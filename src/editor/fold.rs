//! Folding: a region's first line stays with `⋯`, the rest is hidden. Regions
//! come from the server, else brackets, else indentation.

use super::{BRACKET_SCAN_LINES, Editor, Position, closer_of};

impl Editor {
    /// The edits made since last asked, each with whether it began at its
    /// line's start, for what the app keeps by line (diagnostics). `None`:
    /// the buffer was replaced.
    pub fn take_followed_edits(&mut self) -> Option<Vec<(crate::buffer::Edit, bool)>> {
        self.sync_folds();
        self.followed.replace(Vec::new())
    }

    /// Like [`Self::take_followed_edits`], for other groups' views of it
    /// (none after a replacement: those keep their place, within the text).
    pub fn take_view_edits(&mut self) -> Vec<(crate::buffer::Edit, bool)> {
        self.sync_folds();
        std::mem::take(&mut self.followed_views)
    }

    /// Updates folds for edits since: folds below move, folds an edit reaches
    /// open. (Snippet stops follow the same edits.)
    pub(super) fn sync_folds(&mut self) {
        let Some(edits) = self.buffer.take_edits() else {
            self.followed = None;
            self.followed_views.clear();
            self.folds.clear();
            self.snippet = None;
            self.follow_lens_edits(None);
            self.follow_bookmark_edits(None);
            self.follow_breakpoint_edits(None);
            self.follow_semantic_edits(None);
            return;
        };
        self.follow_edits(&edits);
        {
            let starts: Vec<bool> = edits
                .iter()
                .map(|edit| self.starts_line(edit.line, edit.at))
                .collect();
            if let Some(followed) = &mut self.followed {
                followed.extend(edits.iter().copied().zip(starts.iter().copied()));
            }
            self.followed_views
                .extend(edits.iter().copied().zip(starts));
        }
        self.follow_lens_edits(Some(&edits));
        self.follow_bookmark_edits(Some(&edits));
        self.follow_breakpoint_edits(Some(&edits));
        self.follow_semantic_edits(Some(&edits));
        if self.folds.is_empty() {
            return;
        }
        for edit in edits {
            let delta = edit.added_lines as isize - edit.removed_lines as isize;
            self.folds.retain_mut(|(start, end)| {
                if edit.line + edit.removed_lines < *start {
                    *start = start.saturating_add_signed(delta);
                    *end = end.saturating_add_signed(delta);
                    true
                } else {
                    edit.line > *end
                        || (edit.line == *start && edit.removed_lines == 0 && edit.added_lines == 0)
                }
            });
        }
        let last = self.last_line();
        self.folds
            .retain(|&(start, end)| start < end && end <= last);
    }

    /// Revision of the server's folding ranges.
    pub fn fold_ranges_revision(&self) -> Option<u64> {
        self.fold_ranges.as_ref().map(|(revision, _)| *revision)
    }

    /// Whether `line` starts a folded region.
    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.iter().any(|&(start, _)| start == line)
    }

    /// The outermost fold hiding `line`.
    fn hiding(&self, line: usize) -> Option<(usize, usize)> {
        self.folds
            .iter()
            .filter(|&&(start, end)| start < line && line <= end)
            .min_by_key(|&&(start, _)| start)
            .copied()
    }

    pub fn is_hidden(&self, line: usize) -> bool {
        self.hiding(line).is_some()
    }

    /// `line`, or its fold's first line if hidden.
    pub fn shown_line(&self, line: usize) -> usize {
        self.hiding(line).map_or(line, |(start, _)| start)
    }

    /// First visible line after `line`.
    pub fn next_shown(&self, line: usize) -> Option<usize> {
        let mut next = line + 1;
        while next <= self.last_line() {
            match self.hiding(next) {
                Some((_, end)) => next = end + 1,
                None => return Some(next),
            }
        }
        None
    }

    /// First visible line before `line`.
    pub fn prev_shown(&self, line: usize) -> Option<usize> {
        let prev = line.checked_sub(1)?;
        Some(self.shown_line(prev))
    }

    /// `line` moved `delta` visible lines, clamped.
    pub(super) fn step_shown(&self, line: usize, delta: isize) -> usize {
        // From the text's end if past it: lines deleted since the last draw.
        let mut line = self.shown_line(line.min(self.last_line()));
        for _ in 0..delta.unsigned_abs() {
            let next = if delta < 0 {
                self.prev_shown(line)
            } else {
                self.next_shown(line)
            };
            match next {
                Some(next) => line = next,
                None => break,
            }
        }
        line
    }

    /// Line on view `row` (the last line past the end).
    pub fn line_at_row(&self, row: usize) -> usize {
        self.step_shown(self.scroll_line, row as isize)
    }

    /// Line on view `row`, if any (not on a code lens's row).
    pub fn line_on_row(&self, row: usize) -> Option<usize> {
        self.view_rows()
            .get(row)
            .filter(|r| !r.lens)
            .map(|r| r.line)
    }

    /// First view row of `line`'s text, if visible.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        self.view_rows()
            .iter()
            .position(|r| r.line == line && !r.lens)
    }

    /// Last view row of `line`, if visible.
    pub fn last_row_of(&self, line: usize) -> Option<usize> {
        self.view_rows().iter().rposition(|r| r.line == line)
    }

    /// Visible lines from the top, at most `rows`.
    pub fn shown_lines(&self, rows: usize) -> Vec<usize> {
        let mut lines = Vec::with_capacity(rows);
        let mut at = Some(self.shown_scroll_line());
        while let Some(line) = at
            && lines.len() < rows
        {
            lines.push(line);
            at = self.next_shown(line);
        }
        lines
    }

    /// Opens folds hiding `line`.
    pub fn reveal_line(&mut self, line: usize) {
        self.folds
            .retain(|&(start, end)| !(start < line && line <= end));
    }

    /// Sets the server's folding ranges for `revision`.
    pub fn set_fold_ranges(&mut self, revision: u64, ranges: Vec<(usize, usize)>) {
        self.fold_ranges = Some((revision, ranges));
    }

    /// Last line of the region starting at `line`: server, else brackets, else
    /// indentation.
    pub fn fold_range(&self, line: usize) -> Option<usize> {
        if let Some((revision, ranges)) = &self.fold_ranges
            && *revision == self.buffer.revision()
            && !ranges.is_empty()
        {
            return ranges
                .iter()
                .filter(|&&(start, end)| start == line && end > start)
                .map(|&(_, end)| end)
                .max();
        }
        self.bracket_range(line).or_else(|| self.indent_range(line))
    }

    /// If the line's last opening bracket closes below: up to the line before
    /// the closing one.
    fn bracket_range(&self, line: usize) -> Option<usize> {
        let chars: Vec<char> = self.buffer.line_chars(line).collect();
        let mut closed = 0usize;
        for col in (0..chars.len()).rev() {
            let c = chars[col];
            if c.is_whitespace() || !self.is_code_bracket(line, col) {
                continue;
            }
            if super::opener_of(c).is_some() {
                closed += 1;
            } else if closer_of(c).is_some() {
                if closed > 0 {
                    closed -= 1;
                    continue;
                }
                let close = self.partner(Position { line, col }, c)?;
                if close.line > line + BRACKET_SCAN_LINES {
                    return None;
                }
                let end = close.line.checked_sub(1)?;
                return (end > line).then_some(end);
            }
        }
        None
    }

    /// The following deeper-indented lines, including inner blank ones.
    fn indent_range(&self, line: usize) -> Option<usize> {
        let indent = |l: usize| -> Option<usize> {
            let chars: Vec<char> = self.buffer.line_chars(l).collect();
            let first = chars.iter().position(|c| !c.is_whitespace())?;
            Some(crate::text::vcol_of(chars.into_iter(), first))
        };
        let base = indent(line)?;
        let mut end = line;
        for l in line + 1..=self.last_line() {
            match indent(l) {
                None => {}
                Some(i) if i > base => end = l,
                Some(_) => break,
            }
        }
        (end > line).then_some(end)
    }

    /// Innermost open region at (or starting on) the cursor line.
    fn region_at_cursor(&self) -> Option<(usize, usize)> {
        let line = self.cursor.line;
        let first = line.saturating_sub(BRACKET_SCAN_LINES);
        (first..=line).rev().find_map(|start| {
            let end = self.fold_range(start)?;
            (line <= end && !self.is_folded(start) && !self.is_hidden(start))
                .then_some((start, end))
        })
    }

    /// Ctrl+Shift+[: folds the innermost open region; cursor to its first line.
    pub fn fold(&mut self) -> bool {
        self.sync_folds();
        let Some((start, end)) = self.region_at_cursor() else {
            return false;
        };
        self.add_fold(start, end);
        true
    }

    fn add_fold(&mut self, start: usize, end: usize) {
        self.folds.push((start, end));
        self.folds.sort_unstable();
        if self.is_hidden(self.cursor.line) {
            let line = self.shown_line(self.cursor.line);
            self.cursor.line = line;
            let col = self.cursor.col.min(self.current_line_len());
            self.set_col(col);
        }
        if let Some(anchor) = &mut self.anchor
            && self
                .folds
                .iter()
                .any(|&(s, e)| s < anchor.line && anchor.line <= e)
        {
            self.anchor = None;
        }
        self.follow_cursor = true;
    }

    /// Ctrl+Shift+]: unfolds at the cursor line.
    pub fn unfold(&mut self) -> bool {
        self.sync_folds();
        let line = self.cursor.line;
        let before = self.folds.len();
        self.folds.retain(|&(start, _)| start != line);
        before != self.folds.len()
    }

    /// Ctrl+K Ctrl+L.
    pub fn toggle_fold(&mut self) -> bool {
        self.unfold() || self.fold()
    }

    /// Toggles the region at `line` (chevron click).
    pub fn toggle_fold_at(&mut self, line: usize) -> bool {
        self.sync_folds();
        if self.is_folded(line) {
            self.folds.retain(|&(start, _)| start != line);
            return true;
        }
        match self.fold_range(line) {
            Some(end) => {
                self.add_fold(line, end);
                true
            }
            None => false,
        }
    }

    /// Ctrl+K Ctrl+0: folds all regions, nested too.
    pub fn fold_all(&mut self) {
        self.sync_folds();
        if self.buffer.is_large() {
            return;
        }
        self.folds = (0..=self.last_line())
            .filter_map(|line| Some((line, self.fold_range(line)?)))
            .collect();
        let line = self.shown_line(self.cursor.line);
        if line != self.cursor.line {
            self.cursor.line = line;
            self.set_col(0);
        }
        self.anchor = None;
        self.follow_cursor = true;
    }

    /// Ctrl+K Ctrl+J.
    pub fn unfold_all(&mut self) {
        self.folds.clear();
        self.follow_cursor = true;
    }
}

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, editor::Editor};

    fn editor(text: &str) -> Editor {
        let mut ed = Editor::new(Buffer::from_str(text));
        ed.prepare_view(40, 10);
        ed
    }

    const CODE: &str = "fn a() {\n    if x {\n        y();\n    }\n}\n\nfn b() {\n    z();\n}\n";

    #[test]
    fn regions_come_from_brackets_then_indentation() {
        let ed = editor(CODE);
        // Up to the line before the closing bracket.
        assert_eq!(ed.fold_range(0), Some(3));
        assert_eq!(ed.fold_range(1), Some(2));
        assert_eq!(ed.fold_range(2), None);
        assert_eq!(ed.fold_range(6), Some(7));
        let ed = editor("def f():\n    x = 1\n\n    return x\ny = 2\n");
        assert_eq!(ed.fold_range(0), Some(3));
        assert_eq!(ed.fold_range(1), None);
        // Server ranges, while current.
        let mut ed = editor(CODE);
        let revision = ed.buffer.revision();
        ed.set_fold_ranges(revision, vec![(0, 4)]);
        assert_eq!(ed.fold_range(0), Some(4));
        assert_eq!(ed.fold_range(1), None);
    }

    #[test]
    fn folds_hide_lines_from_moves_and_the_view() {
        let mut ed = editor(CODE);
        ed.go_to(2, 4);
        assert!(ed.fold());
        // Innermost region; cursor to its first line.
        assert_eq!(ed.folds, [(1, 2)]);
        assert_eq!(ed.cursor().line, 1);
        ed.go_to(0, 0);
        assert!(ed.fold());
        assert_eq!(ed.folds, [(0, 3), (1, 2)]);
        ed.prepare_view(40, 10);
        assert_eq!(ed.shown_lines(4), [0, 4, 5, 6]);
        assert_eq!(ed.row_of(5), Some(2));
        assert_eq!(ed.row_of(2), None);
        assert_eq!(ed.line_at_row(1), 4);
        ed.move_down();
        assert_eq!(ed.cursor().line, 4);
        ed.move_up();
        assert_eq!(ed.cursor().line, 0);
        ed.move_end();
        ed.move_right();
        assert_eq!(ed.cursor().line, 4, "right off a folded line skips it");
        ed.move_home();
        ed.move_left();
        assert_eq!(ed.cursor().line, 0);

        // Unfolding the outer keeps the inner folded.
        assert!(ed.unfold());
        assert_eq!(ed.folds, [(1, 2)]);
        // Going to a hidden line unfolds.
        ed.go_to(2, 0);
        ed.prepare_view(40, 10);
        assert!(ed.folds.is_empty());

        ed.fold_all();
        assert_eq!(ed.folds, [(0, 3), (1, 2), (6, 7)]);
        assert_eq!(ed.cursor().line, 0);
        ed.unfold_all();
        assert!(ed.folds.is_empty());
    }

    #[test]
    fn folds_move_with_edits_above_and_open_on_edits_inside() {
        let mut ed = editor(CODE);
        assert!(ed.toggle_fold_at(6));
        // A line added above moves the fold.
        ed.go_to(4, 1);
        ed.insert_newline();
        ed.sync_folds();
        assert_eq!(ed.folds, [(7, 8)]);
        // Typing on its first line keeps it.
        ed.go_to(7, 0);
        ed.insert_char('x');
        ed.sync_folds();
        assert_eq!(ed.folds, [(7, 8)]);
        // Joining a line into it unfolds.
        ed.go_to(7, 0);
        ed.backspace();
        ed.backspace();
        ed.sync_folds();
        assert!(ed.folds.is_empty());
    }
}
