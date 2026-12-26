//! The git base: change hunks, the gutter's markers, and reverting or
//! stepping through changes.

use super::Editor;
use crate::{
    git::{self, LineMarker},
    text,
};

impl Editor {
    /// Sets the gutter's comparison base (`None`: no markers).
    pub fn set_git_base(&mut self, base: Option<String>) {
        if self.git_base != base {
            self.git_base = base;
            self.markers_revision = None;
            self.live_diff = None;
            self.markers_followed = None;
        }
    }

    /// The gutter's comparison base: the index content.
    pub fn git_base(&self) -> Option<&str> {
        self.git_base.as_deref()
    }

    /// Changes vs. the git base.
    pub fn change_hunks(&self) -> Vec<crate::diff::Hunk> {
        match &self.git_base {
            Some(base) if !self.buffer.is_large() => {
                crate::diff::hunks(base, &self.buffer.contents())
            }
            _ => Vec::new(),
        }
    }

    /// The lines Stage / Revert Selected Ranges take: the selection's (one
    /// ending at a line's start leaves that line out), and whether it is
    /// only the cursor's line, whose changes go whole.
    pub fn change_lines(&self) -> (usize, usize, bool) {
        match self.selection() {
            Some((start, end)) if end.col == 0 && end.line > start.line => {
                (start.line, end.line - 1, false)
            }
            Some((start, end)) => (start.line, end.line, false),
            None => (self.cursor.line, self.cursor.line, true),
        }
    }

    /// Which lines of the changes the selection takes (see
    /// [`crate::diff::chosen_by_lines`]).
    pub fn chosen_changes(
        &self,
    ) -> impl Fn(&crate::diff::Hunk, crate::diff::Which, usize) -> bool + use<> {
        let (first, last, whole) = self.change_lines();
        crate::diff::chosen_by_lines(first, last, whole, self.buffer.len_lines())
    }

    /// The git base with the `chosen` lines of the changes made: the index
    /// after staging them. `None` without a base.
    pub fn base_with_chosen(
        &self,
        chosen: impl Fn(&crate::diff::Hunk, crate::diff::Which, usize) -> bool,
    ) -> Option<String> {
        let base = self.git_base.as_ref()?;
        let current = self.buffer.contents();
        let hunks = crate::diff::hunks(base, &current);
        Some(crate::diff::mix(base, &current, &hunks, chosen, true))
    }

    /// Takes the `chosen` lines of the changes back to the git base, as one
    /// undo step. Returns whether there were any.
    pub fn revert_chosen(
        &mut self,
        chosen: impl Fn(&crate::diff::Hunk, crate::diff::Which, usize) -> bool,
    ) -> bool {
        let Some(base) = self.git_base.clone() else {
            return false;
        };
        let current = self.buffer.contents();
        let old = crate::diff::split_lines(&base);
        let new = crate::diff::split_lines(&current);
        let line_start = |line: usize| {
            if line < self.buffer.len_lines() {
                self.buffer.char_idx(line, 0)
            } else {
                self.buffer.len_chars()
            }
        };
        let any = |hunk: &crate::diff::Hunk| {
            hunk.old
                .clone()
                .any(|l| chosen(hunk, crate::diff::Which::Old, l))
                || hunk
                    .new
                    .clone()
                    .any(|l| chosen(hunk, crate::diff::Which::New, l))
        };
        let edits: Vec<_> = crate::diff::hunks(&base, &current)
            .iter()
            .filter(|hunk| any(hunk))
            .map(|hunk| {
                let range = line_start(hunk.new.start)..line_start(hunk.new.end);
                let mut text = String::new();
                crate::diff::mix_hunk(&mut text, &old, &new, hunk, &chosen, false);
                (range, text)
            })
            .collect();
        if edits.is_empty() {
            return false;
        }
        self.replace_ranges(edits);
        true
    }

    /// Alt+F5 (`forward: false` for previous): cursor to the next change,
    /// wrapping. Returns its index and the total.
    pub fn go_to_change(&mut self, forward: bool) -> Option<(usize, usize)> {
        let hunks = self.change_hunks();
        if hunks.is_empty() {
            return None;
        }
        let here = self.cursor.line;
        let lines = self.buffer.len_lines();
        let index = if forward {
            hunks
                .iter()
                .position(|h| h.line().min(lines - 1) > here)
                .unwrap_or(0)
        } else {
            hunks
                .iter()
                .rposition(|h| h.line().min(lines - 1) < here && !h.touches(here, lines))
                .unwrap_or(hunks.len() - 1)
        };
        self.go_to(hunks[index].line().min(lines - 1), 0);
        Some((index, hunks.len()))
    }

    /// Click at `line` (a diff row), `cell` columns in.
    pub fn click_line(&mut self, line: usize, cell: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor.line = line.min(self.last_line());
        let col = text::col_at_vcol(
            self.buffer.line_chars(self.cursor.line),
            self.scroll_vcol + cell,
        );
        self.set_col(col);
    }

    /// A marked line's position in the git base (see [`git::base_line`]).
    pub fn git_base_line(&self, line: usize) -> Option<usize> {
        let base = self.git_base.as_ref()?;
        git::base_line(base, &self.buffer.contents(), line, self.buffer.len_lines())
    }

    /// An unchanged line's position in the git base; `None` if changed.
    pub fn git_unchanged_line(&self, line: usize) -> Option<usize> {
        let base = self.git_base.as_ref()?;
        git::unchanged_line(base, &self.buffer.contents(), line)
    }

    /// Per-line git markers, recomputed after edits. A big file's are
    /// followed from the last ones, diffing only around the edit, and
    /// diffed whole once edits pause ([`Editor::markers_wait`]): either is
    /// right, but repeated lines may pair otherwise in a whole diff, as the
    /// diff view shows it.
    pub fn line_markers(&mut self) -> &[Option<LineMarker>] {
        let Some(base) = self.git_base.as_ref().filter(|_| !self.buffer.is_large()) else {
            return &[];
        };
        let revision = self.buffer.revision();
        if self.markers_revision != Some(revision) {
            let lines = self.buffer.len_lines();
            self.markers = match &mut self.live_diff {
                Some(live) if lines >= LIVE_DIFF_LINES => {
                    live.update(base, self.buffer.rope());
                    self.markers_followed = Some(std::time::Instant::now());
                    git::markers_of(live.hunks(), lines)
                }
                _ if lines >= LIVE_DIFF_LINES => {
                    let live = crate::diff::LiveDiff::new(base, self.buffer.rope());
                    let markers = git::markers_of(live.hunks(), lines);
                    self.live_diff = Some(live);
                    markers
                }
                _ => {
                    self.live_diff = None;
                    git::line_markers(base, &self.buffer.contents(), lines)
                }
            };
            self.markers_revision = Some(revision);
        }
        &self.markers
    }

    /// Whether a tab not shown has drawing work to do ahead of being shown:
    /// gutter markers or merge conflicts not found for this text.
    pub fn prepare_pending(&self) -> bool {
        if self.buffer.is_large() {
            return false;
        }
        let revision = self.buffer.revision();
        let markers = self.git_base.is_some() && self.markers_revision != Some(revision);
        let conflicts = self
            .conflicts_cache
            .borrow()
            .as_ref()
            .is_none_or(|(at, _)| *at != revision);
        markers || conflicts
    }

    /// Finds what [`Editor::prepare_pending`] lacks, as the first frame
    /// would (a big file's markers, a whole diff: 30 ms at 100,000 lines).
    pub fn prepare(&mut self) {
        self.line_markers();
        self.conflicts();
    }

    /// Time until the followed markers are diffed whole; `None` if they are.
    pub fn markers_wait(&self) -> Option<std::time::Duration> {
        let followed = self.markers_followed?;
        Some(MARKERS_SETTLE.saturating_sub(followed.elapsed()))
    }

    /// Edits paused: the markers diffed whole, as the diff view has them.
    pub fn settle_markers(&mut self) {
        self.markers_followed = None;
        self.live_diff = None;
        self.markers_revision = None;
        self.line_markers();
    }
}

/// Lines from which the gutter's diff follows edits rather than being done
/// whole after each (about 2 ms a whole diff here, 20 at 100,000).
const LIVE_DIFF_LINES: usize = 10_000;

/// The pause in edits after which followed markers are diffed whole.
const MARKERS_SETTLE: std::time::Duration = std::time::Duration::from_millis(500);
