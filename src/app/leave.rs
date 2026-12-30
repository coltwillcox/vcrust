//! Leaving: quitting, or opening another folder in place of this one. With
//! unsaved changes it asks first.

use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, prompt::PromptAction};
use crate::{
    commands::Command,
    keybindings::{Context, Lookup, Stroke},
    prompt::Prompt,
};

/// File names in the prompt's title; more are counted.
const NAMED: usize = 2;

impl App {
    /// Ctrl+Q (`by_key`: it, or a key of the user's), or Exit in the palette.
    pub(super) fn quit(&mut self, by_key: bool) {
        let ask = match crate::settings::current().confirm_before_close.as_str() {
            "always" => true,
            "keyboardOnly" => by_key,
            _ => false,
        };
        if !ask || self.workspace.any_dirty() {
            return self.leave(None);
        }
        let mut running = Vec::new();
        if self.dap.state().is_some() {
            running.push("a debug session".to_string());
        }
        match self.panel.shells.len() {
            0 => {}
            1 => running.push("a terminal".into()),
            n => running.push(format!("{n} terminals")),
        }
        let title = match running.is_empty() {
            true => "Quit VCRust?".into(),
            false => format!("Quit VCRust? Still running: {}", running.join(", ")),
        };
        self.prompt = Some(Prompt::choice(title, &["Quit", "Cancel"]));
        self.prompt_action = PromptAction::ConfirmQuit;
    }

    /// Quits, or restarts in `folder`; unsaved changes are asked about.
    pub(super) fn leave(&mut self, folder: Option<PathBuf>) {
        let unsaved: Vec<String> = self
            .workspace
            .docs()
            .iter()
            .filter(|ed| ed.buffer.is_dirty())
            .map(|ed| ed.buffer.name())
            .collect();
        if unsaved.is_empty() {
            return self.leave_now(folder);
        }
        let mut names = unsaved[..unsaved.len().min(NAMED)].join(", ");
        if unsaved.len() > NAMED {
            names.push_str(&format!(" +{}", unsaved.len() - NAMED));
        }
        let (doing, verb) = match folder {
            Some(_) => ("opening the folder", "Open"),
            None => ("quitting", "Quit"),
        };
        self.prompt = Some(Prompt::choice(
            format!("Save before {doing}? {names}"),
            &[
                &format!("Save All and {verb}"),
                &format!("{verb} Without Saving (the changes are lost)"),
                "Cancel",
            ],
        ));
        self.prompt_action = PromptAction::Leave(folder);
    }

    fn leave_now(&mut self, folder: Option<PathBuf>) {
        self.reopen = folder;
        self.should_quit = true;
    }

    /// Ctrl+Q, or the user's key for Exit in its place.
    fn is_quit_key(&self, key: &KeyEvent) -> bool {
        let user = Stroke::from_event(key)
            .map(|stroke| self.keybindings.lookup(None, &stroke, Context::Anywhere));
        match user {
            Some(Lookup::Run(command)) => command == Command::Quit,
            Some(Lookup::Freed | Lookup::Chord) => false,
            Some(Lookup::None) | None => {
                key.code == KeyCode::Char('q') && key.modifiers.contains(KeyModifiers::CONTROL)
            }
        }
    }

    /// The option picked, closing the prompt; past the last if cancelled.
    fn leave_choice(&mut self, key: KeyEvent) -> Option<usize> {
        let quit_key = self.is_quit_key(&key);
        let quitting = !matches!(self.prompt_action, PromptAction::Leave(Some(_)));
        let prompt = self.prompt.as_mut()?;
        let chosen = match key.code {
            KeyCode::Up => {
                prompt.choose(-1);
                return None;
            }
            KeyCode::Down => {
                prompt.choose(1);
                return None;
            }
            KeyCode::Enter => prompt.chosen,
            KeyCode::Esc => None,
            // Quit pressed again confirms, as Enter: saving, unless another
            // option was moved to. It doesn't open a folder.
            _ if quit_key => prompt.chosen.filter(|_| quitting),
            _ => return None,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        Some(chosen.unwrap_or(usize::MAX))
    }

    pub(super) fn on_confirm_quit_key(&mut self, key: KeyEvent) {
        if self.leave_choice(key) == Some(0) {
            self.leave_now(None);
        }
    }

    pub(super) fn on_leave_key(&mut self, key: KeyEvent, folder: Option<PathBuf>) {
        let Some(chosen) = self.leave_choice(key) else {
            return;
        };
        match chosen {
            0 => self.save_all_and_leave(folder),
            1 => self.leave_now(folder),
            _ => {}
        }
    }

    /// Stays if a file isn't saved, its reason in the status bar.
    fn save_all_and_leave(&mut self, folder: Option<PathBuf>) {
        // Changed on disk meanwhile: that is asked next, not overwritten.
        let conflicts = std::mem::take(&mut self.conflicts);
        self.conflicts = conflicts
            .into_iter()
            .filter(|path| self.doc_index(path).is_some())
            .collect();
        if !self.conflicts.is_empty() {
            self.message = Some("Not saved: a file changed on disk".into());
            return;
        }
        self.save_all();
        if !self.workspace.any_dirty() {
            return self.leave_now(folder);
        }
        // One without a name: ask for it.
        let untitled = self
            .workspace
            .docs()
            .iter()
            .position(|ed| ed.buffer.is_dirty() && ed.buffer.path().is_none());
        if let Some(index) = untitled {
            self.workspace.activate_doc(index);
            self.focus = Focus::Editor;
            self.open_save_as();
        }
    }
}
