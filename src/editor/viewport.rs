//! Scrolling and the view state kept across restarts.

use super::{Editor, Position, ViewState, WHEEL_LINES};
use crate::text;

impl Editor {
    pub fn scroll_line(&self) -> usize {
        self.scroll_line
    }

    pub fn scroll_vcol(&self) -> usize {
        self.scroll_vcol
    }

    pub fn view_state(&self) -> ViewState {
        ViewState {
            cursor: self.cursor,
            anchor: self.anchor,
            scroll_line: self.scroll_line,
            scroll_vcol: self.scroll_vcol,
        }
    }

    /// Whether the next render follows (and centers) the cursor, carried while
    /// another group draws the document.
    pub fn follow_flags(&self) -> (bool, bool) {
        (self.follow_cursor, self.center_cursor)
    }

    pub fn set_follow_flags(&mut self, (follow, center): (bool, bool)) {
        self.follow_cursor = follow;
        self.center_cursor = center;
    }

    /// Restores cursor, selection and view.
    pub fn restore_view(&mut self, state: ViewState) {
        let clamp = |p: Position, ed: &Self| {
            let line = p.line.min(ed.last_line());
            Position {
                line,
                col: p.col.min(ed.buffer.line_len(line)),
            }
        };
        self.carets.clear();
        self.cursor = clamp(state.cursor, self);
        self.anchor = state.anchor.map(|a| clamp(a, self));
        self.desired_vcol = self.cursor_vcol();
        self.scroll_line = state.scroll_line.min(self.last_line());
        self.scroll_row = 0;
        self.scroll_vcol = state.scroll_vcol;
        self.follow_cursor = false;
    }

    /// Text area height.
    pub fn viewport_height(&self) -> usize {
        self.viewport_height
    }

    /// Scrolls `line` to the top without moving the cursor.
    pub fn scroll_to(&mut self, line: usize) {
        self.scroll_line = self.shown_line(line.min(self.last_line()));
        self.scroll_row = 0;
    }

    /// Scrolls `columns` sideways without moving the cursor, limited by
    /// `widest` (else the editor's own widest line). No-op when wrapped.
    pub fn scroll_sideways(&mut self, columns: isize, widest: Option<usize>) {
        if self.wrap {
            return;
        }
        let widest = widest.unwrap_or_else(|| {
            self.view_rows
                .iter()
                .map(|r| self.line_width(r.line))
                .max()
                .unwrap_or(0)
        });
        self.scroll_vcol =
            text::scroll_sideways(self.scroll_vcol, columns, widest, self.viewport_width);
    }

    /// Line width in columns.
    pub fn line_width(&self, line: usize) -> usize {
        text::vcol_of(self.buffer.line_chars(line), self.buffer.line_len(line))
    }

    /// Scrolls `delta` wheel steps without moving the cursor.
    pub fn scroll_wheel(&mut self, delta: isize) {
        self.sync_folds();
        let top = (self.scroll_line, self.scroll_row);
        // `editor.mouseWheelScrollSensitivity` times three lines, at least one.
        let hundredths = crate::settings::current().wheel_sensitivity;
        let lines = ((WHEEL_LINES as u64 * hundredths + 50) / 100).max(1) as isize;
        (self.scroll_line, self.scroll_row) = self.step_rows(top, delta * lines);
    }

    /// Called with the text area size; scrolls to the cursor if it moved.
    pub fn prepare_view(&mut self, width: usize, height: usize) {
        self.viewport_width = width.max(1);
        self.viewport_height = height.max(1);
        // Open any fold the cursor entered.
        self.sync_folds();
        self.reveal_line(self.cursor.line);
        self.scroll_line = self.shown_line(self.scroll_line.min(self.last_line()));
        self.scroll_row = self.scroll_row.min(self.pieces(self.scroll_line).len() - 1);
        if self.wrap {
            self.scroll_vcol = 0;
        }
        let center = std::mem::take(&mut self.center_cursor);
        if std::mem::take(&mut self.follow_cursor) {
            self.follow(center);
        }
        if !crate::settings::current().scroll_beyond_last_line {
            let top = (self.scroll_line, self.scroll_row);
            (self.scroll_line, self.scroll_row) = top.min(self.last_top());
        }
        self.lay_out();
    }

    /// The top row that shows the last row at the bottom.
    fn last_top(&self) -> (usize, usize) {
        let line = self.shown_line(self.last_line());
        let end = (line, self.pieces(line).len() - 1);
        self.step_rows(end, 1 - self.viewport_height as isize)
    }

    /// Scrolls the cursor row into view: to the nearest edge, or centered.
    fn follow(&mut self, center: bool) {
        let (w, h) = (self.viewport_width, self.viewport_height);
        let at = (
            self.cursor.line,
            self.piece_of(self.cursor.line, self.cursor.col),
        );
        // `editor.cursorSurroundingLines` kept above and below it, from keys.
        let margin = if std::mem::take(&mut self.placed_by_mouse) {
            0
        } else {
            crate::settings::current()
                .cursor_surrounding_lines
                .min(h.saturating_sub(1) / 2)
        };
        let row = self.row_in_view(at);
        let top = if center && row.is_none() {
            self.step_rows(at, -((h / 2) as isize))
        } else if at < (self.scroll_line, self.scroll_row) || row.is_some_and(|r| r < margin) {
            self.step_rows(at, -(margin as isize))
        } else if row.is_none_or(|r| r + margin >= h) {
            self.step_rows(at, (1 + margin) as isize - h as isize)
        } else {
            (self.scroll_line, self.scroll_row)
        };
        (self.scroll_line, self.scroll_row) = top;
        if self.wrap {
            return;
        }
        let vcol = self.cursor_vcol();
        if vcol < self.scroll_vcol {
            self.scroll_vcol = vcol;
        } else if vcol >= self.scroll_vcol + w {
            self.scroll_vcol = vcol + 1 - w;
        }
    }
}
