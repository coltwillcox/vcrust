//! The find widget's keys and clicks.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::find::{Button, Input};

use super::{App, Focus, edit_field, read_only_message, replaced_message};

impl App {
    /// Find keys: Ctrl+F, Ctrl+H (Ctrl+Alt+F where Ctrl+H is Ctrl+Backspace);
    /// while shown, F3 / Shift+F3, Alt+C/W/R toggles, Esc. While focused: Enter
    /// steps (Shift back) or replaces, Ctrl+Alt+Enter replaces all, Tab
    /// switches inputs. Returns whether handled.
    pub(super) fn on_find_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let find = &mut self.find;
        let open = match key.code {
            KeyCode::Char('f' | 'F') if ctrl && alt => Some(true),
            KeyCode::Char('f' | 'F') if ctrl => Some(false),
            KeyCode::Char('h' | 'H') if ctrl && !self.ctrl_h_is_backspace => Some(true),
            _ => None,
        };
        if let Some(replacing) = open {
            find.open(ed, replacing);
            return true;
        }
        if !find.visible {
            return false;
        }
        match key.code {
            KeyCode::F(3) => {
                find.step(ed, !shift);
                return true;
            }
            KeyCode::Esc => {
                find.close();
                return true;
            }
            KeyCode::Char(c)
                if alt && !ctrl && matches!(c.to_ascii_lowercase(), 'c' | 'w' | 'r') =>
            {
                let option = match c.to_ascii_lowercase() {
                    'c' => &mut find.options.case,
                    'w' => &mut find.options.word,
                    _ => &mut find.options.regex,
                };
                *option = !*option;
                if find.focused {
                    find.search_from_origin(ed);
                }
                return true;
            }
            _ => {}
        }
        if !find.focused {
            return false;
        }
        let in_replace = find.replacing && find.input == Some(Input::Replace);
        match key.code {
            KeyCode::Enter if (alt && find.replacing || in_replace) && ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
            }
            KeyCode::Enter if alt && find.replacing => {
                let count = find.replace_all(ed);
                self.message = Some(replaced_message(count));
            }
            KeyCode::Enter if in_replace => find.replace_one(ed),
            KeyCode::Enter => {
                find.step(ed, !shift);
            }
            KeyCode::Tab | KeyCode::BackTab => find.switch_input(),
            KeyCode::Char('v') if ctrl => {
                if let Some(clip) = self.clipboard.paste() {
                    self.find_insert(&clip.text);
                }
            }
            _ => {
                if edit_field(find.field(), key) && !in_replace {
                    find.search_from_origin(ed);
                }
            }
        }
        true
    }

    /// Pastes into the focused find input as one line.
    pub(super) fn find_insert(&mut self, text: &str) {
        let find = &mut self.find;
        // The first line; terminals may paste breaks as `\r`.
        let line = text.split(['\n', '\r']).next().unwrap_or_default();
        find.field().insert(line);
        if find.input == Some(Input::Find)
            && let Some(ed) = self.workspace.active_mut()
        {
            find.search_from_origin(ed);
        }
    }

    pub(super) fn click_find(&mut self, button: Button) {
        self.focus = Focus::Editor;
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let find = &mut self.find;
        match button {
            Button::ToggleReplace => {
                find.replacing = !find.replacing;
                find.input = Some(Input::Find);
            }
            Button::FindInput | Button::ReplaceInput => {
                find.focused = true;
                find.input = Some(if button == Button::FindInput {
                    Input::Find
                } else {
                    Input::Replace
                });
            }
            Button::Case => find.options.case = !find.options.case,
            Button::Word => find.options.word = !find.options.word,
            Button::Regex => find.options.regex = !find.options.regex,
            Button::Previous | Button::Next => {
                find.step(ed, button == Button::Next);
            }
            Button::Close => find.close(),
            Button::ReplaceOne | Button::ReplaceAll if ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
            }
            Button::ReplaceOne => find.replace_one(ed),
            Button::ReplaceAll => {
                let count = find.replace_all(ed);
                self.message = Some(replaced_message(count));
            }
        }
    }
}
