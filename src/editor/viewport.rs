//! Scrolling and the view state kept across restarts.

use std::time::{Duration, Instant};

use super::{Editor, Position, ViewState, WHEEL_LINES};
use crate::text;

/// How long a smooth scroll takes, and the time between its frames.
const GLIDE: Duration = Duration::from_millis(150);
pub const GLIDE_FRAME: Duration = Duration::from_millis(30);

/// A smooth scroll: `rows` rows (negative upwards) to the top, from `start`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Glide {
    rows: isize,
    start: Instant,
}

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
        self.snap_scroll = true;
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
            self.view_rows()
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
        let hundredths = self.settings().wheel_sensitivity;
        let lines = ((WHEEL_LINES as u64 * hundredths + 50) / 100).max(1) as isize;
        (self.scroll_line, self.scroll_row) = self.step_rows(top, delta * lines);
        self.snap_scroll = true;
    }

    /// The next scroll lands at once rather than gliding.
    pub fn snap_scroll(&mut self) {
        self.snap_scroll = true;
    }

    /// The first line shown: short of `scroll_line` while gliding to it.
    pub fn shown_scroll_line(&self) -> usize {
        self.shown_top().0
    }

    /// Time to the glide's next frame, while gliding.
    pub fn glide_wait(&self) -> Option<Duration> {
        let elapsed = self.glide?.start.elapsed();
        (elapsed < GLIDE).then(|| GLIDE_FRAME.min(GLIDE - elapsed))
    }

    /// The top row shown: the glide's, eased out, else the scroll's.
    pub(super) fn shown_top(&self) -> (usize, usize) {
        let top = (self.scroll_line, self.scroll_row);
        let Some(glide) = self.glide else {
            return top;
        };
        let t = glide.start.elapsed().as_secs_f32() / GLIDE.as_secs_f32();
        if t >= 1.0 {
            return top;
        }
        let left = (glide.rows as f32 * (1.0 - t).powi(3)).round() as isize;
        self.step_rows(top, -left)
    }

    /// A glide from `shown` to the scroll, if over a row away; a screen at
    /// most, so a far jump glides its last screen.
    fn glide_from(&self, shown: (usize, usize)) -> Option<Glide> {
        let top = (self.scroll_line, self.scroll_row);
        let back: isize = if shown < top { -1 } else { 1 };
        let mut at = top;
        let mut rows = 0;
        while at != shown && rows < self.viewport_height {
            let next = self.step_rows(at, back);
            if next == at {
                break;
            }
            at = next;
            rows += 1;
        }
        (rows > 1).then(|| Glide {
            rows: -back * rows as isize,
            start: Instant::now(),
        })
    }

    /// Called with the text area size; scrolls to the cursor if it moved.
    pub fn prepare_view(&mut self, width: usize, height: usize) {
        let shown = self.shown_top();
        let before = (self.scroll_line, self.scroll_row);
        let resized = (width.max(1), height.max(1)) != (self.viewport_width, self.viewport_height);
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
        if !self.settings().scroll_beyond_last_line {
            let top = (self.scroll_line, self.scroll_row);
            (self.scroll_line, self.scroll_row) = top.min(self.last_top());
        }
        // `editor.smoothScrolling`: glide to a new top, unless the wheel or
        // a resize moved it.
        let smooth = self.settings().smooth_scrolling && !crate::ui::cassette::still();
        if std::mem::take(&mut self.snap_scroll) || resized || !smooth {
            self.glide = None;
        } else if (self.scroll_line, self.scroll_row) != before {
            self.glide = self.glide_from(shown);
        } else if self.glide_wait().is_none() {
            self.glide = None;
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
            self.settings()
                .cursor_surrounding_lines
                .min(h.saturating_sub(1) / 2)
        };
        let row = self.row_in_view(at);
        // Scrolling up to the line shows its code lenses too.
        let above = match at.1 > 0 && self.pieces(at.0)[at.1 - 1].lens {
            true => (at.0, at.1 - 1),
            false => at,
        };
        let top = if center && row.is_none() {
            self.step_rows(at, -((h / 2) as isize))
        } else if above < (self.scroll_line, self.scroll_row) || row.is_some_and(|r| r < margin) {
            self.step_rows(above, -(margin as isize))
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

#[cfg(test)]
mod tests {
    use super::GLIDE;
    use crate::{buffer::Buffer, editor::Editor};

    fn lines(n: usize) -> Editor {
        // Per-thread in tests.
        crate::settings::apply(crate::settings::Settings {
            smooth_scrolling: true,
            ..Default::default()
        });
        let text: String = (0..n).map(|i| format!("{i}\n")).collect();
        let mut ed = Editor::new(Buffer::from_str(&text));
        ed.prepare_view(20, 10);
        ed
    }

    #[test]
    fn a_page_down_glides_from_where_the_view_was() {
        let mut ed = lines(100);
        // The first only brings the cursor to the bottom edge.
        ed.page_down();
        ed.prepare_view(20, 10);
        assert!(ed.glide_wait().is_none(), "a row: no glide");
        ed.page_down();
        ed.prepare_view(20, 10);
        let target = ed.scroll_line();
        assert_eq!(target, 11, "a page down");
        assert!(ed.glide_wait().is_some(), "gliding");
        assert!(ed.shown_scroll_line() < target, "starts short of it");
        assert_eq!(ed.view_rows()[0].line, ed.shown_scroll_line());
        std::thread::sleep(GLIDE);
        assert!(ed.glide_wait().is_none(), "done");
        ed.prepare_view(20, 10);
        assert_eq!(ed.shown_scroll_line(), target, "lands");
        assert_eq!(ed.view_rows()[0].line, target);
    }

    #[test]
    fn the_wheel_and_a_row_at_a_time_land_at_once() {
        let mut ed = lines(100);
        ed.scroll_wheel(1);
        ed.prepare_view(20, 10);
        assert!(ed.glide_wait().is_none());
        assert_eq!(ed.shown_scroll_line(), ed.scroll_line());
        let top = ed.scroll_line();
        // From line 0 to one past the view's bottom.
        for _ in 0..top + 10 {
            ed.move_down();
        }
        ed.prepare_view(20, 10);
        assert_eq!(ed.scroll_line(), top + 1, "a row down");
        assert!(ed.glide_wait().is_none(), "no glide for a row");
    }

    #[test]
    fn off_by_default_a_page_lands_at_once() {
        let mut ed = lines(100);
        crate::settings::apply(crate::settings::Settings::default());
        ed.page_down();
        ed.page_down();
        ed.prepare_view(20, 10);
        assert_eq!(ed.scroll_line(), 11);
        assert!(ed.glide_wait().is_none());
        assert_eq!(ed.shown_scroll_line(), 11);
    }

    #[test]
    fn a_far_jump_glides_its_last_screen() {
        let mut ed = lines(1000);
        ed.move_doc_end();
        ed.prepare_view(20, 10);
        let shown = ed.shown_scroll_line();
        assert!(ed.scroll_line() - shown <= 10, "{shown}");
    }
}
