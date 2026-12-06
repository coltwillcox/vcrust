//! The Source Control Graph's commits: the history read a page at a time,
//! read again from the start when `HEAD` or a branch or tag moves.

use crate::{
    git::{Commit, Git, Page},
    graph::{self, Row},
};

/// Commits read at a time.
pub const PAGE: usize = 100;

#[derive(Default)]
pub struct GraphList {
    pub commits: Vec<Commit>,
    /// Each commit's row of the graph.
    pub rows: Vec<Row>,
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
        self.generation += 1;
        self.loading = true;
        git.history(self.generation, 0, PAGE);
    }

    /// A page read; whether it was taken (one for an older read is not).
    pub fn take(&mut self, generation: u64, page: Page) -> bool {
        if generation != self.generation {
            return false;
        }
        self.loading = false;
        if page.skip == 0 {
            self.commits = page.commits;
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
}
