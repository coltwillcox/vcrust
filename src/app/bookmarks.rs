//! Bookmarks across files: kept per file while it is closed and in the
//! session; Ctrl+Alt+J / Ctrl+Alt+L go to the previous / next, file by file;
//! Bookmarks: List from All Files picks one; the Bookmarks view in the
//! sidebar lists them all, by file.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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

    /// A bookmarked file neither open nor on disk (deleted or moved
    /// elsewhere): its bookmarks stay, should it come back, but are not gone
    /// to.
    pub fn bookmark_file_gone(&self, path: &Path) -> bool {
        self.doc_index(path).is_none() && !path.exists()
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
                .filter(|(path, _)| !self.bookmark_file_gone(path))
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
            .filter(|(path, _)| !self.bookmark_file_gone(path))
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

/// The Bookmarks view's selection and scroll.
#[derive(Default)]
pub struct BookmarkList {
    pub selected: usize,
    pub scroll: usize,
    /// Closed files' lines, read once per change on disk, for the rows.
    texts: std::collections::HashMap<PathBuf, (Option<std::time::SystemTime>, Vec<String>)>,
}

/// A row of the Bookmarks view: a file and how many it has, or one of its
/// bookmarks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BookmarkRow {
    File(PathBuf, usize),
    Mark(PathBuf, usize),
}

impl BookmarkRow {
    pub fn path(&self) -> &Path {
        match self {
            Self::File(path, _) | Self::Mark(path, _) => path,
        }
    }
}

/// Closed files bigger than this show no line text.
const TEXT_MAX_BYTES: u64 = 16 << 20;

impl App {
    /// Every bookmark: the files by path, each followed by its lines.
    pub fn bookmark_rows(&self) -> Vec<BookmarkRow> {
        let mut rows = Vec::new();
        for (path, lines) in &self.bookmarks {
            rows.push(BookmarkRow::File(path.clone(), lines.len()));
            rows.extend(
                lines
                    .iter()
                    .map(|&line| BookmarkRow::Mark(path.clone(), line)),
            );
        }
        rows
    }

    /// How many bookmarks there are in all, and in the active file.
    pub fn bookmark_counts(&self) -> (usize, usize) {
        // Untitled files' too: the map holds only saved ones.
        let untitled: usize = self
            .workspace
            .docs()
            .iter()
            .filter(|ed| ed.buffer.path().is_none())
            .map(|ed| ed.bookmarks().len())
            .sum();
        let total = self.bookmarks.values().map(Vec::len).sum::<usize>() + untitled;
        let here = self.workspace.active().map_or(0, |ed| ed.bookmarks().len());
        (total, here)
    }

    /// The row of the bookmark at the cursor's line, if it has one.
    pub fn bookmark_cursor_row(&self) -> Option<usize> {
        let ed = self.workspace.active()?;
        let here = BookmarkRow::Mark(ed.buffer.path()?.to_path_buf(), ed.cursor().line);
        self.bookmark_rows().iter().position(|row| *row == here)
    }

    /// `line`'s text: an open file's as edited, a closed one's from disk.
    pub fn bookmark_text(&mut self, path: &Path, line: usize) -> String {
        if self.doc_index(path).is_none() {
            self.read_bookmark_file(path);
        }
        self.cached_bookmark_text(path, line)
    }

    /// `line`'s text as last read: an open file's, or a closed one's when the
    /// view drew it.
    pub(super) fn cached_bookmark_text(&self, path: &Path, line: usize) -> String {
        if let Some(index) = self.doc_index(path) {
            let ed = &self.workspace.docs()[index];
            return match line < ed.buffer.len_lines() {
                true => ed.buffer.line_chars(line).collect(),
                false => String::new(),
            };
        }
        let lines = self.bookmark_list.texts.get(path).map(|(_, lines)| lines);
        lines
            .and_then(|lines| lines.get(line))
            .cloned()
            .unwrap_or_default()
    }

    /// A closed file's lines, again if it changed on disk.
    fn read_bookmark_file(&mut self, path: &Path) {
        let meta = std::fs::metadata(path).ok();
        let modified = meta.as_ref().and_then(|m| m.modified().ok());
        let cached = self.bookmark_list.texts.get(path);
        if cached.is_none_or(|(when, _)| *when != modified) {
            let lines = match meta.is_some_and(|m| m.len() <= TEXT_MAX_BYTES) {
                true => std::fs::read(path)
                    .map(|bytes| {
                        String::from_utf8_lossy(&bytes)
                            .lines()
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
                false => Vec::new(),
            };
            self.bookmark_list
                .texts
                .insert(path.to_path_buf(), (modified, lines));
        }
    }

    /// Row `row`'s file and line: its bookmark's, or a file row's first.
    fn bookmark_row_target(&self, row: usize) -> Option<(PathBuf, usize)> {
        Some(match self.bookmark_rows().get(row)?.clone() {
            BookmarkRow::Mark(path, line) => (path, line),
            BookmarkRow::File(path, _) => {
                let first = self.bookmarks.get(&path).and_then(|l| l.first()).copied();
                (path, first.unwrap_or(0))
            }
        })
    }

    /// The selected row, kept within the rows.
    fn selected_bookmark_row(&self) -> usize {
        let last = self.bookmark_rows().len().saturating_sub(1);
        self.bookmark_list.selected.min(last)
    }

    /// Goes to row `row`'s bookmark, or a file row's first; false if not.
    fn open_bookmark_row(&mut self, row: usize) -> bool {
        let Some((path, line)) = self.bookmark_row_target(row) else {
            return false;
        };
        if self.refuse_gone_bookmark(&path) {
            return false;
        }
        self.open_file(path.clone(), true);
        self.go_to_opened_bookmark(&path, line);
        true
    }

    /// Says so if `path` is gone, rather than open a new empty file there.
    fn refuse_gone_bookmark(&mut self, path: &Path) -> bool {
        let gone = self.bookmark_file_gone(path);
        if gone {
            let shown = path.strip_prefix(self.workspace.root()).unwrap_or(path);
            self.message = Some(format!(
                "{} no longer exists: Delete removes its bookmarks",
                shown.display()
            ));
        }
        gone
    }

    /// After opening `path`: its bookmarks restored, the cursor at `line`.
    fn go_to_opened_bookmark(&mut self, path: &Path, line: usize) {
        self.sync_bookmarks();
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path)
        {
            ed.go_to(line, 0);
        }
    }

    /// Bookmarks: Go to Bookmark, the selected row's; `leave` focuses the
    /// editor.
    pub(super) fn go_to_bookmark_row(&mut self, leave: bool) {
        let went = self.open_bookmark_row(self.selected_bookmark_row());
        self.focus = match leave && went {
            true => super::Focus::Editor,
            false => super::Focus::Sidebar,
        };
    }

    /// Bookmarks: Open to the Side, in the group beside.
    pub(super) fn open_bookmark_to_side(&mut self) {
        let Some((path, line)) = self.bookmark_row_target(self.selected_bookmark_row()) else {
            return;
        };
        if self.refuse_gone_bookmark(&path) {
            return;
        }
        match self.workspace.open_beside(&path) {
            Ok(()) => {
                self.focus = super::Focus::Editor;
                self.find.close();
                self.go_to_opened_bookmark(&path, line);
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// Bookmarks: Copy Location, as `relative/path:line`.
    pub(super) fn copy_bookmark_location(&mut self) {
        let Some((path, line)) = self.bookmark_row_target(self.selected_bookmark_row()) else {
            return;
        };
        let shown = path.strip_prefix(self.workspace.root()).unwrap_or(&path);
        let text = format!("{}:{}", shown.display(), line + 1);
        self.clipboard.copy(crate::clipboard::Clip {
            text: text.clone(),
            linewise: false,
        });
        self.message = Some(format!("Copied {text}"));
    }

    /// Bookmarks: Remove, the selected row's: its bookmark or its file's all.
    pub(super) fn remove_selected_bookmark(&mut self) {
        let selected = self.selected_bookmark_row();
        self.remove_bookmark_row(selected);
        self.bookmark_list.selected = selected.min(self.bookmark_rows().len().saturating_sub(1));
    }

    /// Bookmarks: Clear from All Files, open and closed.
    pub(super) fn clear_all_bookmarks(&mut self) {
        let count = self.bookmark_counts().0;
        self.bookmarks.clear();
        for ed in self.workspace.docs_mut() {
            ed.set_bookmarks(Vec::new());
        }
        self.bookmark_list.selected = 0;
        self.message = Some(match count {
            1 => "Cleared 1 bookmark".into(),
            n => format!("Cleared {n} bookmarks"),
        });
    }

    /// The selected row's menu at `at`.
    pub(super) fn open_bookmark_menu(&mut self, at: (u16, u16)) {
        let file = match self.bookmark_rows().get(self.selected_bookmark_row()) {
            Some(row) => matches!(row, BookmarkRow::File(..)),
            None => return,
        };
        self.menu = Some(crate::menu::Menu::bookmark(at, file));
    }

    /// Delete on a row: that bookmark, or all of a file's.
    fn remove_bookmark_row(&mut self, row: usize) {
        let Some(row) = self.bookmark_rows().get(row).cloned() else {
            return;
        };
        let path = row.path().to_path_buf();
        let mut lines = self.bookmarks.get(&path).cloned().unwrap_or_default();
        match row {
            BookmarkRow::Mark(_, line) => lines.retain(|&l| l != line),
            BookmarkRow::File(..) => lines.clear(),
        }
        match self.doc_index(&path) {
            Some(index) => self.workspace.docs_mut()[index].set_bookmarks(lines),
            None if lines.is_empty() => {
                self.bookmarks.remove(&path);
            }
            None => {
                self.bookmarks.insert(path, lines);
            }
        }
        self.sync_bookmarks();
    }

    /// The Bookmarks view's keys: move, Enter goes (Space stays,
    /// Ctrl+Enter beside), Delete removes, Ctrl+C copies the location,
    /// Shift+F10 / Menu the row's menu, Esc back to the editor.
    pub(super) fn on_bookmarks_key(&mut self, key: KeyEvent) {
        let last = self.bookmark_rows().len().saturating_sub(1);
        let selected = self.selected_bookmark_row();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        self.bookmark_list.selected = match key.code {
            KeyCode::Up => selected.saturating_sub(1),
            KeyCode::Down => (selected + 1).min(last),
            KeyCode::PageUp => selected.saturating_sub(10),
            KeyCode::PageDown => (selected + 10).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Enter if ctrl => {
                self.open_bookmark_to_side();
                return;
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.go_to_bookmark_row(key.code == KeyCode::Enter);
                return;
            }
            KeyCode::Char('c') if ctrl => {
                self.copy_bookmark_location();
                selected
            }
            KeyCode::Delete | KeyCode::Backspace => {
                self.remove_selected_bookmark();
                return;
            }
            KeyCode::F(10) | KeyCode::Menu if shift || key.code == KeyCode::Menu => {
                let list = self.view.sidebar_list;
                let row = selected.saturating_sub(self.bookmark_list.scroll) as u16;
                self.open_bookmark_menu((list.x + 2, list.y + row + 1));
                selected
            }
            KeyCode::Esc => {
                self.focus = super::Focus::Editor;
                selected
            }
            _ => selected,
        };
    }

    /// Click: select and go there.
    pub(super) fn click_bookmark(&mut self, row: usize) {
        let row = self.bookmark_list.scroll + row;
        if row < self.bookmark_rows().len() {
            self.bookmark_list.selected = row;
            self.open_bookmark_row(row);
        }
    }
}
