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
    /// The workspace's settings.json.
    pub fn workspace_settings_path(&self) -> PathBuf {
        self.workspace.root().join(".vscode").join("settings.json")
    }

    /// Reads and applies the user's settings and the workspace's over them;
    /// on error keeps the old ones and reports it.
    pub fn load_settings(&mut self) {
        let workspace = self.workspace_settings_path();
        self.settings_stamp = stamp_of(self.settings_path.clone());
        self.workspace_settings_stamp = stamp_of(Some(workspace.clone()));
        match settings::load_layers(self.settings_path.as_deref(), Some(&workspace)) {
            Ok(layers) => {
                // Wrong values are left out: say so.
                let invalid = &layers.merged.invalid;
                if let Some((_, why)) = invalid.first() {
                    let more = match invalid.len() {
                        1 => String::new(),
                        n => format!(" (and {} more)", n - 1),
                    };
                    self.message = Some(format!("{why}{more}"));
                }
                self.user_settings = std::sync::Arc::new(layers.user);
                self.workspace_keys = layers.workspace_keys;
                self.workspace_settings = std::sync::Arc::new(layers.workspace);
                self.put_settings_in_force(layers.merged);
            }
            Err(err) => self.message = Some(err),
        }
    }

    fn put_settings_in_force(&mut self, settings: settings::Settings) {
        self.auto_save = AutoSave::from_settings(&settings);
        let excludes_changed = settings.files_exclude != settings::current().files_exclude;
        let todos_changed = settings.todo_highlights != settings::current().todo_highlights;
        if settings.debug_adapters != settings::current().debug_adapters {
            self.dap
                .set_configs(crate::dap::configs(&settings.debug_adapters));
        }
        if settings.language_servers != settings::current().language_servers {
            self.lsp
                .set_configs(crate::lsp::configs(&settings.language_servers));
        }
        settings::apply(settings);
        if excludes_changed {
            self.explorer.reload();
        }
        if todos_changed || excludes_changed {
            self.scan_todos();
        }
        // Graph toggled: reload or not.
        if self.git.snapshot.refs_stamp != 0 {
            self.graph
                .refs_changed(self.git.snapshot.refs_stamp, &self.git);
        }
    }

    /// Sets or removes `key` in the settings.json it applies from: the
    /// workspace's when that sets it, else the user's. Applies immediately;
    /// returns whether written.
    pub fn set_setting(&mut self, key: &str, value: Option<serde_json::Value>) -> bool {
        let file = if self.workspace_keys.iter().any(|set| set == key)
            && settings::spec(key).is_some_and(|spec| spec.workspace_ok())
        {
            settings::File::Workspace
        } else {
            settings::File::User
        };
        self.set_setting_in(file, key, value)
    }

    /// Sets or removes `key` in `file` and applies immediately. Returns
    /// whether written.
    pub fn set_setting_in(
        &mut self,
        file: settings::File,
        key: &str,
        value: Option<serde_json::Value>,
    ) -> bool {
        let path = match file {
            settings::File::User => self.settings_path.clone(),
            settings::File::Workspace => Some(self.workspace_settings_path()),
        };
        let Some(path) = path else {
            self.message = Some("No config directory (HOME is not set)".into());
            return false;
        };
        let restricted = settings::spec(key).is_some_and(|spec| !spec.workspace_ok());
        if file == settings::File::Workspace && restricted && value.is_some() {
            self.message = Some(format!("{key} applies only from the user's settings.json"));
            return false;
        }
        let written = settings::write(&path, file, key, value.as_ref());
        self.settings_written(written)
    }

    /// After a settings.json write: reloads, or says why it failed. Returns
    /// whether written.
    fn settings_written(&mut self, written: Result<settings::Settings, String>) -> bool {
        match written {
            Ok(_) => {
                let message = self.message.take();
                self.load_settings();
                // Others' wrong values were said when read.
                self.message = message;
                true
            }
            Err(err) => {
                self.message = Some(err);
                false
            }
        }
    }

    /// Alt+Z: turns `editor.wordWrap` off or on for the active editor; in its
    /// language's block when one sets it (the workspace's first), else for
    /// all.
    pub(super) fn toggle_word_wrap(&mut self) {
        const KEY: &str = "editor.wordWrap";
        let active = self.workspace.active();
        let on = active.map_or_else(
            || settings::current().wrap_width().is_some(),
            |ed| ed.settings().wrap_width().is_some(),
        );
        let value = serde_json::Value::from(if on { "off" } else { "on" });
        let id = active.map(|ed| crate::language::language_id(ed.language()));
        if let Some(id) = id {
            let files = [
                (
                    settings::File::Workspace,
                    Some(self.workspace_settings_path()),
                ),
                (settings::File::User, self.settings_path.clone()),
            ];
            for (file, path) in files {
                let Some(path) = path else { continue };
                let Ok(text) = std::fs::read_to_string(&path) else {
                    continue;
                };
                if let Some(block) = settings::language_block(&text, &id, KEY) {
                    let written = settings::write_in_block(&path, file, &block, KEY, Some(&value));
                    self.settings_written(written);
                    return;
                }
            }
        }
        self.set_setting(KEY, Some(value));
    }

    /// The settings the Settings editor shows: the workspace's, or for the
    /// user's what applies, but the user's own values where the workspace
    /// sets them.
    pub fn scope_settings(&self) -> std::sync::Arc<settings::Settings> {
        let current = settings::current();
        if self.settings_editor.scope == settings::File::Workspace {
            return std::sync::Arc::clone(&self.workspace_settings);
        }
        if self.workspace_keys.is_empty() {
            return current;
        }
        let mut shown = (*current).clone();
        let user = &self.user_settings;
        for spec in settings::SPECS {
            if self.workspace_keys.iter().any(|key| key == spec.key) {
                (spec.set)(&mut shown, &(spec.get)(user));
            }
        }
        shown.invalid = user.invalid.clone();
        shown.unknown = user.unknown.clone();
        std::sync::Arc::new(shown)
    }

    /// Asks before resetting every modified setting.
    pub(super) fn ask_reset_settings(&mut self) {
        let current = self.scope_settings();
        let modified: Vec<&str> = self
            .settings_editor
            .modified_specs(&current)
            .into_iter()
            .map(|spec| spec.key)
            .collect();
        let file = self.settings_editor.scope.label();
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
            &[&format!("Reset (taken out of {file})"), "Cancel"],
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
        let current = self.scope_settings();
        let scope = self.settings_editor.scope;
        let mut count = 0;
        for spec in self.settings_editor.modified_specs(&current) {
            if !self.set_setting_in(scope, spec.key, None) {
                // Failed: it says why.
                return;
            }
            count += 1;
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
        let workspace = stamp_of(Some(self.workspace_settings_path()));
        if stamp_of(self.settings_path.clone()) != self.settings_stamp
            || workspace != self.workspace_settings_stamp
        {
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
                match command {
                    crate::commands::Command::Quit => self.quit(true),
                    _ => self.run_command(command),
                }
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

    /// Opens the workspace's settings.json, creating it.
    pub(super) fn open_workspace_settings_json(&mut self) {
        let path = self.workspace_settings_path();
        self.open_config(path, "{\n}\n");
    }

    /// Opens `file` at the line that sets `key`.
    pub(super) fn open_settings_at(&mut self, file: settings::File, key: &str) {
        match file {
            settings::File::User => self.open_settings_json(),
            settings::File::Workspace => self.open_workspace_settings_json(),
        }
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
