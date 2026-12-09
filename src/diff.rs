//! Diff model: working tree vs. index, or index vs. `HEAD`; side by side
//! aligned, or inline.

use std::{ops::Range, path::Path, time::Instant};

use gix::diff::blob::{Algorithm, Diff, InternedInput};

use crate::{buffer::Buffer, editor::Editor, syntax::Highlighter};

/// What a diff tab compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffKind {
    /// Index vs. working tree; the right side is the editable file.
    WorkingTree,
    /// `HEAD` vs. index; read-only.
    Staged,
    /// A commit vs. its first parent; read-only, file needn't exist.
    Commit(gix::ObjectId),
    /// Conflicts resolved as current vs. as incoming; read-only.
    Conflicts,
}

impl DiffKind {
    /// Tab label: `main.rs (Working Tree)`, `main.rs (2776ab5)`.
    pub fn label(self) -> String {
        match self {
            Self::WorkingTree => "Working Tree".into(),
            Self::Staged => "Index".into(),
            Self::Commit(id) => id.to_hex_with_len(7).to_string(),
            Self::Conflicts => "Current ↔ Incoming".into(),
        }
    }

    /// Both sides from git: keys scroll, nothing edits.
    pub fn read_only(self) -> bool {
        !matches!(self, Self::WorkingTree)
    }
}

/// 0-based lines `old` became `new`; one is empty for pure adds or removes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

impl Hunk {
    /// Its line in the new text (for removals, the following line).
    pub fn line(&self) -> usize {
        self.new.start
    }

    /// Whether new `line` is in it (or carries a removal marker).
    pub fn touches(&self, line: usize, line_count: usize) -> bool {
        if self.new.is_empty() {
            let at = self.new.start.min(line_count.saturating_sub(1));
            line == at
        } else {
            self.new.contains(&line)
        }
    }
}

/// Line changes from `old` to `new` (histogram diff).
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

/// A diff row: old and new line (`None`: filler).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub changed: bool,
}

/// Rows for `hunks`. Side by side pairs changed lines; inline lists removals
/// then additions.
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

/// A side's text and highlighting.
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

    /// Highlights up to `end`. Returns whether done by `deadline`.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }
}

/// Diff tab state.
#[derive(Default)]
pub struct DiffDoc {
    pub old: Option<Side>,
    /// The index text for staged diffs (the working tree uses the editor).
    pub new: Option<Side>,
    pub rows: Vec<Row>,
    pub hunks: Vec<Hunk>,
    /// Editor revision and layout the rows were built from.
    made_from: Option<(u64, bool)>,
    /// First visible row.
    pub scroll: usize,
    /// Horizontal scroll of a staged diff.
    pub scroll_vcol: usize,
    /// Cursor at last draw; the view follows its moves.
    pub last_cursor: Option<(usize, usize)>,
    /// Visible rows at last draw, for paging.
    pub height: usize,
    /// Text columns per side at last draw.
    pub width: usize,
    /// First row of the last change visited (Alt+F5).
    pub current: Option<usize>,
}

impl DiffDoc {
    /// Updates sides and rows for `old` and the new text (the editor's, or
    /// `index` when staged).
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

    /// Row showing new `line`.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        self.rows.iter().position(|row| row.new == Some(line))
    }

    /// First row of each change.
    pub fn hunk_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].changed && (i == 0 || !self.rows[i - 1].changed))
            .collect()
    }

    /// Scrolls `row` to a third of the way down.
    pub fn reveal(&mut self, row: usize) {
        self.current = Some(row);
        self.scroll = row.saturating_sub(self.height / 3);
    }

    /// Widest visible line, in columns; the working tree side is `editor`.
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

    /// Scrolls a read-only diff `columns` sideways.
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
        // a b c d -> a B x c (b changed, x added, d removed)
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
        // b became B, d removed.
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

        // Revealed a third of the way down.
        doc.height = 3;
        doc.reveal(3);
        assert_eq!((doc.current, doc.scroll), (Some(3), 2));
        doc.scroll_by(10);
        assert_eq!(doc.scroll, 4, "no further than the last row");
        doc.scroll_by(-10);
        assert_eq!(doc.scroll, 0);

        // Inline: removal before its replacement.
        doc.update("a\nb\nc\n", None, &ed, Path::new("t.txt"), true);
        assert_eq!(doc.rows.len(), 6);
        assert_eq!(doc.row_of(1), Some(2));
        assert_eq!(doc.hunk_rows(), [1, 4]);
    }
}
