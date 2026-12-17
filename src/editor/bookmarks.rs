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
    pub fn set_bookmarks(&mut self, mut lines: Vec<usize>) {
        self.bookmarks_restored = true;
        let last = self.last_line();
        lines.retain(|&line| line <= last);
        lines.sort_unstable();
        lines.dedup();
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
        if lines.iter().all(|line| self.bookmarks.contains(line)) {
            self.bookmarks.retain(|line| !lines.contains(line));
        } else {
            self.bookmarks.extend(lines);
            let all = std::mem::take(&mut self.bookmarks);
            self.set_bookmarks(all);
        }
    }

    /// Whether an edit starting at char `at` began at `line`'s start.
    pub(super) fn starts_line(&self, line: usize, at: usize) -> bool {
        line < self.buffer.len_lines() && at == self.buffer.char_idx(line, 0)
    }

    /// Moves bookmarks with the edits; `None` (the buffer was replaced, as by
    /// a reload): kept where they are, within the text.
    pub(super) fn follow_bookmark_edits(&mut self, edits: Option<&[Edit]>) {
        if self.bookmarks.is_empty() {
            return;
        }
        if let Some(edits) = edits {
            for edit in edits {
                let at_start = self.starts_line(edit.line, edit.at);
                self.bookmarks = self
                    .bookmarks
                    .iter()
                    .filter_map(|&line| moved_line(line, edit, at_start))
                    .collect();
            }
        }
        let all = std::mem::take(&mut self.bookmarks);
        self.set_bookmarks(all);
    }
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
}
