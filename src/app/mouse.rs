//! Mouse: clicks, drags (text selection, minimap slider, scrollbar thumb,
//! sidebar resize, explorer moves) and the wheel.

use std::time::Instant;

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
};

use super::{App, DOUBLE_CLICK, DiffButton, Focus, PeekButton, PeekHit, TabHit};
use crate::workspace::TabDrop;
use crate::{diff::DiffKind, icons::Activity, minimap, scrollbar::Axis, search::Row, ui};

mod editor;
mod scroll;
mod tabs;

impl App {
    /// Returns whether to redraw.
    pub(super) fn on_mouse(&mut self, mouse: MouseEvent) -> bool {
        let at = Position::new(mouse.column, mouse.row);
        // The activity bar's tint follows the mouse, menus open or not.
        let mut tint_moved = false;
        if mouse.kind == MouseEventKind::Moved {
            let bar = self.view.areas.activity_bar;
            let open = self.open_view();
            let over = bar
                .contains(at)
                .then(|| ui::activity_at(bar, at, open))
                .flatten();
            tint_moved = std::mem::replace(&mut self.activity_hover, over) != over;
        }
        // So does the sidebar row's highlight; not while dragging.
        if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(_)) {
            let row = match mouse.kind {
                MouseEventKind::Moved => self
                    .view
                    .hover_lists
                    .iter()
                    .find(|list| list.contains(at))
                    .map(|list| ratatui::layout::Rect::new(list.x, at.y, list.width, 1)),
                _ => None,
            };
            tint_moved |= std::mem::replace(&mut self.sidebar_hover, row) != row;
        }
        // A link under the mouse with Ctrl held, as one to Ctrl+click. Resting
        // on one, Ctrl alone is reported, to show it without moving.
        if mouse.kind == MouseEventKind::Moved {
            self.mouse_at = Some(at);
            // A diff's block buttons show over the change under the mouse.
            let block = self.block_under(at);
            tint_moved |= std::mem::replace(&mut self.diff_block_hover, block) != block;
            // A faint breakpoint shows where a click would set one.
            let cell = self.breakpoint_cell_line(at);
            tint_moved |= std::mem::replace(&mut self.breakpoint_hover, cell) != cell;
            let over = self
                .link_rect_at(at)
                .filter(|_| crate::settings::current().link_underline);
            crate::terminal::report_all_keys(over.is_some());
            let ctrl = mouse.modifiers.contains(KeyModifiers::CONTROL);
            let link = over.filter(|_| ctrl);
            tint_moved |= std::mem::replace(&mut self.link_hover, link) != link;
        }
        if self.menu.is_some() {
            return self.on_menu_mouse(mouse, at) | tint_moved;
        }
        if self.about.is_some() {
            return self.on_about_mouse(mouse, at) | tint_moved;
        }
        if mouse.kind == MouseEventKind::Moved {
            return self.hover_at(at) | tint_moved;
        }
        // Any other mouse action closes a hover; a press closes popups too.
        self.hover = None;
        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.completion = None;
            self.signature = None;
        }
        if self.quick.is_some() {
            return self.on_quick_mouse(mouse, at);
        }
        // A click elsewhere closes the prompt.
        if self.prompt.is_some() {
            if !matches!(mouse.kind, MouseEventKind::Down(_)) {
                return false;
            }
            if self.view.prompt.contains(at) {
                self.press_prompt(at);
                return true;
            }
            self.prompt = None;
        }
        // A click on a toast dismisses it.
        if matches!(mouse.kind, MouseEventKind::Down(_))
            && let Some(i) = self.view.toasts.iter().position(|r| r.contains(at))
        {
            let toasts = &mut self.notifications.toasts;
            // Those drawn are the newest.
            let index = toasts.len() - self.view.toasts.len() + i;
            toasts.remove(index);
            self.view.toasts.remove(i);
            return true;
        }
        if let Some(redraw) = self.on_panel_mouse(mouse, at) {
            return redraw;
        }
        match mouse.kind {
            MouseEventKind::Down(button) => {
                let close_armed = self.close_armed.take();
                match button {
                    MouseButton::Left => self.press(at, mouse.modifiers, close_armed),
                    MouseButton::Middle => {
                        self.middle_press(at, close_armed) || self.column_press(at, true, true)
                    }
                    MouseButton::Right => self.right_press(at),
                }
            }
            MouseEventKind::Drag(MouseButton::Left | MouseButton::Middle)
                if self.selecting_columns =>
            {
                self.column_press(at, false, false)
            }
            MouseEventKind::Drag(MouseButton::Left) => self.drag(at),
            MouseEventKind::Up(MouseButton::Middle) => std::mem::take(&mut self.selecting_columns),
            MouseEventKind::Up(MouseButton::Left) => self.release(),
            // Shift+wheel scrolls sideways, as terminals send no horizontal
            // wheel.
            MouseEventKind::ScrollLeft => self.scroll_sideways(at, -1),
            MouseEventKind::ScrollRight => self.scroll_sideways(at, 1),
            MouseEventKind::ScrollUp if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_sideways(at, -1)
            }
            MouseEventKind::ScrollDown if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_sideways(at, 1)
            }
            MouseEventKind::ScrollUp => self.scroll_wheel(at, -1),
            MouseEventKind::ScrollDown => self.scroll_wheel(at, 1),
            // Never redraw for plain moves.
            _ => false,
        }
    }

    /// Menu open: hovering selects, clicking runs; a click outside only closes.
    fn on_menu_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let rect = self.view.menu;
        let Some(menu) = &mut self.menu else {
            return false;
        };
        // The entry on that row, inside the border.
        let entry = (rect.contains(at) && at.y > rect.y && at.y + 1 < rect.bottom())
            .then(|| (at.y - rect.y - 1) as usize);
        match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                let before = menu.selected;
                match entry {
                    Some(i) => menu.select(i),
                    None => menu.selected = None,
                }
                menu.selected != before
            }
            MouseEventKind::Down(MouseButton::Left) if entry.is_some() => {
                if let Some(action) = entry.and_then(|i| menu.action(i)) {
                    self.menu = None;
                    self.run_code_action(action);
                } else if let Some(action) = entry.and_then(|i| menu.tape_action(i)) {
                    self.menu = None;
                    self.tape_action(action);
                } else if let Some(command) = entry.and_then(|i| menu.command(i)) {
                    self.menu = None;
                    self.run_command(command);
                }
                true
            }
            MouseEventKind::Down(_) => {
                self.menu = None;
                true
            }
            _ => false,
        }
    }

    /// About open: hovering selects a button, clicking presses; a click outside
    /// only closes.
    fn on_about_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let button = self
            .view
            .about_buttons
            .iter()
            .find(|(rect, _)| rect.contains(at))
            .map(|&(_, i)| i);
        let inside = self.view.about.contains(at);
        let Some(about) = &mut self.about else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::Moved => match button {
                Some(i) if about.button != i => {
                    about.button = i;
                    true
                }
                _ => false,
            },
            MouseEventKind::Down(MouseButton::Left) if button.is_some() => {
                self.press_about(button.unwrap_or_default());
                true
            }
            MouseEventKind::Down(_) if !inside => {
                self.about = None;
                true
            }
            _ => false,
        }
    }

    /// Whether this press completes a double click.
    fn double_press(&mut self, at: Position) -> bool {
        let now = Instant::now();
        let double = self
            .last_press
            .is_some_and(|(time, place)| place == at && now - time < DOUBLE_CLICK);
        self.last_press = (!double).then_some((now, at));
        double
    }

    /// Left press. Returns whether to redraw.
    fn press(&mut self, at: Position, modifiers: KeyModifiers, close_armed: Option<usize>) -> bool {
        // A link: Ctrl+click anywhere, a click in a preview.
        if let Some(target) = self.link_at(at, modifiers.contains(KeyModifiers::CONTROL)) {
            self.follow_link(target);
            return true;
        }
        if self.press_tab_arrow(at) || self.press_button(at, close_armed) || self.press_tape(at) {
            return true;
        }
        let areas = self.view.areas;
        if areas.sidebar_border().is_some_and(|r| r.contains(at)) {
            self.resizing_sidebar = true;
            false
        } else if self.view.graph_sash.contains(at) {
            self.resizing_graph = true;
            true
        } else if areas.activity_bar.contains(at) {
            match ui::activity_at(areas.activity_bar, at, self.open_view()) {
                Some(hit) => {
                    self.click_activity(hit);
                    true
                }
                None => false,
            }
        } else if areas.sidebar.is_some_and(|r| r.contains(at)) {
            self.press_sidebar(at);
            true
        } else if areas.editor.contains(at)
            && ((modifiers == KeyModifiers::ALT && self.alt_click_editor(at))
                || (modifiers == KeyModifiers::SHIFT | KeyModifiers::ALT
                    && self.column_press(at, true, false)))
        {
            true
        } else if areas.editor.contains(at) {
            let ctrl = modifiers.contains(KeyModifiers::CONTROL);
            let pressed = self.press_editor_area(at, modifiers.contains(KeyModifiers::SHIFT));
            // Ctrl+click: go to definition.
            if ctrl && self.text_at(at).is_some() {
                self.selecting_text = false;
                self.go_to_definition();
            }
            pressed
        } else {
            false
        }
    }

    /// Left press on a split button, tab, view or widget button, status item or
    /// breadcrumb. Returns whether it hit one.
    fn press_button(&mut self, at: Position, close_armed: Option<usize>) -> bool {
        let view = &self.view;
        let on = |rect: &ratatui::layout::Rect| rect.contains(at);
        if let Some(&(_, group, forward)) = view.nav_arrows.iter().find(|(r, ..)| on(r)) {
            self.focus_group(group);
            self.run_command(match forward {
                true => crate::commands::Command::GoForward,
                false => crate::commands::Command::GoBack,
            });
        } else if let Some(&(_, group)) = view.split_buttons.iter().find(|(r, _)| on(r)) {
            self.focus_group(group);
            self.split(false);
        } else if let Some(tab) = self.tab_at(at) {
            if tab.group != self.workspace.focused_group() {
                self.focus_group(tab.group);
            }
            if tab.close.contains(at) {
                self.close_tab(tab.index, close_armed);
            } else {
                self.workspace.activate(tab.index);
                // Double click pins a preview.
                if self.double_press(at) {
                    self.workspace.keep(tab.index);
                }
                self.focus = Focus::Editor;
                self.reveal_active();
                self.tab_drag = Some((tab.group, tab.index, at));
            }
        } else if let Some(&(_, action)) = view.search_actions.iter().find(|(r, _)| on(r)) {
            self.focus = Focus::Sidebar;
            self.run_command(match action {
                crate::search::Action::Refresh => crate::commands::Command::SearchRefresh,
                crate::search::Action::Clear => crate::commands::Command::SearchClear,
                crate::search::Action::CollapseAll => crate::commands::Command::SearchCollapseAll,
            });
        } else if let Some(&(_, scope)) = view.search_replace.iter().find(|(r, _)| on(r)) {
            self.click_replace(scope);
        } else if let Some(&(_, button)) = view.search_hits.iter().find(|(r, _)| on(r)) {
            self.click_search(button);
        } else if let Some(&(_, button)) = view.scm_hits.iter().find(|(r, _)| on(r)) {
            self.click_scm(button);
        } else if let Some(&(_, action)) = view.explorer_hits.iter().find(|(r, _)| on(r)) {
            self.focus = Focus::Sidebar;
            self.explorer_action(action);
        } else if let Some(&(_, button)) = view.debug_hits.iter().find(|(r, _)| on(r)) {
            self.run_command(button.command());
        } else if let Some(&(_, follow)) = view.outline_hits.iter().find(|(r, _)| on(r)) {
            if follow {
                self.toggle_outline_follow();
            } else {
                self.sort_outline(self.outline.sort.next());
            }
        } else if let Some(&(_, button)) = view.find_hits.iter().find(|(r, _)| on(r)) {
            self.click_find(button);
        } else if let Some(&(_, item)) = view.status_items.iter().find(|(r, _)| on(r)) {
            self.click_status_item(item);
        } else if let Some(&(_, group, symbol)) = view.symbol_crumbs.iter().find(|(r, ..)| on(r)) {
            self.click_symbol_crumb(group, symbol);
        } else if let Some((_, path)) = view.breadcrumbs.iter().find(|(r, _)| on(r)) {
            // Revealing in the explorer instead of a picker.
            let path = path.clone();
            self.explorer.reveal(&path);
            self.show_explorer();
        } else {
            return false;
        }
        true
    }

    /// Middle press closes the tab.
    fn middle_press(&mut self, at: Position, close_armed: Option<usize>) -> bool {
        let Some(tab) = self.tab_at(at) else {
            return false;
        };
        if tab.group != self.workspace.focused_group() {
            self.focus_group(tab.group);
        }
        self.close_tab(tab.index, close_armed);
        true
    }

    /// Right click: a graph commit's menu.
    fn right_press(&mut self, at: Position) -> bool {
        let menu_at = (at.x, at.y + 1);
        if let Some((_, root)) = self.view.tapes.iter().find(|(r, _)| r.contains(at)) {
            self.menu_tape = Some(root.clone());
            self.menu = Some(crate::menu::Menu::tape(menu_at));
            return true;
        }
        if let Some(&(_, index)) = self.view.problem_rows.iter().find(|(r, _)| r.contains(at)) {
            self.right_click_problem(index, menu_at);
            return true;
        }
        if let Some(tab) = self.tab_at(at) {
            if tab.group != self.workspace.focused_group() {
                self.focus_group(tab.group);
            }
            self.workspace.activate(tab.index);
            self.focus = Focus::Editor;
            self.reveal_active();
            let menu = self.tab_menu();
            self.menu = Some(crate::menu::Menu::tab(menu_at, menu));
            return true;
        }
        if self.view.groups.iter().any(|g| g.body.contains(at)) && self.right_press_breakpoint(at) {
            return true;
        }
        if self.view.groups.iter().any(|g| g.text.contains(at)) {
            return self.right_press_text(at, menu_at);
        }
        let list = self.view.sidebar_list;
        if self.sidebar_view == Activity::Explorer && list.contains(at) {
            self.focus = Focus::Sidebar;
            if self.explorer.select_row((at.y - list.y) as usize) {
                self.open_explorer_menu(menu_at);
            }
            return true;
        }
        if self.sidebar_view == Activity::Run && list.contains(at) {
            self.focus = Focus::Sidebar;
            self.right_press_run((at.y - list.y) as usize, menu_at);
            return true;
        }
        if self.sidebar_view == Activity::Bookmarks && list.contains(at) {
            self.focus = Focus::Sidebar;
            let row = self.bookmark_list.scroll + (at.y - list.y) as usize;
            if row < self.bookmark_rows().len() {
                self.bookmark_list.selected = row;
                self.open_bookmark_menu(menu_at);
            }
            return true;
        }
        if self.sidebar_view == Activity::SourceControl && list.contains(at) {
            self.focus = Focus::Sidebar;
            self.scm.in_input = false;
            self.graph.active = false;
            // Not for a heading: its buttons are on it.
            if self.scm.click((at.y - list.y) as usize)
                && !matches!(
                    self.scm.selected_row(),
                    Some(crate::scm::ScmRow::Header { .. })
                )
            {
                self.open_change_menu(menu_at);
            }
            return true;
        }
        let graph = self.view.graph_list;
        if self.sidebar_view != Activity::SourceControl || !graph.contains(at) {
            return false;
        }
        self.focus = Focus::Sidebar;
        self.scm.in_input = false;
        if let Some(crate::scm_graph::Item::Commit(_)) = self.graph.click((at.y - graph.y) as usize)
        {
            self.open_commit_menu((at.x, at.y + 1));
        }
        true
    }

    /// The selected explorer entry's menu at `at`.
    pub(super) fn open_explorer_menu(&mut self, at: (u16, u16)) {
        if let Some(entry) = self.explorer.selected_entry() {
            self.menu = Some(crate::menu::Menu::explorer(at, entry.is_dir));
        }
    }

    /// Focuses the sidebar; a single click on a row opens it, keeping focus.
    fn press_sidebar(&mut self, at: Position) {
        self.focus = Focus::Sidebar;
        let graph = self.view.graph_list;
        if self.sidebar_view == Activity::SourceControl && graph.contains(at) {
            self.scm.in_input = false;
            // Single click opens: a commit's files, a file's diff.
            if let Some(item) = self.graph.click((at.y - graph.y) as usize) {
                self.open_graph_item(item, false);
            }
            return;
        }
        let list = self.view.sidebar_list;
        if !list.contains(at) {
            return;
        }
        let row = (at.y - list.y) as usize;
        match self.sidebar_view {
            Activity::Search => match self.search.click(row) {
                Some(Row::File(file)) => self.search.toggle(file),
                Some(row) => self.open_search_row(row, false),
                None => {}
            },
            Activity::SourceControl => {
                self.graph.active = false;
                if self.scm.click(row) {
                    self.open_selected_change(false);
                }
            }
            Activity::Outline => self.click_outline(row),
            Activity::Bookmarks => self.click_bookmark(row),
            Activity::Run => self.click_run(row, at),
            Activity::Explorer => {
                let opened = self.explorer.click(row);
                self.explorer_drag = self
                    .explorer
                    .selected_entry()
                    .map(|entry| entry.path.clone());
                // Click previews, double click pins.
                match opened {
                    Some(path) if self.double_press(at) => self.open_file(path, false),
                    Some(path) => self.open_file_preview(path, false),
                    None => {}
                }
            }
        }
    }

    /// Click in the prompt: takes a choice like Enter, or inserts a completion
    /// like Tab.
    fn press_prompt(&mut self, at: Position) {
        let Some(&(_, index)) = self
            .view
            .prompt_rows
            .iter()
            .find(|(row, _)| row.contains(at))
        else {
            return;
        };
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let choice = !prompt.input;
        if choice {
            prompt.chosen = Some(index);
            self.on_prompt_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        } else {
            // Tab inserts the one after the chosen.
            let len = prompt.matches.len();
            prompt.chosen = Some((index + len - 1) % len);
            self.on_prompt_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        }
    }

    /// Left drag: slider, sidebar edge, selection or explorer entry. Returns
    /// whether to redraw.
    fn drag(&mut self, at: Position) -> bool {
        if let Some((group, axis, grab)) = self.scrollbar_grab {
            self.workspace.with_group(group, |ed| ed.snap_scroll());
            self.drag_scrollbar(at, group, axis, grab);
            true
        } else if let Some(grab) = self.minimap_grab {
            if let Some(ed) = self.workspace.active_mut() {
                ed.snap_scroll();
            }
            self.drag_minimap(at, grab);
            true
        } else if self.resizing_sidebar {
            if let Some(sidebar) = self.view.areas.sidebar {
                let width = at.x.saturating_sub(sidebar.x) + 1;
                self.layout.set_sidebar_width(width);
            }
            true
        } else if self.resizing_panel {
            let most = self
                .view
                .areas
                .editor
                .height
                .saturating_sub(crate::layout::MIN_PANEL_HEIGHT);
            let height = self.view.panel.bottom().saturating_sub(at.y);
            self.panel.height = height.min(most).max(crate::layout::MIN_PANEL_HEIGHT);
            self.panel.maximized = false;
            true
        } else if self.resizing_graph {
            self.drag_graph_sash(at);
            true
        } else if self.selecting_text {
            self.click_editor(at, true);
            true
        } else if self.tab_drag.is_some() {
            self.drag_tab(at)
        } else {
            self.drag_entry(at)
        }
    }

    /// The line above the graph follows the mouse: the graph keeps a commit
    /// row and the changes one; unfolds a folded graph.
    fn drag_graph_sash(&mut self, at: Position) {
        let area = self.view.graph_split;
        // Changes, the line, the heading and a commit.
        if area.height < 4 {
            return;
        }
        let most = area.height - 2;
        let below = area.bottom().saturating_sub(at.y + 1);
        self.graph.size = below.clamp(2, most);
        self.graph.collapsed = false;
    }

    /// Dragging an entry highlights the target folder (never itself or a
    /// descendant). Returns whether that changed.
    fn drag_entry(&mut self, at: Position) -> bool {
        let Some(source) = &self.explorer_drag else {
            return false;
        };
        let list = self.view.sidebar_list;
        let target = list
            .contains(at)
            .then(|| self.explorer.row_at((at.y - list.y) as usize))
            .flatten()
            .map(|row| match row.entry.is_dir {
                true => row.entry.path.clone(),
                false => row.entry.path.parent().unwrap_or(&row.entry.path).into(),
            })
            .filter(|dir| !dir.starts_with(source) && source.parent() != Some(dir.as_path()));
        let changed = target != self.drop_target;
        self.drop_target = target;
        changed
    }

    /// Release: drops a dragged entry and ends drags. Returns whether to
    /// redraw.
    fn release(&mut self) -> bool {
        if let (Some((group, tab, _)), Some(drop)) = (self.tab_drag.take(), self.tab_drop.take())
            && self.workspace.move_tab(group, tab, drop)
        {
            // Groups may have come or gone.
            self.tab_scroll.clear();
            self.focus = Focus::Editor;
            self.reveal_active();
            return true;
        }
        let dropped = match (self.explorer_drag.take(), self.drop_target.take()) {
            (Some(source), Some(dir)) => {
                self.drop_entry(source, dir);
                true
            }
            _ => false,
        };
        self.resizing_sidebar = false;
        self.resizing_panel = false;
        // The line above the graph goes back to its color.
        let graph_line = std::mem::take(&mut self.resizing_graph);
        self.minimap_grab = None;
        self.scrollbar_grab = None;
        self.selecting_text = false;
        self.selecting_columns = false;
        dropped || graph_line
    }
}
