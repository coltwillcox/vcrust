//! Settings and keybindings: loading them, putting them in force and
//! opening their files.

use std::path::PathBuf;

use ratatui::crossterm::event::KeyEvent;

use crate::{
    icons::Activity,
    keybindings::{self, Context, Lookup, Stroke},
    settings,
};

use super::{App, AutoSave, Focus, key_name, stamp_of};

impl App {
    /// Reads and applies settings; on error keeps the old ones and reports it.
    pub fn load_settings(&mut self) {
        self.settings_stamp = stamp_of(self.settings_path.clone());
        match settings::load(self.settings_path.as_deref()) {
            Ok(loaded) => {
                // Wrong values keep their defaults: say so.
                if let Some((_, why)) = loaded.invalid.first() {
                    let more = match loaded.invalid.len() {
                        1 => String::new(),
                        n => format!(" (and {} more)", n - 1),
                    };
                    self.message = Some(format!("settings.json: {why}, the default is used{more}"));
                }
                self.put_settings_in_force(loaded);
            }
            Err(err) => self.message = Some(err),
        }
    }

    fn put_settings_in_force(&mut self, settings: settings::Settings) {
        self.auto_save = AutoSave::from_settings(&settings);
        let excludes_changed = settings.files_exclude != settings::current().files_exclude;
        if settings.language_servers != settings::current().language_servers {
            self.lsp
                .set_configs(crate::lsp::configs(&settings.language_servers));
        }
        settings::apply(settings);
        if excludes_changed {
            self.explorer.reload();
        }
        // Graph toggled: reload or not.
        if self.git.snapshot.refs_stamp != 0 {
            self.graph
                .refs_changed(self.git.snapshot.refs_stamp, &self.git);
        }
    }

    /// Sets or removes `key` in settings.json and applies immediately.
    pub fn set_setting(&mut self, key: &str, value: Option<serde_json::Value>) {
        let Some(path) = self.settings_path.clone() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        match settings::write(&path, key, value.as_ref()) {
            Ok(written) => {
                self.settings_stamp = stamp_of(Some(path));
                self.put_settings_in_force(written);
            }
            Err(err) => self.message = Some(err),
        }
    }

    /// Asks before resetting every modified setting.
    pub(super) fn ask_reset_settings(&mut self) {
        let current = settings::current();
        let modified: Vec<&str> = settings::SPECS
            .iter()
            .filter(|spec| crate::settings_editor::modified(spec, &current))
            .map(|spec| spec.key)
            .collect();
        let title = match modified.as_slice() {
            [] => {
                self.message = Some("No setting is modified".into());
                return;
            }
            [one] => format!("Reset {one} to its default?"),
            many => format!("Reset {} modified settings to their defaults?", many.len()),
        };
        self.prompt = Some(crate::prompt::Prompt::choice(
            title,
            &["Reset (taken out of settings.json)", "Cancel"],
        ));
        self.prompt_action = super::PromptAction::ResetSettings;
    }

    pub(super) fn on_reset_settings_key(&mut self, key: KeyEvent) {
        use ratatui::crossterm::event::KeyCode;
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let reset = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = super::PromptAction::SaveAs;
        if !reset {
            return;
        }
        let current = settings::current();
        let mut count = 0;
        self.message = None;
        for spec in settings::SPECS {
            if crate::settings_editor::modified(spec, &current) {
                self.set_setting(spec.key, None);
                if self.message.is_some() {
                    // Failed: say why.
                    return;
                }
                count += 1;
            }
        }
        self.message = Some(match count {
            1 => "1 setting reset".into(),
            n => format!("{n} settings reset"),
        });
    }

    /// Reads keybindings; on error keeps the old ones.
    pub fn load_keybindings(&mut self) {
        self.keybindings_stamp = stamp_of(keybindings::path());
        match keybindings::load() {
            Ok(loaded) => {
                crate::commands::set_user_keys(loaded.labels());
                self.keybindings = loaded;
            }
            Err(err) => self.message = Some(err),
        }
    }

    /// Reloads settings or keybindings after a save.
    pub(super) fn check_settings(&mut self) {
        if stamp_of(self.settings_path.clone()) != self.settings_stamp {
            self.load_settings();
            if self.message.is_none() {
                self.message = Some("Settings applied".into());
            }
        }
        if stamp_of(keybindings::path()) != self.keybindings_stamp {
            self.load_keybindings();
            if self.message.is_none() {
                self.message = Some("Keybindings applied".into());
            }
        }
    }

    /// Runs a user binding. Returns whether handled. User chords take Ctrl+K's
    /// second key first.
    pub(super) fn on_user_key(&mut self, key: KeyEvent) -> bool {
        if self.keybindings.is_empty() {
            return false;
        }
        let Some(stroke) = Stroke::from_event(&key) else {
            return false;
        };
        let context = match self.focus {
            // Settings isn't text: no editor keys.
            Focus::Editor if self.workspace.settings_active() => Context::Anywhere,
            Focus::Editor => Context::Editor,
            Focus::Sidebar if self.sidebar_view == Activity::Explorer => Context::Explorer,
            Focus::Sidebar | Focus::Terminal => Context::Anywhere,
        };
        let ctrl_k = Stroke::parse("ctrl+k");
        let pending = self.user_chord.take();
        let first = pending.clone().or(ctrl_k.clone().filter(|_| self.chord));
        match self.keybindings.lookup(first.as_ref(), &stroke, context) {
            Lookup::Run(command) => {
                self.run_command(command);
                true
            }
            Lookup::Freed => true,
            // Built-in Ctrl+K chords handle it.
            Lookup::Chord if Some(&stroke) == ctrl_k.as_ref() => false,
            Lookup::Chord => {
                self.message = Some(format!(
                    "({}) was pressed. Waiting for second key of chord...",
                    key_name(&key)
                ));
                self.user_chord = Some(stroke);
                true
            }
            Lookup::None if pending.is_some() => {
                self.message = Some("The key combination is not a command".into());
                true
            }
            Lookup::None => false,
        }
    }

    /// Opens settings.json, creating it from the template.
    pub(super) fn open_settings_json(&mut self) {
        let Some(path) = self.settings_path.clone() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        self.open_config(path, &settings::template());
    }

    /// Opens settings.json at the line that sets `key`.
    pub(super) fn open_settings_at(&mut self, key: &str) {
        self.open_settings_json();
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if let Some(line) = settings::line_of(&ed.buffer.contents(), key) {
            ed.go_to(line, 0);
        }
    }

    /// Opens keybindings.json, creating it from the template.
    pub(super) fn open_keybindings(&mut self) {
        let Some(path) = keybindings::path() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        self.open_config(path, keybindings::TEMPLATE);
    }

    fn open_config(&mut self, path: PathBuf, template: &str) {
        if !path.exists()
            && let Err(err) = crate::paths::write_atomically(&path, template.as_bytes())
        {
            self.message = Some(format!("Cannot make {}: {err}", path.display()));
            return;
        }
        self.open_file(path, true);
    }
}
