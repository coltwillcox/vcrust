//! View rows. Each row is a whole line or, with word wrap (`editor.wordWrap`,
//! Alt+Z), a piece of it, continued at its indent and broken after spaces; a
//! line with code lenses has their row above it, holding no text. Drawing,
//! mouse and vertical moves use rows.

use super::{Editor, Position};
use crate::text;

/// Chars `start..end` of `line`, starting at visual column `vcol`, drawn at
/// view column `x`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub vcol: usize,
    /// Visual column of `end`.
    pub end_vcol: usize,
    pub x: usize,
    /// The line's last row, holding the position past its end.
    pub last: bool,
    /// The row of the line's code lenses, above its text: no position.
    pub lens: bool,
}

impl Row {
    /// Whether `col` is on this row (a break belongs to the next).
    fn holds(&self, col: usize) -> bool {
        col >= self.start && (col < self.end || self.last)
    }
}

impl Editor {
    /// Sets wrap for the next layout (diffs never wrap): at the view's edge,
    /// or at `column` if nearer.
    pub fn set_wrap(&mut self, wrap: Option<usize>) {
        let column = wrap.unwrap_or(usize::MAX).max(1);
        if self.wrap != wrap.is_some() || self.wrap_column != column {
            self.wrap = wrap.is_some();
            self.wrap_column = column;
            self.scroll_row = 0;
            self.follow_cursor = true;
        }
    }

    /// Rows as last laid out; none if the text changed since (a click in a
    /// burst of keys, before the next draw, would find lines gone).
    pub fn view_rows(&self) -> &[Row] {
        match self.view_rows_revision == self.buffer.revision() {
            true => &self.view_rows,
            false => &[],
        }
    }

    /// Rows of `line`: its code lenses' first, if it has any.
    pub(super) fn pieces(&self, line: usize) -> Vec<Row> {
        let mut rows = self.text_pieces(line);
        if self.has_lens(line) {
            let first = rows[0];
            rows.insert(
                0,
                Row {
                    end: 0,
                    end_vcol: 0,
                    vcol: 0,
                    start: 0,
                    last: false,
                    lens: true,
                    ..first
                },
            );
        }
        rows
    }

    /// Rows of `line`'s text.
    fn text_pieces(&self, line: usize) -> Vec<Row> {
        let len = self.buffer.line_len(line);
        let width = self.viewport_width.min(self.wrap_column).max(1);
        if !self.wrap {
            return vec![Row {
                line,
                start: 0,
                end: len,
                vcol: 0,
                end_vcol: usize::MAX,
                x: 0,
                last: true,
                lens: false,
            }];
        }
        let chars: Vec<char> = self.buffer.line_chars(line).collect();
        // Start of each char; `vcols[len]` is the end.
        let mut vcols = Vec::with_capacity(len + 1);
        let mut vcol = 0;
        for &c in &chars {
            vcols.push(vcol);
            vcol += text::char_width(c, vcol);
        }
        vcols.push(vcol);
        // Continuation rows indent like the line, unless that leaves under half
        // the view.
        let indent = chars
            .iter()
            .position(|c| !c.is_whitespace())
            .map_or(0, |i| vcols[i]);
        let indent = if indent * 2 > width { 0 } else { indent };
        // Item end: a char, or the cell past the line's end.
        let item_end = |i: usize| {
            if i < len {
                vcols[i + 1]
            } else {
                vcols[len] + 1
            }
        };

        let mut rows = Vec::new();
        let (mut start, mut x) = (0, 0);
        loop {
            let room = width - x;
            let mut fits = start;
            while fits <= len && item_end(fits) - vcols[start] <= room {
                fits += 1;
            }
            if fits > len {
                rows.push(Row {
                    line,
                    start,
                    end: len,
                    vcol: vcols[start],
                    end_vcol: usize::MAX,
                    x,
                    last: true,
                    lens: false,
                });
                return rows;
            }
            // At least one char per row.
            let fits = fits.max(start + 1).min(len.max(start + 1));
            // Break after the last space that follows a word.
            let word = (start..fits)
                .rev()
                .find(|&k| {
                    chars.get(k).is_some_and(|c| c.is_whitespace())
                        && chars[start..k].iter().any(|c| !c.is_whitespace())
                })
                .map(|k| k + 1);
            let end = word.unwrap_or(fits).min(len);
            if end <= start {
                // Only the end position left: its own row.
                rows.push(Row {
                    line,
                    start: len,
                    end: len,
                    vcol: vcols[len],
                    end_vcol: usize::MAX,
                    x: indent,
                    last: true,
                    lens: false,
                });
                return rows;
            }
            rows.push(Row {
                line,
                start,
                end,
                vcol: vcols[start],
                end_vcol: vcols[end],
                x,
                last: false,
                lens: false,
            });
            start = end;
            x = indent;
        }
    }

    /// Which row of `line` has `col`.
    pub(super) fn piece_of(&self, line: usize, col: usize) -> usize {
        let pieces = self.pieces(line);
        pieces
            .iter()
            .position(|row| row.holds(col))
            .unwrap_or(pieces.len() - 1)
    }

    /// `(line, row)` moved `delta` rows, skipping folds, clamped.
    pub(super) fn step_rows(&self, (line, row): (usize, usize), delta: isize) -> (usize, usize) {
        // From a top past the text's end: lines deleted since the last draw.
        let line = line.min(self.last_line());
        let (mut line, mut row) = (self.shown_line(line), row);
        let mut count = self.pieces(line).len();
        row = row.min(count - 1);
        for _ in 0..delta.unsigned_abs() {
            if delta > 0 {
                if row + 1 < count {
                    row += 1;
                } else if let Some(next) = self.next_shown(line) {
                    (line, row) = (next, 0);
                    count = self.pieces(line).len();
                } else {
                    break;
                }
            } else if row > 0 {
                row -= 1;
            } else if let Some(prev) = self.prev_shown(line) {
                count = self.pieces(prev).len();
                (line, row) = (prev, count - 1);
            } else {
                break;
            }
        }
        (line, row)
    }

    /// View row of `(line, row)`, if visible.
    pub(super) fn row_in_view(&self, target: (usize, usize)) -> Option<usize> {
        if target < (self.scroll_line, self.scroll_row) {
            return None;
        }
        let mut at = (self.scroll_line, self.scroll_row);
        for row in 0..self.viewport_height {
            if at == target {
                return Some(row);
            }
            let next = self.step_rows(at, 1);
            if next == at {
                return None;
            }
            at = next;
        }
        None
    }

    /// Lays out rows from the top.
    pub(super) fn lay_out(&mut self) {
        let mut rows = Vec::with_capacity(self.viewport_height);
        let (top, skip) = self.shown_top();
        let mut line = Some(top);
        let mut skip = skip;
        while let Some(at) = line
            && rows.len() < self.viewport_height
        {
            let pieces = self.pieces(at);
            let room = self.viewport_height - rows.len();
            rows.extend(pieces.into_iter().skip(skip).take(room));
            skip = 0;
            line = self.next_shown(at);
        }
        self.view_rows = rows;
        self.view_rows_revision = self.buffer.revision();
    }

    /// (row, column) of `line`'s visual column `vcol`, if visible.
    pub fn cell_of(&self, line: usize, vcol: usize) -> Option<(usize, usize)> {
        let (i, row) = self
            .view_rows
            .iter()
            .enumerate()
            .find(|(_, r)| r.line == line && vcol >= r.vcol && (vcol < r.end_vcol || r.last))?;
        let x = (row.x + vcol - row.vcol).checked_sub(self.scroll_vcol)?;
        (x < self.viewport_width).then_some((i, x))
    }

    /// Column of a click at `cell`; on wrapped rows, at most the last char;
    /// on a lens row, the line's start.
    pub(super) fn col_on_row(&self, row: &Row, cell: usize) -> usize {
        if row.lens {
            return 0;
        }
        let vcol = row.vcol + cell.saturating_sub(row.x) + self.scroll_vcol;
        let col = text::col_at_vcol(self.buffer.line_chars(row.line), vcol).max(row.start);
        if row.last { col } else { col.min(row.end - 1) }
    }

    /// The char at `row`, `cell`, if any.
    pub fn char_at(&self, row: usize, cell: usize) -> Option<Position> {
        let r = self.view_rows().get(row)?;
        let vcol = (r.vcol + cell + self.scroll_vcol).checked_sub(r.x)?;
        if cell < r.x || vcol >= r.end_vcol {
            return None;
        }
        let col = text::col_at_vcol(self.buffer.line_chars(r.line), vcol);
        (col < self.buffer.line_len(r.line)).then_some(Position { line: r.line, col })
    }

    /// Moves `delta` rows, keeping the screen column.
    pub(super) fn move_rows(&mut self, delta: isize) {
        let cursor = self.cursor;
        let pieces = self.pieces(cursor.line);
        let i = self.piece_of(cursor.line, cursor.col);
        let x = match self.desired_x {
            Some((x, at)) if at == cursor => x,
            _ => pieces[i].x + self.cursor_vcol() - pieces[i].vcol,
        };
        let (mut line, mut r) = self.step_rows((cursor.line, i), delta);
        // Over a lens row: on past it, or back to the text below at the top.
        if self.pieces(line)[r].lens {
            let past = self.step_rows((line, r), delta.signum());
            (line, r) = match past == (line, r) {
                true => (line, r + 1),
                false => past,
            };
        }
        let row = self.pieces(line)[r];
        self.cursor = Position {
            line,
            col: self.col_on_row(&row, x),
        };
        self.desired_x = Some((x, self.cursor));
        self.follow_cursor = true;
    }
}

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, editor::Editor};

    fn editor(text: &str, width: usize, height: usize) -> Editor {
        let mut ed = Editor::new(Buffer::from_str(text));
        ed.set_wrap(Some(usize::MAX));
        ed.prepare_view(width, height);
        ed
    }

    fn rows(ed: &Editor) -> Vec<(usize, usize, usize, usize)> {
        ed.view_rows()
            .iter()
            .map(|r| (r.line, r.start, r.end, r.x))
            .collect()
    }

    #[test]
    fn a_wrap_column_nearer_than_the_edge_wraps_there() {
        let mut ed = editor("abcdefghij\n", 40, 10);
        ed.set_wrap(Some(4));
        ed.prepare_view(40, 10);
        assert_eq!(rows(&ed)[..3], [(0, 0, 4, 0), (0, 4, 8, 0), (0, 8, 10, 0)]);
        // The edge, when nearer.
        ed.set_wrap(Some(80));
        ed.prepare_view(5, 10);
        assert_eq!(rows(&ed)[..2], [(0, 0, 5, 0), (0, 5, 10, 0)]);
    }

    #[test]
    fn long_lines_break_after_a_space_from_their_indentation() {
        let ed = editor("    one two three four\nx\n", 12, 10);
        assert_eq!(
            rows(&ed),
            [
                (0, 0, 12, 0),
                (0, 12, 18, 4),
                (0, 18, 22, 4),
                (1, 0, 1, 0),
                (2, 0, 0, 0)
            ]
        );
        // A word longer than a row is cut.
        let ed = editor("abcdefghij\n", 4, 10);
        assert_eq!(rows(&ed)[..3], [(0, 0, 4, 0), (0, 4, 8, 0), (0, 8, 10, 0)]);
        // Without wrap, a row per line.
        let mut ed = editor("    one two three four\n", 12, 10);
        ed.set_wrap(None);
        ed.prepare_view(12, 10);
        assert_eq!(rows(&ed), [(0, 0, 22, 0), (1, 0, 0, 0)]);
    }

    #[test]
    fn a_line_that_fills_the_row_leaves_the_cursor_room() {
        let ed = editor("abcd\n", 4, 10);
        assert_eq!(rows(&ed)[..2], [(0, 0, 4, 0), (0, 4, 4, 0)]);
        assert_eq!(ed.cell_of(0, 4), Some((1, 0)));
    }

    #[test]
    fn cells_and_clicks_go_by_rows() {
        let mut ed = editor("    one two three four\nx\n", 12, 10);
        // `three` starts row three, after the indent.
        assert_eq!(ed.cell_of(0, 12), Some((1, 4)));
        assert_eq!(ed.cell_of(0, 18), Some((2, 4)));
        assert_eq!(ed.char_at(2, 4).map(|p| p.col), Some(18));
        assert_eq!(ed.char_at(2, 1), None, "in the indentation");
        assert_eq!(ed.char_at(1, 11), None, "past the row's text");
        ed.click(1, 11, false);
        assert_eq!(ed.cursor().col, 17, "the row's last char");
        ed.click(2, 0, false);
        assert_eq!(ed.cursor().col, 18);
    }

    #[test]
    fn up_and_down_go_by_rows() {
        let mut ed = editor("    one two three four\nx\n", 12, 10);
        ed.go_to(0, 6);
        ed.move_down();
        assert_eq!(ed.cursor().col, 14, "the same column on screen");
        ed.move_down();
        assert_eq!(ed.cursor().col, 20);
        ed.move_down();
        assert_eq!((ed.cursor().line, ed.cursor().col), (1, 1));
        ed.move_up();
        assert_eq!(
            (ed.cursor().line, ed.cursor().col),
            (0, 20),
            "back where it was"
        );
        ed.move_up();
        ed.move_up();
        assert_eq!(ed.cursor().col, 6);
    }

    #[test]
    fn the_view_scrolls_by_rows() {
        let mut ed = editor("a b c d e f g h\n", 2, 3);
        ed.move_doc_end();
        ed.prepare_view(2, 3);
        assert!(ed.view_rows().iter().any(|r| r.line == 1), "the end shows");
        assert_eq!(ed.view_rows().len(), 3);
        ed.move_doc_start();
        ed.prepare_view(2, 3);
        assert_eq!(ed.view_rows()[0].start, 0);
        ed.scroll_wheel(1);
        ed.prepare_view(2, 3);
        assert_eq!(ed.view_rows()[0].start, 6, "three rows down");
    }
}
