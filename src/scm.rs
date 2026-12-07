//! The Source Control view: the commit message input, then the list,
//! "Merge Changes" (the files in conflict, when there are any), "Staged
//! Changes" (when there are any) and "Changes", each file under its
//! section, as in VS Code.

use std::path::PathBuf;

use crate::{
    field::Field,
    git::{Change, ChangeKind, Snapshot},
};

/// The section of the files in conflict.
pub const MERGE_CHANGES: &str = "Merge Changes";
/// The section of the staged files.
pub const STAGED_CHANGES: &str = "Staged Changes";

/// The files in conflict.
pub fn merge_changes(snapshot: &Snapshot) -> Vec<Change> {
    let conflict = |c: &&Change| c.kind == ChangeKind::Conflict;
    snapshot.unstaged.iter().filter(conflict).cloned().collect()
}

/// The working tree's changes but the files in conflict.
pub fn unmerged_changes(snapshot: &Snapshot) -> Vec<Change> {
    let other = |c: &&Change| c.kind != ChangeKind::Conflict;
    snapshot.unstaged.iter().filter(other).cloned().collect()
}

/// Mouse wheel step, in rows.
const WHEEL_ROWS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmRow {
    Header { title: &'static str, count: usize },
    File { change: Change, staged: bool },
}

#[derive(Default)]
pub struct ScmList {
    /// The commit message.
    pub message: Field,
    /// Whether the keys go to the message (else to the list).
    pub in_input: bool,
    rows: Vec<ScmRow>,
    selected: Option<usize>,
    scroll: usize,
    height: usize,
    follow_selection: bool,
}

impl ScmList {
    pub fn rows(&self) -> &[ScmRow] {
        &self.rows
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    /// Rebuilds the list, keeping the selected file selected if it is still
    /// listed, or the selection near where it was.
    pub fn update(&mut self, snapshot: &Snapshot) {
        let previous = self.selected.and_then(|i| match &self.rows[i] {
            ScmRow::File { change, staged } => Some((change.path.clone(), *staged)),
            ScmRow::Header { .. } => None,
        });

        let mut rows = Vec::new();
        let merge = merge_changes(snapshot);
        // A file in conflict is only a merge change, whatever its stages.
        let staged: Vec<Change> = snapshot
            .staged
            .iter()
            .filter(|c| !merge.iter().any(|m| m.path == c.path))
            .cloned()
            .collect();
        let unstaged = unmerged_changes(snapshot);
        let sections = [
            (MERGE_CHANGES, &merge, false),
            (STAGED_CHANGES, &staged, true),
            ("Changes", &unstaged, false),
        ];
        for (title, changes, staged) in sections {
            if title != "Changes" && changes.is_empty() {
                continue;
            }
            rows.push(ScmRow::Header {
                title,
                count: changes.len(),
            });
            rows.extend(changes.iter().map(|change| ScmRow::File {
                change: change.clone(),
                staged,
            }));
        }
        self.rows = rows;

        let same = previous.and_then(|(path, was_staged)| {
            self.rows.iter().position(|row| {
                matches!(row, ScmRow::File { change, staged } if change.path == path && *staged == was_staged)
            })
        });
        self.selected = same.or_else(|| self.nearest_file(self.selected.unwrap_or(0)));
    }

    fn is_file(&self, index: usize) -> bool {
        matches!(self.rows.get(index), Some(ScmRow::File { .. }))
    }

    /// The file row at `index`, or the closest one after it, or before it.
    fn nearest_file(&self, index: usize) -> Option<usize> {
        (index..self.rows.len())
            .find(|&i| self.is_file(i))
            .or_else(|| {
                (0..index.min(self.rows.len()))
                    .rev()
                    .find(|&i| self.is_file(i))
            })
    }

    /// The selected file's change, and whether it is staged.
    pub fn selected_file(&self) -> Option<(Change, bool)> {
        match self.rows.get(self.selected?) {
            Some(ScmRow::File { change, staged }) => Some((change.clone(), *staged)),
            _ => None,
        }
    }

    /// The file at row `index` of the list, and whether it is staged.
    pub fn file_at(&self, index: usize) -> Option<(Change, bool)> {
        match self.rows.get(index) {
            Some(ScmRow::File { change, staged }) => Some((change.clone(), *staged)),
            _ => None,
        }
    }

    /// Whether the selection is on the list's first file: Up goes on to
    /// the message input.
    pub fn at_first_file(&self) -> bool {
        self.selected.is_some() && self.selected == self.nearest_file(0)
    }

    /// Whether the selection is on the list's last file (or there is no
    /// file): Down goes on to the graph.
    pub fn at_last_file(&self) -> bool {
        let last = (0..self.rows.len()).rev().find(|&i| self.is_file(i));
        last.is_none() || self.selected == last
    }

    pub fn selected_change(&self) -> Option<&Change> {
        match self.rows.get(self.selected?) {
            Some(ScmRow::File { change, .. }) => Some(change),
            _ => None,
        }
    }

    /// Moves the selection by `delta` file rows, skipping section headers.
    pub fn move_selection(&mut self, delta: isize) {
        let files: Vec<usize> = (0..self.rows.len()).filter(|&i| self.is_file(i)).collect();
        let Some(last) = files.len().checked_sub(1) else {
            return;
        };
        let current = self
            .selected
            .and_then(|s| files.iter().position(|&i| i == s));
        let target = match current {
            Some(position) => position.saturating_add_signed(delta).min(last),
            None => 0,
        };
        self.selected = Some(files[target]);
        self.follow_selection = true;
    }

    pub fn page(&mut self, pages: isize) {
        self.move_selection(pages * self.height as isize);
    }

    /// Selects the file at a row of the viewport and returns its path.
    pub fn click(&mut self, row: usize) -> Option<PathBuf> {
        let index = self.scroll + row;
        if !self.is_file(index) {
            return None;
        }
        self.selected = Some(index);
        self.selected_change().map(|change| change.path.clone())
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        let max = self.rows.len().saturating_sub(self.height);
        self.scroll = self
            .scroll
            .saturating_add_signed(delta * WHEEL_ROWS as isize)
            .min(max);
    }

    /// Called by the renderer with the list's height.
    pub fn prepare_view(&mut self, height: usize) {
        self.height = height.max(1);
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(self.height));
        if !std::mem::take(&mut self.follow_selection) {
            return;
        }
        if let Some(i) = self.selected {
            // Keep a section's header in view along with its first file.
            let top = if i > 0 && !self.is_file(i - 1) {
                i - 1
            } else {
                i
            };
            if top < self.scroll {
                self.scroll = top;
            } else if i >= self.scroll + self.height {
                self.scroll = i + 1 - self.height;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::ChangeKind;

    fn change(path: &str, kind: ChangeKind) -> Change {
        Change {
            path: PathBuf::from(path),
            kind,
        }
    }

    fn snapshot(staged: &[&str], unstaged: &[&str]) -> Snapshot {
        Snapshot {
            staged: staged
                .iter()
                .map(|p| change(p, ChangeKind::Added))
                .collect(),
            unstaged: unstaged
                .iter()
                .map(|p| change(p, ChangeKind::Modified))
                .collect(),
            ..Snapshot::default()
        }
    }

    #[test]
    fn sections_and_selection_skip_headers() {
        let mut list = ScmList::default();
        list.update(&snapshot(&["/r/s"], &["/r/a", "/r/b"]));
        assert_eq!(list.rows().len(), 5, "two headers, three files");
        assert_eq!(list.selected_index(), Some(1));

        list.move_selection(1);
        assert_eq!(list.selected_index(), Some(3), "skips the Changes header");
        assert_eq!(list.selected_change().unwrap().path, PathBuf::from("/r/a"));
        list.move_selection(5);
        assert_eq!(list.selected_index(), Some(4));

        // Without staged changes, only the Changes section is shown.
        list.update(&snapshot(&[], &["/r/a", "/r/b"]));
        assert!(matches!(
            list.rows()[0],
            ScmRow::Header {
                title: "Changes",
                count: 2
            }
        ));
        assert_eq!(
            list.selected_change().unwrap().path,
            PathBuf::from("/r/b"),
            "the selected file stays selected"
        );
    }

    #[test]
    fn selection_moves_to_a_neighbour_when_its_file_goes() {
        let mut list = ScmList::default();
        list.update(&snapshot(&[], &["/r/a", "/r/b", "/r/c"]));
        list.move_selection(2);
        list.update(&snapshot(&[], &["/r/a", "/r/b"]));
        assert_eq!(list.selected_change().unwrap().path, PathBuf::from("/r/b"));
        list.update(&snapshot(&[], &[]));
        assert_eq!(list.selected_change(), None);
        assert_eq!(list.click(0), None, "headers are not clickable");
    }
}
