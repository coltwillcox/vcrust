//! The Source Control Graph's commits: the history read a page at a time,
//! read again from the start when `HEAD` or a branch or tag moves.

use crate::{
    git::{Commit, Git, Page},
    graph::{self, Row},
};

/// Commits read at a time.
pub const PAGE: usize = 100;

/// Mouse wheel step, in rows.
const WHEEL_ROWS: usize = 3;

#[derive(Default)]
pub struct GraphList {
    pub commits: Vec<Commit>,
    /// Each commit's row of the graph.
    pub rows: Vec<Row>,
    /// The keys go to the graph (else to the changes above it).
    pub active: bool,
    /// Folded to its heading.
    pub collapsed: bool,
    selected: Option<usize>,
    scroll: usize,
    height: usize,
    follow_selection: bool,
    /// Whether there are older commits to read.
    pub more: bool,
    /// A page is being read.
    pub loading: bool,
    /// The refs the commits were read for; `None` before the first read.
    stamp: Option<u64>,
    /// Counts the reads from the start: a page read for an older one is
    /// dropped.
    generation: u64,
}

impl GraphList {
    /// After a status run: the history read again if the refs moved.
    pub fn refs_changed(&mut self, stamp: u64, git: &Git) {
        if self.stamp == Some(stamp) || !git.has_repo() {
            return;
        }
        self.stamp = Some(stamp);
        self.reload(git);
    }

    /// The history read again from the start (the heading's refresh).
    pub fn reload(&mut self, git: &Git) {
        if !git.has_repo() {
            return;
        }
        self.generation += 1;
        self.loading = true;
        git.history(self.generation, 0, PAGE);
    }

    /// The next page, at the end of the list.
    pub fn load_more(&mut self, git: &Git) {
        if self.loading || !self.more {
            return;
        }
        self.loading = true;
        git.history(self.generation, self.commits.len(), PAGE);
    }

    /// Whether it shows commits: open, with some read.
    pub fn shows_commits(&self) -> bool {
        !self.collapsed && !self.commits.is_empty()
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        self.commits.get(self.selected?)
    }

    /// Selects the first commit, if none is.
    pub fn enter(&mut self) {
        if self.selected.is_none() && !self.commits.is_empty() {
            self.selected = Some(0);
        }
        self.active = true;
        self.follow_selection = true;
    }

    /// Moves the selection `delta` commits, kept to the list; whether it
    /// moved (Up on the first one does not: it leaves the graph).
    pub fn move_selection(&mut self, delta: isize) -> bool {
        let Some(last) = self.commits.len().checked_sub(1) else {
            return false;
        };
        let current = self.selected.unwrap_or(0);
        if delta < 0 && current == 0 {
            return false;
        }
        self.selected = Some(current.saturating_add_signed(delta).min(last));
        self.follow_selection = true;
        true
    }

    pub fn page(&mut self, pages: isize) {
        let delta = pages * self.height as isize;
        if !self.move_selection(delta) {
            self.selected = Some(0);
        }
    }

    /// Selects the commit on a row of the viewport; its index.
    pub fn click(&mut self, row: usize) -> Option<usize> {
        let index = self.scroll + row;
        if index >= self.commits.len() {
            return None;
        }
        self.selected = Some(index);
        self.active = true;
        Some(index)
    }

    /// The commit on a row of the viewport.
    pub fn commit_at(&self, row: usize) -> Option<usize> {
        let index = self.scroll + row;
        (index < self.commits.len()).then_some(index)
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        let max = self.commits.len().saturating_sub(self.height);
        self.scroll = self
            .scroll
            .saturating_add_signed(delta * WHEEL_ROWS as isize)
            .min(max);
    }

    /// Called by the renderer with the list's height. Whether the rows
    /// shown reach the end of what is read (the next page is wanted).
    pub fn prepare_view(&mut self, height: usize) -> bool {
        self.height = height.max(1);
        if std::mem::take(&mut self.follow_selection)
            && let Some(i) = self.selected
        {
            if i < self.scroll {
                self.scroll = i;
            } else if i >= self.scroll + self.height {
                self.scroll = i + 1 - self.height;
            }
        }
        self.scroll = self
            .scroll
            .min(self.commits.len().saturating_sub(self.height));
        self.scroll + self.height >= self.commits.len()
    }

    /// A page read; whether it was taken (one for an older read is not).
    pub fn take(&mut self, generation: u64, page: Page) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        if page.skip == 0 {
            // The selected commit stays selected, if it is still there.
            let selected = self.selected_commit().map(|c| c.id);
            self.commits = page.commits;
            self.selected = match selected {
                Some(id) => self.commits.iter().position(|c| c.id == id).or(Some(0)),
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

    /// A read that failed: tried again on the next status run.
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
        assert_eq!(list.selected(), Some(4), "kept to the end");
        assert!(list.prepare_view(2), "the end shows");
        assert_eq!(list.scroll(), 3);
        list.page(-1);
        assert_eq!(list.selected(), Some(2));

        // A new read keeps the commit selected where it went.
        list.take(0, page(0, &[9, 1, 2, 3], false));
        assert_eq!(list.selected_commit(), Some(&commit(3)));
        list.take(0, page(0, &[8], false));
        assert_eq!(list.selected(), Some(0), "gone: the first");
    }
}
