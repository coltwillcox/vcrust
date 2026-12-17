//! Bookmarks across files: kept per file while it is closed and in the
//! session; Ctrl+Alt+J / Ctrl+Alt+L go to the previous / next, file by file;
//! Bookmarks: List from All Files picks one.

use std::path::{Path, PathBuf};

use super::App;
use crate::quick::{Item, QuickOpen, Target};

impl App {
    /// Open files get their saved bookmarks once; after that the files are
    /// what counts, copied here for when they close and for the session.
    pub(super) fn sync_bookmarks(&mut self) {
        for ed in self.workspace.docs_mut() {
            let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
                continue;
            };
            if !ed.bookmarks_restored() {
                let saved = self.bookmarks.get(&path).cloned().unwrap_or_default();
                ed.set_bookmarks(saved);
            } else if ed.bookmarks().is_empty() {
                self.bookmarks.remove(&path);
            } else {
                self.bookmarks.insert(path, ed.bookmarks().to_vec());
            }
        }
    }

    /// Ctrl+Alt+B.
    pub(super) fn toggle_bookmark(&mut self) {
        self.sync_bookmarks();
        if let Some(ed) = self.workspace.active_mut() {
            ed.toggle_bookmark();
        }
        self.sync_bookmarks();
    }

    /// Bookmarks: Clear, the active file's.
    pub(super) fn clear_bookmarks(&mut self) {
        if let Some(ed) = self.workspace.active_mut() {
            ed.set_bookmarks(Vec::new());
        }
        self.sync_bookmarks();
    }

    /// Ctrl+Alt+L / Ctrl+Alt+J: the next (previous) bookmark after (before)
    /// the cursor's line, on into the next file's, by path, round to the
    /// first (last). A file without a path goes round its own.
    pub(super) fn jump_to_bookmark(&mut self, forward: bool) {
        self.sync_bookmarks();
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let line = ed.cursor().line;
        let path = ed.buffer.path().map(Path::to_path_buf);
        let marks: Vec<(PathBuf, usize)> = match &path {
            Some(_) => self
                .bookmarks
                .iter()
                .flat_map(|(path, lines)| lines.iter().map(|&line| (path.clone(), line)))
                .collect(),
            None => ed
                .bookmarks()
                .iter()
                .map(|&l| (PathBuf::new(), l))
                .collect(),
        };
        if marks.is_empty() {
            self.message = Some("No bookmarks: Ctrl+Alt+B marks the cursor's line".into());
            return;
        }
        let here = (path.clone().unwrap_or_default(), line);
        let target = match forward {
            true => marks.iter().find(|m| **m > here).or(marks.first()),
            false => marks.iter().rev().find(|m| **m < here).or(marks.last()),
        };
        let Some((to, line)) = target.cloned() else {
            return;
        };
        if path.is_some() && Some(&to) != path.as_ref() {
            self.open_file(to.clone(), true);
            self.sync_bookmarks();
        }
        if let Some(ed) = self.workspace.active_mut() {
            ed.go_to(line, 0);
        }
    }

    /// Bookmarks: List from All Files: each with its line's text, by file.
    pub(super) fn list_bookmarks(&mut self) {
        self.sync_bookmarks();
        let root = self.workspace.root().to_path_buf();
        let items: Vec<Item> = self
            .bookmarks
            .iter()
            .flat_map(|(path, lines)| lines.iter().map(move |&line| (path, line)))
            .map(|(path, line)| {
                let text = self.line_text(path, line).unwrap_or_default();
                let relative = path.strip_prefix(&root).unwrap_or(path).display();
                Item {
                    label: text.trim().to_string(),
                    label_hits: Vec::new(),
                    description: format!("{relative}:{}", line + 1),
                    description_hits: Vec::new(),
                    key: String::new(),
                    target: Target::Location {
                        path: path.clone(),
                        line,
                        col: 0,
                    },
                }
            })
            .collect();
        if items.is_empty() {
            self.message = Some("No bookmarks: Ctrl+Alt+B marks the cursor's line".into());
            return;
        }
        self.prompt = None;
        self.quick = Some(QuickOpen::list(&root, "Select a bookmark", items));
    }
}
