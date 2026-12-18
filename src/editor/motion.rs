//! Cursor movement: by character, word, line, page and document, and
//! clicks.

use super::{Editor, Position, char_class};
use crate::{history::EditKind, text};

impl Editor {
    /// Runs a cursor move; `extend` (Shift) adjusts the selection, otherwise
    /// drops it.
    pub fn motion(&mut self, extend: bool, f: impl FnOnce(&mut Self)) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        f(self);
    }

    /// Left; without Shift a selection collapses to its start.
    pub fn left(&mut self, extend: bool) {
        match self.selection() {
            Some((start, _)) if !extend => self.place(start),
            _ => self.motion(extend, Self::move_left),
        }
    }

    /// Right; without Shift a selection collapses to its end.
    pub fn right(&mut self, extend: bool) {
        match self.selection() {
            Some((_, end)) if !extend => self.place(end),
            _ => self.motion(extend, Self::move_right),
        }
    }

    /// Ctrl+Left target: past spaces to the start of the previous word or
    /// punctuation run; from line start, the previous line's end.
    fn word_left_position(&self) -> Position {
        let Position { line, col } = self.cursor;
        if col == 0 {
            return match line.checked_sub(1) {
                Some(prev) => Position {
                    line: prev,
                    col: self.buffer.line_len(prev),
                },
                None => self.cursor,
            };
        }
        let chars: Vec<char> = self.buffer.line_chars(line).take(col).collect();
        let mut i = col;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        if let Some(&c) = i.checked_sub(1).map(|j| &chars[j]) {
            let class = char_class(c);
            while i > 0 && char_class(chars[i - 1]) == class {
                i -= 1;
            }
        }
        Position { line, col: i }
    }

    /// Ctrl+Right target: past spaces to the end of the next word or
    /// punctuation run; from line end, the next line's start.
    fn word_right_position(&self) -> Position {
        let Position { line, col } = self.cursor;
        let chars: Vec<char> = self.buffer.line_chars(line).collect();
        if col >= chars.len() {
            return if line < self.last_line() {
                Position {
                    line: line + 1,
                    col: 0,
                }
            } else {
                self.cursor
            };
        }
        let mut i = col;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if let Some(&c) = chars.get(i) {
            let class = char_class(c);
            while i < chars.len() && char_class(chars[i]) == class {
                i += 1;
            }
        }
        Position { line, col: i }
    }

    pub fn move_word_left(&mut self) {
        let target = self.word_left_position();
        self.cursor.line = target.line;
        self.set_col(target.col);
    }

    pub fn move_word_right(&mut self) {
        let target = self.word_right_position();
        self.cursor.line = target.line;
        self.set_col(target.col);
    }

    /// Ctrl+Backspace: deletes to the Ctrl+Left target (or the selection).
    pub fn delete_word_left(&mut self) {
        if self.replace_selection(EditKind::Backspace, "") {
            return;
        }
        self.anchor = None;
        let target = self.word_left_position();
        if target == self.cursor {
            return;
        }
        let before = self.cursor;
        let range = self.idx(target)..self.cursor_idx();
        let removed = self.buffer.slice(range.clone());
        self.buffer.remove(range.clone());
        self.cursor.line = target.line;
        self.set_col(target.col);
        self.record(
            EditKind::Backspace,
            range.start,
            removed,
            String::new(),
            before,
        );
    }

    /// Ctrl+Delete: deletes to the Ctrl+Right target (or the selection).
    pub fn delete_word_right(&mut self) {
        if self.replace_selection(EditKind::Delete, "") {
            return;
        }
        self.anchor = None;
        let target = self.word_right_position();
        if target == self.cursor {
            return;
        }
        let range = self.cursor_idx()..self.idx(target);
        let removed = self.buffer.slice(range.clone());
        self.buffer.remove(range.clone());
        self.follow_cursor = true;
        self.record(
            EditKind::Delete,
            range.start,
            removed,
            String::new(),
            self.cursor,
        );
    }

    pub fn move_left(&mut self) {
        if self.cursor.col > 0 {
            self.set_col(self.cursor.col - 1);
        } else if let Some(line) = self.prev_shown(self.cursor.line) {
            self.cursor.line = line;
            self.set_col(self.current_line_len());
        }
    }

    pub fn move_right(&mut self) {
        if self.cursor.col < self.current_line_len() {
            self.set_col(self.cursor.col + 1);
        } else if let Some(line) = self.next_shown(self.cursor.line) {
            self.cursor.line = line;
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
        self.sync_folds();
        if self.wrap {
            return self.move_rows(delta);
        }
        self.cursor.line = self.step_shown(self.cursor.line, delta);
        self.cursor.col =
            text::col_at_vcol(self.buffer.line_chars(self.cursor.line), self.desired_vcol);
        self.follow_cursor = true;
    }

    pub fn move_home(&mut self) {
        self.set_col(0);
    }

    pub fn move_end(&mut self) {
        self.set_col(self.current_line_len());
    }

    /// Ctrl+Home.
    pub fn move_doc_start(&mut self) {
        self.cursor.line = 0;
        self.set_col(0);
    }

    /// Ctrl+End.
    pub fn move_doc_end(&mut self) {
        self.cursor.line = self.last_line();
        self.set_col(self.current_line_len());
    }

    /// Places the cursor at a viewport cell; `extend` (drag or Shift) selects.
    pub fn click(&mut self, row: usize, cell: usize, extend: bool) {
        self.carets.clear();
        self.placed_by_mouse = true;
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.sync_folds();
        // Below the text: the last row.
        if let Some(r) = self
            .view_rows()
            .get(row)
            .or(self.view_rows().last())
            .copied()
        {
            self.cursor.line = r.line.min(self.last_line());
            let col = self.col_on_row(&r, cell);
            return self.set_col(col.min(self.current_line_len()));
        }
        self.cursor.line = self.line_at_row(row);
        let col = text::col_at_vcol(
            self.buffer.line_chars(self.cursor.line),
            self.scroll_vcol + cell,
        );
        self.set_col(col);
    }
}
