//! The Settings editor's tab: its keys, clicks and wheel. Each change goes
//! to settings.json at once, through [`App::set_setting`].

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::{Position, Rect},
};
use serde_json::Value;

use super::{App, Focus, edit_field};
use crate::{
    commands::Command,
    settings::{self, Kind, SPECS},
    settings_editor::{SettingsEditor, modified, next_choice, typed_value},
};

/// Where the Settings editor drew its parts, for clicks.
#[derive(Clone, Debug, Default)]
pub struct SettingsHits {
    /// The whole editor: the wheel scrolls it.
    pub area: Rect,
    pub search: Rect,
    /// `Edit in settings.json`.
    pub link: Rect,
    /// Each setting shown: its lines, and its control.
    pub settings: Vec<(Rect, usize, Rect)>,
}

impl App {
    /// `Preferences: Open Settings` (Ctrl+,): the Settings editor, its
    /// search box ready.
    pub(super) fn open_settings_editor(&mut self) {
        self.workspace.open_settings();
        self.focus = Focus::Editor;
        self.find.close();
        let editor = &mut self.settings_editor;
        editor.in_search = true;
        editor.editing = None;
        editor.invalid = None;
    }

    /// A key while the Settings editor has the focus.
    pub(super) fn on_settings_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let current = settings::current();
        let editor = &mut self.settings_editor;
        editor.invalid = None;
        editor.follow = true;

        // Typing a value: Enter takes it, Esc leaves it as it was.
        if let Some(field) = &mut editor.editing {
            match key.code {
                KeyCode::Enter => {
                    let spec = &SPECS[editor.selected];
                    match typed_value(spec.kind, &field.text) {
                        Ok(value) => {
                            editor.editing = None;
                            self.set_setting(spec.key, Some(value));
                        }
                        Err(why) => editor.invalid = Some(why),
                    }
                }
                KeyCode::Esc => editor.editing = None,
                _ => {
                    edit_field(field, key);
                }
            }
            return;
        }

        if ctrl && matches!(key.code, KeyCode::Char('f' | 'F')) {
            editor.in_search = true;
            return;
        }
        if editor.in_search {
            match key.code {
                KeyCode::Down | KeyCode::Enter | KeyCode::Tab => {
                    if editor.selected_spec(&current).is_some() {
                        editor.in_search = false;
                    }
                }
                KeyCode::Esc => editor.search = crate::field::Field::new(""),
                _ => {
                    if edit_field(&mut editor.search, key) {
                        editor.scroll = 0;
                    }
                }
            }
            return;
        }

        let Some(spec) = editor.selected_spec(&current) else {
            editor.in_search = true;
            return;
        };
        match key.code {
            KeyCode::Down => editor.step(1, &current),
            KeyCode::Up => editor.step(-1, &current),
            KeyCode::PageDown => editor.step(5, &current),
            KeyCode::PageUp => editor.step(-5, &current),
            KeyCode::Home => editor.select_end(true, &current),
            KeyCode::End => editor.select_end(false, &current),
            KeyCode::Esc | KeyCode::BackTab => editor.in_search = true,
            KeyCode::Enter | KeyCode::Char(' ') => self.change_setting(true),
            KeyCode::Right if matches!(spec.kind, Kind::Choice(_)) => self.change_setting(true),
            KeyCode::Left if matches!(spec.kind, Kind::Choice(_)) => self.change_setting(false),
            // Back to the default: out of settings.json.
            KeyCode::Delete | KeyCode::Backspace => {
                if modified(spec, &current) {
                    self.set_setting(spec.key, None);
                } else {
                    self.message = Some(format!("{} is at its default", spec.title));
                }
            }
            // Typing in the list searches, as in VS Code.
            KeyCode::Char(c) if !ctrl && !alt => {
                editor.in_search = true;
                editor.search.end();
                editor.search.insert(c.encode_utf8(&mut [0; 4]));
                editor.scroll = 0;
            }
            _ => {}
        }
    }

    /// Changes the selected setting by its control: a flag turned over, a
    /// choice to the next (`forward`) or the one before, a number or a
    /// list of columns to type.
    fn change_setting(&mut self, forward: bool) {
        let current = settings::current();
        let editor = &mut self.settings_editor;
        let spec = &SPECS[editor.selected];
        let value = (spec.get)(&current);
        match spec.kind {
            Kind::Flag | Kind::Switch { .. } => {
                let on = spec.kind.is_on(&value);
                self.set_setting(spec.key, Some(spec.kind.switched(!on)));
            }
            Kind::Choice(names) => {
                let next = next_choice(names, value.as_str().unwrap_or_default(), forward);
                self.set_setting(spec.key, Some(Value::from(next)));
            }
            Kind::Number { .. } | Kind::Columns | Kind::Patterns => editor.start_editing(&current),
        }
    }

    /// A press in the Settings editor: the search box, the link to the
    /// file, a setting (its control changes it). Returns whether it was
    /// on the editor.
    pub(super) fn press_settings(&mut self, at: Position) -> bool {
        let hits = self.view.settings.clone();
        if !hits.area.contains(at) {
            return false;
        }
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        let current = settings::current();
        let editor = &mut self.settings_editor;
        editor.invalid = None;
        editor.follow = true;
        if hits.search.contains(at) {
            editor.editing = None;
            editor.in_search = true;
        } else if hits.link.contains(at) {
            self.run_command(Command::OpenSettingsJson);
        } else if let Some(&(_, index, control)) =
            hits.settings.iter().find(|(lines, ..)| lines.contains(at))
        {
            let again = editor.selected == index && editor.editing.is_some();
            if !again {
                editor.editing = None;
            }
            editor.selected = index;
            editor.in_search = false;
            if control.contains(at) && !again {
                self.change_setting(true);
            }
        } else if editor.selected_spec(&current).is_some() {
            editor.editing = None;
            editor.in_search = false;
        }
        true
    }

    /// The wheel over the Settings editor scrolls it, three lines a notch.
    pub(super) fn scroll_settings(&mut self, at: Position, delta: isize) -> bool {
        if !self.view.settings.area.contains(at) {
            return false;
        }
        let editor: &mut SettingsEditor = &mut self.settings_editor;
        editor.scroll = editor.scroll.saturating_add_signed(delta * 3);
        // Kept to the list by the next draw.
        editor.follow = false;
        true
    }
}
