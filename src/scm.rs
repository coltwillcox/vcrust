//! The Source Control view: message input, then Merge Changes, Staged Changes
//! and Changes (when non-empty), then Stashes.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use crate::{
    field::Field,
    git::{Change, ChangeKind, CommitFile, Snapshot, Stash},
};

pub const STASHES: &str = "Stashes";

pub const MERGE_CHANGES: &str = "Merge Changes";
pub const STAGED_CHANGES: &str = "Staged Changes";
pub const CHANGES: &str = "Changes";

/// Every section's title, for reading folded ones back.
const SECTIONS: [&str; 4] = [MERGE_CHANGES, STAGED_CHANGES, CHANGES, STASHES];

/// Conflicted files.
pub fn merge_changes(snapshot: &Snapshot) -> Vec<Change> {
    let conflict = |c: &&Change| c.kind == ChangeKind::Conflict;
    snapshot.unstaged.iter().filter(conflict).cloned().collect()
}

/// Working tree changes, except conflicts.
pub fn unmerged_changes(snapshot: &Snapshot) -> Vec<Change> {
    let other = |c: &&Change| c.kind != ChangeKind::Conflict;
    snapshot.unstaged.iter().filter(other).cloned().collect()
}

/// Rows per wheel step.
const WHEEL_ROWS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScmRow {
    /// A section's heading; `folded` hides its rows.
    Header {
        title: &'static str,
        count: usize,
        folded: bool,
    },
    File {
        change: Change,
        staged: bool,
    },
    /// A stash, with its files when `expanded`.
    Stash {
        stash: Stash,
        expanded: bool,
    },
    /// A stashed file.
    StashFile {
        stash: Stash,
        file: CommitFile,
    },
}

/// Row identity, for reselecting after rebuilds.
#[derive(PartialEq)]
enum RowKey {
    Header(&'static str),
    File(PathBuf, bool),
    Stash(gix::ObjectId),
    StashFile(gix::ObjectId, PathBuf),
}

impl ScmRow {
    fn key(&self) -> RowKey {
        match self {
            Self::Header { title, .. } => RowKey::Header(title),
            Self::File { change, staged } => RowKey::File(change.path.clone(), *staged),
            Self::Stash { stash, .. } => RowKey::Stash(stash.id),
            Self::StashFile { stash, file } => RowKey::StashFile(stash.id, file.path.clone()),
        }
    }

    fn is_header(&self) -> bool {
        matches!(self, Self::Header { .. })
    }
}

#[derive(Default)]
pub struct ScmList {
    /// The commit message.
    pub message: Field,
    /// Keys go to the message, else the list.
    pub in_input: bool,
    rows: Vec<ScmRow>,
    /// Change sections from the last status: title, files, whether staged.
    sections: Vec<(&'static str, Vec<Change>, bool)>,
    /// Sections folded to their heading.
    folded: HashSet<&'static str>,
    stashes: Vec<Stash>,
    /// Expanded stashes' files.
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

    /// Rebuilds from `snapshot`, keeping the selection.
    pub fn update(&mut self, snapshot: &Snapshot) {
        let merge = merge_changes(snapshot);
        // Conflicted files are only merge changes.
        let staged: Vec<Change> = snapshot
            .staged
            .iter()
            .filter(|c| !merge.iter().any(|m| m.path == c.path))
            .cloned()
            .collect();
        let unstaged = unmerged_changes(snapshot);
        // Changes always shows; the others when not empty.
        self.sections = [
            (MERGE_CHANGES, merge, false),
            (STAGED_CHANGES, staged, true),
            (CHANGES, unstaged, false),
        ]
        .into_iter()
        .filter(|(title, changes, _)| *title == CHANGES || !changes.is_empty())
        .collect();
        self.stashes = snapshot.stashes.clone();
        let ids: Vec<_> = self.stashes.iter().map(|s| s.id).collect();
        self.stash_files.retain(|id, _| ids.contains(id));
        self.rebuild();
    }

    /// Rebuilds rows, keeping the selection or staying near it.
    fn rebuild(&mut self) {
        let previous = self.selected.and_then(|i| Some(self.rows.get(i)?.key()));
        let mut rows = Vec::new();
        for (title, changes, staged) in &self.sections {
            let folded = self.folded.contains(title);
            rows.push(ScmRow::Header {
                title,
                count: changes.len(),
                folded,
            });
            if !folded {
                rows.extend(changes.iter().map(|change| ScmRow::File {
                    change: change.clone(),
                    staged: *staged,
                }));
            }
        }
        if !self.stashes.is_empty() {
            let folded = self.folded.contains(STASHES);
            rows.push(ScmRow::Header {
                title: STASHES,
                count: self.stashes.len(),
                folded,
            });
            let stashes = if folded { &[][..] } else { &self.stashes[..] };
            for stash in stashes {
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
        let same = previous.and_then(|key| self.rows.iter().position(|row| row.key() == key));
        // Else a file near where it was (a heading only when chosen).
        self.selected = same.or_else(|| self.nearest_file(self.selected.unwrap_or(0)));
    }

    /// Folds or unfolds a section; a selection inside it moves to its heading.
    pub fn toggle_section(&mut self, title: &'static str) {
        let folding = !self.folded.contains(title);
        if folding && let Some(header) = self.header_index(title) {
            let end = (header + 1..self.rows.len())
                .find(|&i| self.rows[i].is_header())
                .unwrap_or(self.rows.len());
            if self.selected.is_some_and(|i| (header..end).contains(&i)) {
                self.selected = Some(header);
            }
        }
        if folding {
            self.folded.insert(title);
        } else {
            self.folded.remove(title);
        }
        self.rebuild();
        self.follow_selection = true;
    }

    /// Folds (`false`) or unfolds a section, if not already.
    pub fn set_section_open(&mut self, title: &'static str, open: bool) {
        if self.folded.contains(title) == open {
            self.toggle_section(title);
        }
    }

    fn header_index(&self, title: &str) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(row, ScmRow::Header { title: t, .. } if *t == title))
    }

    /// The heading of the section row `index` is in.
    pub fn section_of(&self, index: usize) -> Option<&'static str> {
        self.rows[..=index.min(self.rows.len().checked_sub(1)?)]
            .iter()
            .rev()
            .find_map(|row| match row {
                ScmRow::Header { title, .. } => Some(*title),
                _ => None,
            })
    }

    /// Selects the heading of the section row `index` is in.
    pub fn select_section_of(&mut self, index: usize) {
        if let Some(header) = self.section_of(index).and_then(|t| self.header_index(t)) {
            self.selected = Some(header);
            self.follow_selection = true;
        }
    }

    /// Folded sections' titles, for the session.
    pub fn folded_sections(&self) -> Vec<String> {
        let mut titles: Vec<String> = self.folded.iter().map(|t| t.to_string()).collect();
        titles.sort();
        titles
    }

    /// Folds the sections the session had folded.
    pub fn restore_folded(&mut self, titles: &[String]) {
        self.folded = SECTIONS
            .into_iter()
            .filter(|title| titles.iter().any(|t| t == title))
            .collect();
        self.rebuild();
    }

    /// Shows a stash's files.
    pub fn expand_stash(&mut self, stash: gix::ObjectId, files: Vec<CommitFile>) {
        self.stash_files.insert(stash, files);
        self.rebuild();
    }

    /// Hides a stash's files, moving the selection to it.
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

    /// The selected row, a heading too.
    pub fn selected_row(&self) -> Option<&ScmRow> {
        self.rows.get(self.selected?)
    }

    /// Any row but a header.
    fn is_file(&self, index: usize) -> bool {
        self.rows.get(index).is_some_and(|row| !row.is_header())
    }

    /// File row at or after `index`, else before.
    fn nearest_file(&self, index: usize) -> Option<usize> {
        (index..self.rows.len())
            .find(|&i| self.is_file(i))
            .or_else(|| {
                (0..index.min(self.rows.len()))
                    .rev()
                    .find(|&i| self.is_file(i))
            })
    }

    /// Selected file's change, and whether staged.
    pub fn selected_file(&self) -> Option<(Change, bool)> {
        match self.rows.get(self.selected?) {
            Some(ScmRow::File { change, staged }) => Some((change.clone(), *staged)),
            _ => None,
        }
    }

    /// File at row `index`, and whether staged.
    pub fn file_at(&self, index: usize) -> Option<(Change, bool)> {
        match self.rows.get(index) {
            Some(ScmRow::File { change, staged }) => Some((change.clone(), *staged)),
            _ => None,
        }
    }

    /// On the first row, or none: Up goes to the message.
    pub fn at_first_row(&self) -> bool {
        self.selected.is_none_or(|i| i == 0)
    }

    /// On the last row, or none to select: Down goes to the graph.
    pub fn at_last_row(&self) -> bool {
        match self.selected {
            Some(i) => i + 1 >= self.rows.len(),
            None => self.rows.is_empty(),
        }
    }

    #[cfg(test)]
    pub fn selected_change(&self) -> Option<&Change> {
        match self.rows.get(self.selected?) {
            Some(ScmRow::File { change, .. }) => Some(change),
            _ => None,
        }
    }

    /// Moves `delta` rows, headings included.
    pub fn move_selection(&mut self, delta: isize) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        self.selected = Some(match self.selected {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None => 0,
        });
        self.follow_selection = true;
    }

    pub fn page(&mut self, pages: isize) {
        self.move_selection(pages * self.height as isize);
    }

    /// Selects the row at viewport `row`, a heading too. Returns whether
    /// there was one.
    pub fn click(&mut self, row: usize) -> bool {
        let index = self.scroll + row;
        if index >= self.rows.len() {
            return false;
        }
        self.selected = Some(index);
        true
    }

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

    /// Called with the list height.
    pub fn prepare_view(&mut self, height: usize) {
        self.height = height.max(1);
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(self.height));
        if !std::mem::take(&mut self.follow_selection) {
            return;
        }
        if let Some(i) = self.selected {
            // Keep a section header visible with its first file.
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
    fn sections_and_selection_through_headings() {
        let mut list = ScmList::default();
        list.update(&snapshot(&["/r/s"], &["/r/a", "/r/b"]));
        assert_eq!(list.rows().len(), 5, "two headings, three files");
        assert_eq!(list.selected_index(), Some(1), "a file first");

        list.move_selection(1);
        assert_eq!(list.selected_index(), Some(2), "the Changes heading");
        assert_eq!(list.selected_change(), None);
        list.move_selection(1);
        assert_eq!(list.selected_change().unwrap().path, PathBuf::from("/r/a"));
        list.move_selection(5);
        assert_eq!(list.selected_index(), Some(4));
        assert!(list.at_last_row());

        // Only Changes without staged changes.
        list.update(&snapshot(&[], &["/r/a", "/r/b"]));
        assert!(matches!(
            list.rows()[0],
            ScmRow::Header {
                title: "Changes",
                count: 2,
                folded: false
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
        assert_eq!(list.selected_index(), None, "not the heading left");
        assert!(!list.at_last_row(), "Down selects it");
        assert!(list.click(0), "headings are clickable");
        assert!(!list.click(1), "nothing below");
    }

    #[test]
    fn a_folded_section_keeps_its_heading_and_count() {
        let mut list = ScmList::default();
        list.update(&snapshot(&["/r/s"], &["/r/a", "/r/b"]));
        list.move_selection(3);
        assert_eq!(list.selected_change().unwrap().path, PathBuf::from("/r/b"));
        list.toggle_section(CHANGES);
        assert_eq!(list.rows().len(), 3, "its files hidden");
        assert!(matches!(
            list.rows()[2],
            ScmRow::Header {
                title: CHANGES,
                count: 2,
                folded: true
            }
        ));
        assert_eq!(
            list.selected_index(),
            Some(2),
            "the selection to its heading"
        );
        // Still folded when the status changes, and in the session.
        list.update(&snapshot(&["/r/s"], &["/r/a", "/r/b", "/r/c"]));
        assert_eq!(list.rows().len(), 3);
        assert_eq!(list.folded_sections(), ["Changes"]);
        let mut restored = ScmList::default();
        restored.update(&snapshot(&[], &["/r/a"]));
        restored.restore_folded(&["Changes".into(), "Unknown".into()]);
        assert_eq!(restored.rows().len(), 1);
        // Unfolded: back again.
        list.set_section_open(CHANGES, true);
        assert_eq!(list.rows().len(), 6);
        assert_eq!(list.selected_index(), Some(2));
        // Left from a file goes to its heading.
        list.move_selection(2);
        list.select_section_of(list.selected_index().unwrap());
        assert_eq!(list.selected_index(), Some(2));
    }
}
