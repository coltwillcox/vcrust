//! Mouse in an editor: clicks in the text, Alt and column clicks, and the
//! lightbulb, code lenses, blame and sticky lines.

use super::*;

impl App {
    /// Right click in text: moves the cursor (keeping a selection) and opens
    /// the editor menu.
    pub(super) fn right_press_text(&mut self, at: Position, menu_at: (u16, u16)) -> bool {
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        let selected = self
            .workspace
            .active()
            .is_some_and(|ed| ed.selected_chars() > 0);
        if !selected {
            self.click_editor(at, false);
            self.selecting_text = false;
        }
        self.menu = Some(crate::menu::Menu::editor(menu_at));
        true
    }

    pub(super) fn press_editor_area(&mut self, at: Position, shift: bool) -> bool {
        if self.press_settings(at) {
            return true;
        }
        // The definition or references peek: its parts, else a click
        // elsewhere closes it.
        if let Some(&(_, hit)) = self
            .view
            .location_peek_hits
            .iter()
            .find(|(r, _)| r.contains(at))
        {
            let double = self.double_press(at);
            self.press_location_peek(hit, double);
            return true;
        }
        if self.view.location_peek.contains(at) {
            return true;
        }
        self.location_peek = None;
        if let Some(&(_, button)) = self.view.peek_buttons.iter().find(|(r, _)| r.contains(at)) {
            let hunk = self.peek.as_ref().map(|peek| peek.hunk);
            match button {
                PeekButton::Stage => self.stage_hunks(hunk),
                PeekButton::Revert => self.revert_hunks(hunk),
                PeekButton::Close => self.peek = None,
                PeekButton::Previous => self.go_to_change(false),
                PeekButton::Next => self.go_to_change(true),
            }
            return true;
        }
        if self.view.peek.contains(at) {
            return false;
        }
        if let Some(&(_, group, button)) =
            self.view.diff_buttons.iter().find(|(r, ..)| r.contains(at))
        {
            self.focus_group(group);
            match button {
                DiffButton::OpenFile => self.open_file_of_diff(),
                DiffButton::ToggleInline => self.diff_inline = !self.diff_inline,
                DiffButton::History => self.view_file_history(),
                DiffButton::NextChange => self.go_to_change(true),
                DiffButton::PreviousChange => self.go_to_change(false),
                DiffButton::Preview => self.open_markdown_preview(true),
                DiffButton::PreviewSource => self.close_markdown_preview(),
            }
            return true;
        }
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        if self.press_scrollbar(at) {
            return true;
        }
        if self.press_lightbulb(at)
            || self.press_block_button(at)
            || self.press_line_stage(at)
            || self.press_code_lens(at)
            || self.press_sticky(at)
            || self.press_breakpoint(at)
            || self.press_blame(at)
            || self.press_conflict_action(at)
            || self.press_marker(at)
            || self.press_chevron(at)
        {
            return true;
        }
        if self.view.minimap.contains(at) {
            self.press_minimap(at);
            return true;
        }
        self.press_editor(at, shift);
        true
    }

    /// Shows code actions.
    fn press_lightbulb(&mut self, at: Position) -> bool {
        if !self.view.lightbulb.is_some_and(|r| r.contains(at)) {
            return false;
        }
        self.quick_fix();
        true
    }

    /// Runs the code lens clicked.
    fn press_code_lens(&mut self, at: Position) -> bool {
        let Some(&(_, group, index)) = self.view.code_lenses.iter().find(|(r, ..)| r.contains(at))
        else {
            return false;
        };
        let Some(path) = self
            .workspace
            .group_editor(group)
            .and_then(|ed| ed.buffer.path())
            .map(std::path::Path::to_path_buf)
        else {
            return false;
        };
        self.run_code_lens(&path, index);
        true
    }

    /// Opens the blamed commit's change.
    fn press_blame(&mut self, at: Position) -> bool {
        if !self.view.blame.is_some_and(|r| r.contains(at)) {
            return false;
        }
        self.open_blame();
        true
    }

    /// Goes to a sticky line: cursor at its first non-blank, line at the top.
    fn press_sticky(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(&(_, _, line)) = self
            .view
            .sticky
            .iter()
            .find(|(row, g, _)| *g == group && row.contains(at))
        else {
            return false;
        };
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let col = ed
            .buffer
            .line_chars(line)
            .take_while(|c| c.is_whitespace() && *c != '\n')
            .count();
        ed.go_to(line, col);
        ed.scroll_to(line);
        true
    }

    /// Press in text: click places (Shift extends), double selects a word,
    /// triple the line. Line numbers go to the first visible column.
    fn press_editor(&mut self, at: Position, shift: bool) {
        let in_diff = self.view.diff_hits.iter().any(|hit| hit.area.contains(at));
        if !self.view.editor_body.contains(at) && !in_diff {
            return;
        }
        let now = Instant::now();
        let count = match self.last_click {
            Some((time, place, count)) if place == at && now - time < DOUBLE_CLICK => count % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, at, count));
        self.selecting_text = true;
        self.find.focused = false;
        self.click_editor(at, shift && count == 1);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match count {
            2 => ed.select_word(),
            3 => ed.select_line(),
            _ => {}
        }
    }

    /// Alt+click in text: a caret there, or none if one was. Not in diffs.
    pub(super) fn alt_click_editor(&mut self, at: Position) -> bool {
        let text = self.view.editor_text;
        let group = self.workspace.focused_group();
        if !self.view.editor_body.contains(at)
            || text.is_empty()
            || self.view.diff_hits.iter().any(|h| h.group == group)
        {
            return false;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x).min(text.width - 1);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        ed.toggle_caret_at(row as usize, cell as usize);
        self.find.focused = false;
        self.focus = Focus::Editor;
        true
    }

    /// Shift+Alt or the middle button in text: a column selection to `at`
    /// (`start`: a new one, from the cursor or, `here`, from `at`), grown
    /// while dragged. Not in diffs.
    pub(super) fn column_press(&mut self, at: Position, start: bool, here: bool) -> bool {
        if start && here {
            self.focus_group_at(at);
        }
        let text = self.view.editor_text;
        let group = self.workspace.focused_group();
        if start
            && (!self.view.editor_body.contains(at)
                || self.view.diff_hits.iter().any(|h| h.group == group))
        {
            return false;
        }
        if text.is_empty() {
            return false;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        ed.column_select_at(row as usize, cell as usize, start, here);
        self.selecting_columns = true;
        self.find.focused = false;
        self.focus = Focus::Editor;
        true
    }

    /// Places the cursor at the nearest text cell (left of the text: first
    /// column).
    pub(super) fn click_editor(&mut self, at: Position, extend: bool) {
        let group = self.workspace.focused_group();
        if let Some(hit) = self
            .view
            .diff_hits
            .iter()
            .find(|h| h.group == group)
            .cloned()
        {
            let text = hit.text;
            if text.is_empty() || !hit.area.contains(at) && !extend {
                return;
            }
            let row = (at.y.clamp(text.y, text.bottom() - 1) - text.y) as usize;
            if self.click_read_only_diff(row, extend) {
                return;
            }
            let cell = at.x.saturating_sub(text.x).min(text.width - 1) as usize;
            let line = hit.lines.get(row).copied().flatten();
            if let (Some(line), Some(ed)) = (line, self.workspace.active_mut()) {
                ed.click_line(line, cell, extend);
            }
            return;
        }
        let text = self.view.editor_text;
        if text.is_empty() {
            return;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x).min(text.width - 1);
        if let Some(ed) = self.workspace.active_mut() {
            ed.click(row as usize, cell as usize, extend);
        }
    }
}
