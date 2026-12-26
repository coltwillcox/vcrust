//! TODO tags for the Problems view, the minimap and the scrollbar: the
//! workspace scanned at start, files rescanned as they change on disk, open
//! files as they are edited.

use std::{collections::BTreeMap, path::PathBuf};

use super::App;
use crate::{lsp::Diagnostic, todos};

impl App {
    /// Scans the workspace for tags (`vcrust.todoHighlights`), on a thread.
    pub(super) fn scan_todos(&mut self) {
        self.todos.clear();
        self.todo_revisions.clear();
        if crate::settings::current().todo_highlights {
            todos::scan_workspace(self.workspace.root(), &self.tx);
        }
    }

    /// The scan's tags; open files keep theirs, read from the editor.
    pub(super) fn todos_scanned(&mut self, mut found: BTreeMap<PathBuf, Vec<Diagnostic>>) -> bool {
        if !crate::settings::current().todo_highlights {
            return false;
        }
        for path in self.todo_revisions.keys() {
            found.remove(path);
            if let Some(tags) = self.todos.get(path) {
                found.insert(path.clone(), tags.clone());
            }
        }
        self.todos = found;
        true
    }

    /// Files changed on disk, not open: read again; gone, their tags go.
    pub(super) fn todos_changed_on_disk(&mut self, paths: &[PathBuf]) {
        if !crate::settings::current().todo_highlights {
            return;
        }
        for path in paths {
            if self.todo_revisions.contains_key(path) {
                continue;
            }
            if !path.exists() {
                self.todos.retain(|file, _| !file.starts_with(path));
                continue;
            }
            match todos::scan_file(path).filter(|tags| !tags.is_empty()) {
                Some(tags) => {
                    self.todos.insert(path.clone(), tags);
                }
                None => {
                    self.todos.remove(path);
                }
            }
        }
    }

    /// Open files' tags, read again after edits; closed ones' from disk
    /// again, unsaved edits gone with them.
    pub(super) fn sync_todos(&mut self) {
        if !crate::settings::current().todo_highlights {
            return;
        }
        let closed: Vec<PathBuf> = self
            .todo_revisions
            .keys()
            .filter(|path| self.doc_index(path).is_none())
            .cloned()
            .collect();
        if !closed.is_empty() {
            for path in &closed {
                self.todo_revisions.remove(path);
            }
            self.todos_changed_on_disk(&closed);
        }
        for ed in self.workspace.docs() {
            let Some(path) = ed.buffer.path() else {
                continue;
            };
            let revision = ed.buffer.revision();
            if self.todo_revisions.get(path) == Some(&revision) || ed.buffer.is_large() {
                continue;
            }
            let tags = todos::scan(&ed.buffer.contents(), &todos::markers_for(path));
            self.todo_revisions.insert(path.to_path_buf(), revision);
            match tags.is_empty() {
                true => self.todos.remove(path),
                false => self.todos.insert(path.to_path_buf(), tags),
            };
        }
    }
}
