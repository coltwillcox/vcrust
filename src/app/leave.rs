//! Leaving: quitting, or opening another folder in place of this one. With
//! unsaved changes it asks first.

use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, prompt::PromptAction};
use crate::prompt::Prompt;

/// File names in the prompt's title; more are counted.
const NAMED: usize = 2;

impl App {
    /// Ctrl+Q.
    pub(super) fn quit(&mut self) {
        self.leave(None);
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

    pub(super) fn on_leave_key(&mut self, key: KeyEvent, folder: Option<PathBuf>) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let chosen = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen,
            // Ctrl+Q pressed twice loses nothing.
            KeyCode::Esc => None,
            KeyCode::Char('q') if ctrl => None,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        match chosen {
            Some(0) => self.save_all_and_leave(folder),
            Some(1) => self.leave_now(folder),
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
