//! Editor state: a buffer plus cursor and viewport scrolling.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use crate::{
    buffer::{Buffer, Encoding, LineEnding},
    clipboard::Clip,
    git::{self, LineMarker},
    history::{Change, EditKind, History, Step},
    language::{self, Comment},
    syntax::Highlighter,
    text,
};

/// A position in the buffer. `col` counts chars, not terminal cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub col: usize,
}

/// Where the cursor and the view are, to come back to (Esc after a go to
/// line preview).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
    cursor: Position,
    anchor: Option<Position>,
    scroll_line: usize,
    scroll_vcol: usize,
}

impl ViewState {
    /// A cursor at `line`, `col`, the view scrolled to `scroll_line`,
    /// `scroll_vcol` (a session restored).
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

    /// The cursor's line and column.
    pub fn cursor(&self) -> (usize, usize) {
        (self.cursor.line, self.cursor.col)
    }
}

/// Word highlight leaves files over this many chars alone, and stops at
/// this many occurrences.
const OCCURRENCES_MAX_CHARS: usize = 4 << 20;
const OCCURRENCES_LIMIT: usize = 10_000;

/// Lines an indent guide search looks through at most, each way.
const GUIDE_SCAN_LINES: usize = 500;

/// Lines a bracket search looks through at most, each way.
const BRACKET_SCAN_LINES: usize = 5000;

/// Mouse wheel step, in lines (VS Code's default).
const WHEEL_LINES: usize = 3;

mod conflict;
mod fold;
mod sticky;
mod tabstops;
mod wrap;

pub use conflict::{Conflict, ConflictAction, Resolution};
pub use wrap::Row;

pub struct Editor {
    pub buffer: Buffer,
    cursor: Position,
    /// The other end of the selection; the cursor is the end that moves.
    anchor: Option<Position>,
    /// Visual column the cursor tries to return to when moving vertically.
    desired_vcol: usize,
    /// First visible line.
    scroll_line: usize,
    /// Which of its rows is at the top, the line wrapped.
    scroll_row: usize,
    /// Word wrap: long lines go on in the rows below.
    wrap: bool,
    /// The view's rows, as last laid out.
    view_rows: Vec<Row>,
    /// Moving up and down with wrap: the column on screen to keep to, and
    /// where the cursor was put (another place forgets it).
    desired_x: Option<(usize, Position)>,
    /// First visible visual column.
    scroll_vcol: usize,
    viewport_width: usize,
    viewport_height: usize,
    /// Set by cursor moves and edits: the next render scrolls the cursor into
    /// view. Mouse wheel scrolling leaves it unset so the view can move away
    /// from the cursor.
    follow_cursor: bool,
    /// With `follow_cursor`: a cursor out of view is brought to the middle
    /// of it rather than to its nearest edge.
    center_cursor: bool,
    /// The file's content in the git index, if tracked.
    git_base: Option<String>,
    /// Gutter markers against `git_base`, and the buffer revision they are for.
    markers: Vec<Option<LineMarker>>,
    markers_revision: Option<u64>,
    highlighter: Highlighter,
    /// The word under the cursor's occurrences, and the revision and word
    /// they are for.
    occurrences: Vec<std::ops::Range<usize>>,
    occurrences_of: Option<(u64, String)>,
    history: History,
    /// How Ctrl+/ comments out lines in this file's language.
    comment: Option<Comment>,
    /// Folded regions: each one's first line and its last (hidden) one,
    /// sorted.
    folds: Vec<(usize, usize)>,
    /// The language server's folding ranges, and the revision they are of.
    fold_ranges: Option<(u64, Vec<(usize, usize)>)>,
    /// A snippet being filled in: its tab stops.
    snippet: Option<tabstops::Session>,
    /// The language picked for it (Change Language Mode), over its name's.
    language: Option<&'static str>,
    /// Spaces or tabs picked for it (Indent Using...), over what is found.
    indent_spaces: Option<bool>,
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
            wrap: false,
            view_rows: Vec::new(),
            desired_x: None,
            scroll_vcol: 0,
            viewport_width: 1,
            viewport_height: 1,
            follow_cursor: true,
            center_cursor: false,
            git_base: None,
            markers: Vec::new(),
            markers_revision: None,
            occurrences: Vec::new(),
            occurrences_of: None,
            highlighter,
            history: History::default(),
            comment,
            folds: Vec::new(),
            fold_ranges: None,
            snippet: None,
            language: None,
            indent_spaces: None,
        }
    }

    /// Its language mode: the one picked, else its file name's.
    pub fn language(&self) -> &'static str {
        self.language.unwrap_or_else(|| {
            self.buffer
                .path()
                .map_or("Plain Text", language::language_name)
        })
    }

    /// Change Language Mode: highlighted and commented as `language`.
    pub fn set_language(&mut self, language: &'static str) {
        self.language = Some(language);
        let sample = language::sample_name(language).filter(|_| !self.buffer.is_large());
        self.highlighter = Highlighter::new(sample.map(Path::new), "");
        self.comment = language::comment(language);
    }

    /// Indent Using Spaces / Tabs, for this document.
    pub fn set_indent_spaces(&mut self, spaces: bool) {
        self.indent_spaces = Some(spaces);
    }

    /// Convert Indentation to Spaces / Tabs: every line's leading
    /// whitespace redone so (a tab's width of spaces to a tab), as one undo
    /// step; then indenting so too. How many lines changed.
    pub fn convert_indentation(&mut self, spaces: bool) -> usize {
        let size = text::tab_size();
        let mut edits = Vec::new();
        for line in 0..self.buffer.len_lines() {
            let lead: String = self
                .buffer
                .line_chars(line)
                .take_while(|&c| c == ' ' || c == '\t')
                .collect();
            let width = lead.chars().fold(0, |w, c| match c {
                '\t' => (w / size + 1) * size,
                _ => w + 1,
            });
            let redone = if spaces {
                " ".repeat(width)
            } else {
                "\t".repeat(width / size) + &" ".repeat(width % size)
            };
            if redone != lead {
                let start = self.buffer.char_idx(line, 0);
                edits.push((start..start + lead.chars().count(), redone));
            }
        }
        let changed = edits.len();
        self.replace_ranges(edits);
        self.indent_spaces = Some(spaces);
        changed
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

    /// What the gutter markers compare against: the file in the index.
    pub fn git_base(&self) -> Option<&str> {
        self.git_base.as_deref()
    }

    /// The changes against the git base, as the gutter marks them.
    pub fn change_hunks(&self) -> Vec<crate::diff::Hunk> {
        match &self.git_base {
            Some(base) if !self.buffer.is_large() => {
                crate::diff::hunks(base, &self.buffer.contents())
            }
            _ => Vec::new(),
        }
    }

    /// The changes the selection's lines touch, else the one at the
    /// cursor's line (VS Code's "selected ranges").
    pub fn selected_hunks(&self) -> Vec<crate::diff::Hunk> {
        let (first, last) = match self.selection() {
            Some((start, end)) => (start.line, end.line),
            None => (self.cursor.line, self.cursor.line),
        };
        let lines = self.buffer.len_lines();
        self.change_hunks()
            .into_iter()
            .filter(|hunk| {
                if hunk.new.is_empty() {
                    (first..=last).contains(&hunk.new.start.min(lines - 1))
                } else {
                    hunk.new.start <= last && hunk.new.end > first
                }
            })
            .collect()
    }

    /// The git base with `hunks` of the current text in it: what the
    /// index holds once those changes are staged. `None` without a base.
    pub fn base_with(&self, hunks: &[crate::diff::Hunk]) -> Option<String> {
        let base = self.git_base.as_ref()?;
        let current = self.buffer.contents();
        // The lines as the diff counts them, each with its line break.
        let old: Vec<&str> = base.split_inclusive('\n').collect();
        let new: Vec<&str> = current.split_inclusive('\n').collect();
        let mut hunks = hunks.to_vec();
        hunks.sort_by_key(|hunk| hunk.old.start);
        let mut text = String::with_capacity(base.len());
        let mut at = 0;
        for hunk in &hunks {
            text.extend(old[at..hunk.old.start].iter().copied());
            text.extend(new[hunk.new.clone()].iter().copied());
            at = hunk.old.end;
        }
        text.extend(old[at..].iter().copied());
        Some(text)
    }

    /// Puts the git base's lines back in place of `hunks` (VS Code's
    /// Revert Change), as one step of undo.
    pub fn revert_hunks(&mut self, hunks: &[crate::diff::Hunk]) {
        let Some(base) = self.git_base.clone() else {
            return;
        };
        let old: Vec<&str> = base.split_inclusive('\n').collect();
        let line_start = |line: usize| {
            if line < self.buffer.len_lines() {
                self.buffer.char_idx(line, 0)
            } else {
                self.buffer.len_chars()
            }
        };
        let edits = hunks
            .iter()
            .map(|hunk| {
                let range = line_start(hunk.new.start)..line_start(hunk.new.end);
                (range, old[hunk.old.clone()].concat())
            })
            .collect();
        self.replace_ranges(edits);
    }

    /// Go to Next Change (Alt+F5; `forward: false`, the previous one):
    /// the cursor to the start of the next change, wrapping. Returns the
    /// change's index and how many there are.
    pub fn go_to_change(&mut self, forward: bool) -> Option<(usize, usize)> {
        let hunks = self.change_hunks();
        if hunks.is_empty() {
            return None;
        }
        let here = self.cursor.line;
        let lines = self.buffer.len_lines();
        let index = if forward {
            hunks
                .iter()
                .position(|h| h.line().min(lines - 1) > here)
                .unwrap_or(0)
        } else {
            hunks
                .iter()
                .rposition(|h| h.line().min(lines - 1) < here && !h.touches(here, lines))
                .unwrap_or(hunks.len() - 1)
        };
        self.go_to(hunks[index].line().min(lines - 1), 0);
        Some((index, hunks.len()))
    }

    /// A click at `line` (a diff's row), `cell` columns into the view.
    pub fn click_line(&mut self, line: usize, cell: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.cursor.line = line.min(self.last_line());
        let col = text::col_at_vcol(
            self.buffer.line_chars(self.cursor.line),
            self.scroll_vcol + cell,
        );
        self.set_col(col);
    }

    /// Where a marked line stood in the git base (see [`git::base_line`]).
    pub fn git_base_line(&self, line: usize) -> Option<usize> {
        let base = self.git_base.as_ref()?;
        git::base_line(base, &self.buffer.contents(), line, self.buffer.len_lines())
    }

    /// Where an unchanged line stands in the git base; `None` for a
    /// changed one.
    pub fn git_unchanged_line(&self, line: usize) -> Option<usize> {
        let base = self.git_base.as_ref()?;
        git::unchanged_line(base, &self.buffer.contents(), line)
    }

    /// A git change marker for each line, recomputed after edits.
    pub fn line_markers(&mut self) -> &[Option<LineMarker>] {
        let Some(base) = self.git_base.as_ref().filter(|_| !self.buffer.is_large()) else {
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

    // ── Selection ───────────────────────────────────────────────────────

    /// The selected range, start first; `None` when nothing is selected.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let anchor = self.anchor.filter(|&a| a != self.cursor)?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// How many chars are selected.
    pub fn selected_chars(&self) -> usize {
        self.selection()
            .map_or(0, |(start, end)| self.idx(end) - self.idx(start))
    }

    pub fn clear_selection(&mut self) {
        self.anchor = None;
    }

    /// Runs a cursor move. With `extend` (Shift held), the selection grows
    /// or shrinks to the new cursor; without, it is dropped.
    pub fn motion(&mut self, extend: bool, f: impl FnOnce(&mut Self)) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        f(self);
    }

    /// Left arrow: without Shift, a selection collapses to its start.
    pub fn left(&mut self, extend: bool) {
        match self.selection() {
            Some((start, _)) if !extend => self.place(start),
            _ => self.motion(extend, Self::move_left),
        }
    }

    /// Right arrow: without Shift, a selection collapses to its end.
    pub fn right(&mut self, extend: bool) {
        match self.selection() {
            Some((_, end)) if !extend => self.place(end),
            _ => self.motion(extend, Self::move_right),
        }
    }

    /// Ctrl+A.
    pub fn select_all(&mut self) {
        self.anchor = Some(Position::default());
        self.move_doc_end();
    }

    /// Double-click: the word, run of spaces or run of punctuation at the
    /// cursor.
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

    /// Triple-click: the whole line, with its line break.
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

    fn position_of(&self, idx: usize) -> Position {
        let (line, col) = self.buffer.line_col(idx);
        Position { line, col }
    }

    /// The selection as a range of char indexes.
    pub fn selection_range(&self) -> Option<std::ops::Range<usize>> {
        self.selection()
            .map(|(start, end)| self.idx(start)..self.idx(end))
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selection_range().map(|range| self.buffer.slice(range))
    }

    /// The word (letters, digits, `_`) the cursor is in or at an edge of,
    /// as a range of char indexes.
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

    /// Word highlight (`editor.occurrencesHighlight`): every occurrence of
    /// the word the cursor is in or at an edge of, as a whole word; none
    /// with a selection, or in a file too large to scan on each move.
    pub fn word_occurrences(&mut self) -> &[std::ops::Range<usize>] {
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
        let key = (self.buffer.revision(), word);
        if self.occurrences_of.as_ref() != Some(&key) {
            self.occurrences = self.buffer.whole_words(&key.1, OCCURRENCES_LIMIT);
            self.occurrences_of = Some(key);
        }
        &self.occurrences
    }

    pub fn view_state(&self) -> ViewState {
        ViewState {
            cursor: self.cursor,
            anchor: self.anchor,
            scroll_line: self.scroll_line,
            scroll_vcol: self.scroll_vcol,
        }
    }

    /// Puts the cursor, the selection and the view back as they were.
    /// Whether the next render scrolls the cursor into view (and centers
    /// it): kept while another group draws the same document.
    pub fn follow_flags(&self) -> (bool, bool) {
        (self.follow_cursor, self.center_cursor)
    }

    pub fn set_follow_flags(&mut self, (follow, center): (bool, bool)) {
        self.follow_cursor = follow;
        self.center_cursor = center;
    }

    pub fn restore_view(&mut self, state: ViewState) {
        let clamp = |p: Position, ed: &Self| {
            let line = p.line.min(ed.last_line());
            Position {
                line,
                col: p.col.min(ed.buffer.line_len(line)),
            }
        };
        self.cursor = clamp(state.cursor, self);
        self.anchor = state.anchor.map(|a| clamp(a, self));
        self.desired_vcol = self.cursor_vcol();
        self.scroll_line = state.scroll_line.min(self.last_line());
        self.scroll_row = 0;
        self.scroll_vcol = state.scroll_vcol;
        self.follow_cursor = false;
    }

    /// Puts the cursor at a line and column (counted from 0, clamped to the
    /// text), centered in the view if it was out of it.
    pub fn go_to(&mut self, line: usize, col: usize) {
        self.anchor = None;
        self.cursor.line = line.min(self.last_line());
        self.set_col(col.min(self.current_line_len()));
        self.center_cursor = true;
    }

    /// Selects a range of char indexes, the cursor at its end. When the
    /// cursor ends up out of view, the view centers on it, as VS Code
    /// reveals a match.
    pub fn select_range(&mut self, range: std::ops::Range<usize>) {
        self.anchor = Some(self.position_of(range.start));
        self.cursor = self.position_of(range.end);
        self.set_col(self.cursor.col);
        self.center_cursor = true;
    }

    /// Puts the cursor at `p`, dropping the selection.
    fn place(&mut self, p: Position) {
        self.anchor = None;
        self.cursor.line = p.line;
        self.set_col(p.col);
    }

    /// Replaces the selection with `inserted`, as a new step of undo that
    /// further edits of the same kind join. Returns whether there was one.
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

    /// The lines a selection covers for indenting: a selection ending at the
    /// start of a line leaves that line out. Without one, the cursor's line.
    fn selected_lines(&self) -> std::ops::RangeInclusive<usize> {
        match self.selection() {
            Some((start, end)) if end.col == 0 && end.line > start.line => {
                start.line..=end.line - 1
            }
            Some((start, end)) => start.line..=end.line,
            None => self.cursor.line..=self.cursor.line,
        }
    }

    /// Tab: indents the lines of a selection that spans lines; otherwise
    /// inserts a tab (over a selection within one line).
    pub fn indent(&mut self) {
        match self.selection() {
            Some((start, end)) if start.line != end.line => self.indent_lines(),
            _ if self.indents_with_spaces() => {
                // Spaces to the next tab stop.
                let tab = text::tab_size();
                let start = match self.selection() {
                    Some((start, _)) => start,
                    None => self.cursor,
                };
                let vcol = text::vcol_of(self.buffer.line_chars(start.line), start.col);
                let clip = crate::clipboard::Clip {
                    text: " ".repeat(tab - vcol % tab),
                    linewise: false,
                };
                self.paste(&clip);
            }
            _ => self.insert_char('\t'),
        }
    }

    /// "Indent Line": indents the selected lines, or the cursor's, by a tab
    /// (empty lines left alone).
    pub fn indent_lines(&mut self) {
        let lines: Vec<usize> = self
            .selected_lines()
            .filter(|&line| self.buffer.line_len(line) > 0)
            .collect();
        let unit = self.indent_unit();
        let edits = lines
            .iter()
            .map(|&line| (line, 0, 0, unit.clone()))
            .collect();
        self.edit_lines(edits);
    }

    /// Shift+Tab: removes one level of indentation (a tab, or up to a tab's
    /// width of spaces) from the selected lines, or the cursor's line.
    pub fn outdent(&mut self) {
        let lines: Vec<usize> = self.selected_lines().collect();
        let buffer = &self.buffer;
        let removable = |line: usize| {
            let mut chars = buffer.line_chars(line);
            match chars.next() {
                Some('\t') => 1,
                Some(' ') => {
                    1 + chars
                        .take(text::tab_size() - 1)
                        .take_while(|&c| c == ' ')
                        .count()
                }
                _ => 0,
            }
        };
        let counts: Vec<(usize, usize)> = lines.iter().map(|&l| (l, removable(l))).collect();
        let lines: Vec<usize> = counts
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(l, _)| *l)
            .collect();
        let count_of = |line: usize| {
            counts
                .iter()
                .find(|(l, _)| *l == line)
                .map_or(0, |(_, n)| *n)
        };
        let edits = lines
            .iter()
            .map(|&line| (line, 0, count_of(line), String::new()))
            .collect();
        self.edit_lines(edits);
    }

    /// Makes `(line, col, n, text)` edits, each replacing `n` chars at a
    /// column with `text`, as one step of undo. The cursor and the selection
    /// move with the text after an edit; at the edit's own column they stay.
    fn edit_lines(&mut self, mut edits: Vec<(usize, usize, usize, String)>) {
        if edits.is_empty() {
            return;
        }
        // Back to front, so the columns of those still to make hold.
        edits.sort_by_key(|edit| std::cmp::Reverse((edit.0, edit.1)));
        let before = self.cursor;
        let mut changes = Vec::new();
        for (line, col, remove, insert) in &edits {
            let at = self.buffer.char_idx(*line, *col);
            let removed = self.buffer.slice(at..at + remove);
            self.buffer.remove(at..at + remove);
            self.buffer.insert(at, insert);
            changes.push(Change {
                at,
                removed,
                inserted: insert.clone(),
            });
        }
        let shift = |p: &mut Position| {
            for (line, col, remove, insert) in &edits {
                if p.line == *line && p.col > *col {
                    let inserted = insert.chars().count();
                    p.col = if p.col >= col + remove {
                        p.col - remove + inserted
                    } else {
                        col + inserted
                    };
                }
            }
        };
        let mut cursor = self.cursor;
        shift(&mut cursor);
        if let Some(anchor) = &mut self.anchor {
            shift(anchor);
        }
        self.cursor.line = cursor.line;
        self.set_col(cursor.col.min(self.current_line_len()));
        self.history.record_step(changes, before, self.cursor);
    }

    /// Replaces ranges of char indexes, which must not overlap, as one
    /// step of undo. The cursor moves with the text around it; inside a
    /// replaced range, it goes to the end of the new text. Insertions at
    /// the same place go in in their order, before a range replaced there,
    /// as a language server's edits are meant.
    pub fn replace_ranges(&mut self, edits: Vec<(std::ops::Range<usize>, String)>) {
        if edits.is_empty() {
            return;
        }
        // Applied from the end, so each leaves the places of those before
        // it alone: at one place, the replaced range first, then the
        // insertions from the last.
        let mut edits: Vec<_> = edits.into_iter().enumerate().collect();
        edits.sort_by_key(|(i, (range, _))| std::cmp::Reverse((range.start, range.end, *i)));
        let edits: Vec<_> = edits.into_iter().map(|(_, edit)| edit).collect();
        let before = self.cursor;
        let mut cursor = self.cursor_idx();
        let mut changes = Vec::new();
        for (range, with) in &edits {
            let removed = self.buffer.slice(range.clone());
            self.buffer.remove(range.clone());
            self.buffer.insert(range.start, with);
            let inserted = with.chars().count();
            if cursor >= range.end {
                cursor = cursor - range.len() + inserted;
            } else if cursor > range.start {
                cursor = range.start + inserted;
            }
            changes.push(Change {
                at: range.start,
                removed,
                inserted: with.clone(),
            });
        }
        self.anchor = None;
        self.cursor = self.position_of(cursor);
        self.set_col(self.cursor.col);
        self.history.record_step(changes, before, self.cursor);
    }

    // ── Lines ───────────────────────────────────────────────────────────

    fn line_texts(&self, lines: std::ops::RangeInclusive<usize>) -> Vec<String> {
        lines
            .map(|line| self.buffer.line_chars(line).collect())
            .collect()
    }

    /// Replaces lines `first..=last` (not the last one's break) with
    /// `texts`, one per line, as one step of undo; the cursor and the
    /// selection go `delta` lines down (or up).
    fn rewrite_lines(&mut self, first: usize, last: usize, texts: &[String], delta: isize) {
        let before = self.cursor;
        let from = self.buffer.char_idx(first, 0);
        let to = self.buffer.char_idx(last, 0) + self.buffer.line_len(last);
        let removed = self.buffer.slice(from..to);
        let inserted = texts.join(self.buffer.line_ending().as_str());
        self.buffer.remove(from..to);
        self.buffer.insert(from, &inserted);
        let mv = |p: &mut Position| p.line = p.line.saturating_add_signed(delta);
        mv(&mut self.cursor);
        if let Some(anchor) = &mut self.anchor {
            mv(anchor);
        }
        self.follow_cursor = true;
        let change = Change {
            at: from,
            removed,
            inserted,
        };
        self.history.record_step(vec![change], before, self.cursor);
    }

    /// Alt+Up / Alt+Down: moves the selected lines, or the cursor's, past
    /// the line above or below.
    pub fn move_lines(&mut self, up: bool) {
        let (first, last) = self.selected_lines().into_inner();
        if up && first > 0 {
            let mut texts = self.line_texts(first - 1..=last);
            texts.rotate_left(1);
            self.rewrite_lines(first - 1, last, &texts, -1);
        } else if !up && last < self.last_line() {
            let mut texts = self.line_texts(first..=last + 1);
            texts.rotate_right(1);
            self.rewrite_lines(first, last + 1, &texts, 1);
        }
    }

    /// Shift+Alt+Up / Shift+Alt+Down: copies the selected lines, or the
    /// cursor's, above or below themselves; the selection stays with the
    /// copy that is above or below.
    pub fn copy_lines(&mut self, down: bool) {
        let (first, last) = self.selected_lines().into_inner();
        let texts = self.line_texts(first..=last);
        let doubled = [texts.clone(), texts].concat();
        let delta = if down { last - first + 1 } else { 0 };
        self.rewrite_lines(first, last, &doubled, delta as isize);
    }

    /// Ctrl+Shift+K: deletes the selected lines, or the cursor's, with their
    /// line breaks. The cursor keeps its column.
    pub fn delete_lines(&mut self) {
        let (first, last) = self.selected_lines().into_inner();
        let before = self.cursor;
        let mut from = self.buffer.char_idx(first, 0);
        let to = if last < self.last_line() {
            self.buffer.char_idx(last + 1, 0)
        } else {
            self.buffer.char_idx(last, 0) + self.buffer.line_len(last)
        };
        if last == self.last_line() && first > 0 {
            // The last line has no break of its own: take the one before.
            from = self
                .buffer
                .char_idx(first - 1, self.buffer.line_len(first - 1));
        }
        if from == to {
            return;
        }
        let removed = self.buffer.slice(from..to);
        self.buffer.remove(from..to);
        self.anchor = None;
        self.cursor.line = first.min(self.last_line());
        self.cursor.col =
            text::col_at_vcol(self.buffer.line_chars(self.cursor.line), self.desired_vcol);
        self.follow_cursor = true;
        let change = Change {
            at: from,
            removed,
            inserted: String::new(),
        };
        self.history.record_step(vec![change], before, self.cursor);
    }

    /// Ctrl+Enter / Ctrl+Shift+Enter: a new line below or above the cursor's,
    /// with its indentation, wherever the cursor is in it.
    pub fn insert_line(&mut self, below: bool) {
        let before = self.cursor;
        let line = self.cursor.line;
        let indent: String = self
            .buffer
            .line_chars(line)
            .take_while(|&c| c == ' ' || c == '\t')
            .collect();
        let ending = self.buffer.line_ending().as_str();
        let opens = self
            .buffer
            .line_chars(line)
            .filter(|c| !c.is_whitespace())
            .last()
            .and_then(closer_of)
            .is_some();
        let indent = if below && opens {
            format!("{indent}{}", self.indent_unit())
        } else {
            indent
        };
        let (at, inserted) = if below {
            let at = self.buffer.char_idx(line, self.buffer.line_len(line));
            (at, format!("{ending}{indent}"))
        } else {
            (self.buffer.char_idx(line, 0), format!("{indent}{ending}"))
        };
        self.buffer.insert(at, &inserted);
        self.anchor = None;
        self.cursor.line = if below { line + 1 } else { line };
        self.set_col(indent.chars().count());
        self.history.seal();
        self.record(EditKind::Other, at, String::new(), inserted, before);
    }

    /// Ctrl+/: comments out the selected lines, or the cursor's, with the
    /// language's marker; if every one of them is commented, uncomments
    /// them. Blank lines are left alone. Line markers go at the least
    /// indentation of the lines, block markers around each line's text.
    pub fn toggle_comment(&mut self) {
        let Some(comment) = self.comment else {
            return;
        };
        let lines: Vec<(usize, usize, String)> = self
            .selected_lines()
            .filter_map(|line| {
                let text: String = self.buffer.line_chars(line).collect();
                let indent = text.chars().take_while(|c| c.is_whitespace()).count();
                let rest: String = text.chars().skip(indent).collect();
                let rest = rest.trim_end().to_string();
                (!rest.is_empty()).then_some((line, indent, rest))
            })
            .collect();
        let len = |s: &str| s.chars().count();
        let mut edits = Vec::new();
        match comment {
            Comment::Line(marker) => {
                if lines.iter().all(|(_, _, rest)| rest.starts_with(marker)) {
                    for (line, indent, rest) in &lines {
                        let space = rest[marker.len()..].starts_with(' ') as usize;
                        edits.push((*line, *indent, len(marker) + space, String::new()));
                    }
                } else {
                    let at = lines
                        .iter()
                        .map(|(_, indent, _)| *indent)
                        .min()
                        .unwrap_or(0);
                    for (line, _, _) in &lines {
                        edits.push((*line, at, 0, format!("{marker} ")));
                    }
                }
            }
            Comment::Block(open, close) => {
                let wrapped = |rest: &str| {
                    rest.len() >= open.len() + close.len()
                        && rest.starts_with(open)
                        && rest.ends_with(close)
                };
                if lines.iter().all(|(_, _, rest)| wrapped(rest)) {
                    for (line, indent, rest) in &lines {
                        let inner = &rest[open.len()..rest.len() - close.len()];
                        let lead = inner.starts_with(' ') as usize;
                        let trail = (inner.len() > lead && inner.ends_with(' ')) as usize;
                        let end = indent + len(rest);
                        edits.push((
                            *line,
                            end - len(close) - trail,
                            len(close) + trail,
                            String::new(),
                        ));
                        edits.push((*line, *indent, len(open) + lead, String::new()));
                    }
                } else {
                    for (line, indent, rest) in &lines {
                        edits.push((*line, indent + len(rest), 0, format!(" {close}")));
                        edits.push((*line, *indent, 0, format!("{open} ")));
                    }
                }
            }
        }
        self.edit_lines(edits);
    }

    // ── Clipboard ───────────────────────────────────────────────────────

    /// What Ctrl+C copies: the selection, or without one the cursor's whole
    /// line with its line break.
    pub fn copy(&self) -> Clip {
        match self.selection() {
            Some((start, end)) => Clip {
                text: self.buffer.slice(self.idx(start)..self.idx(end)),
                linewise: false,
            },
            None => {
                let (from, to) = self.line_range(self.cursor.line);
                let mut text = self.buffer.slice(from..to);
                if self.cursor.line == self.last_line() {
                    text.push_str(self.buffer.line_ending().as_str());
                }
                Clip {
                    text,
                    linewise: true,
                }
            }
        }
    }

    /// Ctrl+X: copies as [`Editor::copy`] does, then removes it. Without a
    /// selection the whole line goes, and the cursor keeps its column.
    pub fn cut(&mut self) -> Clip {
        let clip = self.copy();
        if self.replace_selection(EditKind::Other, "") {
            return clip;
        }
        let before = self.cursor;
        let line = self.cursor.line;
        let (mut from, to) = self.line_range(line);
        if line == self.last_line() && line > 0 {
            // The last line has no break of its own: take the one before it.
            from = self
                .buffer
                .char_idx(line - 1, self.buffer.line_len(line - 1));
        }
        let removed = self.buffer.slice(from..to);
        self.buffer.remove(from..to);
        self.cursor.line = line.min(self.last_line());
        self.cursor.col =
            text::col_at_vcol(self.buffer.line_chars(self.cursor.line), self.desired_vcol);
        self.follow_cursor = true;
        self.record(EditKind::Other, from, removed, String::new(), before);
        clip
    }

    /// Pastes as one step of undo, line breaks converted to the file's own.
    /// A whole line copied without a selection goes in above the cursor's
    /// line; anything else at the cursor, over the selection.
    pub fn paste(&mut self, clip: &Clip) {
        let lf = clip.text.replace("\r\n", "\n").replace('\r', "\n");
        let text = match self.buffer.line_ending() {
            LineEnding::Lf => lf,
            LineEnding::Crlf => lf.replace('\n', "\r\n"),
        };
        if text.is_empty() || self.replace_selection(EditKind::Other, &text) {
            return;
        }
        self.anchor = None;
        let before = self.cursor;
        if clip.linewise && text.ends_with('\n') {
            let at = self.buffer.char_idx(self.cursor.line, 0);
            self.buffer.insert(at, &text);
            self.cursor.line += text.matches('\n').count();
            self.follow_cursor = true;
            self.record(EditKind::Other, at, String::new(), text, before);
        } else {
            let at = self.cursor_idx();
            self.buffer.insert(at, &text);
            let (line, col) = self.buffer.line_col(at + text.chars().count());
            self.cursor.line = line;
            self.set_col(col);
            self.record(EditKind::Other, at, String::new(), text, before);
        }
    }

    /// The chars of a line with its line break.
    fn line_range(&self, line: usize) -> (usize, usize) {
        let from = self.buffer.char_idx(line, 0);
        let to = if line < self.last_line() {
            self.buffer.char_idx(line + 1, 0)
        } else {
            from + self.buffer.line_len(line)
        };
        (from, to)
    }

    // ── Words ───────────────────────────────────────────────────────────

    /// Where Ctrl+Left goes: past spaces, then to the start of the word (or
    /// run of punctuation) before the cursor; from a line's start, to the
    /// end of the line before.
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

    /// Where Ctrl+Right goes: past spaces, then to the end of the word (or
    /// run of punctuation) after the cursor; from a line's end, to the start
    /// of the next line.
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

    /// Ctrl+Backspace: deletes back to where Ctrl+Left goes (or the
    /// selection).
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

    /// Ctrl+Delete: deletes up to where Ctrl+Right goes (or the selection).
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

    // ── Movement ────────────────────────────────────────────────────────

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
    /// With `extend` (a drag, or Shift held) the selection reaches there.
    pub fn click(&mut self, row: usize, cell: usize, extend: bool) {
        if extend {
            self.anchor.get_or_insert(self.cursor);
        } else {
            self.anchor = None;
        }
        self.sync_folds();
        // A row below the text: its last one's.
        if let Some(r) = self.view_rows.get(row).or(self.view_rows.last()).copied() {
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

    // ── Editing ─────────────────────────────────────────────────────────

    pub fn cursor_index(&self) -> usize {
        self.cursor_idx()
    }

    fn cursor_idx(&self) -> usize {
        self.buffer.char_idx(self.cursor.line, self.cursor.col)
    }

    /// Inserts a char; `'\t'` inserts a real tab (VS Code's `insertSpaces: false`).
    /// A closing bracket typed first on a line takes the indentation of the
    /// line its opening one is on.
    ///
    /// Brackets and quotes close themselves where text does not follow, and
    /// wrap a selection; typing a closing one where it already stands
    /// steps over it.
    pub fn insert_char(&mut self, c: char) {
        if let Some(close) = self.pair_of(c)
            && let Some((start, end)) = self.selection()
        {
            return self.surround(start, end, c, close);
        }
        if self.replace_selection(EditKind::Typing, c.encode_utf8(&mut [0; 4])) {
            return;
        }
        self.anchor = None;
        let before = self.cursor;
        let line: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        let next = line.get(self.cursor.col).copied();
        let prev = self.cursor.col.checked_sub(1).map(|i| line[i]);
        if next == Some(c) && (opener_of(c).is_some() || is_quote(c)) {
            self.set_col(self.cursor.col + 1);
            return;
        }
        let closes_here = next.is_none_or(|n| n.is_whitespace() || ";:.,=}])>\"'`".contains(n));
        let word_before = prev.is_some_and(|p| p.is_alphanumeric() || p == '_');
        if let Some(close) = self.pair_of(c)
            && closes_here
            && !(is_quote(c) && (word_before || prev == Some(c)))
        {
            let at = self.cursor_idx();
            let inserted = format!("{c}{close}");
            self.buffer.insert(at, &inserted);
            self.set_col(self.cursor.col + 1);
            self.record(EditKind::Typing, at, String::new(), inserted, before);
            return;
        }
        if let Some(indent) = self.closing_indent(c) {
            let at = self.buffer.char_idx(self.cursor.line, 0);
            let removed = self.buffer.slice(at..at + self.cursor.col);
            let inserted = format!("{indent}{c}");
            self.buffer.remove(at..at + self.cursor.col);
            self.buffer.insert(at, &inserted);
            self.set_col(inserted.chars().count());
            self.record(EditKind::Typing, at, removed, inserted, before);
            return;
        }
        let at = self.cursor_idx();
        self.buffer.insert(at, c.encode_utf8(&mut [0; 4]));
        self.set_col(self.cursor.col + 1);
        self.record(EditKind::Typing, at, String::new(), c.to_string(), before);
    }

    /// Enter: the document's own line break (LF or CRLF), over the
    /// selection. The new line keeps the indentation, one level more after
    /// an opening bracket; between a pair of brackets the closing one goes
    /// on a line of its own. Spaces after the cursor are dropped.
    pub fn insert_newline(&mut self) {
        let ending = self.buffer.line_ending().as_str();
        let before = self.cursor;
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        self.anchor = None;
        let line: Vec<char> = self.buffer.line_chars(start.line).collect();
        let indent: String = line[..start.col]
            .iter()
            .take_while(|&&c| c == ' ' || c == '\t')
            .collect();
        let opener = line[..start.col]
            .iter()
            .rev()
            .find(|c| !c.is_whitespace())
            .and_then(|&c| closer_of(c));
        // Spaces after the cursor (or the selection) go.
        let rest: Vec<char> = self.buffer.line_chars(end.line).skip(end.col).collect();
        let spaces = rest.iter().take_while(|&&c| c == ' ' || c == '\t').count();
        let next = rest.get(spaces).copied();
        let mut inserted = format!("{ending}{indent}");
        let mut col = indent.chars().count();
        if let Some(close) = opener {
            let unit = self.indent_unit();
            inserted.push_str(&unit);
            col += unit.chars().count();
            if next == Some(close) {
                inserted.push_str(&format!("{ending}{indent}"));
            }
        }
        let from = self.idx(start);
        let to = self.idx(end) + spaces;
        let removed = self.buffer.slice(from..to);
        self.buffer.remove(from..to);
        self.buffer.insert(from, &inserted);
        self.cursor.line = start.line + 1;
        self.set_col(col);
        self.history.seal();
        self.record(EditKind::Other, from, removed, inserted, before);
    }

    /// The char that closes `c` when typed in this file: brackets and
    /// quotes, but `'` only in languages with comment markers, and not in
    /// Rust (lifetimes) nor in Markdown and plain text (apostrophes).
    fn pair_of(&self, c: char) -> Option<char> {
        match c {
            '\'' => {
                let prose_or_lifetimes =
                    matches!(self.highlighter.syntax_name(), Some("Rust" | "Markdown"));
                (self.comment.is_some() && !prose_or_lifetimes).then_some(c)
            }
            '"' | '`' => Some(c),
            _ => closer_of(c),
        }
    }

    /// Wraps the selection in `open` and `close`, keeping it selected; one
    /// step of undo.
    fn surround(&mut self, start: Position, end: Position, open: char, close: char) {
        let before = self.cursor;
        let (from, to) = (self.idx(start), self.idx(end));
        self.buffer.insert(to, &close.to_string());
        self.buffer.insert(from, &open.to_string());
        let shift = |p: Position| Position {
            line: p.line,
            col: p.col + if p.line == start.line { 1 } else { 0 },
        };
        let (anchor, cursor) = if self.cursor == end {
            (shift(start), shift(end))
        } else {
            (shift(end), shift(start))
        };
        self.anchor = Some(anchor);
        self.cursor.line = cursor.line;
        self.set_col(cursor.col);
        let changes = vec![
            Change {
                at: to,
                removed: String::new(),
                inserted: close.to_string(),
            },
            Change {
                at: from,
                removed: String::new(),
                inserted: open.to_string(),
            },
        ];
        self.history.record_step(changes, before, self.cursor);
    }

    /// Whether indentation is spaces here: the file's own way where it has
    /// indented lines (`editor.detectIndentation`), else
    /// `editor.insertSpaces`.
    pub fn indents_with_spaces(&self) -> bool {
        if let Some(spaces) = self.indent_spaces {
            return spaces;
        }
        let settings = crate::settings::current();
        if settings.detect_indentation {
            let (mut tabs, mut spaces) = (0, 0);
            for line in 0..self.buffer.len_lines().min(1000) {
                let mut chars = self.buffer.line_chars(line);
                match (chars.next(), chars.next()) {
                    (Some('\t'), _) => tabs += 1,
                    (Some(' '), Some(' ')) => spaces += 1,
                    _ => {}
                }
            }
            if tabs != spaces {
                return spaces > tabs;
            }
        }
        settings.insert_spaces
    }

    /// One level of indentation: a tab, or a tab's width of spaces.
    fn indent_unit(&self) -> String {
        if self.indents_with_spaces() {
            " ".repeat(text::tab_size())
        } else {
            "\t".into()
        }
    }

    /// The indentation for closing bracket `c` typed with only indentation
    /// before it on the line: that of the line its opening bracket is on.
    fn closing_indent(&self, c: char) -> Option<String> {
        let open = opener_of(c)?;
        let line: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        let before = &line[..self.cursor.col];
        if before.is_empty() || !before.iter().all(|&c| c == ' ' || c == '\t') {
            return None;
        }
        // Back from the cursor to the unmatched opening bracket.
        let mut depth = 0usize;
        let first = self.cursor.line.saturating_sub(10_000);
        for l in (first..self.cursor.line).rev() {
            let chars: Vec<char> = self.buffer.line_chars(l).collect();
            for &ch in chars.iter().rev() {
                if ch == c {
                    depth += 1;
                } else if ch == open {
                    if depth == 0 {
                        let indent: String = chars
                            .iter()
                            .take_while(|&&c| c == ' ' || c == '\t')
                            .collect();
                        return (indent.as_str() != before.iter().collect::<String>())
                            .then_some(indent);
                    }
                    depth -= 1;
                }
            }
        }
        None
    }

    pub fn backspace(&mut self) {
        if self.replace_selection(EditKind::Backspace, "") {
            return;
        }
        self.anchor = None;
        let before = self.cursor;
        let line: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        let around = (
            self.cursor.col.checked_sub(1).map(|i| line[i]),
            line.get(self.cursor.col).copied(),
        );
        let empty_pair = match around {
            (Some(open), Some(close)) => {
                closer_of(open) == Some(close) || (is_quote(open) && open == close)
            }
            _ => false,
        };
        let range = if empty_pair {
            // Between an empty pair: both go.
            let idx = self.cursor_idx();
            self.set_col(self.cursor.col - 1);
            idx - 1..idx + 1
        } else if self.cursor.col > 0 {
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
        if self.replace_selection(EditKind::Delete, "") {
            return;
        }
        self.anchor = None;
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
    /// `files.trimTrailingWhitespace` and `files.insertFinalNewline` tidy
    /// it first, as one step of undo.
    pub fn save(&mut self) -> std::io::Result<()> {
        self.tidy_for_save();
        self.buffer.save()?;
        self.history.mark_saved();
        Ok(())
    }

    fn tidy_for_save(&mut self) {
        let settings = crate::settings::current();
        let mut edits = Vec::new();
        if settings.trim_trailing_whitespace {
            for line in 0..self.buffer.len_lines() {
                let chars: Vec<char> = self.buffer.line_chars(line).collect();
                let kept = chars
                    .iter()
                    .rposition(|c| !c.is_whitespace())
                    .map_or(0, |i| i + 1);
                if kept < chars.len() {
                    edits.push((line, kept, chars.len() - kept, String::new()));
                }
            }
        }
        let last = self.last_line();
        if settings.insert_final_newline {
            let trimmed = edits
                .iter()
                .find(|(line, ..)| *line == last)
                .map_or(0, |(.., n, _)| *n);
            if self.buffer.line_len(last) > trimmed {
                let ending = self.buffer.line_ending().as_str().to_string();
                edits.push((last, self.buffer.line_len(last), 0, ending));
            }
        }
        if !edits.is_empty() {
            self.history.seal();
            self.edit_lines(edits);
            self.history.seal();
        }
    }

    /// Loads the file as another program left it, as one step of undo (undo
    /// brings the text before back). Only what differs is replaced, so the
    /// cursor, the view and the highlighting stay where they were.
    pub fn reload(&mut self) -> std::io::Result<()> {
        self.reload_as(None)
    }

    /// Reopen with Encoding: the file read again in `encoding`, as one step
    /// of undo.
    pub fn reopen_with(&mut self, encoding: Encoding) -> std::io::Result<()> {
        self.reload_as(Some(encoding))
    }

    fn reload_as(&mut self, encoding: Option<Encoding>) -> std::io::Result<()> {
        let Some((fresh, disk)) = self.buffer.read_disk(encoding)? else {
            return Ok(());
        };
        let old: Vec<char> = self.buffer.contents().chars().collect();
        let new: Vec<char> = fresh.contents().chars().collect();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let removed: String = old[prefix..old.len() - suffix].iter().collect();
        let inserted: String = new[prefix..new.len() - suffix].iter().collect();
        let before = self.cursor;
        let changed = !removed.is_empty() || !inserted.is_empty();
        if changed {
            self.buffer.remove(prefix..old.len() - suffix);
            self.buffer.insert(prefix, &inserted);
        }
        self.buffer.take_format(&fresh);
        self.buffer.acknowledge_disk(Some(disk));
        self.anchor = None;
        self.cursor.line = self.cursor.line.min(self.last_line());
        self.cursor.col = self.cursor.col.min(self.current_line_len());
        if changed {
            let change = Change {
                at: prefix,
                removed,
                inserted,
            };
            self.history.record_step(vec![change], before, self.cursor);
        }
        self.history.mark_saved();
        self.buffer.set_dirty(false);
        Ok(())
    }

    /// Saves to `path` from now on (Save As). The language is found again
    /// from the new name; on failure the old path stays.
    /// The file was renamed or moved: the tab follows it, highlighted for
    /// its new name.
    pub fn moved_to(&mut self, path: PathBuf) {
        self.buffer.set_path(path);
        self.language = None;
        let first_line: String = self.buffer.line_chars(0).collect();
        self.highlighter = highlighter_for(&self.buffer, &first_line);
        self.comment = comment_for(&self.buffer, &self.highlighter);
        self.markers_revision = None;
    }

    pub fn save_as(&mut self, path: PathBuf) -> std::io::Result<()> {
        let old = self.buffer.path().map(PathBuf::from);
        self.buffer.set_path(path);
        if let Err(err) = self.save() {
            match old {
                Some(old) => self.buffer.set_path(old),
                None => self.buffer.clear_path(),
            }
            return Err(err);
        }
        let first_line: String = self.buffer.line_chars(0).collect();
        self.highlighter = highlighter_for(&self.buffer, &first_line);
        self.comment = comment_for(&self.buffer, &self.highlighter);
        self.markers_revision = None;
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
        self.anchor = None;
        self.cursor.line = cursor.line.min(self.last_line());
        self.set_col(cursor.col.min(self.current_line_len()));
    }

    // ── Indent guides ───────────────────────────────────────────────────

    /// The width of a line's indentation in cells; `None` for a blank line.
    fn indent_width(&self, line: usize) -> Option<usize> {
        let mut width = 0;
        for c in self.buffer.line_chars(line) {
            match c {
                ' ' => width += 1,
                '\t' => width += text::tab_size() - width % text::tab_size(),
                c if c.is_whitespace() => width += 1,
                _ => return Some(width),
            }
        }
        None
    }

    /// The indentation guides run through. A blank line belongs to the
    /// block it is in, as VS Code carries guides through blank lines: one
    /// level past the smaller indentation of the lines around it, up to the
    /// larger (none at the start or end of the file).
    pub fn guide_indent(&self, line: usize) -> usize {
        if let Some(width) = self.indent_width(line) {
            return width;
        }
        let last = self.last_line();
        let above = (line.saturating_sub(GUIDE_SCAN_LINES)..line)
            .rev()
            .find_map(|l| self.indent_width(l));
        let below =
            (line + 1..=(line + GUIDE_SCAN_LINES).min(last)).find_map(|l| self.indent_width(l));
        match (above, below) {
            (Some(above), Some(below)) if above == below => above,
            (Some(above), Some(below)) => {
                (above.min(below) + text::tab_size()).min(above.max(below))
            }
            _ => 0,
        }
    }

    /// The active indent guide (`editor.guides.highlightActiveIndentation`):
    /// the innermost level of the block the cursor is in (or opens, on the
    /// line before it), as its column in cells and the lines it runs down.
    pub fn active_guide(&self) -> Option<(usize, std::ops::RangeInclusive<usize>)> {
        let line = self.cursor.line;
        let here = self.guide_indent(line);
        let next = (line < self.last_line()).then(|| self.guide_indent(line + 1));
        let (level, start) = match next {
            Some(next) if next > here => (next, line + 1),
            _ => (here, line),
        };
        if level == 0 {
            return None;
        }
        let inside = |l: usize| self.guide_indent(l) >= level;
        let first = (start.saturating_sub(GUIDE_SCAN_LINES)..start)
            .rev()
            .take_while(|&l| inside(l))
            .last()
            .unwrap_or(start);
        let last = (start..=(start + GUIDE_SCAN_LINES).min(self.last_line()))
            .take_while(|&l| inside(l))
            .last()
            .unwrap_or(start);
        let column = (level - 1) / text::tab_size() * text::tab_size();
        Some((column, first..=last))
    }

    // ── Brackets ────────────────────────────────────────────────────────

    /// Whether the bracket at a place is code, not in a string or comment.
    fn is_code_bracket(&self, line: usize, col: usize) -> bool {
        match self.highlighter.code_brackets(line) {
            Some(cols) => cols.binary_search(&col).is_ok(),
            None => true,
        }
    }

    fn bracket_at(&self, p: Position) -> Option<char> {
        let c = self.buffer.line_chars(p.line).nth(p.col)?;
        let bracket = closer_of(c).is_some() || opener_of(c).is_some();
        (bracket && self.is_code_bracket(p.line, p.col)).then_some(c)
    }

    /// The partner of the bracket `c` at `at`: forward from an opening one,
    /// back from a closing one, over brackets of its kind that are code.
    fn partner(&self, at: Position, c: char) -> Option<Position> {
        let (open, close) = match (closer_of(c), opener_of(c)) {
            (Some(close), _) => (c, close),
            (_, Some(open)) => (open, c),
            _ => return None,
        };
        let forward = c == open;
        let (first, step) = if forward {
            (open, close)
        } else {
            (close, open)
        };
        let mut depth = 0usize;
        let lines: Box<dyn Iterator<Item = usize>> = if forward {
            Box::new(at.line..(at.line + BRACKET_SCAN_LINES).min(self.buffer.len_lines()))
        } else {
            Box::new((at.line.saturating_sub(BRACKET_SCAN_LINES)..=at.line).rev())
        };
        for line in lines {
            let chars: Vec<char> = self.buffer.line_chars(line).collect();
            let cols: Box<dyn Iterator<Item = usize>> = match (forward, line == at.line) {
                (true, true) => Box::new(at.col..chars.len()),
                (true, false) => Box::new(0..chars.len()),
                (false, true) => Box::new((0..=at.col.min(chars.len().saturating_sub(1))).rev()),
                (false, false) => Box::new((0..chars.len()).rev()),
            };
            for col in cols {
                let ch = chars[col];
                if (ch != first && ch != step) || !self.is_code_bracket(line, col) {
                    continue;
                }
                if ch == first {
                    depth += 1;
                } else {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(Position { line, col });
                    }
                }
            }
        }
        None
    }

    /// The bracket just before the cursor, or else just after it, and its
    /// partner: the pair VS Code outlines. The opening one first.
    pub fn bracket_pair(&self) -> Option<(Position, Position)> {
        let cursor = self.cursor;
        let before = cursor
            .col
            .checked_sub(1)
            .map(|col| Position { col, ..cursor });
        for at in before.into_iter().chain([cursor]) {
            if let Some(c) = self.bracket_at(at) {
                let partner = self.partner(at, c)?;
                return Some((at.min(partner), at.max(partner)));
            }
        }
        None
    }

    /// The innermost pair of brackets around the cursor, the opening one
    /// first: the active pair, whose guide is drawn.
    pub fn enclosing_pair(&self) -> Option<(Position, Position)> {
        let mut depth = [0usize; 3];
        let kind = |c: char| match c {
            '(' | ')' => 0,
            '[' | ']' => 1,
            _ => 2,
        };
        let first = self.cursor.line.saturating_sub(BRACKET_SCAN_LINES);
        for line in (first..=self.cursor.line).rev() {
            let chars: Vec<char> = self.buffer.line_chars(line).collect();
            let end = if line == self.cursor.line {
                self.cursor.col.min(chars.len())
            } else {
                chars.len()
            };
            for col in (0..end).rev() {
                let c = chars[col];
                let opening = closer_of(c).is_some();
                if !(opening || opener_of(c).is_some()) || !self.is_code_bracket(line, col) {
                    continue;
                }
                let k = kind(c);
                if !opening {
                    depth[k] += 1;
                } else if depth[k] > 0 {
                    depth[k] -= 1;
                } else {
                    let open = Position { line, col };
                    return Some((open, self.partner(open, c)?));
                }
            }
        }
        None
    }

    /// Ctrl+Shift+\: to the partner of the bracket at the cursor; away
    /// from brackets, to the closing one of the pair around the cursor.
    pub fn go_to_bracket(&mut self) {
        let target = match self.bracket_pair() {
            Some((open, close)) => {
                let at_open = open == self.cursor
                    || (open.line == self.cursor.line && open.col + 1 == self.cursor.col);
                if at_open { close } else { open }
            }
            None => match self.enclosing_pair() {
                Some((_, close)) => close,
                None => return,
            },
        };
        self.anchor = None;
        self.cursor.line = target.line;
        self.set_col(target.col);
    }

    // ── Viewport ────────────────────────────────────────────────────────

    /// Scrolls the view by `delta` wheel steps without moving the cursor.
    pub fn viewport_height(&self) -> usize {
        self.viewport_height
    }

    /// Scrolls so `line` is at the top, leaving the cursor where it is.
    pub fn scroll_to(&mut self, line: usize) {
        self.scroll_line = self.shown_line(line.min(self.last_line()));
        self.scroll_row = 0;
    }

    /// Scrolls the view `columns` sideways (negative: left), leaving the
    /// cursor where it is, no further than the widest line in view needs:
    /// `widest`, or the editor's own. Wrapped lines need none.
    pub fn scroll_sideways(&mut self, columns: isize, widest: Option<usize>) {
        if self.wrap {
            return;
        }
        let widest = widest.unwrap_or_else(|| {
            self.view_rows
                .iter()
                .map(|r| self.line_width(r.line))
                .max()
                .unwrap_or(0)
        });
        self.scroll_vcol =
            text::scroll_sideways(self.scroll_vcol, columns, widest, self.viewport_width);
    }

    /// A line's width in columns.
    pub fn line_width(&self, line: usize) -> usize {
        text::vcol_of(self.buffer.line_chars(line), self.buffer.line_len(line))
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        self.sync_folds();
        let top = (self.scroll_line, self.scroll_row);
        (self.scroll_line, self.scroll_row) = self.step_rows(top, delta * WHEEL_LINES as isize);
    }

    /// Called by the renderer with the text area size. Scrolls the cursor
    /// into view if it moved since the last render.
    pub fn prepare_view(&mut self, width: usize, height: usize) {
        self.viewport_width = width.max(1);
        self.viewport_height = height.max(1);
        // The cursor is never in a fold: one it went into opens.
        self.sync_folds();
        self.reveal_line(self.cursor.line);
        self.scroll_line = self.shown_line(self.scroll_line.min(self.last_line()));
        self.scroll_row = self.scroll_row.min(self.pieces(self.scroll_line).len() - 1);
        if self.wrap {
            self.scroll_vcol = 0;
        }
        let center = std::mem::take(&mut self.center_cursor);
        if std::mem::take(&mut self.follow_cursor) {
            self.follow(center);
        }
        self.lay_out();
    }

    /// Scrolls the cursor's row into view: to the nearest edge, or with
    /// `center` (a jump) to the middle.
    fn follow(&mut self, center: bool) {
        let (w, h) = (self.viewport_width, self.viewport_height);
        let at = (
            self.cursor.line,
            self.piece_of(self.cursor.line, self.cursor.col),
        );
        let out_of_view = self.row_in_view(at).is_none();
        let top = if center && out_of_view {
            self.step_rows(at, -((h / 2) as isize))
        } else if at < (self.scroll_line, self.scroll_row) {
            at
        } else if out_of_view {
            self.step_rows(at, 1 - h as isize)
        } else {
            (self.scroll_line, self.scroll_row)
        };
        (self.scroll_line, self.scroll_row) = top;
        if self.wrap {
            return;
        }
        let vcol = self.cursor_vcol();
        if vcol < self.scroll_vcol {
            self.scroll_vcol = vcol;
        } else if vcol >= self.scroll_vcol + w {
            self.scroll_vcol = vcol + 1 - w;
        }
    }
}

/// How lines are commented out in a buffer's language: by its file name, or
/// for files known only by their first line, by the grammar found.
/// The grammar for the file; none for a large one, which would take too
/// long to parse.
fn highlighter_for(buffer: &Buffer, first_line: &str) -> Highlighter {
    let path = buffer.path().filter(|_| !buffer.is_large());
    Highlighter::new(path, first_line)
}

fn comment_for(buffer: &Buffer, highlighter: &Highlighter) -> Option<Comment> {
    buffer
        .path()
        .and_then(|path| language::comment(language::language_name(path)))
        .or_else(|| highlighter.syntax_name().and_then(language::comment))
}

/// The closing bracket of an opening one.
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

/// The opening bracket of a closing one.
fn opener_of(c: char) -> Option<char> {
    match c {
        '}' => Some('{'),
        ')' => Some('('),
        ']' => Some('['),
        _ => None,
    }
}

/// Word chars (letters, digits, `_`), spaces and punctuation: a word move
/// or a double-click covers a run of one of them.
fn char_class(c: char) -> u8 {
    if c.is_alphanumeric() || c == '_' {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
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

    #[test]
    fn indentation_converts_both_ways_in_one_undo_step() {
        // The tab size is 4 in tests.
        let text = "a\n\tb\n      c\n  \td\n";
        let mut ed = Editor::new(Buffer::from_str(text));
        assert_eq!(ed.convert_indentation(true), 2, "c's are spaces already");
        assert_eq!(ed.buffer.contents(), "a\n    b\n      c\n    d\n");
        assert!(ed.indents_with_spaces());
        ed.undo();
        assert_eq!(ed.buffer.contents(), text);
        assert_eq!(ed.convert_indentation(false), 2);
        assert_eq!(ed.buffer.contents(), "a\n\tb\n\t  c\n\td\n");
        assert!(!ed.indents_with_spaces());
        ed.set_indent_spaces(true);
        assert!(ed.indents_with_spaces(), "picked, over what is found");
    }

    #[test]
    fn a_language_picked_highlights_and_comments_so() {
        let mut ed = Editor::new(Buffer::from_str("x = 1\n"));
        assert_eq!(ed.language(), "Plain Text");
        assert_eq!(ed.highlighter().syntax_name(), None);
        ed.set_language("Python");
        assert_eq!(ed.language(), "Python");
        assert_eq!(ed.highlighter().syntax_name(), Some("Python"));
        ed.toggle_comment();
        assert_eq!(ed.buffer.contents(), "# x = 1\n");
        ed.set_language("Plain Text");
        assert_eq!(ed.highlighter().syntax_name(), None);
    }

    #[test]
    fn edits_at_one_place_go_in_in_order() {
        let mut ed = Editor::new(Buffer::from_str("xy"));
        ed.replace_ranges(vec![(1..1, "A".into()), (1..1, "B".into())]);
        assert_eq!(ed.buffer.contents(), "xABy");
        for edits in [
            vec![(1..2, "R".into()), (1..1, "I".into())],
            vec![(1..1, "I".into()), (1..2, "R".into())],
        ] {
            let mut ed = Editor::new(Buffer::from_str("xyz"));
            ed.replace_ranges(edits);
            assert_eq!(ed.buffer.contents(), "xIRz");
        }
        ed.undo();
        assert_eq!(ed.buffer.contents(), "xy", "one step of undo");
    }

    /// Text without a line break gets LF, not the platform's own (CRLF on
    /// Windows), so the expected texts hold everywhere.
    fn editor(text: &str) -> Editor {
        let mut buffer = Buffer::from_str(text);
        if !text.contains('\n') {
            buffer.set_line_ending_kind(crate::buffer::LineEnding::Lf);
        }
        Editor::new(buffer)
    }

    fn pos(line: usize, col: usize) -> Position {
        Position { line, col }
    }

    #[test]
    fn alt_f5_goes_between_changes_wrapping() {
        let mut ed = editor("a\nB\nc\nd\nE\n");
        assert_eq!(ed.go_to_change(true), None, "no base, no changes");
        ed.set_git_base(Some("a\nb\nc\nd\ne\n".into()));
        assert_eq!(ed.go_to_change(true), Some((0, 2)));
        assert_eq!(ed.cursor(), pos(1, 0));
        assert_eq!(ed.go_to_change(true), Some((1, 2)));
        assert_eq!(ed.cursor(), pos(4, 0));
        assert_eq!(ed.go_to_change(true), Some((0, 2)), "wraps");
        assert_eq!(ed.go_to_change(false), Some((1, 2)), "back, wrapping");
        assert_eq!(ed.go_to_change(false), Some((0, 2)));
    }

    #[test]
    fn typing_and_newline() {
        let mut ed = Editor::new(Buffer::from_str(""));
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
    fn the_sideways_wheel_scrolls_without_moving_the_cursor() {
        let mut ed = editor(&format!("{}\nshort\n", "x".repeat(30)));
        ed.prepare_view(10, 10);
        ed.scroll_sideways(6, None);
        ed.prepare_view(10, 10);
        assert_eq!(ed.scroll_vcol(), 6);
        assert_eq!(ed.cursor(), pos(0, 0));
        assert_eq!(ed.cell_of(0, 0), None, "the cursor's cell is off the view");
        ed.scroll_sideways(60, None);
        assert_eq!(ed.scroll_vcol(), 21, "to the end of the widest line");
        // A move brings the cursor back into view.
        ed.move_right();
        ed.prepare_view(10, 10);
        assert_eq!(ed.scroll_vcol(), 1);
        // Wrapped, there is nothing to the side.
        ed.set_wrap(true);
        ed.prepare_view(10, 10);
        ed.scroll_sideways(6, None);
        assert_eq!(ed.scroll_vcol(), 0);
    }

    #[test]
    fn click_maps_cells_to_chars() {
        let mut ed = editor("a\tb\n日本");
        ed.prepare_view(20, 5);
        ed.click(0, 4, false);
        assert_eq!(ed.cursor(), pos(0, 2), "cell 4 is b, after the tab");
        ed.click(1, 3, false);
        assert_eq!(ed.cursor(), pos(1, 2), "right half of 本");
        ed.click(9, 0, false);
        assert_eq!(ed.cursor(), pos(1, 0), "below the last line");
    }

    #[test]
    fn changes_stage_and_revert_one_at_a_time() {
        // b changed, d added; the base's lines end in CRLF, its last has no
        // line break.
        let base = "a\r\nb\r\nc\r\ne";
        let mut ed = editor("a\r\nB\r\nc\r\nd\r\ne");
        ed.set_git_base(Some(base.into()));
        assert_eq!(ed.change_hunks().len(), 2);

        ed.go_to(1, 0);
        let first = ed.selected_hunks();
        assert_eq!(first.len(), 1, "only the change at the cursor");
        assert_eq!(ed.base_with(&first).unwrap(), "a\r\nB\r\nc\r\ne");
        ed.go_to(3, 0);
        let second = ed.selected_hunks();
        assert_eq!(ed.base_with(&second).unwrap(), "a\r\nb\r\nc\r\nd\r\ne");

        // A selection over both takes both.
        ed.go_to(0, 0);
        ed.motion(true, Editor::move_doc_end);
        assert_eq!(ed.selected_hunks().len(), 2);

        ed.clear_selection();
        ed.revert_hunks(&second);
        assert_eq!(ed.buffer.contents(), "a\r\nB\r\nc\r\ne");
        ed.revert_hunks(&ed.change_hunks());
        assert_eq!(ed.buffer.contents(), base);
        assert!(ed.change_hunks().is_empty());
        ed.undo();
        assert_eq!(
            ed.buffer.contents(),
            "a\r\nB\r\nc\r\ne",
            "one step of undo each"
        );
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

    #[test]
    fn shift_moves_select_and_plain_moves_collapse() {
        let mut ed = editor("hello world");
        ed.right(true);
        ed.right(true);
        assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 2))));
        assert_eq!(ed.selected_chars(), 2);
        ed.left(false);
        assert_eq!(
            (ed.selection(), ed.cursor()),
            (None, pos(0, 0)),
            "collapses to the start"
        );
        ed.motion(true, Editor::move_end);
        ed.right(false);
        assert_eq!(
            (ed.selection(), ed.cursor()),
            (None, pos(0, 11)),
            "collapses to the end"
        );
        ed.motion(true, Editor::move_home);
        ed.motion(false, Editor::move_end);
        assert_eq!(ed.selection(), None, "a plain move drops it");
    }

    #[test]
    fn typing_replaces_the_selection_in_one_undo_step() {
        let mut ed = editor("hello world");
        ed.select_word();
        assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 5))));
        for c in "bye".chars() {
            ed.insert_char(c);
        }
        assert_eq!(ed.buffer.text(), "bye world");
        ed.undo();
        assert_eq!(
            ed.buffer.text(),
            "hello world",
            "the replacement and the typing after it"
        );
        ed.select_all();
        ed.backspace();
        assert_eq!(ed.buffer.text(), "");
        ed.undo();
        assert_eq!(ed.buffer.text(), "hello world");
    }

    #[test]
    fn words_lines_and_clicks() {
        let mut ed = editor("let x = a.b;\nnext");
        ed.click(0, 9, false);
        ed.select_word();
        assert_eq!(
            ed.selection(),
            Some((pos(0, 9), pos(0, 10))),
            "punctuation run"
        );
        ed.click(0, 1, false);
        ed.select_line();
        assert_eq!(
            ed.selection(),
            Some((pos(0, 0), pos(1, 0))),
            "with its line break"
        );
        ed.click(0, 2, false);
        ed.click(1, 2, true);
        assert_eq!(
            ed.selection(),
            Some((pos(0, 2), pos(1, 2))),
            "drag or Shift+click"
        );
    }

    #[test]
    fn tab_indents_and_shift_tab_outdents_selected_lines() {
        let mut ed = editor("a\n\nb\nc");
        ed.motion(true, Editor::move_down);
        ed.motion(true, Editor::move_down);
        ed.motion(true, Editor::move_end);
        ed.indent();
        assert_eq!(
            ed.buffer.text(),
            "\ta\n\n\tb\nc",
            "empty lines are left alone"
        );
        assert_eq!(
            ed.selection(),
            Some((pos(0, 0), pos(2, 2))),
            "still selected"
        );
        ed.outdent();
        assert_eq!(ed.buffer.text(), "a\n\nb\nc");
        ed.undo();
        assert_eq!(ed.buffer.text(), "\ta\n\n\tb\nc");
        ed.undo();
        assert_eq!(ed.buffer.text(), "a\n\nb\nc");

        // Spaces count as indentation up to a tab's width; no selection:
        // the cursor's line.
        let mut ed = editor("      x");
        ed.outdent();
        assert_eq!(ed.buffer.text(), "  x");
        // A selection inside one line: Tab replaces it.
        let mut ed = editor("abc");
        ed.right(true);
        ed.indent();
        assert_eq!(ed.buffer.text(), "\tbc");
    }

    #[test]
    fn copy_cut_and_paste_a_selection() {
        let mut ed = editor("hello world");
        ed.select_word();
        assert_eq!(
            ed.copy(),
            Clip {
                text: "hello".into(),
                linewise: false
            }
        );
        let clip = ed.cut();
        assert_eq!(ed.buffer.text(), " world");
        ed.motion(false, Editor::move_end);
        ed.paste(&clip);
        assert_eq!(ed.buffer.text(), " worldhello");
        assert_eq!(ed.cursor(), pos(0, 11));
        ed.undo();
        assert_eq!(ed.buffer.text(), " world", "a paste is one step");
    }

    #[test]
    fn without_a_selection_whole_lines_are_copied_and_pasted_above() {
        let mut ed = editor("one\ntwo\nthree");
        ed.move_right();
        let clip = ed.copy();
        assert_eq!(
            clip,
            Clip {
                text: "one\n".into(),
                linewise: true
            }
        );
        ed.motion(false, Editor::move_down);
        ed.paste(&clip);
        assert_eq!(ed.buffer.text(), "one\none\ntwo\nthree");
        assert_eq!(ed.cursor(), pos(2, 1), "still on two, same column");

        // Cutting the last line takes the break before it.
        ed.motion(false, Editor::move_doc_end);
        let clip = ed.cut();
        assert_eq!(clip.text, "three\n");
        assert_eq!(ed.buffer.text(), "one\none\ntwo");
        assert_eq!(ed.cursor().line, 2);
        ed.undo();
        assert_eq!(ed.buffer.text(), "one\none\ntwo\nthree");
    }

    #[test]
    fn pasted_line_breaks_take_the_files_own() {
        let mut ed = editor("a\r\nb");
        ed.paste(&Clip {
            text: "x\ny\r\n".into(),
            linewise: false,
        });
        assert_eq!(ed.buffer.text(), "x\r\ny\r\na\r\nb");
        assert_eq!(ed.cursor(), pos(2, 0));
    }

    #[test]
    fn word_moves_stop_at_word_and_punctuation_runs() {
        let mut ed = editor("let x = a.b;\nnext");
        let mut stops = Vec::new();
        for _ in 0..8 {
            ed.move_word_right();
            stops.push(ed.cursor());
        }
        assert_eq!(
            stops,
            [
                pos(0, 3),
                pos(0, 5),
                pos(0, 7),
                pos(0, 9),
                pos(0, 10),
                pos(0, 11),
                pos(0, 12),
                pos(1, 0)
            ]
        );
        let mut stops = Vec::new();
        for _ in 0..4 {
            ed.move_word_left();
            stops.push(ed.cursor());
        }
        assert_eq!(stops, [pos(0, 12), pos(0, 11), pos(0, 10), pos(0, 9)]);
    }

    #[test]
    fn word_deletes_and_shift_selects() {
        let mut ed = editor("foo bar baz");
        ed.motion(false, Editor::move_end);
        ed.delete_word_left();
        assert_eq!(ed.buffer.text(), "foo bar ");
        ed.delete_word_left();
        assert_eq!(ed.buffer.text(), "foo ", "spaces and the word before them");
        ed.undo();
        assert_eq!(
            ed.buffer.text(),
            "foo bar baz",
            "one step, as a run of Backspace"
        );

        ed.motion(false, Editor::move_home);
        ed.delete_word_right();
        assert_eq!(ed.buffer.text(), " bar baz");
        ed.motion(true, Editor::move_word_right);
        assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 4))));

        // At a line's edge, the line break goes.
        let mut ed = editor("ab\ncd");
        ed.motion(false, Editor::move_down);
        ed.delete_word_left();
        assert_eq!(ed.buffer.text(), "abcd");
    }

    #[test]
    fn alt_arrows_move_and_copy_lines() {
        let mut ed = editor("a\nb\nc\nd");
        ed.motion(false, Editor::move_down);
        ed.motion(true, Editor::move_down);
        ed.motion(true, Editor::move_end);
        ed.move_lines(true);
        assert_eq!(ed.buffer.text(), "b\nc\na\nd");
        assert_eq!(
            ed.selection(),
            Some((pos(0, 0), pos(1, 1))),
            "the selection moves along"
        );
        ed.move_lines(true);
        assert_eq!(ed.buffer.text(), "b\nc\na\nd", "nothing above");
        ed.move_lines(false);
        ed.move_lines(false);
        assert_eq!(ed.buffer.text(), "a\nd\nb\nc");
        ed.undo();
        ed.undo();
        ed.undo();
        assert_eq!(ed.buffer.text(), "a\nb\nc\nd");

        let mut ed = editor("x\ny");
        ed.right(false);
        ed.copy_lines(true);
        assert_eq!(ed.buffer.text(), "x\nx\ny");
        assert_eq!(ed.cursor(), pos(1, 1), "on the copy below");
        ed.copy_lines(false);
        assert_eq!(ed.buffer.text(), "x\nx\nx\ny");
        assert_eq!(ed.cursor(), pos(1, 1), "on the copy above");
    }

    #[test]
    fn delete_lines_and_insert_lines() {
        let mut ed = editor("one\n  two\nthree");
        ed.motion(false, Editor::move_down);
        ed.motion(false, Editor::move_end);
        ed.insert_line(true);
        assert_eq!(
            ed.buffer.text(),
            "one\n  two\n  \nthree",
            "keeps the indentation"
        );
        assert_eq!(ed.cursor(), pos(2, 2));
        ed.insert_line(false);
        assert_eq!(ed.buffer.text(), "one\n  two\n  \n  \nthree");
        assert_eq!(ed.cursor(), pos(2, 2));
        ed.undo();
        ed.undo();
        ed.delete_lines();
        assert_eq!(ed.buffer.text(), "one\nthree");
        ed.motion(false, Editor::move_doc_end);
        ed.delete_lines();
        assert_eq!(
            ed.buffer.text(),
            "one",
            "the last line takes the break before"
        );
        ed.delete_lines();
        assert_eq!(ed.buffer.text(), "");
        ed.undo();
        ed.undo();
        ed.undo();
        assert_eq!(ed.buffer.text(), "one\n  two\nthree");
    }

    #[test]
    fn ctrl_slash_toggles_line_and_block_comments() {
        let mut ed = editor("fn a() {\n    x;\n\n    // y;\n}");
        ed.comment = Some(Comment::Line("//"));
        ed.motion(false, Editor::move_down);
        ed.motion(true, Editor::move_down);
        ed.motion(true, Editor::move_down);
        ed.motion(true, Editor::move_end);
        ed.toggle_comment();
        assert_eq!(
            ed.buffer.text(),
            "fn a() {\n    // x;\n\n    // // y;\n}",
            "not all commented: all get one, blank lines none"
        );
        ed.toggle_comment();
        assert_eq!(ed.buffer.text(), "fn a() {\n    x;\n\n    // y;\n}");
        ed.clear_selection();
        ed.toggle_comment();
        assert_eq!(
            ed.buffer.text(),
            "fn a() {\n    x;\n\n    y;\n}",
            "the cursor's line"
        );
        ed.undo();
        assert_eq!(ed.buffer.text(), "fn a() {\n    x;\n\n    // y;\n}");

        let mut ed = editor("  <p>hi</p>");
        ed.comment = Some(Comment::Block("<!--", "-->"));
        ed.toggle_comment();
        assert_eq!(ed.buffer.text(), "  <!-- <p>hi</p> -->");
        ed.toggle_comment();
        assert_eq!(ed.buffer.text(), "  <p>hi</p>");

        let ed = Editor::new(Buffer::from_str(""));
        assert_eq!(ed.comment, None, "plain text has no marker");
    }

    #[test]
    fn enter_keeps_indentation_and_indents_after_brackets() {
        let mut ed = editor("    x");
        ed.motion(false, Editor::move_end);
        ed.insert_newline();
        assert_eq!(ed.buffer.text(), "    x\n    ");
        assert_eq!(ed.cursor(), pos(1, 4));

        let mut ed = editor("\tfn a() {}");
        ed.motion(false, Editor::move_end);
        ed.left(false);
        ed.insert_newline();
        assert_eq!(ed.buffer.text(), "\tfn a() {\n\t\t\n\t}", "between a pair");
        assert_eq!(ed.cursor(), pos(1, 2));
        ed.undo();
        assert_eq!(ed.buffer.text(), "\tfn a() {}", "one step");

        // Spaces after the cursor go; a file indented with spaces gets spaces.
        let mut ed = editor("if x {   y\n  z");
        ed.click(0, 6, false);
        ed.insert_newline();
        assert_eq!(ed.buffer.text(), "if x {\n    y\n  z");
    }

    #[test]
    fn closing_bracket_outdents_to_its_opener() {
        let mut ed = editor("\tfoo(\n\t\ta,\n\t\t");
        ed.motion(false, Editor::move_doc_end);
        ed.insert_char(')');
        assert_eq!(ed.buffer.text(), "\tfoo(\n\t\ta,\n\t)");
        assert_eq!(ed.cursor(), pos(2, 2));
        ed.insert_char(';');
        ed.undo();
        assert_eq!(ed.buffer.text(), "\tfoo(\n\t\ta,\n\t\t", "typing, one step");

        // Not first on the line: as typed.
        let mut ed = editor("{\n\tx");
        ed.motion(false, Editor::move_doc_end);
        ed.insert_char('}');
        assert_eq!(ed.buffer.text(), "{\n\tx}");
    }

    #[test]
    fn brackets_and_quotes_close_themselves() {
        let mut ed = editor("");
        for c in "f(\"a\")".chars() {
            ed.insert_char(c);
        }
        assert_eq!(
            ed.buffer.text(),
            "f(\"a\")",
            "the closing ones are stepped over"
        );
        assert_eq!(ed.cursor(), pos(0, 6));

        // Not before text, nor a quote after a word.
        let mut ed = editor("x");
        ed.insert_char('(');
        assert_eq!(ed.buffer.text(), "(x");
        let mut ed = editor("");
        ed.insert_char('a');
        ed.insert_char('"');
        assert_eq!(ed.buffer.text(), "a\"");

        // Backspace between an empty pair takes both.
        let mut ed = editor("");
        ed.insert_char('[');
        ed.backspace();
        assert_eq!(ed.buffer.text(), "");
    }

    #[test]
    fn single_quotes_pair_by_language_and_selections_get_wrapped() {
        let mut ed = editor("");
        ed.insert_char('\'');
        assert_eq!(ed.buffer.text(), "'", "plain text: an apostrophe");
        let mut ed = editor("");
        ed.comment = Some(Comment::Line("#"));
        ed.insert_char('\'');
        assert_eq!(ed.buffer.text(), "''");

        let mut ed = editor("ab cd");
        ed.select_word();
        ed.insert_char('(');
        assert_eq!(ed.buffer.text(), "(ab) cd");
        assert_eq!(
            ed.selection(),
            Some((pos(0, 1), pos(0, 3))),
            "still selected"
        );
        ed.insert_char('"');
        assert_eq!(ed.buffer.text(), "(\"ab\") cd");
        ed.undo();
        ed.undo();
        assert_eq!(ed.buffer.text(), "ab cd");
    }

    #[test]
    fn the_word_at_the_cursor_is_found_as_a_whole_word() {
        let mut ed = editor("let ab = ab_c + ab;\nab(cab, ab)");
        ed.click(0, 5, false);
        assert_eq!(ed.word_occurrences(), [4..6, 16..18, 20..22, 28..30]);
        ed.click(0, 7, false);
        assert!(ed.word_occurrences().is_empty(), "not in a word");
        ed.click(0, 6, false);
        assert_eq!(ed.word_occurrences().len(), 4, "at its end");
        ed.motion(true, Editor::move_left);
        assert!(ed.word_occurrences().is_empty(), "not with a selection");
    }

    #[test]
    fn indent_guides_run_through_blank_lines() {
        let mut ed = editor("fn a() {\n\tif x {\n\n\t\ty();\n\t}\n  \n}");
        let indents: Vec<usize> = (0..7).map(|l| ed.guide_indent(l)).collect();
        assert_eq!(
            indents,
            [0, 4, 8, 8, 4, 4, 0],
            "blank lines: in their block"
        );
        ed.click(3, 0, false);
        assert_eq!(ed.active_guide(), Some((4, 2..=3)), "the innermost block");
        ed.click(1, 0, false);
        assert_eq!(
            ed.active_guide(),
            Some((4, 2..=3)),
            "a line opening a block: its block"
        );
        ed.click(0, 0, false);
        assert_eq!(ed.active_guide(), Some((0, 1..=5)));
        ed.click(6, 0, false);
        assert_eq!(ed.active_guide(), None);
    }

    #[test]
    fn brackets_pair_up_and_go_to_bracket_jumps() {
        let mut ed = editor("fn a(b: [u8]) {\n    x(1);\n}");
        ed.motion(false, Editor::move_end);
        assert_eq!(
            ed.bracket_pair(),
            Some((pos(0, 14), pos(2, 0))),
            "the brace before"
        );
        ed.go_to_bracket();
        assert_eq!(ed.cursor(), pos(2, 0));
        ed.go_to_bracket();
        assert_eq!(ed.cursor(), pos(0, 14), "and back");
        ed.click(0, 4, false);
        assert_eq!(
            ed.bracket_pair(),
            Some((pos(0, 4), pos(0, 12))),
            "the paren after"
        );
        ed.click(1, 6, false);
        assert_eq!(ed.enclosing_pair(), Some((pos(1, 5), pos(1, 7))));
        ed.click(1, 2, false);
        assert_eq!(ed.bracket_pair(), None);
        assert_eq!(ed.enclosing_pair(), Some((pos(0, 14), pos(2, 0))));
        ed.go_to_bracket();
        assert_eq!(
            ed.cursor(),
            pos(2, 0),
            "away from brackets: the closing one"
        );
    }

    #[test]
    fn brackets_in_strings_do_not_count() {
        let mut ed = Editor::new(Buffer::from_str("f(\")\", x)"));
        ed.highlighter = Highlighter::new(Some(std::path::Path::new("a.rs")), "");
        ed.highlight(10, Instant::now() + std::time::Duration::from_secs(5));
        ed.click(0, 2, false);
        assert_eq!(
            ed.bracket_pair(),
            Some((pos(0, 1), pos(0, 8))),
            "not the one in quotes"
        );
    }

    #[test]
    fn reload_takes_the_disk_text_as_one_undo_step() {
        let dir = std::env::temp_dir().join(format!("vcrust-reload-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.txt");
        std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
        let mut ed = Editor::new(Buffer::open(&path).unwrap());
        ed.motion(false, Editor::move_doc_end);
        std::fs::write(&path, "one\n2\n").unwrap();
        ed.reload().unwrap();
        assert_eq!(ed.buffer.text(), "one\n2\n");
        assert!(!ed.buffer.is_dirty());
        assert_eq!(ed.cursor(), pos(2, 0), "clamped into the shorter text");
        ed.undo();
        assert_eq!(ed.buffer.text(), "one\ntwo\nthree\n");
        assert!(
            ed.buffer.is_dirty(),
            "the text before differs from the file"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
