//! The Search view's keys and clicks.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::{
    find::Button,
    icons::Activity,
    search::{Row, Scope},
};

use super::{App, Focus, edit_field};

impl App {
    pub(super) fn search_input_focused(&self) -> bool {
        self.focus == Focus::Sidebar
            && self.sidebar_view == Activity::Search
            && self.layout.sidebar_visible
            && self.search.in_input
    }

    /// Ctrl+Shift+F: focuses search, seeded from a single-line selection.
    pub(super) fn open_search(&mut self) {
        let seed = self
            .workspace
            .active()
            .filter(|_| self.focus == Focus::Editor)
            .and_then(|ed| match ed.selection() {
                Some((start, end)) if start.line == end.line => ed.selected_text(),
                _ => None,
            });
        self.show_view(Activity::Search);
        self.search.in_input = true;
        self.search.in_replace = false;
        match seed {
            Some(seed) if seed != self.search.query.text => {
                self.search.query.set_selected(seed);
                self.start_search();
            }
            _ => {
                let text = std::mem::take(&mut self.search.query.text);
                self.search.query.set_selected(text);
            }
        }
    }

    /// Inputs: typing in the query searches, Alt+C/W/R toggle, Enter reruns,
    /// Tab and Up / Down go between the query and the replacement, Down from
    /// the last to the results. Results: Enter opens (Space keeps focus), Left
    /// / Right fold, typing returns to the query. With the replacement shown,
    /// Ctrl+Enter or Ctrl+Shift+1 replaces the selected match or file,
    /// Ctrl+Alt+Enter all.
    pub(super) fn on_search_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let mut restart = false;
        let search = &mut self.search;
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Char(c)
                if alt && !ctrl && matches!(c.to_ascii_lowercase(), 'c' | 'w' | 'r') =>
            {
                let option = match c.to_ascii_lowercase() {
                    'c' => &mut search.options.case,
                    'w' => &mut search.options.word,
                    _ => &mut search.options.regex,
                };
                *option = !*option;
                restart = true;
            }
            // Legacy terminals send Ctrl+Alt+Enter as Alt+Enter.
            KeyCode::Enter if alt && search.replacing => self.replace_in_files(Scope::All),
            // Kitty reports Ctrl+Shift+1 as `1` or `!`, unless its own
            // shortcut takes it; Ctrl+Enter is free there.
            KeyCode::Char('1' | '!') if ctrl && shift && search.replacing && !search.in_input => {
                self.replace_selected()
            }
            KeyCode::Enter if ctrl && search.replacing && !search.in_input => {
                self.replace_selected()
            }
            _ if search.in_input => match key.code {
                KeyCode::Enter => restart = true,
                KeyCode::Tab | KeyCode::BackTab if search.replacing => {
                    search.in_replace = !search.in_replace;
                }
                KeyCode::Down if search.replacing && !search.in_replace => {
                    search.in_replace = true;
                }
                KeyCode::Down => {
                    search.enter_results();
                }
                KeyCode::Up if search.in_replace => search.in_replace = false,
                KeyCode::Char('v') if ctrl => {
                    if let Some(clip) = self.clipboard.paste() {
                        let line = clip.text.lines().next().unwrap_or_default().to_string();
                        search.field().insert(&line);
                        restart = !search.in_replace;
                    }
                }
                _ => {
                    // The replacement only changes the preview.
                    restart = edit_field(search.field(), key) && !search.in_replace;
                }
            },
            KeyCode::Up => {
                search.move_selection(-1);
                // Back to the input nearest the results.
                search.in_replace = search.replacing;
            }
            KeyCode::Down => search.move_selection(1),
            KeyCode::PageUp => search.page(-1),
            KeyCode::PageDown => search.page(1),
            KeyCode::Home => search.move_selection(isize::MIN / 2),
            KeyCode::End => search.move_selection(isize::MAX / 2),
            KeyCode::Left | KeyCode::Right => {
                let expand = key.code == KeyCode::Right;
                match search.selected_row() {
                    Some(Row::File(file)) if search.is_collapsed(file) == expand => {
                        search.toggle(file)
                    }
                    Some(Row::Match(file, _)) if !expand => search.toggle(file),
                    _ => {}
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => match search.selected_row() {
                Some(Row::File(file)) => search.toggle(file),
                Some(row) => self.open_search_row(row, key.code == KeyCode::Enter),
                None => {}
            },
            KeyCode::Char(c) if !ctrl && !alt => {
                search.in_input = true;
                search.in_replace = false;
                search.query.end();
                search.query.insert(c.encode_utf8(&mut [0; 4]));
                restart = true;
            }
            _ => {}
        }
        if restart {
            self.start_search();
        }
    }

    /// Pastes into the focused input as one line.
    pub(super) fn search_insert(&mut self, text: &str) {
        // The first line; terminals may paste breaks as `\r`.
        let line = text.split(['\n', '\r']).next().unwrap_or_default();
        self.search.field().insert(line);
        if !self.search.in_replace {
            self.start_search();
        }
    }

    /// Opens a match with it selected.
    pub(super) fn open_search_row(&mut self, row: Row, focus_editor: bool) {
        let Some((file, found)) = self.search.row_match(row) else {
            return;
        };
        let (path, line, range) = (file.path.clone(), found.line, found.range.clone());
        self.open_file_preview(path, focus_editor);
        if let Some(ed) = self.workspace.active_mut()
            && line < ed.buffer.len_lines()
        {
            let start = ed
                .buffer
                .char_idx(line, range.start.min(ed.buffer.line_len(line)));
            let end = ed
                .buffer
                .char_idx(line, range.end.min(ed.buffer.line_len(line)));
            ed.select_range(start..end);
        }
    }

    pub(super) fn click_search(&mut self, button: Button) {
        self.show_view(Activity::Search);
        let search = &mut self.search;
        match button {
            Button::Case => search.options.case = !search.options.case,
            Button::Word => search.options.word = !search.options.word,
            Button::Regex => search.options.regex = !search.options.regex,
            Button::ToggleReplace => {
                search.toggle_replace();
                search.in_input = true;
                return;
            }
            Button::ReplaceAll => return self.replace_in_files(Scope::All),
            Button::ReplaceInput => {
                search.in_input = true;
                search.in_replace = true;
                return;
            }
            _ => {
                search.in_input = true;
                search.in_replace = false;
                return;
            }
        }
        self.start_search();
    }
}
