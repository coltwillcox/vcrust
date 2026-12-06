//! Folding, as VS Code's: a region's first line stays, with `⋯` after it,
//! and the lines below it up to the region's end are hidden. Regions come
//! from the language server when it gives them, otherwise from the
//! brackets the grammar finds in code, otherwise from the indentation.

use super::{BRACKET_SCAN_LINES, Editor, Position, closer_of};

impl Editor {
    /// Brings the folds up to the edits made since: a fold below an edit
    /// moves with its lines, one an edit reaches into opens. (A snippet's
    /// tab stops follow the same edits.)
    pub(super) fn sync_folds(&mut self) {
        let Some(edits) = self.buffer.take_edits() else {
            self.folds.clear();
            self.snippet = None;
            return;
        };
        self.follow_edits(&edits);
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

    /// The revision the language server's folding ranges are of.
    pub fn fold_ranges_revision(&self) -> Option<u64> {
        self.fold_ranges.as_ref().map(|(revision, _)| *revision)
    }

    /// Whether `line` is the first line of a folded region.
    pub fn is_folded(&self, line: usize) -> bool {
        self.folds.iter().any(|&(start, _)| start == line)
    }

    /// The outermost fold hiding `line`, if any.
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

    /// `line`, or the line its fold shows when it is hidden.
    pub fn shown_line(&self, line: usize) -> usize {
        self.hiding(line).map_or(line, |(start, _)| start)
    }

    /// The first line shown after `line`.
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

    /// The first line shown before `line`.
    pub fn prev_shown(&self, line: usize) -> Option<usize> {
        let prev = line.checked_sub(1)?;
        Some(self.shown_line(prev))
    }

    /// `line` moved by `delta` shown lines, stopping at the ends.
    pub(super) fn step_shown(&self, line: usize, delta: isize) -> usize {
        let mut line = self.shown_line(line);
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

    /// The line shown on `row` of the view (the last line below the end).
    pub fn line_at_row(&self, row: usize) -> usize {
        self.step_shown(self.scroll_line, row as isize)
    }

    /// The line shown on `row` of the view, if any is.
    pub fn line_on_row(&self, row: usize) -> Option<usize> {
        self.shown_lines(row + 1).get(row).copied()
    }

    /// The row of the view `line` is shown on, if it is.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        if line < self.scroll_line || self.is_hidden(line) {
            return None;
        }
        let mut at = self.scroll_line;
        for row in 0..self.viewport_height {
            if at == line {
                return Some(row);
            }
            at = self.next_shown(at)?;
        }
        None
    }

    /// The lines shown from the top of the view, `rows` of them at most.
    pub fn shown_lines(&self, rows: usize) -> Vec<usize> {
        let mut lines = Vec::with_capacity(rows);
        let mut at = Some(self.scroll_line);
        while let Some(line) = at
            && lines.len() < rows
        {
            lines.push(line);
            at = self.next_shown(line);
        }
        lines
    }

    /// Opens the folds hiding `line`.
    pub fn reveal_line(&mut self, line: usize) {
        self.folds
            .retain(|&(start, end)| !(start < line && line <= end));
    }

    /// The language server's folding ranges, for the buffer at `revision`.
    pub fn set_fold_ranges(&mut self, revision: u64, ranges: Vec<(usize, usize)>) {
        self.fold_ranges = Some((revision, ranges));
    }

    /// The region starting at `line`, as its last line: the server's,
    /// else the brackets', else the indentation's.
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

    /// From a line whose last opening bracket closes lines below: up to
    /// the line before the closing one, which stays to be seen.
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

    /// From a line, the lines after it indented deeper, blank ones within
    /// them included.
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

    /// The innermost region the cursor is in (or starts) that is open.
    fn region_at_cursor(&self) -> Option<(usize, usize)> {
        let line = self.cursor.line;
        let first = line.saturating_sub(BRACKET_SCAN_LINES);
        (first..=line).rev().find_map(|start| {
            let end = self.fold_range(start)?;
            (line <= end && !self.is_folded(start) && !self.is_hidden(start))
                .then_some((start, end))
        })
    }

    /// Fold (Ctrl+Shift+[): the innermost open region at the cursor; the
    /// cursor goes to its first line.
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

    /// Unfold (Ctrl+Shift+]): the fold on the cursor's line.
    pub fn unfold(&mut self) -> bool {
        self.sync_folds();
        let line = self.cursor.line;
        let before = self.folds.len();
        self.folds.retain(|&(start, _)| start != line);
        before != self.folds.len()
    }

    /// Toggle Fold (Ctrl+K Ctrl+L).
    pub fn toggle_fold(&mut self) -> bool {
        self.unfold() || self.fold()
    }

    /// Folds or unfolds the region starting at `line` (a chevron's click).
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

    /// Fold All (Ctrl+K Ctrl+0): every region, nested ones too.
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

    /// Unfold All (Ctrl+K Ctrl+J).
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
        // To the line before the closing bracket, which stays.
        assert_eq!(ed.fold_range(0), Some(3));
        assert_eq!(ed.fold_range(1), Some(2));
        assert_eq!(ed.fold_range(2), None);
        assert_eq!(ed.fold_range(6), Some(7));
        let ed = editor("def f():\n    x = 1\n\n    return x\ny = 2\n");
        assert_eq!(ed.fold_range(0), Some(3));
        assert_eq!(ed.fold_range(1), None);
        // The server's ranges, while they are of the text.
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
        // The innermost region: the cursor goes to its first line.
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

        // Unfolding the outer one leaves the inner folded.
        assert!(ed.unfold());
        assert_eq!(ed.folds, [(1, 2)]);
        // Going to a hidden line opens its fold.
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
        // A line added above moves the fold down.
        ed.go_to(4, 1);
        ed.insert_newline();
        ed.sync_folds();
        assert_eq!(ed.folds, [(7, 8)]);
        // Typing on its first line keeps it.
        ed.go_to(7, 0);
        ed.insert_char('x');
        ed.sync_folds();
        assert_eq!(ed.folds, [(7, 8)]);
        // A line joined into it opens it.
        ed.go_to(7, 0);
        ed.backspace();
        ed.backspace();
        ed.sync_folds();
        assert!(ed.folds.is_empty());
    }
}
