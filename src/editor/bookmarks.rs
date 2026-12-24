//! Bookmarks: lines marked to come back to (Ctrl+Alt+B), shown in the gutter,
//! the minimap and the scrollbar. They follow lines added or removed above
//! them; the app keeps them per file and in the session, and goes between
//! them across files (Ctrl+Alt+J / Ctrl+Alt+L).

use super::Editor;
use crate::buffer::Edit;

/// Where a mark on `line` goes after `edit` (`None`: its line went). Lines
/// added or removed above it move it, as do lines opened at its line's start
/// (`at_start`: the edit began there); a line deleted whole takes it.
pub(super) fn moved_line(line: usize, edit: &Edit, at_start: bool) -> Option<usize> {
    let delta = edit.added_lines as isize - edit.removed_lines as isize;
    if line < edit.line || (line == edit.line && !at_start) {
        Some(line)
    } else if line == edit.line && edit.removed_lines == 0 {
        Some(line + edit.added_lines)
    } else if line <= edit.line + edit.removed_lines {
        None
    } else {
        Some(line.saturating_add_signed(delta))
    }
}

impl Editor {
    /// Bookmarked lines, in order.
    pub fn bookmarks(&self) -> &[usize] {
        &self.bookmarks
    }

    /// Whether the app has given it the file's saved bookmarks yet.
    pub fn bookmarks_restored(&self) -> bool {
        self.bookmarks_restored
    }

    /// Sets the bookmarks (a restored file's), within the text.
    pub fn set_bookmarks(&mut self, lines: Vec<usize>) {
        // Edits not yet followed would move them again.
        self.sync_folds();
        self.bookmarks_restored = true;
        self.place_bookmarks(lines);
    }

    /// `lines`, within the text, in order, each once, and their spans.
    pub(super) fn place_bookmarks(&mut self, mut lines: Vec<usize>) {
        let last = self.last_line();
        lines.retain(|&line| line <= last);
        lines.sort_unstable();
        lines.dedup();
        self.bookmark_spans = lines
            .iter()
            .map(|&line| {
                let start = self.buffer.char_idx(line, 0);
                (start, start + self.buffer.line_len(line))
            })
            .collect();
        self.bookmarks = lines;
    }

    /// Ctrl+Alt+B: bookmarks the cursor's line, or the lines of every caret;
    /// if all are bookmarked, unmarks them.
    pub fn toggle_bookmark(&mut self) {
        self.sync_folds();
        let mut lines: Vec<usize> = self
            .carets()
            .iter()
            .map(|caret| caret.cursor.line)
            .chain([self.cursor.line])
            .collect();
        lines.sort_unstable();
        lines.dedup();
        let mut all = self.bookmarks.clone();
        if lines.iter().all(|line| all.contains(line)) {
            all.retain(|line| !lines.contains(line));
        } else {
            all.extend(lines);
        }
        self.place_bookmarks(all);
    }

    /// Whether an edit starting at char `at` began at `line`'s start.
    pub(super) fn starts_line(&self, line: usize, at: usize) -> bool {
        line < self.buffer.len_lines() && at == self.buffer.char_idx(line, 0)
    }

    /// Moves bookmarks with the edits, one after another, as chars: a line
    /// whose text and break all went (or, the last, its text and the break
    /// before it) takes its bookmark; one joined to the line above moves
    /// onto it. `None` (the buffer was replaced, as by a reload): kept where
    /// they are, within the text.
    pub(super) fn follow_bookmark_edits(&mut self, edits: Option<&[Edit]>) {
        if self.bookmarks.is_empty() {
            return;
        }
        let Some(edits) = edits else {
            let lines = std::mem::take(&mut self.bookmarks);
            return self.place_bookmarks(lines);
        };
        let mut spans = std::mem::take(&mut self.bookmark_spans);
        // The text's end, before each edit: a line ending there has no break.
        let mut len = self.buffer.len_chars();
        for edit in edits.iter().rev() {
            len = len + edit.removed - edit.added;
        }
        for edit in edits {
            spans.retain_mut(|span| {
                let gone = moved_span(span, edit, len);
                !gone
            });
            len = len - edit.removed + edit.added;
        }
        let lines = spans
            .iter()
            .map(|&(start, _)| self.buffer.line_col(start.min(self.buffer.len_chars())).0)
            .collect();
        self.place_bookmarks(lines);
    }
}

/// Moves a bookmarked line's `span` past `edit` in a text `len` chars long
/// before it; true if the line went.
pub(super) fn moved_span(span: &mut (usize, usize), edit: &Edit, len: usize) -> bool {
    let (start, end) = *span;
    let (from, to) = (edit.at, edit.at + edit.removed);
    // Its text and its break, or the break before it (the last line's).
    let broken = to > end || (end == len && from < start);
    if edit.removed > 0 && from <= start && to >= end && broken {
        return true;
    }
    let map = |pos: usize, after_insert: bool| {
        if pos < from || (pos == from && edit.removed == 0 && !after_insert) {
            pos
        } else if pos >= to {
            pos - edit.removed + edit.added
        } else {
            from + edit.added
        }
    };
    // Text put at its start goes before it; at its end, into it.
    *span = (map(start, true), map(end, true).max(map(start, true)));
    false
}

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, editor::Editor};

    fn editor() -> Editor {
        let mut ed = Editor::new(Buffer::from_str("a\nb\nc\nd\n"));
        ed.prepare_view(20, 10);
        ed
    }

    #[test]
    fn ctrl_alt_b_marks_and_unmarks_each_carets_line() {
        let mut ed = editor();
        ed.go_to(2, 0);
        ed.toggle_bookmark();
        assert_eq!(ed.bookmarks(), [2]);
        ed.go_to(0, 0);
        ed.add_caret_vertical(false);
        ed.toggle_bookmark();
        assert_eq!(ed.bookmarks(), [0, 1, 2]);
        ed.toggle_bookmark();
        assert_eq!(ed.bookmarks(), [2], "all marked: unmarked");
    }

    #[test]
    fn bookmarks_follow_lines_added_and_removed_above() {
        let mut ed = editor();
        ed.set_bookmarks(vec![1, 3]);
        // A line opened above line 1's start, from its start: both move.
        ed.go_to(1, 0);
        ed.insert_newline();
        ed.prepare_view(20, 10);
        assert_eq!(ed.bookmarks(), [2, 4]);
        // Typing on a marked line keeps it.
        ed.insert_char('x');
        ed.prepare_view(20, 10);
        assert_eq!(ed.bookmarks(), [2, 4]);
        // Its line deleted: gone; the one below moves up.
        ed.delete_lines();
        ed.prepare_view(20, 10);
        assert_eq!(ed.bookmarks(), [3]);
        // Past the end after a reload: kept within the text.
        ed.set_bookmarks(vec![1, 99]);
        assert_eq!(ed.bookmarks(), [1]);
    }

    #[test]
    fn bookmarks_survive_lines_deleted_or_joined_next_to_them() {
        let view = |ed: &mut Editor| ed.prepare_view(20, 10);
        // A whole line deleted above a mark: it moves up, not away.
        let mut ed = editor();
        ed.set_bookmarks(vec![2]);
        ed.go_to(1, 0);
        ed.delete_lines();
        view(&mut ed);
        assert_eq!(ed.bookmarks(), [1]);
        // The last line deleted (its break before it goes): its mark too.
        let mut ed = Editor::new(Buffer::from_str("a\nb\nc"));
        ed.set_bookmarks(vec![1, 2]);
        ed.go_to(2, 0);
        ed.delete_lines();
        view(&mut ed);
        assert_eq!(ed.bookmarks(), [1]);
        // A line joined to the one above (Delete at its end): onto it.
        let mut ed = editor();
        ed.set_bookmarks(vec![2]);
        ed.go_to(1, 1);
        ed.delete();
        view(&mut ed);
        assert_eq!(ed.bookmarks(), [1]);
        // Typing at a marked line's start keeps it on its line.
        let mut ed = editor();
        ed.set_bookmarks(vec![1]);
        ed.go_to(1, 0);
        ed.insert_char('x');
        view(&mut ed);
        assert_eq!(ed.bookmarks(), [1]);
    }
}
