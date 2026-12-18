//! Indent guides and bracket pairs.

use super::{BRACKET_SCAN_LINES, Editor, GUIDE_SCAN_LINES, Position, closer_of, opener_of};
use crate::text;

impl Editor {
    /// Indent width in cells; `None` if blank.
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

    /// Guide depth. Blank lines continue guides: one level past the smaller
    /// indent of their neighbours, up to the larger (none at file edges).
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

    /// Active indent guide: the innermost block at (or opened just after) the
    /// cursor, as cell column and line range.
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

    /// The bracket isn't in a string or comment.
    /// The line's code bracket columns, as highlighting found them; `None`
    /// if unknown, or edited since (highlighting learns of edits as it is
    /// drawn).
    fn code_brackets(&self, line: usize) -> Option<&[usize]> {
        if self.buffer.changed_from().is_some_and(|from| line >= from) {
            return None;
        }
        self.highlighter.code_brackets(line)
    }

    pub(super) fn is_code_bracket(&self, line: usize, col: usize) -> bool {
        match self.code_brackets(line) {
            Some(cols) => cols.binary_search(&col).is_ok(),
            None => true,
        }
    }

    /// The line's code brackets, columns and chars, left to right: from
    /// highlighting where done, which knows strings and comments, else every
    /// bracket. Scans read these, not whole lines.
    fn line_brackets(&self, line: usize) -> Vec<(usize, char)> {
        match self.code_brackets(line) {
            Some(cols) => {
                let start = self.buffer.char_idx(line, 0);
                cols.iter()
                    .map(|&col| (col, self.buffer.char_at(start + col)))
                    .collect()
            }
            None => self
                .buffer
                .line_chars(line)
                .enumerate()
                .filter(|&(_, c)| closer_of(c).is_some() || opener_of(c).is_some())
                .collect(),
        }
    }

    fn bracket_at(&self, p: Position) -> Option<char> {
        let c = self.buffer.line_chars(p.line).nth(p.col)?;
        let bracket = closer_of(c).is_some() || opener_of(c).is_some();
        (bracket && self.is_code_bracket(p.line, p.col)).then_some(c)
    }

    /// Matching bracket for `c` at `at`, scanning code brackets forward or
    /// back.
    pub(super) fn partner(&self, at: Position, c: char) -> Option<Position> {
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
            let mut brackets = self.line_brackets(line);
            if line == at.line {
                brackets.retain(|&(col, _)| {
                    if forward {
                        col >= at.col
                    } else {
                        col <= at.col
                    }
                });
            }
            if !forward {
                brackets.reverse();
            }
            for (col, ch) in brackets {
                if ch != first && ch != step {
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

    /// Bracket before (else after) the cursor and its partner, opener first.
    pub fn bracket_pair(&self) -> Option<(Position, Position)> {
        let cursor = self.cursor;
        let before = cursor
            .col
            .checked_sub(1)
            .map(|col| Position { col, ..cursor });
        // An unmatched bracket before gives way to the one after.
        before.into_iter().chain([cursor]).find_map(|at| {
            let partner = self.partner(at, self.bracket_at(at)?)?;
            Some((at.min(partner), at.max(partner)))
        })
    }

    /// Innermost enclosing pair, opener first: the active pair for guides.
    /// Found once per text and cursor, as each frame asks.
    pub fn enclosing_pair(&self) -> Option<(Position, Position)> {
        let key = (
            self.buffer.revision(),
            self.cursor,
            self.highlighter.highlighted(),
        );
        if let Some((at, pair)) = self.enclosing_cache.get()
            && at == key
        {
            return pair;
        }
        let pair = self.find_enclosing_pair();
        self.enclosing_cache.set(Some((key, pair)));
        pair
    }

    fn find_enclosing_pair(&self) -> Option<(Position, Position)> {
        let mut depth = [0usize; 3];
        let kind = |c: char| match c {
            '(' | ')' => 0,
            '[' | ']' => 1,
            _ => 2,
        };
        let first = self.cursor.line.saturating_sub(BRACKET_SCAN_LINES);
        for line in (first..=self.cursor.line).rev() {
            let brackets = self.line_brackets(line);
            for &(col, c) in brackets.iter().rev() {
                if line == self.cursor.line && col >= self.cursor.col {
                    continue;
                }
                let opening = closer_of(c).is_some();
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

    /// Ctrl+Shift+\: to the matching bracket, or the enclosing pair's closer.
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
}
