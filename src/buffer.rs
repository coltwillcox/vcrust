//! Rope-backed text storage and file I/O.

use std::{
    fs::{self, File},
    hash::Hasher,
    io::{self, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use ropey::Rope;

mod file;
mod format;
mod search;
#[cfg(test)]
mod tests;

pub use file::*;
pub use format::*;

const BOM: char = '\u{FEFF}';

/// Larger files open read-only without highlighting, git markers or minimap.
pub const LARGE_FILE: usize = 5 << 20;

/// Global revision numbers, so a revision identifies a buffer and its state.
fn next_revision() -> u64 {
    static REVISIONS: AtomicU64 = AtomicU64::new(1);
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

pub struct Buffer {
    text: Rope,
    path: Option<PathBuf>,
    /// Fingerprint as last read, written or acknowledged, to spot foreign
    /// writes (`None`: no file yet).
    disk: Option<u64>,
    /// The file was deleted.
    deleted: bool,
    /// `Untitled-N` number, without a path.
    untitled: usize,
    dirty: bool,
    line_ending: LineEnding,
    encoding: Encoding,
    /// Changes with every edit; see [`next_revision`].
    revision: u64,
    /// Over [`LARGE_FILE`]: read-only.
    large: bool,
    /// Lines changed since [`Buffer::take_changed`]: the first, and how many
    /// at the end are untouched.
    changed: Option<(usize, usize)>,
    /// Edits since [`Buffer::take_edits`], for folds and snippet stops; `None`
    /// if too many.
    edits: Option<Vec<Edit>>,
}

impl Buffer {
    /// Save with Encoding: the next save uses `encoding`.
    pub fn set_encoding(&mut self, encoding: Encoding) {
        if self.encoding != encoding {
            self.encoding = encoding;
            self.dirty = true;
            self.revision = next_revision();
        }
    }

    /// Copies `other`'s encoding and line endings.
    pub fn take_format(&mut self, other: &Buffer) {
        self.encoding = other.encoding;
        self.line_ending = other.line_ending;
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted
    }

    fn from_rope(mut text: Rope) -> Self {
        // Strip the BOM; save writes it back.
        let encoding = if text.len_chars() > 0 && text.char(0) == BOM {
            text.remove(0..1);
            Encoding::Utf8Bom
        } else {
            Encoding::Utf8
        };
        Self {
            line_ending: LineEnding::detect(&text),
            encoding,
            text,
            path: None,
            disk: None,
            deleted: false,
            untitled: 0,
            dirty: false,
            revision: next_revision(),
            changed: None,
            edits: Some(Vec::new()),
            large: false,
        }
    }

    /// A new `Untitled-<number>` file.
    pub fn untitled(number: usize) -> Self {
        let mut buffer = Self::from_rope(Rope::new());
        buffer.encoding = Encoding::for_new_files();
        buffer.untitled = number;
        buffer
    }

    /// `Untitled-N` number, without a path.
    pub fn untitled_number(&self) -> Option<usize> {
        self.path.is_none().then_some(self.untitled)
    }

    pub fn clear_path(&mut self) {
        self.path = None;
    }

    /// Sets the save path (Save As).
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    /// A buffer of `text` without a file.
    pub fn from_str(text: &str) -> Self {
        Self::from_rope(Rope::from_str(text))
    }

    /// Chars in `range`.
    pub fn slice(&self, range: Range<usize>) -> String {
        self.text.slice(range).to_string()
    }

    /// Undo can return to the saved state.
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Sets the line ending for new lines without converting (undo restores
    /// text itself).
    pub fn set_line_ending_kind(&mut self, ending: LineEnding) {
        self.line_ending = ending;
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whole text, line breaks included.
    pub fn contents(&self) -> String {
        self.text.to_string()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Converts all line breaks to `ending`, a lone `\r` too. Positions stay
    /// valid: each line keeps its place.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        if ending == self.line_ending {
            return;
        }
        // Break by break: replacing `\r\n` in the text would join a lone `\r`
        // and the `\r\n` after it (`\r\r\n`) into one.
        let text = self.text.to_string();
        let mut converted = String::with_capacity(text.len());
        for line in crate::diff::split_lines(&text) {
            let unbroken = line.trim_end_matches(['\r', '\n']);
            converted.push_str(unbroken);
            if unbroken.len() < line.len() {
                converted.push_str(ending.as_str());
            }
        }
        if converted != text {
            self.rebreak(&converted);
        }
        self.line_ending = ending;
    }

    /// Replaces the text with the same lines, broken differently (a line
    /// ending conversion, or its undo). Logs no edits, as every line keeps its
    /// place: what follows edits by char must be placed again.
    pub fn rebreak(&mut self, text: &str) {
        let text = Rope::from_str(text);
        debug_assert_eq!(text.len_lines(), self.text.len_lines());
        self.text = text;
        self.dirty = true;
        self.revision = next_revision();
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Opened over [`LARGE_FILE`]: view only.
    pub fn is_large(&self) -> bool {
        self.large
    }

    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Untitled-{}", self.untitled))
    }

    /// Unsaved edits (unlike [`Buffer::is_dirty`], ignoring deletion).
    pub fn is_edited(&self) -> bool {
        self.dirty
    }

    /// Unsaved edits, or the file was deleted.
    pub fn is_dirty(&self) -> bool {
        self.dirty || self.deleted
    }

    /// The text, to share with another thread: clones are cheap and don't
    /// change with later edits.
    pub fn rope(&self) -> &Rope {
        &self.text
    }

    /// Line count, at least 1 (a trailing break starts an empty line).
    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    /// The line's chars, without its break.
    pub fn line_chars(&self, line: usize) -> impl Iterator<Item = char> + '_ {
        self.text.line(line).chars().take(self.line_len(line))
    }

    pub fn len_chars(&self) -> usize {
        self.text.len_chars()
    }

    /// Line length in chars, without its break.
    pub fn line_len(&self, line: usize) -> usize {
        let slice = self.text.line(line);
        let len = slice.len_chars();
        if len == 0 {
            return 0;
        }
        let last = slice.char(len - 1);
        if last == '\n' && len >= 2 && slice.char(len - 2) == '\r' {
            len - 2
        } else if is_line_break(last) {
            len - 1
        } else {
            len
        }
    }

    /// (line, column) of a char index.
    pub fn line_col(&self, char_idx: usize) -> (usize, usize) {
        let line = self.text.char_to_line(char_idx);
        (line, char_idx - self.text.line_to_char(line))
    }

    /// The char at `char_idx`.
    pub fn char_at(&self, char_idx: usize) -> char {
        self.text.char(char_idx)
    }

    /// Char index of (line, column).
    pub fn char_idx(&self, line: usize, col: usize) -> usize {
        self.text.line_to_char(line) + col
    }

    /// Takes the lines changed since the last call: the first, and how many
    /// lines at the end no edit touched (counted from the end, so edits above
    /// leave them right).
    pub fn take_changed(&mut self) -> Option<(usize, usize)> {
        self.changed.take()
    }

    /// The first line changed since [`Buffer::take_changed`] last took it.
    pub fn changed_from(&self) -> Option<usize> {
        self.changed.map(|(from, _)| from)
    }

    /// Takes edits since the last call, oldest first; `None` if too many
    /// (dependents should restart).
    pub fn take_edits(&mut self) -> Option<Vec<Edit>> {
        self.edits.replace(Vec::new())
    }

    fn log_edit(&mut self, edit: Edit) {
        if let Some(edits) = &mut self.edits {
            if edits.len() >= MAX_EDITS {
                self.edits = None;
            } else {
                edits.push(edit);
            }
        }
    }

    /// Notes an edit of lines `first..=last`, as they are after it.
    fn mark_changed(&mut self, first: usize, last: usize) {
        let tail = self.text.len_lines() - 1 - last;
        self.changed = Some(match self.changed {
            Some((from, untouched)) => (from.min(first), untouched.min(tail)),
            None => (first, tail),
        });
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        let line = self.text.char_to_line(char_idx);
        let before = (self.text.len_lines(), self.text.len_chars());
        self.text.insert(char_idx, text);
        let added_lines = self.text.len_lines() - before.0;
        // A break after a `\r` joins them as `\r\n`: the line before changes.
        self.mark_changed(line.saturating_sub(1), line + added_lines);
        self.log_edit(Edit {
            at: char_idx,
            removed: 0,
            added: self.text.len_chars() - before.1,
            line,
            removed_lines: 0,
            added_lines: self.text.len_lines() - before.0,
        });
        self.dirty = true;
        self.revision = next_revision();
    }

    pub fn remove(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let line = self.text.char_to_line(range.start);
        let removed_lines = self.text.char_to_line(range.end) - line;
        let (at, removed) = (range.start, range.len());
        self.text.remove(range);
        // Removing between `\r` and `\n` joins them: the line before changes.
        self.mark_changed(
            line.saturating_sub(1),
            (line + 1).min(self.text.len_lines() - 1),
        );
        self.log_edit(Edit {
            at,
            removed,
            added: 0,
            line,
            removed_lines,
            added_lines: 0,
        });
        self.dirty = true;
        self.revision = next_revision();
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.text.to_string()
    }
}

/// Max edits kept for [`Buffer::take_edits`].
const MAX_EDITS: usize = 10_000;

/// At char `at`, `removed` chars replaced by `added`; from `line`,
/// `removed_lines` breaks replaced by `added_lines`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: usize,
    pub added: usize,
    pub line: usize,
    pub removed_lines: usize,
    pub added_lines: usize,
}

/// Line breaks as ropey's `cr_lines` and language servers count them.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r')
}
