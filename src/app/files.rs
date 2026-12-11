//! Opening and saving files, auto-save, and changes on disk.

use std::{collections::HashSet, path::PathBuf};

use notify::RecursiveMode;

use crate::{buffer::DiskState, fileops::Done, navigation::Location, prompt::Prompt, settings};

use super::{App, AutoSave, Focus, PromptAction, describe};

impl App {
    pub(super) fn open_file(&mut self, path: PathBuf, focus_editor: bool) {
        self.open_file_as(path, focus_editor, false);
    }

    /// Opens as a preview, or a normal tab with previews off.
    pub(super) fn open_file_preview(&mut self, path: PathBuf, focus_editor: bool) {
        let preview = settings::current().enable_preview;
        self.open_file_as(path, focus_editor, preview);
    }

    fn open_file_as(&mut self, path: PathBuf, focus_editor: bool, preview: bool) {
        let opened = if preview {
            self.workspace.open_preview(&path)
        } else {
            self.workspace.open(&path)
        };
        match opened {
            Ok(()) => {
                self.reveal_active();
                self.refresh_git();
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// Active file and cursor; `None` for untitled.
    pub(super) fn location(&self) -> Option<Location> {
        let ed = self.workspace.active()?;
        Some(Location {
            path: ed.buffer.path()?.to_path_buf(),
            position: ed.cursor(),
        })
    }

    /// Alt+Left / Alt+Right, reopening closed files.
    pub(super) fn navigate(&mut self, forward: bool) {
        let target = if forward {
            self.navigation.forward()
        } else {
            self.navigation.back()
        };
        let Some(target) = target else {
            return;
        };
        let Location { path, position } = target;
        self.open_file(path.clone(), true);
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path.as_path())
        {
            ed.go_to(position.line, position.col);
        }
        let here = self.location();
        self.navigation.arrived(here);
    }

    /// Ctrl+K S: saves all dirty documents; untitled ones prompt.
    pub(super) fn save_all(&mut self) {
        let mut saved = 0;
        let mut untitled = 0;
        let mut failed = Vec::new();
        let mut paths = Vec::new();
        for ed in self.workspace.docs_mut() {
            if !ed.buffer.is_dirty() {
                continue;
            }
            if ed.buffer.path().is_none() {
                untitled += 1;
                continue;
            }
            match ed.save() {
                Ok(()) => {
                    saved += 1;
                    paths.extend(ed.buffer.path().map(PathBuf::from));
                }
                Err(err) => failed.push(format!("{}: {err}", ed.buffer.name())),
            }
        }
        // Servers check on save.
        for path in &paths {
            self.lsp.saved(path);
        }
        self.message = Some(if !failed.is_empty() {
            format!("Save failed: {}", failed.join(", "))
        } else {
            let files = if saved == 1 { "file" } else { "files" };
            let mut message = format!("Recorded {saved} {files}");
            if untitled > 0 {
                message.push_str(&format!(", {untitled} untitled need a name (Ctrl+S)"));
            }
            message
        });
        self.refresh_git();
    }

    /// Auto-saves a named, edited document unless deleted or changed on disk.
    /// Returns whether saved.
    fn auto_save_doc(&mut self, path: &std::path::Path) -> bool {
        let Some(index) = self.doc_index(path) else {
            return false;
        };
        let in_conflict = self.conflicts.iter().any(|p| p == path)
            || self.prompt_action == PromptAction::Conflict(path.to_path_buf());
        let ed = &mut self.workspace.docs_mut()[index];
        if !ed.buffer.is_edited() || ed.buffer.is_deleted() || in_conflict {
            return false;
        }
        if let Err(err) = ed.save() {
            self.message = Some(format!("Auto save failed: {err}"));
            return false;
        }
        self.lsp.saved(path);
        true
    }

    /// `onWindowChange`: saves all that can.
    pub(super) fn auto_save_all(&mut self) {
        let paths: Vec<PathBuf> = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path().map(PathBuf::from))
            .collect();
        let mut any = false;
        for path in paths {
            any |= self.auto_save_doc(&path);
        }
        if any {
            self.refresh_git();
        }
    }

    /// `afterDelay`: notes when the unsaved edits last changed.
    pub(super) fn track_unsaved(&mut self) {
        if self.auto_save != AutoSave::AfterDelay {
            self.unsaved_since = None;
            return;
        }
        // Sum of the unsaved named documents' revisions: changes on each edit.
        let mut edits = None::<u64>;
        for doc in self.workspace.docs() {
            if doc.buffer.path().is_some() && doc.buffer.is_edited() && !doc.buffer.is_deleted() {
                let sum = edits.unwrap_or_default();
                edits = Some(sum.wrapping_add(doc.buffer.revision()).wrapping_add(1));
            }
        }
        self.unsaved_since = match (edits, self.unsaved_since) {
            (None, _) => None,
            (Some(edits), Some((seen, since))) if seen == edits => Some((seen, since)),
            (Some(edits), _) => Some((edits, std::time::Instant::now())),
        };
    }

    /// `afterDelay`: time left till the unsaved edits are saved.
    pub(super) fn auto_save_wait(&self) -> Option<std::time::Duration> {
        let (_, since) = self.unsaved_since?;
        let delay = std::time::Duration::from_millis(crate::settings::current().auto_save_delay);
        Some(delay.saturating_sub(since.elapsed()))
    }

    /// `afterDelay`: the pause is over; saves all.
    pub(super) fn auto_save_timed_out(&mut self) {
        self.auto_save_all();
        // What couldn't be saved waits another delay.
        self.unsaved_since = None;
        self.track_unsaved();
    }

    /// `onFocusChange`: saves the previously edited document. Returns whether
    /// saved.
    pub(super) fn auto_save_on_focus_change(&mut self) -> bool {
        let editing = (self.focus == Focus::Editor && self.window_focused)
            .then(|| self.workspace.active()?.buffer.path().map(PathBuf::from))
            .flatten();
        let left = std::mem::replace(&mut self.editing, editing.clone());
        match left {
            Some(left)
                if self.auto_save == AutoSave::OnFocusChange && Some(&left) != editing.as_ref() =>
            {
                let saved = self.auto_save_doc(&left);
                if saved {
                    self.refresh_git();
                }
                saved
            }
            _ => false,
        }
    }

    /// Ctrl+S; untitled files prompt.
    pub(super) fn save(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(PathBuf::from) else {
            return self.open_save_as();
        };
        // Wait for format-on-save.
        if self.format_before_save() {
            return;
        }
        self.save_doc(&path);
    }

    /// Saves `path`'s document.
    pub(super) fn save_doc(&mut self, path: &std::path::Path) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ed = &mut self.workspace.docs_mut()[index];
        self.message = Some(match ed.save() {
            Ok(()) => format!("Recorded {}", ed.buffer.name()),
            Err(err) => format!("Save failed: {err}"),
        });
        self.lsp.saved(path);
        self.refresh_git();
    }

    /// Save As prompt, prefilled with the path.
    pub(super) fn open_save_as(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let text = match ed.buffer.path() {
            Some(path) => match path.strip_prefix(self.workspace.root()) {
                Ok(relative) => relative.display().to_string(),
                Err(_) => path.display().to_string(),
            },
            None => String::new(),
        };
        self.prompt = Some(Prompt::new(format!("Save {} As", ed.buffer.name()), text));
        self.prompt_action = PromptAction::SaveAs;
        self.replace_armed = None;
    }

    /// Enter in the New File, New Folder or Rename prompt.
    pub(super) fn accept_path_prompt(&mut self) {
        let Some(prompt) = &self.prompt else {
            return;
        };
        let typed = prompt.field.text.trim();
        if typed.is_empty() {
            return;
        }
        let path = self.workspace.resolve(typed);
        let result = match self.prompt_action.clone() {
            PromptAction::NewEntry { folder: true } => self.file_ops.new_folder(&path),
            PromptAction::NewEntry { folder: false } => self.file_ops.new_file(&path),
            PromptAction::Rename(from) if from == path => {
                self.prompt = None;
                return;
            }
            PromptAction::Rename(from) => self.file_ops.rename(&from, &path),
            _ => return,
        };
        match result {
            Ok(done) => {
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                self.follow_file_op(&done);
                self.message = Some(describe(&done, self.workspace.root()));
                if let Done::Created(path) = done
                    && path.is_file()
                {
                    self.open_file(path, true);
                }
            }
            // Keep the prompt to fix the name.
            Err(err) => self.message = Some(err.to_string()),
        }
    }

    /// Checks open files among `paths`: reloads unedited ones, queues edited
    /// ones, marks deleted ones. Returns whether any changed.
    pub(super) fn check_disk(&mut self, paths: &[PathBuf]) -> bool {
        let mut any = false;
        for ed in self.workspace.docs_mut() {
            let Some(path) = ed.buffer.path().map(PathBuf::from) else {
                continue;
            };
            if !paths.contains(&path) {
                continue;
            }
            match ed.buffer.disk_state() {
                DiskState::Same => continue,
                DiskState::Changed(_) if !ed.buffer.is_edited() => {
                    if let Err(err) = ed.reload() {
                        self.message = Some(format!("Cannot reload {}: {err}", ed.buffer.name()));
                    }
                }
                DiskState::Changed(disk) => {
                    // Ask once per change, however many writes.
                    ed.buffer.acknowledge_disk(Some(disk));
                    let asking = self.prompt_action == PromptAction::Conflict(path.clone())
                        && self.prompt.is_some();
                    if !asking && !self.conflicts.contains(&path) {
                        self.conflicts.push(path);
                    }
                }
                DiskState::Deleted => ed.buffer.acknowledge_disk(None),
            }
            any = true;
        }
        any
    }

    pub(super) fn doc_index(&self, path: &std::path::Path) -> Option<usize> {
        self.workspace
            .docs()
            .iter()
            .position(|doc| doc.buffer.path() == Some(path))
    }

    /// Watches open files' folders (saves often rename over the file).
    pub(super) fn sync_watches(&mut self) {
        let Some(watcher) = &mut self.doc_watcher else {
            return;
        };
        let wanted: HashSet<PathBuf> = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path()?.parent().map(PathBuf::from))
            .collect();
        for gone in self.watched.difference(&wanted) {
            let _ = watcher.unwatch(gone);
        }
        self.watched.retain(|dir| wanted.contains(dir));
        for dir in wanted {
            // Retry missing folders later.
            if !self.watched.contains(&dir)
                && watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok()
            {
                self.watched.insert(dir);
            }
        }
    }
}
