//! Expand / shrink selection (Shift+Alt+Right / Left): each step selects the
//! smallest region holding the selection: the word, a string's contents then
//! the string, brackets' contents then the brackets, the line's text, a block
//! (a folding region, its closing line too), the file. The server's selection
//! ranges, once come, join them. Shrinking retraces the steps.

use std::ops::Range;

use super::{BRACKET_SCAN_LINES, Editor, Position, char_class, closer_of, opener_of};

/// Lines above the cursor searched for blocks holding it.
const BLOCK_SCAN_LINES: usize = 1000;

/// Selections expanded from, for shrinking, valid while the selection is the
/// last one expanded to.
#[derive(Clone, Debug, Default)]
pub(super) struct Expansion {
    /// Where the first step started: the server's ranges are asked there.
    origin: Position,
    /// Earlier selections (anchor, cursor), the last most recent.
    steps: Vec<(Option<Position>, Position)>,
    /// The selection the last step made, and the document's revision then.
    made: (Position, Position, u64),
}

impl Editor {
    /// The running expansion, if the selection is still the one it made.
    fn live_expansion(&self) -> Option<&Expansion> {
        let ex = self.expansion.as_ref()?;
        let current = (self.anchor?, self.cursor, self.buffer.revision());
        (ex.made == current).then_some(ex)
    }

    /// Where expanding asks the server: the running expansion's start, else
    /// the cursor.
    pub fn expand_origin(&self) -> Position {
        self.live_expansion().map_or(self.cursor, |ex| ex.origin)
    }

    /// Whether the server's selection ranges for `origin` at this revision
    /// are still to come.
    pub fn wants_server_selection(&self, origin: Position) -> bool {
        self.server_selection
            .as_ref()
            .is_none_or(|(revision, at, _)| *revision != self.buffer.revision() || *at != origin)
    }

    /// The server's selection ranges at `origin`, innermost first, for
    /// `revision`.
    pub fn set_server_selection(
        &mut self,
        revision: u64,
        origin: Position,
        ranges: Vec<Range<usize>>,
    ) {
        self.server_selection = Some((revision, origin, ranges));
    }

    /// Shift+Alt+Right: the next larger region. Returns whether it grew.
    pub fn expand_selection(&mut self) -> bool {
        let (start, end) = self.selection().unwrap_or((self.cursor, self.cursor));
        let (from, to) = (self.idx(start), self.idx(end));
        let origin = self.expand_origin();
        let Some(next) = self
            .selection_candidates(start, end, origin)
            .into_iter()
            .filter(|r| r.start <= from && to <= r.end && r.len() > to - from)
            .min_by_key(|r| (r.len(), std::cmp::Reverse(r.start)))
        else {
            return false;
        };
        let mut ex = self.live_expansion().cloned().unwrap_or(Expansion {
            origin,
            ..Expansion::default()
        });
        ex.steps.push((self.anchor, self.cursor));
        self.carets.clear();
        self.anchor = Some(self.position_of(next.start));
        let cursor = self.position_of(next.end);
        self.cursor.line = cursor.line;
        self.set_col(cursor.col);
        ex.made = (
            self.anchor.unwrap_or_default(),
            self.cursor,
            self.buffer.revision(),
        );
        self.expansion = Some(ex);
        true
    }

    /// Shift+Alt+Left: back to the selection before the last expansion.
    /// Returns whether it shrank.
    pub fn shrink_selection(&mut self) -> bool {
        if self.live_expansion().is_none() {
            self.expansion = None;
            return false;
        }
        let Some(mut ex) = self.expansion.take() else {
            return false;
        };
        let Some((anchor, cursor)) = ex.steps.pop() else {
            return false;
        };
        self.anchor = anchor;
        self.cursor.line = cursor.line;
        self.set_col(cursor.col);
        if let Some(anchor) = anchor
            && !ex.steps.is_empty()
        {
            ex.made = (anchor, self.cursor, self.buffer.revision());
            self.expansion = Some(ex);
        }
        true
    }

    /// Regions around `start..end`, as char ranges, unordered.
    fn selection_candidates(
        &self,
        start: Position,
        end: Position,
        origin: Position,
    ) -> Vec<Range<usize>> {
        let mut out = Vec::new();
        if start.line == end.line {
            let line = start.line;
            let chars: Vec<char> = self.buffer.line_chars(line).collect();
            let base = self.buffer.char_idx(line, 0);
            let at = |col: usize| base + col;
            // The word.
            let word = |c: char| char_class(c) == 0;
            let mut ws = start.col.min(chars.len());
            while ws > 0 && word(chars[ws - 1]) {
                ws -= 1;
            }
            let mut we = end.col.min(chars.len()).max(ws);
            while we < chars.len() && word(chars[we]) {
                we += 1;
            }
            if chars[ws..we].iter().all(|&c| word(c)) && ws < we {
                out.push(at(ws)..at(we));
            }
            // Strings on the line: contents, then with the quotes.
            for (open, close) in self.strings_on(&chars) {
                out.push(at(open + 1)..at(close));
                out.push(at(open)..at(close + 1));
            }
            // The line's text, then the line.
            let first = chars.iter().position(|c| !c.is_whitespace());
            let last = chars.iter().rposition(|c| !c.is_whitespace());
            if let (Some(first), Some(last)) = (first, last) {
                out.push(at(first)..at(last + 1));
            }
        }
        // Brackets around: contents, then the brackets.
        for (open, close) in self.enclosing_brackets(start) {
            let (open, close) = (self.idx(open), self.idx(close));
            out.push(open + 1..close);
            out.push(open..close + 1);
        }
        // Blocks: folding regions holding the lines, with their closing line.
        let last_line = self.last_line();
        let first = start.line.saturating_sub(BLOCK_SCAN_LINES);
        for line in (first..=start.line).rev() {
            let Some(mut last) = self.fold_range(line) else {
                continue;
            };
            let closes = |l: usize| {
                self.buffer
                    .line_chars(l)
                    .find(|c| !c.is_whitespace())
                    .is_some_and(|c| opener_of(c).is_some())
            };
            if last < last_line && closes(last + 1) {
                last += 1;
            }
            if last < end.line {
                continue;
            }
            let indent = self
                .buffer
                .line_chars(line)
                .take_while(|c| c.is_whitespace())
                .count();
            let tail = self.buffer.line_chars(last).count();
            out.push(self.buffer.char_idx(line, indent)..self.buffer.char_idx(last, tail));
        }
        // The server's, asked where the expansion started.
        if let Some((revision, at, ranges)) = &self.server_selection
            && *revision == self.buffer.revision()
            && *at == origin
        {
            out.extend(ranges.iter().cloned());
        }
        out.push(0..self.buffer.len_chars());
        out
    }

    /// Quoted strings on a line, as the quotes' columns. A `'` counts only
    /// after a non-word char, and in Rust only around a char (not a
    /// lifetime).
    fn strings_on(&self, chars: &[char]) -> Vec<(usize, usize)> {
        let rust = self.language() == "Rust";
        let mut out = Vec::new();
        let mut col = 0;
        while col < chars.len() {
            let q = chars[col];
            let quote = q == '"'
                || q == '`'
                || (q == '\'' && (col == 0 || char_class(chars[col - 1]) != 0));
            if !quote {
                col += 1;
                continue;
            }
            let mut end = col + 1;
            let mut close = None;
            while end < chars.len() {
                match chars[end] {
                    '\\' => end += 2,
                    c if c == q => {
                        close = Some(end);
                        break;
                    }
                    _ => end += 1,
                }
            }
            match close {
                // A Rust char is one char or an escape; else a lifetime.
                Some(close) if q == '\'' && rust && close != col + 2 && chars[col + 1] != '\\' => {
                    col += 1
                }
                Some(close) => {
                    out.push((col, close));
                    col = close + 1;
                }
                None => col += 1,
            }
        }
        out
    }

    /// Code bracket pairs around `at`, innermost first: each opener before it
    /// left open, and its partner.
    fn enclosing_brackets(&self, at: Position) -> Vec<(Position, Position)> {
        let mut out = Vec::new();
        let mut depth = 0usize;
        let first = at.line.saturating_sub(BRACKET_SCAN_LINES);
        for line in (first..=at.line).rev() {
            let chars: Vec<char> = self.buffer.line_chars(line).collect();
            let upto = if line == at.line {
                at.col.min(chars.len())
            } else {
                chars.len()
            };
            for col in (0..upto).rev() {
                let c = chars[col];
                let closer = opener_of(c).is_some();
                let opener = closer_of(c).is_some();
                if !(closer || opener) || !self.is_code_bracket(line, col) {
                    continue;
                }
                if closer {
                    depth += 1;
                } else if depth > 0 {
                    depth -= 1;
                } else {
                    let open = Position { line, col };
                    let Some(close) = self.partner(open, c) else {
                        return out;
                    };
                    out.push((open, close));
                }
            }
        }
        out
    }
}
