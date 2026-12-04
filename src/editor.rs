//! Editor state: a buffer plus cursor and viewport scrolling.

use std::time::Instant;

use crate::{
    buffer::Buffer,
    git::{self, LineMarker},
    syntax::Highlighter,
    text,
};

/// A position in the buffer. `col` counts chars, not terminal cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

/// Mouse wheel step, in lines (VS Code's default).
const WHEEL_LINES: usize = 3;

pub struct Editor {
    pub buffer: Buffer,
    cursor: Position,
    /// Visual column the cursor tries to return to when moving vertically.
    desired_vcol: usize,
    /// First visible line.
    scroll_line: usize,
    /// First visible visual column.
    scroll_vcol: usize,
    viewport_width: usize,
    viewport_height: usize,
    /// Set by cursor moves and edits: the next render scrolls the cursor into
    /// view. Mouse wheel scrolling leaves it unset so the view can move away
    /// from the cursor.
    follow_cursor: bool,
    /// The file's content in the git index, if tracked.
    git_base: Option<String>,
    /// Gutter markers against `git_base`, and the buffer revision they are for.
    markers: Vec<Option<LineMarker>>,
    markers_revision: Option<u64>,
    highlighter: Highlighter,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        let first_line: String = buffer.line_chars(0).collect();
        let highlighter = Highlighter::new(buffer.path(), &first_line);
        Self {
            buffer,
            cursor: Position::default(),
            desired_vcol: 0,
            scroll_line: 0,
            scroll_vcol: 0,
            viewport_width: 1,
            viewport_height: 1,
            follow_cursor: true,
            git_base: None,
            markers: Vec::new(),
            markers_revision: None,
            highlighter,
        }
    }

    pub fn highlighter(&self) -> &Highlighter {
        &self.highlighter
    }

    /// Highlights lines up to `end` (exclusive), restarting from the first
    /// edited line. Stops at `deadline`; returns whether `end` was reached.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        if let Some(line) = self.buffer.take_changed_from() {
            self.highlighter.invalidate_from(line);
        }
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }

    /// Sets what the gutter markers compare against (`None`: no markers).
    pub fn set_git_base(&mut self, base: Option<String>) {
        if self.git_base != base {
            self.git_base = base;
            self.markers_revision = None;
        }
    }

    /// A git change marker for each line, recomputed after edits.
    pub fn line_markers(&mut self) -> &[Option<LineMarker>] {
        let Some(base) = &self.git_base else {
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

    pub fn cursor(&self) -> Position {
        self.cursor
    }

    pub fn scroll_line(&self) -> usize {
        self.scroll_line
    }

    pub fn scroll_vcol(&self) -> usize {
        self.scroll_vcol
    }

    /// Visual column of the cursor.
    pub fn cursor_vcol(&self) -> usize {
        text::vcol_of(self.buffer.line_chars(self.cursor.line), self.cursor.col)
    }

    fn last_line(&self) -> usize {
        self.buffer.len_lines() - 1
    }

    fn set_col(&mut self, col: usize) {
        self.cursor.col = col;
        self.desired_vcol = self.cursor_vcol();
        self.follow_cursor = true;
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
        } else if self.cursor.line < self.last_line() {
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
        let line = self.cursor.line.saturating_add_signed(delta);
        self.cursor.line = line.min(self.last_line());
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

    /// Ctrl+Home: the start of the document.
    pub fn move_doc_start(&mut self) {
        self.cursor.line = 0;
        self.set_col(0);
    }

    /// Ctrl+End: the end of the document.
    pub fn move_doc_end(&mut self) {
        self.cursor.line = self.last_line();
        self.set_col(self.current_line_len());
    }

    /// Places the cursor at a cell of the viewport, e.g. from a mouse click.
    pub fn click(&mut self, row: usize, cell: usize) {
        self.cursor.line = (self.scroll_line + row).min(self.last_line());
        let col = text::col_at_vcol(
            self.buffer.line_chars(self.cursor.line),
            self.scroll_vcol + cell,
        );
        self.set_col(col);
    }

    // ── Editing ─────────────────────────────────────────────────────────

    fn cursor_idx(&self) -> usize {
        self.buffer.char_idx(self.cursor.line, self.cursor.col)
    }

    /// Inserts a char; `'\t'` inserts a real tab (VS Code's `insertSpaces: false`).
    pub fn insert_char(&mut self, c: char) {
        let mut tmp = [0; 4];
        self.buffer
            .insert(self.cursor_idx(), c.encode_utf8(&mut tmp));
        self.set_col(self.cursor.col + 1);
    }

    /// Inserts the document's own line break (LF or CRLF).
    pub fn insert_newline(&mut self) {
        let ending = self.buffer.line_ending().as_str();
        self.buffer.insert(self.cursor_idx(), ending);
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
        } else if self.cursor.line < self.last_line() {
            let next_start = self.buffer.char_idx(self.cursor.line + 1, 0);
            self.buffer.remove(idx..next_start);
        }
        self.follow_cursor = true;
    }

    // ── Viewport ────────────────────────────────────────────────────────

    /// Scrolls the view by `delta` wheel steps without moving the cursor.
    pub fn viewport_height(&self) -> usize {
        self.viewport_height
    }

    /// Scrolls so `line` is at the top, leaving the cursor where it is.
    pub fn scroll_to(&mut self, line: usize) {
        self.scroll_line = line.min(self.last_line());
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        let line = self
            .scroll_line
            .saturating_add_signed(delta * WHEEL_LINES as isize);
        self.scroll_line = line.min(self.last_line());
    }

    /// Called by the renderer with the text area size. Scrolls the cursor
    /// into view if it moved since the last render.
    pub fn prepare_view(&mut self, width: usize, height: usize) {
        self.viewport_width = width.max(1);
        self.viewport_height = height.max(1);
        self.scroll_line = self.scroll_line.min(self.last_line());
        if !std::mem::take(&mut self.follow_cursor) {
            return;
        }

        let (w, h) = (self.viewport_width, self.viewport_height);
        if self.cursor.line < self.scroll_line {
            self.scroll_line = self.cursor.line;
        } else if self.cursor.line >= self.scroll_line + h {
            self.scroll_line = self.cursor.line + 1 - h;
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
        // An empty file gets the platform's line break.
        let newline = crate::buffer::LineEnding::NATIVE.as_str();
        assert_eq!(ed.buffer.text(), format!("hi{newline}é"));
        assert_eq!(ed.cursor(), pos(1, 1));
    }

    #[test]
    fn newline_matches_the_document() {
        let mut ed = editor("a\r\nb");
        ed.move_end();
        ed.insert_newline();
        assert_eq!(ed.buffer.text(), "a\r\n\r\nb");
        assert_eq!(ed.cursor(), pos(1, 0));
    }

    #[test]
    fn tab_inserts_a_tab_char() {
        let mut ed = editor("x");
        ed.insert_char('\t');
        assert_eq!(ed.buffer.text(), "\tx");
        assert_eq!(ed.cursor_vcol(), 4);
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
    fn vertical_movement_keeps_visual_column_across_tabs_and_wide_chars() {
        let mut ed = editor("abcdefgh\n\tx\n日本語");
        ed.move_end(); // vcol 8
        ed.move_up();
        ed.move_down();
        assert_eq!(ed.cursor(), pos(1, 2), "tab (4) + x (1): end of line");
        ed.move_up();
        ed.move_home();
        for _ in 0..4 {
            ed.move_right(); // vcol 4
        }
        ed.move_down();
        assert_eq!(ed.cursor(), pos(1, 1), "just after the tab");
        ed.move_down();
        assert_eq!(ed.cursor(), pos(2, 2), "vcol 4 = after two wide chars");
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
        ed.prepare_view(10, 10);
        ed.page_down();
        ed.page_down();
        ed.prepare_view(10, 10);
        assert_eq!(ed.cursor().line, 20);
        assert_eq!(ed.scroll_line(), 11);
        ed.page_up();
        ed.page_up();
        ed.page_up();
        ed.prepare_view(10, 10);
        assert_eq!(ed.cursor().line, 0);
        assert_eq!(ed.scroll_line(), 0);
    }

    #[test]
    fn wheel_scrolls_without_moving_cursor() {
        let text = (0..100)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut ed = editor(&text);
        ed.prepare_view(10, 10);
        ed.scroll_wheel(2);
        ed.prepare_view(10, 10);
        assert_eq!(ed.scroll_line(), 6);
        assert_eq!(ed.cursor(), pos(0, 0));
        ed.scroll_wheel(-5);
        assert_eq!(ed.scroll_line(), 0);
    }

    #[test]
    fn click_maps_cells_to_chars() {
        let mut ed = editor("a\tb\n日本");
        ed.prepare_view(20, 5);
        ed.click(0, 4);
        assert_eq!(ed.cursor(), pos(0, 2), "cell 4 is b, after the tab");
        ed.click(1, 3);
        assert_eq!(ed.cursor(), pos(1, 2), "right half of 本");
        ed.click(9, 0);
        assert_eq!(ed.cursor(), pos(1, 0), "below the last line");
    }

    #[test]
    fn markers_follow_edits() {
        let mut ed = editor("a\nb\n");
        assert!(ed.line_markers().is_empty(), "untracked: no markers");
        ed.set_git_base(Some("a\nb\n".into()));
        assert_eq!(ed.line_markers(), [None, None, None]);
        ed.move_down();
        ed.insert_char('!');
        assert_eq!(ed.line_markers(), [None, Some(LineMarker::Modified), None]);
    }

    #[test]
    fn document_start_and_end() {
        let mut ed = editor("ab\ncd\nlast");
        ed.move_doc_end();
        assert_eq!((ed.cursor().line, ed.cursor().col), (2, 4));
        ed.move_doc_start();
        assert_eq!((ed.cursor().line, ed.cursor().col), (0, 0));
    }
}
