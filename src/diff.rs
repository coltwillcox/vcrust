//! The diff editor, as VS Code's: a file against the index (its working
//! tree changes) or the index against `HEAD` (its staged changes), side by
//! side with the lines aligned, or inline.

use std::{ops::Range, path::Path, time::Instant};

use gix::diff::blob::{Algorithm, Diff, InternedInput};

use crate::{buffer::Buffer, editor::Editor, syntax::Highlighter};

/// What a diff tab compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffKind {
    /// The index against the working tree: the right side is the file,
    /// and can be edited.
    WorkingTree,
    /// `HEAD` against the index: both sides read-only.
    Staged,
    /// What a commit changed in a file, against its first parent:
    /// read-only, the file need not be open (nor still be there).
    Commit(gix::ObjectId),
    /// A file's merge conflicts: every one resolved as the current change
    /// against every one as the incoming (VS Code's Compare Changes),
    /// read-only, as the file is now.
    Conflicts,
}

impl DiffKind {
    /// As VS Code's tab says it: `main.rs (Working Tree)`, `main.rs
    /// (2776ab5)`.
    pub fn label(self) -> String {
        match self {
            Self::WorkingTree => "Working Tree".into(),
            Self::Staged => "Index".into(),
            Self::Commit(id) => id.to_hex_with_len(7).to_string(),
            Self::Conflicts => "Current ↔ Incoming".into(),
        }
    }

    /// Both sides are git's: keys scroll it, and nothing edits it.
    pub fn read_only(self) -> bool {
        !matches!(self, Self::WorkingTree)
    }
}

/// Lines changed together: `old` (0-based lines of the old text) became
/// `new`. One of them is empty for lines only added or only removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

impl Hunk {
    /// The line of the new text it is at: its first line, or for removed
    /// lines the one after them.
    pub fn line(&self) -> usize {
        self.new.start
    }

    /// Whether `line` of the new text is in it (or, for removed lines,
    /// carries their marker).
    pub fn touches(&self, line: usize, line_count: usize) -> bool {
        if self.new.is_empty() {
            let at = self.new.start.min(line_count.saturating_sub(1));
            line == at
        } else {
            self.new.contains(&line)
        }
    }
}

/// The changes from `old` to `new`, line by line, as git's histogram diff
/// finds them.
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    let input = InternedInput::new(old, new);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff.hunks()
        .map(|hunk| Hunk {
            old: hunk.before.start as usize..hunk.before.end as usize,
            new: hunk.after.start as usize..hunk.after.end as usize,
        })
        .collect()
}

/// One screen row of a diff: the old and the new line it shows (`None`:
/// filler, where the other side has lines this one does not).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub changed: bool,
}

/// The rows showing `hunks` between texts of `old_lines` and `new_lines`
/// lines. Side by side, a changed line faces the line it became; inline,
/// the removed lines come first, then the added ones.
pub fn rows(hunks: &[Hunk], old_lines: usize, new_lines: usize, inline: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(old_lines.max(new_lines));
    let (mut old, mut new) = (0, 0);
    let same = |old: usize, new: usize, rows: &mut Vec<Row>| {
        rows.push(Row {
            old: (old < old_lines).then_some(old),
            new: (new < new_lines).then_some(new),
            changed: false,
        });
    };
    for hunk in hunks {
        while old < hunk.old.start && new < hunk.new.start {
            same(old, new, &mut rows);
            (old, new) = (old + 1, new + 1);
        }
        let changed = |old: Option<usize>, new: Option<usize>| Row {
            old,
            new,
            changed: true,
        };
        if inline {
            rows.extend(hunk.old.clone().map(|line| changed(Some(line), None)));
            rows.extend(hunk.new.clone().map(|line| changed(None, Some(line))));
        } else {
            for i in 0..hunk.old.len().max(hunk.new.len()) {
                let old = (i < hunk.old.len()).then_some(hunk.old.start + i);
                let new = (i < hunk.new.len()).then_some(hunk.new.start + i);
                rows.push(changed(old, new));
            }
        }
        (old, new) = (hunk.old.end, hunk.new.end);
    }
    while old < old_lines || new < new_lines {
        same(old, new, &mut rows);
        (old, new) = (old + 1, new + 1);
    }
    rows
}

/// A side's text and its highlighting.
pub struct Side {
    pub buffer: Buffer,
    pub highlighter: Highlighter,
    text: String,
}

impl Side {
    fn new(text: &str, path: &Path) -> Self {
        let buffer = Buffer::from_str(text);
        let first_line: String = buffer.line_chars(0).collect();
        Self {
            highlighter: Highlighter::new(Some(path), &first_line),
            buffer,
            text: text.to_string(),
        }
    }

    /// Highlights up to `end`; whether it got there by `deadline`.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }
}

/// A diff tab's state: its sides, its rows and where it is scrolled.
#[derive(Default)]
pub struct DiffDoc {
    pub old: Option<Side>,
    /// The index's text, for a staged diff (the working tree's is the
    /// editor's own).
    pub new: Option<Side>,
    pub rows: Vec<Row>,
    pub hunks: Vec<Hunk>,
    /// What the rows were made from: the editor's revision and the layout.
    made_from: Option<(u64, bool)>,
    /// The first row shown.
    pub scroll: usize,
    /// A staged diff's columns scrolled off to the left.
    pub scroll_vcol: usize,
    /// The editor's cursor when last drawn: when it moves, the view
    /// follows it.
    pub last_cursor: Option<(usize, usize)>,
    /// The rows shown when last drawn, for paging.
    pub height: usize,
    /// A side's text columns when last drawn.
    pub width: usize,
    /// The first row of the change gone to last (Alt+F5).
    pub current: Option<usize>,
}

impl DiffDoc {
    /// Brings the sides and rows up to date with `old` and the new text:
    /// the editor's (working tree) or `index` (staged).
    pub fn update(
        &mut self,
        old: &str,
        index: Option<&str>,
        ed: &Editor,
        path: &Path,
        inline: bool,
    ) {
        let mut stale = false;
        if self.old.as_ref().is_none_or(|side| side.text != old) {
            self.old = Some(Side::new(old, path));
            stale = true;
        }
        match index {
            Some(index) if self.new.as_ref().is_none_or(|side| side.text != index) => {
                self.new = Some(Side::new(index, path));
                stale = true;
            }
            Some(_) => {}
            None => self.new = None,
        }
        let made_from = (ed.buffer.revision(), inline);
        if stale || self.made_from != Some(made_from) {
            self.made_from = Some(made_from);
            let new_text;
            let (new, new_lines) = match &self.new {
                Some(side) => (side.text.as_str(), side.buffer.len_lines()),
                None => {
                    new_text = ed.buffer.contents();
                    (new_text.as_str(), ed.buffer.len_lines())
                }
            };
            let old_lines = self.old.as_ref().map_or(1, |side| side.buffer.len_lines());
            self.hunks = hunks(old, new);
            self.rows = rows(&self.hunks, old_lines, new_lines, inline);
        }
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(1));
    }

    /// The row showing `line` of the new text.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        self.rows.iter().position(|row| row.new == Some(line))
    }

    /// The first row of each change.
    pub fn hunk_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].changed && (i == 0 || !self.rows[i - 1].changed))
            .collect()
    }

    /// Scrolls so `row` shows a third of the way down.
    pub fn reveal(&mut self, row: usize) {
        self.current = Some(row);
        self.scroll = row.saturating_sub(self.height / 3);
    }

    /// Scrolls by `rows`, as far as the last row.
    /// The widest line of the rows in view, in columns; the working
    /// tree's new side is `editor`'s.
    pub fn widest_in_view(&self, editor: &Buffer) -> usize {
        let width = |buffer: &Buffer, line: usize| {
            if line < buffer.len_lines() {
                crate::text::vcol_of(buffer.line_chars(line), buffer.line_len(line))
            } else {
                0
            }
        };
        let new = self.new.as_ref().map_or(editor, |side| &side.buffer);
        self.rows
            .iter()
            .skip(self.scroll)
            .take(self.height)
            .flat_map(|row| {
                let old = self
                    .old
                    .as_ref()
                    .zip(row.old)
                    .map(|(side, line)| width(&side.buffer, line));
                [old, row.new.map(|line| width(new, line))]
            })
            .flatten()
            .max()
            .unwrap_or(0)
    }

    /// A read-only diff's columns scrolled `columns` sideways.
    pub fn scroll_sideways(&mut self, columns: isize, editor: &Buffer) {
        let widest = self.widest_in_view(editor);
        self.scroll_vcol =
            crate::text::scroll_sideways(self.scroll_vcol, columns, widest, self.width);
    }

    pub fn scroll_by(&mut self, rows: isize) {
        let max = self.rows.len().saturating_sub(1);
        self.scroll = self.scroll.saturating_add_signed(rows).min(max);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(rows: &[Row]) -> Vec<(Option<usize>, Option<usize>, bool)> {
        rows.iter().map(|r| (r.old, r.new, r.changed)).collect()
    }

    #[test]
    fn a_read_only_diff_scrolls_sideways_to_its_widest_line_in_view() {
        let wide = "y".repeat(40);
        let ed = Editor::new(Buffer::from_str(""));
        let mut doc = DiffDoc::default();
        let new = format!("a\n{wide}\n");
        doc.update("a\nb\n", Some(&new), &ed, Path::new("a.txt"), false);
        (doc.height, doc.width) = (10, 10);
        assert_eq!(doc.widest_in_view(&ed.buffer), 40);
        doc.scroll_sideways(6, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 6);
        doc.scroll_sideways(100, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 31);
        doc.scroll_sideways(-100, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 0);
    }

    #[test]
    fn rows_align_changed_lines() {
        // a b c d  ->  a B x c (b changed, x added, d removed)
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nx\nc\n";
        let hunks = hunks(old, new);
        let side = rows(&hunks, 5, 5, false);
        assert_eq!(
            lines(&side),
            [
                (Some(0), Some(0), false),
                (Some(1), Some(1), true),
                (None, Some(2), true),
                (Some(2), Some(3), false),
                (Some(3), None, true),
                (Some(4), Some(4), false),
            ]
        );
        let inline = rows(&hunks, 5, 5, true);
        assert_eq!(
            lines(&inline)[1..4],
            [
                (Some(1), None, true),
                (None, Some(1), true),
                (None, Some(2), true)
            ]
        );
        assert!(
            hunks[1].touches(4, 5),
            "removed d is marked on the line after it"
        );
    }

    #[test]
    fn a_new_file_is_one_added_hunk_and_the_same_text_none() {
        assert_eq!(
            hunks("", "a\nb\n"),
            [Hunk {
                old: 0..0,
                new: 0..2
            }]
        );
        assert_eq!(hunks("a\nb\n", "a\nb\n"), []);
    }

    #[test]
    fn a_doc_makes_its_rows_from_the_editor_and_scrolls_within_them() {
        // b became B, d was added.
        let ed = Editor::new(Buffer::from_str("a\nB\nc\nd\n"));
        let mut doc = DiffDoc::default();
        doc.update("a\nb\nc\n", None, &ed, Path::new("t.txt"), false);
        assert_eq!(
            lines(&doc.rows),
            [
                (Some(0), Some(0), false),
                (Some(1), Some(1), true),
                (Some(2), Some(2), false),
                (None, Some(3), true),
                (Some(3), Some(4), false),
            ]
        );
        assert_eq!(doc.row_of(3), Some(3));
        assert_eq!(doc.hunk_rows(), [1, 3]);

        // A change revealed shows a third of the way down.
        doc.height = 3;
        doc.reveal(3);
        assert_eq!((doc.current, doc.scroll), (Some(3), 2));
        doc.scroll_by(10);
        assert_eq!(doc.scroll, 4, "no further than the last row");
        doc.scroll_by(-10);
        assert_eq!(doc.scroll, 0);

        // Inline, the removed line comes before the one that replaced it.
        doc.update("a\nb\nc\n", None, &ed, Path::new("t.txt"), true);
        assert_eq!(doc.rows.len(), 6);
        assert_eq!(doc.row_of(1), Some(2));
        assert_eq!(doc.hunk_rows(), [1, 4]);
    }
}
