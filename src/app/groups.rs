//! Editor groups and tabs: splitting, focusing and closing.

use ratatui::layout::Position;

use crate::{
    explorer::{self},
    icons::Activity,
    workspace::{MAX_GROUPS, TabDrop},
};

use super::{App, Focus, TabsToClose};

/// Where Move Editor sends the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum GroupMove {
    Next,
    Previous,
    New,
}

impl App {
    /// Ctrl+\ / Ctrl+K Ctrl+\: the file in a new group beside or below.
    pub(super) fn split(&mut self, stacked: bool) {
        self.split_to(stacked, true);
    }

    /// Split Left / Up (`after` false) or Right / Down: the file in a new
    /// group on that side.
    pub(super) fn split_to(&mut self, stacked: bool, after: bool) {
        if self.workspace.active().is_none() {
            return;
        }
        if !self.workspace.split_to(stacked, after) {
            self.message = Some(format!(
                "At most {} editor groups",
                crate::workspace::MAX_GROUPS
            ));
        }
        self.find.close();
        self.focus = Focus::Editor;
    }

    /// Ctrl+Alt+Right / Left, Move Editor into New Group: the active tab to
    /// the end of the next or previous group's tabs, or alone into a new
    /// group after its own (next, from the last group, as VS Code does). The
    /// tab is moved, not copied; a group left empty closes.
    pub(super) fn move_editor(&mut self, to: GroupMove) {
        let ws = &self.workspace;
        let (group, groups) = (ws.focused_group(), ws.group_count());
        let Some(tab) = ws.active_index() else {
            return;
        };
        let into = |group: usize| TabDrop::Tabs {
            group,
            index: ws.group_tabs(group).len(),
        };
        let new_group = TabDrop::Split {
            group,
            after: true,
            stacked: ws.stacked(),
        };
        let drop = match to {
            GroupMove::Next if group + 1 < groups => into(group + 1),
            GroupMove::Previous if group > 0 => into(group - 1),
            GroupMove::Next | GroupMove::New => new_group,
            GroupMove::Previous => {
                self.message = Some("There is no editor group before this one".into());
                return;
            }
        };
        if !self.workspace.move_tab(group, tab, drop) {
            self.message = Some(match drop {
                TabDrop::Split { .. } if groups >= MAX_GROUPS => {
                    format!("At most {MAX_GROUPS} editor groups")
                }
                _ => "The only tab in its group".into(),
            });
            return;
        }
        self.find.close();
        self.focus = Focus::Editor;
        self.reveal_active();
    }

    /// What the active tab's menu offers. Splits all go one way, so with
    /// groups already beside (or below) each other only that way is offered,
    /// as dragging a tab does; none past the most groups, or for Settings.
    pub(super) fn tab_menu(&self) -> crate::menu::TabMenu {
        let ws = &self.workspace;
        let single = ws.group_count() == 1;
        let split = ws.group_count() < crate::workspace::MAX_GROUPS && !ws.settings_active();
        let group = ws.focused_group();
        crate::menu::TabMenu {
            file: ws.active().is_some_and(|ed| ed.buffer.path().is_some()),
            split_right: split && (single || !ws.stacked()),
            split_down: split && (single || ws.stacked()),
            previous_group: group > 0,
            next_group: group + 1 < ws.group_count(),
            new_group: ws.group_count() < MAX_GROUPS && ws.tab_count() > 1,
            markdown: !ws.markdown_active()
                && ws.active().is_some_and(|ed| ed.language() == "Markdown"),
        }
    }

    /// Ctrl+K Shift+M: the focused group fills the window, hiding the
    /// sidebar, the panel and the other groups, till pressed again.
    pub(super) fn toggle_zoom(&mut self) {
        if self.zoomed.take().is_some() {
            return;
        }
        self.zoomed = Some(self.workspace.group_count());
        self.focus = Focus::Editor;
        self.find.close();
    }

    /// Ctrl+K Z: Zen mode on or off.
    pub(super) fn toggle_zen(&mut self) {
        self.zen = !self.zen;
        self.zen_escape = false;
        if self.zen {
            self.focus = Focus::Editor;
            self.find.close();
        }
    }

    /// Esc Esc leaves Zen mode; the first Esc still does its own thing.
    /// Returns whether it left.
    pub(super) fn zen_escape(&mut self, key: &ratatui::crossterm::event::KeyEvent) -> bool {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        if !self.zen {
            return false;
        }
        if key.code != KeyCode::Esc || key.modifiers != KeyModifiers::NONE {
            self.zen_escape = false;
            return false;
        }
        if std::mem::replace(&mut self.zen_escape, true) {
            self.toggle_zen();
            return true;
        }
        false
    }

    /// Ends a zoom that no longer holds: a group came or went, or the sidebar
    /// or panel took focus. A maximized panel restores when the editor takes
    /// focus. Called before each draw.
    pub(crate) fn end_zoom_if_left(&mut self) {
        if let Some(count) = self.zoomed
            && (count != self.workspace.group_count() || self.focus != Focus::Editor)
        {
            self.zoomed = None;
        }
        // Zen mode is the editor's alone.
        if self.zen && self.focus != Focus::Editor {
            self.zen = false;
        }
        if self.panel.maximized && self.panel.visible && self.focus == Focus::Editor {
            self.panel.maximized = false;
        }
    }

    /// Ctrl+1..3: focuses a group; one past the last splits.
    pub(super) fn focus_group(&mut self, group: usize) {
        self.focus = Focus::Editor;
        let count = self.workspace.group_count();
        if group == count && count > 0 {
            return self.split(false);
        }
        if group < count && group != self.workspace.focused_group() {
            self.workspace.focus_group(group);
            self.find.close();
            self.use_group_hits(group);
            self.reveal_active();
        }
    }

    /// Focuses the group at `at`.
    pub(super) fn focus_group_at(&mut self, at: Position) {
        let Some(group) = self.view.groups.iter().position(|g| g.area.contains(at)) else {
            return;
        };
        if group != self.workspace.focused_group() {
            self.workspace.focus_group(group);
            self.find.close();
            self.reveal_active();
        }
        self.use_group_hits(group);
    }

    fn use_group_hits(&mut self, group: usize) {
        if let Some(hit) = self.view.groups.get(group).copied() {
            self.view.editor_body = hit.body;
            self.view.editor_text = hit.text;
            self.view.minimap = hit.minimap;
            self.view.minimap_top = hit.minimap_top;
        }
    }

    /// Closes a tab. Unsaved ones need a second close right after (`armed`
    /// is the tab the previous action armed).
    pub(super) fn close_tab(&mut self, index: usize, armed: Option<usize>) {
        if index >= self.workspace.tab_count() {
            return;
        }
        // Settings has nothing unsaved.
        let Some(doc) = self.workspace.tab_doc(index) else {
            self.workspace.close(index);
            return self.reveal_active();
        };
        // Another tab keeps the changes.
        if doc.buffer.is_dirty() && !self.workspace.tab_shared(index) && armed != Some(index) {
            self.close_armed = Some(index);
            self.message = Some(format!(
                "{} has unsaved changes! Close it again to discard them",
                doc.buffer.name()
            ));
            return;
        }
        self.workspace.close(index);
        self.reveal_active();
    }

    /// Ctrl+Shift+T (Ctrl+T where kitty takes that): the last closed file
    /// tab again, at its cursor.
    pub(super) fn reopen_closed_editor(&mut self) {
        match self.workspace.reopen_closed() {
            Some(_) => {
                self.focus = Focus::Editor;
                self.reveal_active();
            }
            None => self.message = Some("No closed editor to reopen".into()),
        }
    }

    /// Closes some tabs; unsaved ones (not open elsewhere) stay.
    pub(super) fn close_tabs(&mut self, which: TabsToClose) {
        let active = self.workspace.active_index();
        let count = self.workspace.tab_count();
        let mut kept = 0;
        for index in (0..count).rev() {
            let close = match which {
                TabsToClose::All => true,
                TabsToClose::Others => Some(index) != active,
                TabsToClose::ToTheRight => active.is_some_and(|a| index > a),
                TabsToClose::Saved => true,
            };
            if !close {
                continue;
            }
            let dirty = self
                .workspace
                .tab_doc(index)
                .is_some_and(|d| d.buffer.is_dirty());
            // Unsaved ones are what Close Saved leaves, open elsewhere or not.
            if dirty && which == TabsToClose::Saved {
                continue;
            }
            if dirty && !self.workspace.tab_shared(index) {
                kept += 1;
                continue;
            }
            self.workspace.close(index);
        }
        self.reveal_active();
        if kept > 0 {
            let tabs = if kept == 1 { "tab" } else { "tabs" };
            self.message = Some(format!("Kept {kept} {tabs} with unsaved changes"));
        }
    }

    /// Selected explorer entry, when focused.
    pub(super) fn explorer_target(&self) -> Option<&explorer::Entry> {
        (self.focus == Focus::Sidebar && self.sidebar_view == Activity::Explorer)
            .then(|| self.explorer.selected_entry())
            .flatten()
    }

    /// Opens the selected file in the next group.
    pub(super) fn open_to_side(&mut self) {
        let Some(path) = self
            .explorer_target()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        match self.workspace.open_beside(&path) {
            Ok(()) => {
                self.focus = Focus::Editor;
                self.find.close();
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }
}
