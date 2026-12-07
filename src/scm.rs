//! The Source Control view: the commit message input, then the list,
//! "Merge Changes" (the files in conflict, when there are any), "Staged
//! Changes" (when there are any) and "Changes", each file under its
//! section, as in VS Code; then the "Stashes", each unfolding into its
//! files.

use std::{collections::HashMap, path::PathBuf};

use crate::{
    field::Field,
    git::{Change, ChangeKind, CommitFile, Snapshot, Stash},
};

/// The section of the stashes.
pub const STASHES: &str = "Stashes";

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
    Header {
        title: &'static str,
        count: usize,
    },
    File {
        change: Change,
        staged: bool,
    },
    /// A stash, its files listed under it when `expanded`.
    Stash {
        stash: Stash,
        expanded: bool,
    },
    /// A file a stash holds.
    StashFile {
        stash: Stash,
        file: CommitFile,
    },
}

/// What a row is, to find it again when the list is made anew.
#[derive(PartialEq)]
enum RowKey {
    File(PathBuf, bool),
    Stash(gix::ObjectId),
    StashFile(gix::ObjectId, PathBuf),
}

impl ScmRow {
    fn key(&self) -> Option<RowKey> {
        Some(match self {
            Self::Header { .. } => return None,
            Self::File { change, staged } => RowKey::File(change.path.clone(), *staged),
            Self::Stash { stash, .. } => RowKey::Stash(stash.id),
            Self::StashFile { stash, file } => RowKey::StashFile(stash.id, file.path.clone()),
        })
    }
}

#[derive(Default)]
pub struct ScmList {
    /// The commit message.
    pub message: Field,
    /// Whether the keys go to the message (else to the list).
    pub in_input: bool,
    rows: Vec<ScmRow>,
    /// The changes' sections, as the last status made them.
    changes: Vec<ScmRow>,
    stashes: Vec<Stash>,
    /// The files of the stashes unfolded.
    stash_files: HashMap<gix::ObjectId, Vec<CommitFile>>,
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
        self.changes = rows;
        self.stashes = snapshot.stashes.clone();
        let ids: Vec<_> = self.stashes.iter().map(|s| s.id).collect();
        self.stash_files.retain(|id, _| ids.contains(id));
        self.rebuild();
    }

    /// The rows anew, from the changes and the stashes, the selected one
    /// still selected if it is still listed, or the selection near where
    /// it was.
    fn rebuild(&mut self) {
        let previous = self.selected.and_then(|i| self.rows.get(i)?.key());
        let mut rows = self.changes.clone();
        if !self.stashes.is_empty() {
            rows.push(ScmRow::Header {
                title: STASHES,
                count: self.stashes.len(),
            });
            for stash in &self.stashes {
                let files = self.stash_files.get(&stash.id);
                rows.push(ScmRow::Stash {
                    stash: stash.clone(),
                    expanded: files.is_some(),
                });
                rows.extend(files.into_iter().flatten().map(|file| ScmRow::StashFile {
                    stash: stash.clone(),
                    file: file.clone(),
                }));
            }
        }
        self.rows = rows;
        let same = previous.and_then(|key| {
            self.rows
                .iter()
                .position(|row| row.key().as_ref() == Some(&key))
        });
        self.selected = same.or_else(|| self.nearest_file(self.selected.unwrap_or(0)));
    }

    /// Lists a stash's files under it.
    pub fn expand_stash(&mut self, stash: gix::ObjectId, files: Vec<CommitFile>) {
        self.stash_files.insert(stash, files);
        self.rebuild();
    }

    /// Folds a stash's files away; the selection on one goes to the stash.
    pub fn collapse_stash(&mut self, stash: gix::ObjectId) {
        if let Some(ScmRow::StashFile { stash: s, .. }) =
            self.selected.and_then(|i| self.rows.get(i))
            && s.id == stash
        {
            self.selected = self
                .rows
                .iter()
                .position(|row| matches!(row, ScmRow::Stash { stash: s, .. } if s.id == stash));
        }
        self.stash_files.remove(&stash);
        self.rebuild();
    }

    /// The selected row, if it is not a header.
    pub fn selected_row(&self) -> Option<&ScmRow> {
        self.rows
            .get(self.selected?)
            .filter(|row| row.key().is_some())
    }

    /// Whether a row can be selected: any but a header.
    fn is_file(&self, index: usize) -> bool {
        self.rows.get(index).is_some_and(|row| row.key().is_some())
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

    #[cfg(test)]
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

    /// Selects the row at a row of the viewport (not a header): whether
    /// there was one.
    pub fn click(&mut self, row: usize) -> bool {
        let index = self.scroll + row;
        if !self.is_file(index) {
            return false;
        }
        self.selected = Some(index);
        true
    }

    /// The row at `index` of the list.
    /// A stash's files, once read.
    pub fn stash_files(&self, id: &gix::ObjectId) -> Option<&[CommitFile]> {
        self.stash_files.get(id).map(Vec::as_slice)
    }

    pub fn row(&self, index: usize) -> Option<&ScmRow> {
        self.rows.get(index)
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
        assert!(!list.click(0), "headers are not clickable");
    }
}
