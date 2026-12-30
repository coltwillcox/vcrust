//! The prompt line's keys: confirmations, names and values typed, and
//! choosing between a changed file's two versions.

use super::*;

/// What the prompt asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PromptAction {
    SaveAs,
    /// Save, quit (or open the folder) without saving, or cancel.
    Leave(Option<PathBuf>),
    /// Quit with everything saved, or cancel.
    ConfirmQuit,
    /// New explorer file or folder.
    NewEntry {
        folder: bool,
    },
    Rename(PathBuf),
    /// Trash or cancel.
    Delete(PathBuf),
    /// Reset every modified setting, or cancel.
    ResetSettings,
    /// Move an explorer entry into a folder, or cancel.
    MoveEntry {
        source: PathBuf,
        dir: PathBuf,
    },
    /// Reopen or save with encoding.
    EncodingAction,
    /// A watch expression to add, or the `n`th to change.
    Watch(Option<usize>),
    /// A new value for a variable or a watch expression.
    SetValue(crate::dap::SetTarget),
    /// A breakpoint's condition, hit count or log message.
    Breakpoint {
        line: usize,
        field: crate::editor::BreakpointField,
    },
    /// Encoding to reopen in (`save`: save in).
    Encoding {
        save: bool,
    },
    /// Changed on disk with unsaved edits: reload or keep.
    Conflict(PathBuf),
    /// Discard or cancel.
    Discard(Vec<git::Change>),
    /// Nothing staged: commit all or cancel.
    CommitAll,
    /// Sync or cancel.
    ConfirmSync,
    /// A commit action or stash drop, or cancel.
    ConfirmGit(git::Op),
    /// New stash message.
    StashMessage,
    /// Replace All in the Search view, or cancel.
    ReplaceInFiles,
    /// New name for the symbol at `line`, `col` of `path`.
    RenameSymbol {
        path: PathBuf,
        line: usize,
        col: usize,
    },
}

impl App {
    /// Changed-on-disk prompt: Up / Down and Enter choose; Esc keeps yours.
    fn on_conflict_key(&mut self, key: KeyEvent, path: PathBuf) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let reload = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        let Some(index) = self.doc_index(&path) else {
            return;
        };
        let ed = &mut self.workspace.docs_mut()[index];
        self.message = Some(if !reload {
            format!("Kept your {}", ed.buffer.name())
        } else {
            match ed.reload() {
                Ok(()) => format!("Reloaded {}", ed.buffer.name()),
                Err(err) => format!("Cannot reload {}: {err}", ed.buffer.name()),
            }
        });
    }

    /// Asks about the next conflicting file if no prompt is open. Returns
    /// whether it did.
    pub(super) fn ask_next_conflict(&mut self) -> bool {
        while self.prompt.is_none() && !self.conflicts.is_empty() {
            let path = self.conflicts.remove(0);
            let Some(index) = self.doc_index(&path) else {
                continue; // Closed meanwhile.
            };
            let name = self.workspace.docs()[index].buffer.name();
            self.prompt = Some(Prompt::choice(
                format!("{name} changed on disk"),
                &[
                    "Reload it (Ctrl+Z brings your changes back)",
                    "Keep yours (Ctrl+S writes them over it)",
                ],
            ));
            self.prompt_action = PromptAction::Conflict(path);
            self.workspace.activate_doc(index);
            self.focus = Focus::Editor;
            return true;
        }
        false
    }

    pub(super) fn on_prompt_key(&mut self, key: KeyEvent) {
        match self.prompt_action.clone() {
            PromptAction::Conflict(path) => return self.on_conflict_key(key, path),
            PromptAction::ConfirmQuit => return self.on_confirm_quit_key(key),
            PromptAction::Leave(folder) => return self.on_leave_key(key, folder),
            PromptAction::Delete(path) => return self.on_delete_key(key, path),
            PromptAction::ResetSettings => return self.on_reset_settings_key(key),
            PromptAction::MoveEntry { source, dir } => {
                return self.on_move_entry_key(key, source, dir);
            }
            PromptAction::Discard(changes) => return self.on_discard_key(key, changes),
            PromptAction::CommitAll => return self.on_commit_all_key(key),
            PromptAction::ConfirmSync => return self.on_confirm_sync_key(key),
            PromptAction::ReplaceInFiles => return self.on_replace_in_files_key(key),
            PromptAction::ConfirmGit(op) => return self.on_confirm_git_key(key, op),
            PromptAction::RenameSymbol { path, line, col } => {
                if self.on_rename_symbol_key(key, path, line, col) {
                    return;
                }
            }
            PromptAction::Breakpoint { line, field } => {
                return self.on_breakpoint_key(key, line, field);
            }
            PromptAction::Watch(index) => return self.on_watch_key(key, index),
            PromptAction::SetValue(target) => return self.on_set_value_key(key, target),
            PromptAction::StashMessage => {
                if self.on_stash_message_key(key) {
                    return;
                }
            }
            PromptAction::EncodingAction | PromptAction::Encoding { .. } => {
                return self.on_encoding_key(key);
            }
            PromptAction::NewEntry { .. } | PromptAction::Rename(_)
                if key.code == KeyCode::Enter =>
            {
                return self.accept_path_prompt();
            }
            _ => {}
        }
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let replace_armed = self.replace_armed.take();
        match key.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Char('q') if ctrl => self.prompt = None,
            KeyCode::Tab => prompt.complete(self.workspace.root()),
            KeyCode::Enter => {
                let typed = prompt.field.text.trim();
                if typed.is_empty() {
                    return;
                }
                let path = self.workspace.resolve(typed);
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                if path.is_dir() {
                    self.message = Some(format!("{name} is a folder"));
                    return;
                }
                let own = self.workspace.active().and_then(|ed| ed.buffer.path());
                if path.exists()
                    && own != Some(path.as_path())
                    && replace_armed.as_ref() != Some(&path)
                {
                    self.message = Some(format!("{name} exists! Enter again to replace it"));
                    self.replace_armed = Some(path);
                    return;
                }
                match self.workspace.save_active_as(path.clone()) {
                    Ok(()) => {
                        self.prompt = None;
                        self.message = Some(format!("Recorded {name}"));
                        self.reveal_active();
                        self.refresh_git();
                    }
                    Err(err) => self.message = Some(format!("Save failed: {err}")),
                }
            }
            _ => {
                if edit_field(&mut prompt.field, key) {
                    prompt.edited();
                }
            }
        }
    }
}
