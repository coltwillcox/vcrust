//! The Settings editor's input. Changes go straight to settings.json via
//! [`App::set_setting`].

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

/// Click targets.
#[derive(Clone, Debug, Default)]
pub struct SettingsHits {
    /// Whole editor, for the wheel.
    pub area: Rect,
    pub search: Rect,
    /// `User` and `Workspace`.
    pub scopes: [Rect; 2],
    /// `Edit in settings.json`.
    pub link: Rect,
    /// `Reset Modified`, when some are.
    pub reset: Rect,
    /// Each setting's lines and control.
    pub settings: Vec<(Rect, usize, Rect)>,
    /// Group headings: a click shows the group's settings alone.
    pub headings: Vec<(Rect, settings::Group)>,
    /// Unknown keys: a click opens settings.json at one.
    pub unknown: Vec<(Rect, String)>,
}

impl App {
    /// Ctrl+,: opens the Settings editor with the search focused.
    pub(super) fn open_settings_editor(&mut self) {
        self.workspace.open_settings();
        self.focus = Focus::Editor;
        self.find.close();
        let editor = &mut self.settings_editor;
        editor.in_search = true;
        editor.editing = None;
        editor.invalid = None;
    }

    /// Opens the Settings editor on the user's or the workspace's settings.
    pub(super) fn show_settings_of(&mut self, scope: settings::File) {
        self.open_settings_editor();
        let editor = &mut self.settings_editor;
        editor.scope = scope;
        editor.scroll = 0;
    }

    /// Opens the settings.json the Settings editor shows.
    fn open_scope_json(&mut self) {
        match self.settings_editor.scope {
            settings::File::User => self.run_command(Command::OpenSettingsJson),
            settings::File::Workspace => self.run_command(Command::OpenWorkspaceSettingsJson),
        }
    }

    /// Keys in the Settings editor.
    pub(super) fn on_settings_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let current = self.scope_settings();
        let scope = self.settings_editor.scope;
        let editor = &mut self.settings_editor;
        editor.invalid = None;
        editor.follow = true;

        // Editing a value: Enter accepts, Esc cancels.
        if let Some(field) = &mut editor.editing {
            match key.code {
                KeyCode::Enter => {
                    let spec = &SPECS[editor.selected];
                    match typed_value(spec.kind, &field.text) {
                        Ok(value) => {
                            editor.editing = None;
                            self.set_setting_in(scope, spec.key, Some(value));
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
            // Reset to default.
            KeyCode::Delete | KeyCode::Backspace => {
                if modified(spec, &current) {
                    self.set_setting_in(scope, spec.key, None);
                } else {
                    self.message = Some(format!("{} is at its default", spec.title));
                }
            }
            // Typing in the list searches.
            KeyCode::Char(c) if !ctrl && !alt => {
                editor.in_search = true;
                editor.search.end();
                editor.search.insert(c.encode_utf8(&mut [0; 4]));
                editor.scroll = 0;
            }
            _ => {}
        }
    }

    /// Changes the selected setting: toggles a flag, cycles a choice, or edits
    /// a number or list.
    fn change_setting(&mut self, forward: bool) {
        let current = self.scope_settings();
        let scope = self.settings_editor.scope;
        let editor = &mut self.settings_editor;
        let spec = &SPECS[editor.selected];
        let value = (spec.get)(&current);
        match spec.kind {
            Kind::Flag | Kind::Switch { .. } => {
                let on = spec.kind.is_on(&value);
                self.set_setting_in(scope, spec.key, Some(spec.kind.switched(!on)));
            }
            Kind::Choice(names) => {
                let next = next_choice(names, value.as_str().unwrap_or_default(), forward);
                self.set_setting_in(scope, spec.key, Some(Value::from(next)));
            }
            Kind::Number { .. }
            | Kind::Decimal { .. }
            | Kind::Columns
            | Kind::Patterns(_)
            | Kind::Text
            | Kind::Strings => editor.start_editing(&current),
            // Objects are written in settings.json.
            Kind::Servers => self.open_scope_json(),
        }
    }

    /// A click in the Settings editor. Returns whether it hit it.
    pub(super) fn press_settings(&mut self, at: Position) -> bool {
        let hits = self.view.settings.clone();
        if !hits.area.contains(at) {
            return false;
        }
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        let current = self.scope_settings();
        let editor = &mut self.settings_editor;
        editor.invalid = None;
        editor.follow = true;
        if hits.search.contains(at) {
            editor.editing = None;
            editor.in_search = true;
        } else if let Some(i) = hits.scopes.iter().position(|r| r.contains(at)) {
            let scope = [settings::File::User, settings::File::Workspace][i];
            self.show_settings_of(scope);
        } else if hits.link.contains(at) {
            self.open_scope_json();
        } else if hits.reset.contains(at) {
            self.run_command(Command::ResetSettings);
        } else if let Some((_, key)) = hits.unknown.iter().find(|(r, _)| r.contains(at)) {
            let scope = editor.scope;
            self.open_settings_at(scope, &key.clone());
        } else if let Some(&(_, group)) = hits.headings.iter().find(|(r, _)| r.contains(at)) {
            let search = format!("{}{}", crate::settings_editor::GROUP, group.id());
            editor.search = crate::field::Field::new(search);
            editor.editing = None;
            editor.in_search = true;
            editor.scroll = 0;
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

    /// Scrolls three lines per notch.
    pub(super) fn scroll_settings(&mut self, at: Position, delta: isize) -> bool {
        if !self.view.settings.area.contains(at) {
            return false;
        }
        let editor: &mut SettingsEditor = &mut self.settings_editor;
        editor.scroll = editor.scroll.saturating_add_signed(delta * 3);
        // Let the next draw clamp to the list.
        editor.follow = false;
        true
    }
}
