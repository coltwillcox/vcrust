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

    /// Changes touching the selection's lines, else the one at the cursor line.
    pub fn selected_hunks(&self) -> Vec<crate::diff::Hunk> {
        let (first, last) = match self.selection() {
            Some((start, end)) => (start.line, end.line),
            None => (self.cursor.line, self.cursor.line),
        };
        let lines = self.buffer.len_lines();
        self.change_hunks()
            .into_iter()
            .filter(|hunk| {
                if hunk.new.is_empty() {
                    (first..=last).contains(&hunk.new.start.min(lines - 1))
                } else {
                    hunk.new.start <= last && hunk.new.end > first
                }
            })
            .collect()
    }

    /// The git base with `hunks` applied: the index after staging them. `None`
    /// without a base.
    pub fn base_with(&self, hunks: &[crate::diff::Hunk]) -> Option<String> {
        let base = self.git_base.as_ref()?;
        let current = self.buffer.contents();
        // Lines with their breaks, as the diff counts them.
        let old: Vec<&str> = base.split_inclusive('\n').collect();
        let new: Vec<&str> = current.split_inclusive('\n').collect();
        let mut hunks = hunks.to_vec();
        hunks.sort_by_key(|hunk| hunk.old.start);
        let mut text = String::with_capacity(base.len());
        let mut at = 0;
        for hunk in &hunks {
            text.extend(old[at..hunk.old.start].iter().copied());
            text.extend(new[hunk.new.clone()].iter().copied());
            at = hunk.old.end;
        }
        text.extend(old[at..].iter().copied());
        Some(text)
    }

    /// Reverts `hunks` to the git base as one undo step.
    pub fn revert_hunks(&mut self, hunks: &[crate::diff::Hunk]) {
        let Some(base) = self.git_base.clone() else {
            return;
        };
        let old: Vec<&str> = base.split_inclusive('\n').collect();
        let line_start = |line: usize| {
            if line < self.buffer.len_lines() {
                self.buffer.char_idx(line, 0)
            } else {
                self.buffer.len_chars()
            }
        };
        let edits = hunks
            .iter()
            .map(|hunk| {
                let range = line_start(hunk.new.start)..line_start(hunk.new.end);
                (range, old[hunk.old.clone()].concat())
            })
            .collect();
        self.replace_ranges(edits);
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

    /// Per-line git markers, recomputed after edits.
    pub fn line_markers(&mut self) -> &[Option<LineMarker>] {
        let Some(base) = self.git_base.as_ref().filter(|_| !self.buffer.is_large()) else {
            return &[];
        };
        let revision = self.buffer.revision();
        if self.markers_revision != Some(revision) {
            self.markers =
                git::line_markers(base, &self.buffer.contents(), self.buffer.len_lines());
            self.markers_revision = Some(revision);
        }
        &self.markers
    }
}
