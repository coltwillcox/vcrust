//! Editor state: a buffer plus cursor and viewport scrolling.

use std::time::Instant;

use crate::{
    buffer::{Buffer, LineEnding},
    git::{self, LineMarker},
    history::{Change, EditKind, History, Step},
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
    history: History,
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
            history: History::default(),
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
        let before = self.cursor;
        let at = self.cursor_idx();
        self.buffer.insert(at, c.encode_utf8(&mut [0; 4]));
        self.set_col(self.cursor.col + 1);
        self.record(EditKind::Typing, at, String::new(), c.to_string(), before);
    }

    /// Inserts the document's own line break (LF or CRLF).
    pub fn insert_newline(&mut self) {
        let before = self.cursor;
        let at = self.cursor_idx();
        let ending = self.buffer.line_ending().as_str();
        self.buffer.insert(at, ending);
        self.cursor.line += 1;
        self.set_col(0);
        self.record(EditKind::Other, at, String::new(), ending.into(), before);
    }

    pub fn backspace(&mut self) {
        let before = self.cursor;
        let range = if self.cursor.col > 0 {
            let idx = self.cursor_idx();
            self.set_col(self.cursor.col - 1);
            idx - 1..idx
        } else if self.cursor.line > 0 {
            // Join with the previous line, removing its line break (1 or 2 chars).
            let prev = self.cursor.line - 1;
            let prev_len = self.buffer.line_len(prev);
            let start = self.buffer.char_idx(prev, prev_len);
            let end = self.buffer.char_idx(self.cursor.line, 0);
            self.cursor.line = prev;
            self.set_col(prev_len);
            start..end
        } else {
            return;
        };
        let removed = self.buffer.slice(range.clone());
        self.buffer.remove(range.clone());
        self.record(
            EditKind::Backspace,
            range.start,
            removed,
            String::new(),
            before,
        );
    }

    pub fn delete(&mut self) {
        self.follow_cursor = true;
        let idx = self.cursor_idx();
        let range = if self.cursor.col < self.current_line_len() {
            idx..idx + 1
        } else if self.cursor.line < self.last_line() {
            idx..self.buffer.char_idx(self.cursor.line + 1, 0)
        } else {
            return;
        };
        let removed = self.buffer.slice(range.clone());
        self.buffer.remove(range);
        self.record(EditKind::Delete, idx, removed, String::new(), self.cursor);
    }

    /// Converts the document's line endings (VS Code's "Change End of Line
    /// Sequence"), as one step of undo.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        let previous = self.buffer.line_ending();
        if previous == ending {
            return;
        }
        let removed = self.buffer.contents();
        self.buffer.set_line_ending(ending);
        let inserted = self.buffer.contents();
        let change = Change {
            at: 0,
            removed,
            inserted,
        };
        self.history
            .record_line_endings(change, (previous, ending), self.cursor);
    }

    fn record(
        &mut self,
        kind: EditKind,
        at: usize,
        removed: String,
        inserted: String,
        before: Position,
    ) {
        let change = Change {
            at,
            removed,
            inserted,
        };
        self.history
            .record(kind, change, before, self.cursor, Instant::now());
    }

    /// Saves the file; undo can come back to this state as unmodified.
    pub fn save(&mut self) -> std::io::Result<()> {
        self.buffer.save()?;
        self.history.mark_saved();
        Ok(())
    }

    /// Reverts the last step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.history.undo() else {
            return false;
        };
        apply(&mut self.buffer, step, true);
        let cursor = step.cursor_before;
        self.after_history(cursor);
        true
    }

    /// Applies the last undone step again. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.history.redo() else {
            return false;
        };
        apply(&mut self.buffer, step, false);
        let cursor = step.cursor_after;
        self.after_history(cursor);
        true
    }

    fn after_history(&mut self, cursor: Position) {
        self.buffer.set_dirty(!self.history.is_saved());
        self.cursor.line = cursor.line.min(self.last_line());
        self.set_col(cursor.col.min(self.current_line_len()));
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

/// Applies a step's changes to `buffer`, or reverts them.
fn apply(buffer: &mut Buffer, step: &Step, revert: bool) {
    let replace = |buffer: &mut Buffer, at: usize, old: &str, new: &str| {
        buffer.remove(at..at + old.chars().count());
        buffer.insert(at, new);
    };
    if revert {
        for change in step.changes.iter().rev() {
            replace(buffer, change.at, &change.inserted, &change.removed);
        }
    } else {
        for change in &step.changes {
            replace(buffer, change.at, &change.removed, &change.inserted);
        }
    }
    if let Some((before, after)) = step.line_endings {
        buffer.set_line_ending_kind(if revert { before } else { after });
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

    #[test]
    fn undo_and_redo_restore_text_cursor_and_saved_state() {
        let mut ed = editor("ab\ncd");
        ed.move_end();
        for c in "xy".chars() {
            ed.insert_char(c);
        }
        ed.insert_newline();
        ed.insert_char('z');
        assert_eq!(ed.buffer.text(), "abxy\nz\ncd");
        assert!(ed.buffer.is_dirty());

        assert!(ed.undo(), "z");
        assert!(ed.undo(), "the newline");
        assert_eq!(ed.buffer.text(), "abxy\ncd");
        assert_eq!(ed.cursor(), pos(0, 4));
        assert!(ed.undo(), "xy, typed as one run");
        assert_eq!(ed.buffer.text(), "ab\ncd");
        assert_eq!(ed.cursor(), pos(0, 2));
        assert!(!ed.buffer.is_dirty(), "back to the opened text");
        assert!(!ed.undo());

        assert!(ed.redo());
        assert_eq!(ed.buffer.text(), "abxy\ncd");
        assert_eq!(ed.cursor(), pos(0, 4));
        assert!(ed.buffer.is_dirty());
    }

    #[test]
    fn undo_joins_and_deletions() {
        let mut ed = editor("ab\ncd");
        ed.move_down();
        ed.backspace(); // joins the lines
        ed.backspace();
        assert_eq!(ed.buffer.text(), "acd");
        ed.undo();
        assert_eq!(ed.buffer.text(), "ab\ncd");
        assert_eq!(ed.cursor(), pos(1, 0));

        ed.move_doc_start();
        ed.delete();
        ed.delete();
        assert_eq!(ed.buffer.text(), "\ncd");
        ed.undo();
        assert_eq!(ed.buffer.text(), "ab\ncd");
        ed.redo();
        assert_eq!(ed.buffer.text(), "\ncd");
    }

    #[test]
    fn line_ending_conversion_undoes_exactly() {
        // Mixed endings: converting and undoing restores both.
        let mut ed = editor("a\r\nb\nc");
        ed.set_line_ending(LineEnding::Lf);
        assert_eq!(ed.buffer.text(), "a\nb\nc");
        ed.undo();
        assert_eq!(ed.buffer.text(), "a\r\nb\nc");
        assert_eq!(ed.buffer.line_ending(), LineEnding::Crlf);
        ed.redo();
        assert_eq!(ed.buffer.line_ending(), LineEnding::Lf);
    }
}
