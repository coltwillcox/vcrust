//! Editor state: a buffer plus cursor and viewport scrolling.

use crate::buffer::Buffer;

const TAB: &str = "    ";

/// A position in the buffer. `col` counts chars, not terminal cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

pub struct Editor {
    pub buffer: Buffer,
    cursor: Position,
    /// Column the cursor tries to return to when moving vertically.
    desired_col: usize,
    /// Top-left position visible in the viewport.
    scroll: Position,
    viewport_height: usize,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        Self {
            buffer,
            cursor: Position::default(),
            desired_col: 0,
            scroll: Position::default(),
            viewport_height: 1,
        }
    }

    pub fn cursor(&self) -> Position {
        self.cursor
    }

    pub fn scroll(&self) -> Position {
        self.scroll
    }

    fn set_col(&mut self, col: usize) {
        self.cursor.col = col;
        self.desired_col = col;
    }

    fn current_line_len(&self) -> usize {
        self.buffer.line_len(self.cursor.line)
    }

    // ── Movement ────────────────────────────────────────────────────────

    pub fn move_left(&mut self) {
        if self.cursor.col > 0 {
            self.set_col(self.cursor.col - 1);
        } else if self.cursor.line > 0 {
            self.cursor.line -= 1;
            self.set_col(self.current_line_len());
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor.col < self.current_line_len() {
            self.set_col(self.cursor.col + 1);
        } else if self.cursor.line + 1 < self.buffer.len_lines() {
            self.cursor.line += 1;
            self.set_col(0);
        }
    }

    pub fn move_up(&mut self) {
        self.move_vertical(-1);
    }

    pub fn move_down(&mut self) {
        self.move_vertical(1);
    }

    pub fn page_up(&mut self) {
        self.move_vertical(-(self.viewport_height as isize));
    }

    pub fn page_down(&mut self) {
        self.move_vertical(self.viewport_height as isize);
    }

    fn move_vertical(&mut self, delta: isize) {
        let last = self.buffer.len_lines() as isize - 1;
        self.cursor.line = (self.cursor.line as isize + delta).clamp(0, last) as usize;
        self.cursor.col = self.desired_col.min(self.current_line_len());
    }

    pub fn move_home(&mut self) {
        self.set_col(0);
    }

    pub fn move_end(&mut self) {
        self.set_col(self.current_line_len());
    }

    // ── Editing ─────────────────────────────────────────────────────────

    fn cursor_idx(&self) -> usize {
        self.buffer.char_idx(self.cursor.line, self.cursor.col)
    }

    pub fn insert_char(&mut self, c: char) {
        let mut tmp = [0; 4];
        self.buffer
            .insert(self.cursor_idx(), c.encode_utf8(&mut tmp));
        self.set_col(self.cursor.col + 1);
    }

    pub fn insert_tab(&mut self) {
        self.buffer.insert(self.cursor_idx(), TAB);
        self.set_col(self.cursor.col + TAB.chars().count());
    }

    pub fn insert_newline(&mut self) {
        self.buffer.insert(self.cursor_idx(), "\n");
        self.cursor.line += 1;
        self.set_col(0);
    }

    pub fn backspace(&mut self) {
        if self.cursor.col > 0 {
            let idx = self.cursor_idx();
            self.buffer.remove(idx - 1..idx);
            self.set_col(self.cursor.col - 1);
        } else if self.cursor.line > 0 {
            // Join with the previous line, removing its line break (1 or 2 chars).
            let prev = self.cursor.line - 1;
            let prev_len = self.buffer.line_len(prev);
            let start = self.buffer.char_idx(prev, prev_len);
            let end = self.buffer.char_idx(self.cursor.line, 0);
            self.buffer.remove(start..end);
            self.cursor.line = prev;
            self.set_col(prev_len);
        }
    }

    pub fn delete(&mut self) {
        let idx = self.cursor_idx();
        if self.cursor.col < self.current_line_len() {
            self.buffer.remove(idx..idx + 1);
        } else if self.cursor.line + 1 < self.buffer.len_lines() {
            let next_start = self.buffer.char_idx(self.cursor.line + 1, 0);
            self.buffer.remove(idx..next_start);
        }
    }

    // ── Viewport ────────────────────────────────────────────────────────

    /// Adjusts scrolling so the cursor is inside a `width` x `height` viewport.
    pub fn scroll_to_cursor(&mut self, width: usize, height: usize) {
        let width = width.max(1);
        let height = height.max(1);
        self.viewport_height = height;

        if self.cursor.line < self.scroll.line {
            self.scroll.line = self.cursor.line;
        } else if self.cursor.line >= self.scroll.line + height {
            self.scroll.line = self.cursor.line + 1 - height;
        }

        if self.cursor.col < self.scroll.col {
            self.scroll.col = self.cursor.col;
        } else if self.cursor.col >= self.scroll.col + width {
            self.scroll.col = self.cursor.col + 1 - width;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor(text: &str) -> Editor {
        Editor::new(Buffer::from_str(text))
    }

    fn pos(line: usize, col: usize) -> Position {
        Position { line, col }
    }

    #[test]
    fn typing_and_newline() {
        let mut ed = editor("");
        for c in "hi".chars() {
            ed.insert_char(c);
        }
        ed.insert_newline();
        ed.insert_char('é');
        assert_eq!(ed.buffer.text(), "hi\né");
        assert_eq!(ed.cursor(), pos(1, 1));
    }

    #[test]
    fn backspace_joins_lines_including_crlf() {
        let mut ed = editor("ab\r\ncd");
        ed.move_down();
        ed.move_home();
        ed.backspace();
        assert_eq!(ed.buffer.text(), "abcd");
        assert_eq!(ed.cursor(), pos(0, 2));
    }

    #[test]
    fn delete_at_end_of_line_joins_next() {
        let mut ed = editor("ab\ncd");
        ed.move_end();
        ed.delete();
        assert_eq!(ed.buffer.text(), "abcd");
        assert_eq!(ed.cursor(), pos(0, 2));
    }

    #[test]
    fn edits_at_buffer_edges_are_noops() {
        let mut ed = editor("ab");
        ed.backspace();
        ed.move_end();
        ed.delete();
        assert_eq!(ed.buffer.text(), "ab");
        assert!(!ed.buffer.is_dirty());
    }

    #[test]
    fn vertical_movement_remembers_column() {
        let mut ed = editor("long line\nx\nanother line");
        ed.move_end(); // col 9
        ed.move_down();
        assert_eq!(ed.cursor(), pos(1, 1));
        ed.move_down();
        assert_eq!(ed.cursor(), pos(2, 9));
    }

    #[test]
    fn horizontal_movement_wraps_lines() {
        let mut ed = editor("ab\ncd");
        ed.move_end();
        ed.move_right();
        assert_eq!(ed.cursor(), pos(1, 0));
        ed.move_left();
        assert_eq!(ed.cursor(), pos(0, 2));
    }

    #[test]
    fn scroll_follows_cursor() {
        let text = (0..100)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut ed = editor(&text);
        ed.scroll_to_cursor(10, 10);
        ed.page_down();
        ed.page_down();
        ed.scroll_to_cursor(10, 10);
        assert_eq!(ed.cursor().line, 20);
        assert_eq!(ed.scroll().line, 11);
        ed.page_up();
        ed.page_up();
        ed.page_up();
        ed.scroll_to_cursor(10, 10);
        assert_eq!(ed.cursor().line, 0);
        assert_eq!(ed.scroll().line, 0);
    }
}
