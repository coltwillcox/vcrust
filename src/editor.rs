//! Editor state: a buffer, cursor and scrolling.

use std::{path::Path, time::Instant};

use crate::{
    buffer::Buffer,
    git::LineMarker,
    history::{EditKind, History, Step},
    language::{self, Comment},
    syntax::Highlighter,
    text,
};

/// A buffer position; `col` counts chars, not cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

/// Cursor and view, to restore (Esc after a go-to-line preview).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
    cursor: Position,
    anchor: Option<Position>,
    scroll_line: usize,
    scroll_vcol: usize,
}

impl ViewState {
    /// Moved with `edits` (each with whether it began at its line's start):
    /// lines added or removed above take the cursor, selection and scroll
    /// with their text, as in the group editing it.
    pub fn follow_edits(&mut self, edits: &[(crate::buffer::Edit, bool)]) {
        for (edit, at_start) in edits {
            let line = |line: usize| moved_line(line, edit, *at_start).unwrap_or(edit.line);
            self.cursor.line = line(self.cursor.line);
            if let Some(anchor) = &mut self.anchor {
                anchor.line = line(anchor.line);
            }
            self.scroll_line = line(self.scroll_line);
        }
    }

    /// A restored session's cursor and scroll.
    pub fn at(line: usize, col: usize, scroll_line: usize, scroll_vcol: usize) -> Self {
        Self {
            cursor: Position { line, col },
            anchor: None,
            scroll_line,
            scroll_vcol,
        }
    }

    pub fn scroll(&self) -> (usize, usize) {
        (self.scroll_line, self.scroll_vcol)
    }

    /// Cursor line and column.
    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor.line, self.cursor.col)
    }
}

/// Word highlight skips larger files and stops at this many occurrences.
const OCCURRENCES_MAX_CHARS: usize = 4 << 20;
const OCCURRENCES_LIMIT: usize = 10_000;

/// Max lines an indent guide search scans each way.
const GUIDE_SCAN_LINES: usize = 500;

/// Max lines a bracket search scans each way.
const BRACKET_SCAN_LINES: usize = 5000;

/// Lines per wheel step.
const WHEEL_LINES: usize = 3;

mod bookmarks;
mod brackets;
mod breakpoints;
mod carets;
mod code_lens;
mod column_select;
mod conflict;
mod editing;
mod expand;
mod fold;
mod git_hunks;
mod line_ops;
mod motion;
mod saving;
mod semantic;
mod sticky;
mod tabstops;
mod undo;
mod viewport;
mod wrap;

pub(crate) use bookmarks::moved_line;
pub use breakpoints::{Breakpoint, BreakpointField};
pub use carets::Caret;
pub use code_lens::CodeLens;
pub use conflict::{Conflict, ConflictAction, Resolution};
pub use viewport::GLIDE_FRAME;
pub use wrap::Row;

/// What the enclosing pair depends on: the text, the cursor, and how far
/// highlighting (which tells code brackets from those in strings) has got.
type EnclosingKey = (u64, Position, usize);

/// A bracket pair, opener first.
type Pair = (Position, Position);

pub struct Editor {
    pub buffer: Buffer,
    cursor: Position,
    /// Selection anchor; the cursor is the moving end.
    anchor: Option<Position>,
    /// Visual column kept across vertical moves.
    desired_vcol: usize,
    /// First visible line.
    scroll_line: usize,
    /// Its top visible row, when wrapped.
    scroll_row: usize,
    /// The view gliding to `scroll_line` / `scroll_row` (`editor.smoothScrolling`).
    glide: Option<viewport::Glide>,
    /// The next scroll lands at once: the wheel, a dragged slider.
    snap_scroll: bool,
    /// Word wrap: long lines go on in the rows below.
    wrap: bool,
    /// Wrap at this column if the view is wider (`editor.wordWrapColumn`).
    wrap_column: usize,
    /// Rows as last laid out.
    view_rows: Vec<Row>,
    /// The text's revision they were laid out for.
    view_rows_revision: u64,
    /// Wrapped vertical moves: screen column to keep, and where the cursor was
    /// placed (other positions reset it).
    desired_x: Option<(usize, Position)>,
    /// First visible visual column.
    scroll_vcol: usize,
    viewport_width: usize,
    viewport_height: usize,
    /// Scroll the cursor into view on the next render. Wheel scrolling leaves
    /// it unset.
    follow_cursor: bool,
    /// With `follow_cursor`: center rather than scroll to the nearest edge.
    center_cursor: bool,
    /// The cursor was last placed by a click: no surrounding lines kept.
    placed_by_mouse: bool,
    /// Index content, if tracked.
    git_base: Option<String>,
    /// Gutter markers vs. `git_base`, and their revision.
    markers: Vec<Option<LineMarker>>,
    markers_revision: Option<u64>,
    /// A big file's diff against `git_base`, followed edit by edit.
    live_diff: Option<crate::diff::LiveDiff>,
    /// When the markers were last followed rather than diffed whole: a
    /// whole diff is due once edits pause.
    markers_followed: Option<std::time::Instant>,
    /// The enclosing bracket pair, and what it was found for.
    enclosing_cache: std::cell::Cell<Option<(EnclosingKey, Option<Pair>)>>,
    /// Merge conflicts, and the revision they were found in.
    conflicts_cache: std::cell::RefCell<Option<(u64, Vec<conflict::Conflict>)>>,
    highlighter: Highlighter,
    /// Occurrences of the word under the cursor, with revision and word.
    occurrences: Vec<std::ops::Range<usize>>,
    /// What they are of: revision, word and lines searched.
    occurrences_of: Option<(u64, String, std::ops::Range<usize>)>,
    history: History,
    /// Comment style for Ctrl+/.
    comment: Option<Comment>,
    /// Folded regions (first line, last hidden line), sorted.
    folds: Vec<(usize, usize)>,
    /// Edits followed since the app last took them, each with whether it
    /// began at its line's start; `None` once the buffer was replaced.
    followed: Option<Vec<(crate::buffer::Edit, bool)>>,
    /// The same, for the views other groups keep of it.
    followed_views: Vec<(crate::buffer::Edit, bool)>,
    /// Server folding ranges and their revision.
    fold_ranges: Option<(u64, Vec<(usize, usize)>)>,
    /// Active snippet's tab stops.
    snippet: Option<tabstops::Session>,
    /// The language server's code lenses, the lines they are over, the
    /// revision asked for, and which set they are.
    code_lenses: Vec<CodeLens>,
    /// The language server's semantic tokens.
    semantic: Option<semantic::Semantic>,
    /// Bookmarked lines, in order, and whether the saved ones came.
    bookmarks: Vec<usize>,
    /// Each bookmark's line as chars: its start and its end (before the
    /// line break), moved edit by edit.
    bookmark_spans: Vec<(usize, usize)>,
    bookmarks_restored: bool,
    /// Breakpoints by line, their lines as chars (as bookmarks'), and
    /// whether the saved ones came.
    breakpoints: Vec<Breakpoint>,
    breakpoint_spans: Vec<(usize, usize)>,
    breakpoints_restored: bool,
    /// The column selection the carets make, if they still do.
    column_box: Option<column_select::ColumnBox>,
    lens_lines: Vec<usize>,
    code_lens_revision: Option<u64>,
    code_lens_generation: u64,
    /// Language override (Change Language Mode).
    language: Option<&'static str>,
    /// Indentation override (Indent Using...).
    indent_spaces: Option<bool>,
    /// Other carets (multiple cursors), valid at `carets_revision`.
    carets: Vec<Caret>,
    carets_revision: u64,
    /// The word Ctrl+D started from, matched whole.
    carets_word: Option<(String, Option<(Position, Position)>)>,
    /// Expand Selection's steps, for Shrink.
    expansion: Option<expand::Expansion>,
    /// The server's selection ranges: revision, where asked, innermost first.
    server_selection: Option<(u64, Position, Vec<std::ops::Range<usize>>)>,
}

impl Editor {
    pub fn new(buffer: Buffer) -> Self {
        let first_line: String = buffer.line_chars(0).collect();
        let highlighter = highlighter_for(&buffer, &first_line);
        let comment = comment_for(&buffer, &highlighter);
        Self {
            buffer,
            cursor: Position::default(),
            anchor: None,
            desired_vcol: 0,
            scroll_line: 0,
            scroll_row: 0,
            glide: None,
            snap_scroll: false,
            wrap: false,
            wrap_column: usize::MAX,
            view_rows: Vec::new(),
            view_rows_revision: 0,
            desired_x: None,
            scroll_vcol: 0,
            viewport_width: 1,
            viewport_height: 1,
            follow_cursor: true,
            center_cursor: false,
            placed_by_mouse: false,
            git_base: None,
            markers: Vec::new(),
            markers_revision: None,
            live_diff: None,
            markers_followed: None,
            enclosing_cache: Default::default(),
            conflicts_cache: Default::default(),
            occurrences: Vec::new(),
            occurrences_of: None,
            highlighter,
            history: History::default(),
            comment,
            folds: Vec::new(),
            followed: Some(Vec::new()),
            followed_views: Vec::new(),
            fold_ranges: None,
            snippet: None,
            code_lenses: Vec::new(),
            semantic: None,
            column_box: None,
            bookmarks: Vec::new(),
            bookmark_spans: Vec::new(),
            bookmarks_restored: false,
            breakpoints: Vec::new(),
            breakpoint_spans: Vec::new(),
            breakpoints_restored: false,
            lens_lines: Vec::new(),
            code_lens_revision: None,
            code_lens_generation: 0,
            language: None,
            indent_spaces: None,
            carets: Vec::new(),
            carets_revision: 0,
            carets_word: None,
            expansion: None,
            server_selection: None,
        }
    }

    /// The settings for its language: `"[id]"`'s in settings.json over the
    /// rest.
    pub fn settings(&self) -> std::sync::Arc<crate::settings::Settings> {
        crate::settings::current().for_language(&language::language_id(self.language()))
    }

    /// The override, else by file name.
    pub fn language(&self) -> &'static str {
        self.language.unwrap_or_else(|| {
            self.buffer
                .path()
                .map_or("Plain Text", language::language_name)
        })
    }

    /// Overrides the language for highlighting and comments.
    pub fn set_language(&mut self, language: &'static str) {
        self.language = Some(language);
        let sample = language::sample_name(language).filter(|_| !self.buffer.is_large());
        self.highlighter = Highlighter::new(sample.map(Path::new), "");
        self.comment = language::comment(language);
    }

    /// Indent Using Spaces / Tabs.
    pub fn set_indent_spaces(&mut self, spaces: bool) {
        self.indent_spaces = Some(spaces);
    }

    pub fn highlighter(&self) -> &Highlighter {
        &self.highlighter
    }

    /// Highlights up to `end` (exclusive) from the first edited line until
    /// `deadline`. Returns whether done.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        if let Some((from, tail)) = self.buffer.take_changed() {
            let lines = self.buffer.len_lines();
            self.highlighter.edited(from, tail, lines);
        }
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }

    /// Lines a tab not shown is highlighted to ahead of being shown, from
    /// `top`: a view of `rows` rows (its own, once drawn), and as many below,
    /// for the minimap's two lines a row.
    fn ahead(&self, top: usize, rows: usize) -> usize {
        let rows = match self.viewport_height() {
            1 => rows,
            own => own,
        };
        top + 2 * rows
    }

    /// Whether [`Editor::highlight_ahead`] has work to do.
    pub fn highlight_ahead_pending(&self, top: usize, rows: usize) -> bool {
        self.highlighter
            .pending(&self.buffer, self.ahead(top, rows))
    }

    /// Highlights a tab not shown, as far as it would show from `top` (see
    /// [`Editor::ahead`]): lines nearby on this thread until `deadline`,
    /// further ones by a worker. Returns whether done or left to it.
    pub fn highlight_ahead(&mut self, top: usize, rows: usize, deadline: Instant) -> bool {
        let end = self.ahead(top, rows);
        self.highlight(end, deadline)
    }

    pub fn cursor(&self) -> Position {
        self.cursor
    }

    /// Whether there is nothing to undo, for tests.
    #[cfg(test)]
    pub fn undo_empty(&self) -> bool {
        self.history.top_id() == 0
    }

    /// The first cursor or anchor (the primary's, then the other carets')
    /// outside the text, for tests.
    #[cfg(test)]
    pub fn invalid_position(&self) -> Option<String> {
        let valid =
            |p: Position| p.line <= self.last_line() && p.col <= self.buffer.line_len(p.line);
        let primary = [("cursor", Some(self.cursor)), ("anchor", self.anchor)];
        let others = self
            .carets()
            .iter()
            .flat_map(|c| [("caret", Some(c.cursor)), ("caret anchor", c.anchor)]);
        primary
            .into_iter()
            .chain(others)
            .find_map(|(what, p)| p.filter(|&p| !valid(p)).map(|p| format!("{what} {p:?}")))
    }

    /// Cursor visual column.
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

    // ── Selection ───────────────────────────────────────────────────────

    /// Selection, start first; `None` if empty.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let anchor = self.anchor.filter(|&a| a != self.cursor)?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// Selected char count.
    pub fn selected_chars(&self) -> usize {
        self.selection()
            .map_or(0, |(start, end)| self.idx(end) - self.idx(start))
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    /// Ctrl+A.
    pub fn select_all(&mut self) {
        self.carets.clear();
        self.anchor = Some(Position::default());
        self.move_doc_end();
    }

    /// Double click: the word, space run or punctuation run at the cursor.
    pub fn select_word(&mut self) {
        let chars: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        if chars.is_empty() {
            return;
        }
        let class = char_class;
        let at = self.cursor.col.min(chars.len() - 1);
        let kind = class(chars[at]);
        let start = (0..at)
            .rev()
            .find(|&i| class(chars[i]) != kind)
            .map_or(0, |i| i + 1);
        let end = (at..chars.len())
            .find(|&i| class(chars[i]) != kind)
            .unwrap_or(chars.len());
        self.anchor = Some(Position {
            line: self.cursor.line,
            col: start,
        });
        self.set_col(end);
    }

    /// Triple click: the line with its break.
    pub fn select_line(&mut self) {
        let line = self.cursor.line;
        self.anchor = Some(Position { line, col: 0 });
        if line < self.last_line() {
            self.cursor.line = line + 1;
            self.set_col(0);
        } else {
            self.set_col(self.current_line_len());
        }
    }

    fn idx(&self, p: Position) -> usize {
        self.buffer.char_idx(p.line, p.col)
    }

    /// The position of char `idx`: one inside a `\r\n` is at the line's
    /// end.
    fn position_of(&self, idx: usize) -> Position {
        let (line, col) = self.buffer.line_col(idx);
        Position {
            line,
            col: col.min(self.buffer.line_len(line)),
        }
    }

    /// Selection as char indexes.
    pub fn selection_range(&self) -> Option<std::ops::Range<usize>> {
        self.selection()
            .map(|(start, end)| self.idx(start)..self.idx(end))
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection_range().map(|range| self.buffer.slice(range))
    }

    /// Char range of the word (letters, digits, `_`) at the cursor.
    pub fn word_range_at_cursor(&self) -> Option<std::ops::Range<usize>> {
        let chars: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        let is_word = |c: &char| char_class(*c) == 0;
        let col = self.cursor.col.min(chars.len());
        let start = chars[..col]
            .iter()
            .rposition(|c| !is_word(c))
            .map_or(0, |i| i + 1);
        let end = chars[col..]
            .iter()
            .position(|c| !is_word(c))
            .map_or(chars.len(), |i| col + i);
        let line_start = self.buffer.char_idx(self.cursor.line, 0);
        (start < end).then(|| line_start + start..line_start + end)
    }

    /// Whole-word occurrences in `lines` of the word at the cursor; none with
    /// a selection or in very large files. Only the lines shown are searched,
    /// so typing in a big file doesn't rescan it all.
    pub fn word_occurrences(&mut self, lines: std::ops::Range<usize>) -> &[std::ops::Range<usize>] {
        let word = self
            .word_range_at_cursor()
            .filter(|_| self.anchor.is_none_or(|a| a == self.cursor))
            .filter(|_| self.buffer.len_chars() <= OCCURRENCES_MAX_CHARS)
            .map(|range| self.buffer.slice(range));
        let Some(word) = word else {
            self.occurrences_of = None;
            self.occurrences.clear();
            return &[];
        };
        let key = (self.buffer.revision(), word, lines);
        if self.occurrences_of.as_ref() != Some(&key) {
            self.occurrences = self
                .buffer
                .whole_words_in(&key.1, key.2.clone(), OCCURRENCES_LIMIT);
            self.occurrences_of = Some(key);
        }
        &self.occurrences
    }

    /// Moves the cursor to 0-based `line`, `col` (clamped), centering if off
    /// screen.
    pub fn go_to(&mut self, line: usize, col: usize) {
        self.carets.clear();
        self.anchor = None;
        self.cursor.line = line.min(self.last_line());
        self.set_col(col.min(self.current_line_len()));
        self.center_cursor = true;
    }

    /// Selects a char range, cursor at its end, centering if off screen.
    pub fn select_range(&mut self, range: std::ops::Range<usize>) {
        self.carets.clear();
        self.anchor = Some(self.position_of(range.start));
        self.cursor = self.position_of(range.end);
        self.set_col(self.cursor.col);
        self.center_cursor = true;
    }

    /// Moves the cursor to `p`, dropping the selection.
    fn place(&mut self, p: Position) {
        self.anchor = None;
        self.cursor.line = p.line;
        self.set_col(p.col);
    }

    /// Replaces the selection with `inserted` as a new undo step that same-kind
    /// edits join. Returns whether there was one.
    fn replace_selection(&mut self, kind: EditKind, inserted: &str) -> bool {
        let Some((start, end)) = self.selection() else {
            return false;
        };
        let before = self.cursor;
        let (from, to) = (self.idx(start), self.idx(end));
        let removed = self.buffer.slice(from..to);
        self.buffer.remove(from..to);
        self.buffer.insert(from, inserted);
        let (line, col) = self.buffer.line_col(from + inserted.chars().count());
        self.place(Position { line, col });
        self.history.seal();
        self.record(kind, from, removed, inserted.into(), before);
        true
    }

    /// Lines to indent: a selection ending at column 0 excludes that line;
    /// without one, the cursor's.
    fn selected_lines(&self) -> std::ops::RangeInclusive<usize> {
        match self.selection() {
            Some((start, end)) if end.col == 0 && end.line > start.line => {
                start.line..=end.line - 1
            }
            Some((start, end)) => start.line..=end.line,
            None => self.cursor.line..=self.cursor.line,
        }
    }

    // ── Lines ───────────────────────────────────────────────────────────

    // ── Clipboard ───────────────────────────────────────────────────────

    // ── Words ───────────────────────────────────────────────────────────

    // ── Movement ────────────────────────────────────────────────────────

    // ── Editing ─────────────────────────────────────────────────────────

    pub fn cursor_index(&self) -> usize {
        self.cursor_idx()
    }

    fn cursor_idx(&self) -> usize {
        self.buffer.char_idx(self.cursor.line, self.cursor.col)
    }

    // ── Indent guides ───────────────────────────────────────────────────

    // ── Brackets ────────────────────────────────────────────────────────

    // ── Viewport ────────────────────────────────────────────────────────
}

/// The file's grammar; none for large files.
fn highlighter_for(buffer: &Buffer, first_line: &str) -> Highlighter {
    let path = buffer.path().filter(|_| !buffer.is_large());
    Highlighter::new(path, first_line)
}

/// Comment style by file name, else by the detected grammar.
fn comment_for(buffer: &Buffer, highlighter: &Highlighter) -> Option<Comment> {
    buffer
        .path()
        .and_then(|path| language::comment(language::language_name(path)))
        .or_else(|| highlighter.syntax_name().and_then(language::comment))
}

/// Closer for an opener.
fn closer_of(c: char) -> Option<char> {
    match c {
        '{' => Some('}'),
        '(' => Some(')'),
        '[' => Some(']'),
        _ => None,
    }
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '\'' | '`')
}

/// Opener for a closer.
fn opener_of(c: char) -> Option<char> {
    match c {
        '}' => Some('{'),
        ')' => Some('('),
        ']' => Some('['),
        _ => None,
    }
}

/// Char class (word, space, punctuation) for word moves and double clicks.
fn char_class(c: char) -> u8 {
    if c.is_alphanumeric() || c == '_' {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}

/// Applies or reverts a step.
fn apply(buffer: &mut Buffer, step: &Step, revert: bool) {
    let replace = |buffer: &mut Buffer, at: usize, old: &str, new: &str| {
        buffer.remove(at..at + old.chars().count());
        buffer.insert(at, new);
    };
    if let Some((before, after)) = step.line_endings {
        // One change, the whole text.
        for change in &step.changes {
            buffer.rebreak(if revert {
                &change.removed
            } else {
                &change.inserted
            });
        }
        buffer.set_line_ending_kind(if revert { before } else { after });
        return;
    }
    if revert {
        for change in step.changes.iter().rev() {
            replace(buffer, change.at, &change.inserted, &change.removed);
        }
    } else {
        for change in &step.changes {
            replace(buffer, change.at, &change.removed, &change.inserted);
        }
    }
}

#[cfg(test)]
mod tests;
