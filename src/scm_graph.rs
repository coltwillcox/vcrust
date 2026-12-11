//! Graph commits, read a page at a time and reread when refs move. Expanded
//! commits list their files.

use std::collections::HashMap;

use gix::ObjectId;

use crate::{
    git::{Commit, CommitFile, Git, Page},
    graph::{self, Row},
};

/// Commits per page.
pub const PAGE: usize = 100;

/// Rows per wheel step.
const WHEEL_ROWS: usize = 3;

/// A commit row, or a file of an expanded one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Commit(usize),
    File(usize, usize),
}

impl Item {
    pub fn commit(self) -> usize {
        match self {
            Self::Commit(i) | Self::File(i, _) => i,
        }
    }
}

#[derive(Default)]
pub struct GraphList {
    pub commits: Vec<Commit>,
    /// Graph rows per commit.
    pub rows: Vec<Row>,
    /// Expanded commits' files.
    expanded: HashMap<ObjectId, Vec<CommitFile>>,
    /// Keys go to the graph, not the changes.
    pub active: bool,
    /// Folded to its heading.
    pub collapsed: bool,
    /// Its dragged height, heading included (0: by its commits).
    pub size: u16,
    selected: Option<Item>,
    scroll: usize,
    height: usize,
    follow_selection: bool,
    /// More commits to read.
    pub more: bool,
    /// A page is loading.
    pub loading: bool,
    /// Refs the commits were read for; `None` before the first read.
    stamp: Option<u64>,
    /// Read counter; pages from older reads are dropped.
    generation: u64,
}

impl GraphList {
    /// After status or settings: rereads if refs moved. With
    /// `scm.showHistoryGraph` off, waits until on.
    pub fn refs_changed(&mut self, stamp: u64, git: &Git) {
        if !crate::settings::current().show_history_graph {
            self.stamp = None;
            self.active = false;
            return;
        }
        if self.stamp == Some(stamp) || !git.has_repo() {
            return;
        }
        self.stamp = Some(stamp);
        self.reload(git);
    }

    /// Rereads from the start.
    pub fn reload(&mut self, git: &Git) {
        if !git.has_repo() {
            return;
        }
        self.generation += 1;
        self.loading = true;
        git.history(self.generation, 0, PAGE);
    }

    /// Reads the next page.
    pub fn load_more(&mut self, git: &Git) {
        if self.loading || !self.more {
            return;
        }
        self.loading = true;
        git.history(self.generation, self.commits.len(), PAGE);
    }

    /// Enabled, open and non-empty.
    pub fn shows_commits(&self) -> bool {
        crate::settings::current().show_history_graph && !self.collapsed && !self.commits.is_empty()
    }

    /// Rows: commits, with expanded ones' files.
    pub fn items(&self) -> Vec<Item> {
        let mut items = Vec::with_capacity(self.commits.len());
        for (i, commit) in self.commits.iter().enumerate() {
            items.push(Item::Commit(i));
            if let Some(files) = self.expanded.get(&commit.id) {
                items.extend((0..files.len()).map(|f| Item::File(i, f)));
            }
        }
        items
    }

    pub fn is_expanded(&self, commit: usize) -> bool {
        self.commits
            .get(commit)
            .is_some_and(|c| self.expanded.contains_key(&c.id))
    }

    /// Shows `files` under a commit.
    pub fn expand(&mut self, commit: usize, files: Vec<CommitFile>) {
        if let Some(c) = self.commits.get(commit) {
            self.expanded.insert(c.id, files);
            self.follow_selection = true;
        }
    }

    /// Hides a commit's files, moving the selection to it.
    pub fn collapse(&mut self, commit: usize) {
        if let Some(c) = self.commits.get(commit) {
            self.expanded.remove(&c.id);
        }
        if self.selected.is_some_and(|item| item.commit() == commit) {
            self.selected = Some(Item::Commit(commit));
        }
    }

    pub fn file(&self, commit: usize, file: usize) -> Option<&CommitFile> {
        self.expanded.get(&self.commits.get(commit)?.id)?.get(file)
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn selected(&self) -> Option<Item> {
        self.selected
    }

    /// Selected commit, or the selected file's commit.
    pub fn selected_commit(&self) -> Option<&Commit> {
        self.commits.get(self.selected?.commit())
    }

    /// Selects the first commit if none.
    pub fn enter(&mut self) {
        if self.selected.is_none() && !self.commits.is_empty() {
            self.selected = Some(Item::Commit(0));
        }
        self.active = true;
        self.follow_selection = true;
    }

    /// Moves the selection `delta`, clamped. Returns whether it moved (Up from
    /// the first leaves the graph).
    pub fn move_selection(&mut self, delta: isize) -> bool {
        let items = self.items();
        let Some(last) = items.len().checked_sub(1) else {
            return false;
        };
        let current = self
            .selected
            .and_then(|s| items.iter().position(|&i| i == s))
            .unwrap_or(0);
        if delta < 0 && current == 0 {
            return false;
        }
        self.selected = Some(items[current.saturating_add_signed(delta).min(last)]);
        self.follow_selection = true;
        true
    }

    pub fn page(&mut self, pages: isize) {
        let delta = pages * self.height as isize;
        if !self.move_selection(delta) {
            self.selected = self.items().first().copied();
        }
    }

    /// Selects the item at viewport `row`.
    pub fn click(&mut self, row: usize) -> Option<Item> {
        let item = self.item_at(row)?;
        self.selected = Some(item);
        self.active = true;
        Some(item)
    }

    /// The item at viewport `row`.
    pub fn item_at(&self, row: usize) -> Option<Item> {
        self.items().get(self.scroll + row).copied()
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        let max = self.items().len().saturating_sub(self.height);
        self.scroll = self
            .scroll
            .saturating_add_signed(delta * WHEEL_ROWS as isize)
            .min(max);
    }

    /// Called with the list height. Returns whether the next page is needed.
    pub fn prepare_view(&mut self, height: usize) -> bool {
        self.height = height.max(1);
        let items = self.items();
        if std::mem::take(&mut self.follow_selection)
            && let Some(i) = self
                .selected
                .and_then(|s| items.iter().position(|&i| i == s))
        {
            // Show as many of an expanded commit's files as fit.
            let mut bottom = i;
            if let Item::Commit(c) = items[i] {
                while items.get(bottom + 1).is_some_and(|item| item.commit() == c)
                    && bottom + 1 < i + self.height
                {
                    bottom += 1;
                }
            }
            if i < self.scroll {
                self.scroll = i;
            } else if bottom >= self.scroll + self.height {
                self.scroll = bottom + 1 - self.height;
            }
        }
        self.scroll = self.scroll.min(items.len().saturating_sub(self.height));
        self.scroll + self.height >= items.len()
    }

    /// Takes a page. Returns false for an older read.
    pub fn take(&mut self, generation: u64, page: Page) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        if page.skip == 0 {
            // Keep the selection and expanded files whose commits remain.
            let selected = self
                .selected
                .and_then(|item| Some((item, self.commits.get(item.commit())?.id)));
            self.commits = page.commits;
            let ids: std::collections::HashSet<ObjectId> =
                self.commits.iter().map(|c| c.id).collect();
            self.expanded.retain(|id, _| ids.contains(id));
            self.selected = match selected {
                Some((item, id)) => match self.commits.iter().position(|c| c.id == id) {
                    Some(i) => Some(match item {
                        Item::Commit(_) => Item::Commit(i),
                        Item::File(_, f) => Item::File(i, f),
                    }),
                    None => Some(Item::Commit(0)),
                },
                None => None,
            }
            .filter(|_| !self.commits.is_empty());
        } else if page.skip == self.commits.len() {
            self.commits.extend(page.commits);
        } else {
            return false;
        }
        self.more = page.more;
        self.rows = graph::layout(&self.commits);
        true
    }

    /// Retries on the next status run.
    pub fn failed(&mut self, generation: u64) {
        if generation == self.generation {
            self.loading = false;
            self.stamp = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(n: u8) -> Commit {
        Commit {
            id: gix::ObjectId::from_bytes_or_panic(&[n; 20]),
            parents: Vec::new(),
            author: String::new(),
            email: String::new(),
            seconds: 0,
            summary: format!("{n}"),
            message: String::new(),
            refs: Vec::new(),
            incoming: false,
        }
    }

    fn page(skip: usize, ids: &[u8], more: bool) -> Page {
        Page {
            skip,
            commits: ids.iter().map(|&n| commit(n)).collect(),
            more,
        }
    }

    #[test]
    fn pages_go_at_the_end_and_old_reads_are_dropped() {
        let mut list = GraphList::default();
        assert!(list.take(0, page(0, &[1, 2], true)));
        assert!(list.more);
        assert!(list.take(0, page(2, &[3], false)));
        assert_eq!(list.commits.len(), 3);
        assert_eq!(list.rows.len(), 3, "laid out");
        assert!(!list.more);
        assert!(
            !list.take(0, page(1, &[9], false)),
            "not where the list ends"
        );
        list.generation = 1;
        assert!(!list.take(0, page(0, &[9], false)), "for an older read");
        assert!(list.take(1, page(0, &[4], false)), "a new read replaces it");
        assert_eq!(list.commits, [commit(4)]);
    }

    #[test]
    fn the_selection_goes_through_the_commits() {
        let mut list = GraphList::default();
        list.take(0, page(0, &[1, 2, 3, 4, 5], false));
        list.enter();
        assert_eq!(list.selected_commit(), Some(&commit(1)));
        assert!(!list.move_selection(-1), "up from the first leaves");
        assert!(list.move_selection(10));
        assert_eq!(list.selected(), Some(Item::Commit(4)), "kept to the end");
        assert!(list.prepare_view(2), "the end shows");
        assert_eq!(list.scroll(), 3);
        list.page(-1);
        assert_eq!(list.selected(), Some(Item::Commit(2)));

        // A reread keeps the selected commit.
        list.take(0, page(0, &[9, 1, 2, 3], false));
        assert_eq!(list.selected_commit(), Some(&commit(3)));
        list.take(0, page(0, &[8], false));
        assert_eq!(list.selected(), Some(Item::Commit(0)), "gone: the first");
    }

    #[test]
    fn an_expanded_commit_lists_its_files() {
        let file = |name: &str| CommitFile {
            path: name.into(),
            old_path: None,
            kind: crate::git::ChangeKind::Modified,
            old: None,
            new: None,
        };
        let mut list = GraphList::default();
        list.take(0, page(0, &[1, 2, 3], false));
        list.enter();
        list.expand(0, vec![file("a"), file("b")]);
        assert_eq!(
            list.items(),
            [
                Item::Commit(0),
                Item::File(0, 0),
                Item::File(0, 1),
                Item::Commit(1),
                Item::Commit(2)
            ]
        );
        assert!(list.is_expanded(0));
        list.move_selection(2);
        assert_eq!(list.selected(), Some(Item::File(0, 1)));
        assert_eq!(list.file(0, 1).unwrap().path, std::path::Path::new("b"));
        assert_eq!(list.selected_commit(), Some(&commit(1)));

        // A reread keeps it expanded with the file selected.
        list.take(0, page(0, &[9, 1, 2, 3], false));
        assert_eq!(list.selected(), Some(Item::File(1, 1)));
        assert!(list.is_expanded(1));
        list.collapse(1);
        assert_eq!(list.selected(), Some(Item::Commit(1)));
        assert_eq!(list.items().len(), 4);
    }
}
