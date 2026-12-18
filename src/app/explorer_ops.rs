//! Explorer actions: new, rename, delete, copy, paste and their undo, and
//! revealing files.

use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::{
    explorer::{self},
    fileops::Done,
    icons::Activity,
    prompt::Prompt,
};

use super::{App, Focus, PromptAction, describe, shown_in};

impl App {
    /// A path relative to the workspace when inside.
    fn shown_path(&self, path: &std::path::Path) -> String {
        match path.strip_prefix(self.workspace.root()) {
            Ok(relative) => relative.display().to_string(),
            Err(_) => path.display().to_string(),
        }
    }

    /// Explorer header: New File and New Folder prompt in the selected folder;
    /// Collapse closes all.
    pub(super) fn explorer_action(&mut self, action: explorer::Action) {
        self.show_explorer();
        if action == explorer::Action::CollapseAll {
            return self.explorer.collapse_all();
        }
        let folder = action == explorer::Action::NewFolder;
        let dir = self.explorer.target_dir();
        let mut text = self.shown_path(&dir);
        if !text.is_empty() {
            text.push(std::path::MAIN_SEPARATOR);
        }
        let title = if folder { "New Folder" } else { "New File" };
        self.prompt = Some(Prompt::new(title, text));
        self.prompt_action = PromptAction::NewEntry { folder };
    }

    /// F2: rename or move the selected entry.
    pub(super) fn open_rename(&mut self) {
        let Some(entry) = self.explorer.selected_entry() else {
            return;
        };
        let path = entry.path.clone();
        let title = format!("Rename {}", entry.name);
        self.prompt = Some(Prompt::new(title, self.shown_path(&path)));
        self.prompt_action = PromptAction::Rename(path);
    }

    /// Delete: trash, after confirming (`explorer.confirmDelete`).
    pub(super) fn ask_delete(&mut self) {
        let Some(entry) = self.explorer.selected_entry() else {
            return;
        };
        if !crate::settings::current().confirm_delete {
            let path = entry.path.clone();
            let result = self.file_ops.trash(&path);
            return self.apply_file_op(result, "delete");
        }
        let what = if entry.is_dir {
            "the folder and its contents"
        } else {
            "the file"
        };
        self.prompt = Some(Prompt::choice(
            format!("Delete '{}'?", entry.name),
            &[
                &format!("Move {what} to the trash (Ctrl+Z restores it)"),
                "Cancel",
            ],
        ));
        self.prompt_action = PromptAction::Delete(entry.path.clone());
    }

    pub(super) fn copy_entry(&mut self, cut: bool) {
        if let Some(entry) = self.explorer.selected_entry() {
            let verb = if cut { "Cut" } else { "Copied" };
            self.message = Some(format!("{verb} {}: Ctrl+V pastes it", entry.name));
            self.file_clipboard = Some((entry.path.clone(), cut));
        }
    }

    /// Ctrl+V: copies (free name if taken) or moves the clipboard entry into
    /// the selected folder.
    pub(super) fn paste_entry(&mut self) {
        let Some((source, cut)) = self.file_clipboard.clone() else {
            return;
        };
        let dir = self.explorer.target_dir();
        if cut {
            if source.parent() == Some(dir.as_path()) {
                return;
            }
            self.file_clipboard = None;
            let result = self.file_ops.move_into(&source, &dir);
            self.apply_file_op(result, "move");
        } else {
            let result = self.file_ops.copy_into(&source, &dir);
            self.apply_file_op(result, "paste");
        }
    }

    /// Ctrl+Z: undoes the last file operation.
    pub(super) fn undo_file_op(&mut self) {
        if !self.file_ops.can_undo() {
            self.message = Some("No file operation to undo".into());
            return;
        }
        match self.file_ops.undo() {
            Ok(Some(done)) => {
                self.follow_file_op(&done);
                let root = self.workspace.root();
                self.message = Some(match &done {
                    Done::Created(path) => format!("Restored {}", shown_in(path, root)),
                    Done::Removed(path) => format!("Undid creating {}", shown_in(path, root)),
                    Done::Moved { from, to } => format!(
                        "Moved {} back to {}",
                        shown_in(from, root),
                        shown_in(to, root)
                    ),
                });
            }
            Ok(None) => {}
            Err(err) => self.message = Some(format!("Cannot undo: {err}")),
        }
    }

    /// Reports a result and follows the change.
    pub(super) fn apply_file_op(&mut self, result: std::io::Result<Done>, verb: &str) {
        match result {
            Ok(done) => {
                self.follow_file_op(&done);
                self.message = Some(describe(&done, self.workspace.root()));
            }
            Err(err) => self.message = Some(format!("Cannot {verb}: {err}")),
        }
    }

    /// Moves tabs with their files; updates and selects in the explorer.
    pub(super) fn follow_file_op(&mut self, done: &Done) {
        // Bookmarks and breakpoints under the old paths first, before the
        // tabs move.
        self.sync_bookmarks();
        self.sync_breakpoints();
        let changed: Vec<PathBuf> = match done {
            Done::Created(path) | Done::Removed(path) => vec![path.clone()],
            Done::Moved { from, to } => {
                for ed in self.workspace.docs_mut() {
                    let moved = ed
                        .buffer
                        .path()
                        .and_then(|path| path.strip_prefix(from).ok())
                        .map(|rest| {
                            if rest.as_os_str().is_empty() {
                                to.clone()
                            } else {
                                to.join(rest)
                            }
                        });
                    if let Some(path) = moved {
                        ed.moved_to(path);
                    }
                }
                vec![from.clone(), to.clone()]
            }
        };
        // Recent files, back / forward places and closed tabs follow, so none
        // opens a new empty file where one was, or is lost.
        let follow = |path: &std::path::Path| match done {
            Done::Created(_) => Some(path.to_path_buf()),
            Done::Removed(gone) => (!path.starts_with(gone)).then(|| path.to_path_buf()),
            Done::Moved { from, to } => Some(match path.strip_prefix(from) {
                Ok(rest) if rest.as_os_str().is_empty() => to.clone(),
                Ok(rest) => to.join(rest),
                Err(_) => path.to_path_buf(),
            }),
        };
        self.recent = std::mem::take(&mut self.recent)
            .iter()
            .filter_map(|path| follow(path))
            .collect();
        self.navigation.follow(follow);
        // Bookmarks: with their files, gone with them.
        let bookmarks = std::mem::take(&mut self.bookmarks);
        for (path, lines) in bookmarks {
            if let Some(path) = follow(&path) {
                let all = self.bookmarks.entry(path).or_default();
                all.extend(lines);
                all.sort_unstable();
                all.dedup();
            }
        }
        self.follow_breakpoints(follow);
        self.workspace.follow_closed(follow);
        let mut paths = changed.clone();
        paths.extend(changed.iter().filter_map(|p| p.parent().map(PathBuf::from)));
        self.explorer.files_changed(&paths);
        match done {
            Done::Created(path) | Done::Moved { to: path, .. } => self.explorer.reveal(path),
            Done::Removed(_) => {}
        }
        self.refresh_git();
    }

    pub(super) fn show_explorer(&mut self) {
        self.show_view(Activity::Explorer);
    }

    /// Copies the active file's path, or the explorer selection's.
    pub(super) fn copy_active_path(&mut self, relative: bool) {
        let explorer = self.explorer_target().map(|entry| entry.path.as_path());
        let Some(path) =
            explorer.or_else(|| self.workspace.active().and_then(|ed| ed.buffer.path()))
        else {
            self.message = Some("The active editor has no file".into());
            return;
        };
        // Relative to the workspace folder, when within it.
        let shown = match path.strip_prefix(self.workspace.root()) {
            Ok(inner) if relative && !inner.as_os_str().is_empty() => inner,
            _ => path,
        };
        let text = shown.display().to_string();
        self.clipboard.copy(crate::clipboard::Clip {
            text: text.clone(),
            linewise: false,
        });
        self.message = Some(format!("Copied {text}"));
    }

    /// File: Reveal Active File in Explorer View.
    pub(super) fn reveal_in_explorer(&mut self) {
        let Some(path) = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path().map(std::path::Path::to_path_buf))
        else {
            self.message = Some("The active editor has no file".into());
            return;
        };
        self.show_view(Activity::Explorer);
        self.explorer.reveal(&path);
        self.focus = Focus::Sidebar;
    }

    /// Selects the active document in the explorer.
    pub(super) fn reveal_active(&mut self) {
        if let Some(path) = self.workspace.active().and_then(|ed| ed.buffer.path()) {
            self.explorer.reveal(path);
        }
    }

    /// Delete prompt: Enter on the first choice trashes.
    /// A dropped explorer entry: moves it into `dir`, after confirming
    /// (`explorer.confirmDragAndDrop`).
    pub(super) fn drop_entry(&mut self, source: PathBuf, dir: PathBuf) {
        if !crate::settings::current().confirm_drag_and_drop {
            let result = self.file_ops.move_into(&source, &dir);
            return self.apply_file_op(result, "move");
        }
        let name = |path: &std::path::Path| {
            path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        };
        self.prompt = Some(Prompt::choice(
            format!("Move '{}' into '{}'?", name(&source), name(&dir)),
            &["Move (Ctrl+Z moves it back)", "Cancel"],
        ));
        self.prompt_action = PromptAction::MoveEntry { source, dir };
    }

    pub(super) fn on_move_entry_key(&mut self, key: KeyEvent, source: PathBuf, dir: PathBuf) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let accept = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if accept {
            let result = self.file_ops.move_into(&source, &dir);
            self.apply_file_op(result, "move");
        }
    }

    pub(super) fn on_delete_key(&mut self, key: KeyEvent, path: PathBuf) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let delete = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if delete {
            let result = self.file_ops.trash(&path);
            self.apply_file_op(result, "delete");
        }
    }
}
