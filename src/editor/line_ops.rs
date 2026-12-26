//! Whole-line edits: indent and outdent, move, copy, delete and insert
//! lines, toggle comments, convert indentation.

use super::{Editor, Position, closer_of};
use crate::{
    history::{Change, EditKind},
    language::Comment,
    text,
};

impl Editor {
    /// Converts leading whitespace to spaces or tabs as one undo step, and
    /// indents that way after. Returns lines changed.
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

    /// Tab: indents a multi-line selection, else inserts a tab.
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

    /// Indents the selected or cursor lines one level, skipping empty ones.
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

    /// Shift+Tab: removes one level (a tab or up to a tab's width of spaces)
    /// from the selected or cursor lines.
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

    /// Applies `(line, col, n, text)` edits as one undo step. Cursor and
    /// selection shift with text after an edit, but not at its column.
    pub(super) fn edit_lines(&mut self, mut edits: Vec<(usize, usize, usize, String)>) {
        if edits.is_empty() {
            return;
        }
        // Back to front, so earlier columns stay valid.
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
        // Lines removed at the end: to the new last line.
        let last = self.last_line();
        let clamp = |p: &mut Position| {
            if p.line > last {
                p.line = last;
                p.col = 0;
            }
        };
        let mut cursor = self.cursor;
        shift(&mut cursor);
        clamp(&mut cursor);
        if let Some(anchor) = &mut self.anchor {
            shift(anchor);
            clamp(anchor);
        }
        self.cursor.line = cursor.line;
        self.set_col(cursor.col.min(self.current_line_len()));
        self.history.record_step(changes, before, self.cursor);
    }

    /// Replaces non-overlapping char ranges as one undo step. The cursor moves
    /// with surrounding text, or to the end of a replacement containing it.
    /// Inserts at one spot keep their order, before a replacement there, as LSP
    /// intends. A range overlapping one after it, or past the end (a server's
    /// mistake), is left out rather than applied to the wrong text.
    pub fn replace_ranges(&mut self, edits: Vec<(std::ops::Range<usize>, String)>) {
        if edits.is_empty() {
            return;
        }
        // From the end. At one spot: the replacement first, then inserts last
        // to first.
        let mut edits: Vec<_> = edits.into_iter().enumerate().collect();
        edits.sort_by_key(|(i, (range, _))| std::cmp::Reverse((range.start, range.end, *i)));
        // Each must end where the one after it starts, or before.
        let mut limit = self.buffer.len_chars();
        let edits: Vec<_> = edits
            .into_iter()
            .map(|(_, edit)| edit)
            .filter(|(range, _)| {
                let fits = range.start <= range.end && range.end <= limit;
                if fits {
                    limit = range.start;
                }
                fits
            })
            .collect();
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

    fn line_texts(&self, lines: std::ops::RangeInclusive<usize>) -> Vec<String> {
        lines
            .map(|line| self.buffer.line_chars(line).collect())
            .collect()
    }

    /// Replaces lines `first..=last` (minus the last break) with `texts` as one
    /// undo step, shifting cursor and selection by `delta` lines.
    fn rewrite_lines(&mut self, first: usize, last: usize, texts: &[String], delta: isize) {
        let before = self.cursor;
        let from = self.buffer.char_idx(first, 0);
        let to = self.buffer.char_idx(last, 0) + self.buffer.line_len(last);
        let removed = self.buffer.slice(from..to);
        let inserted = texts.join(self.buffer.line_ending().as_str());
        self.buffer.remove(from..to);
        self.buffer.insert(from, &inserted);
        // A selection ending at the start of the line after moves past the
        // last line with the block: it ends at the end of the text instead.
        let last_line = self.last_line();
        let end = Position {
            line: last_line,
            col: self.buffer.line_len(last_line),
        };
        let mv = |p: &mut Position| {
            p.line = p.line.saturating_add_signed(delta);
            if p.line > last_line {
                *p = end;
            }
        };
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

    /// Alt+Up / Alt+Down: moves the selected or cursor lines.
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

    /// Shift+Alt+Up / Down: duplicates the selected or cursor lines; the
    /// selection follows the copy in that direction.
    pub fn copy_lines(&mut self, down: bool) {
        let (first, last) = self.selected_lines().into_inner();
        let texts = self.line_texts(first..=last);
        let doubled = [texts.clone(), texts].concat();
        let delta = if down { last - first + 1 } else { 0 };
        self.rewrite_lines(first, last, &doubled, delta as isize);
    }

    /// Ctrl+Shift+K: deletes the selected or cursor lines, keeping the column.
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
            // The last line has no break: take the previous one.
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

    /// Ctrl+Enter / Ctrl+Shift+Enter: a new indented line below or above.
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

    /// Ctrl+/: toggles comments on the selected or cursor lines, skipping
    /// blanks. Line markers go at the least indentation, block markers around
    /// each line.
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
}
