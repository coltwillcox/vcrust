//! Sticky scroll, as VS Code's (`editor.stickyScroll.enabled`): the first
//! lines of the blocks the top of the view is in (a `fn`, an `impl`, a
//! class) stay at the top as it scrolls, over the rows they cover. The
//! blocks are the regions that fold: the language server's, else the
//! brackets', else the indentation's.

use super::{BRACKET_SCAN_LINES, Editor};

impl Editor {
    /// The lines to stick at the top of the view as last laid out,
    /// outermost first, `max` at most: those of the blocks still open at
    /// the first row they leave in sight, and begun above the view. A
    /// block's last line coming up takes it away.
    pub fn sticky_lines(&self, max: usize) -> Vec<usize> {
        if self.buffer.is_large() {
            return Vec::new();
        }
        let rows = self.view_rows();
        let Some(top) = rows.first().map(|row| row.line) else {
            return Vec::new();
        };
        for k in 0..=max {
            let Some(row) = rows.get(k) else {
                break;
            };
            let mut chain: Vec<usize> = self
                .enclosing(row.line)
                .into_iter()
                .filter(|&start| start < top)
                .collect();
            chain.truncate(max);
            if chain.len() <= k {
                return chain;
            }
        }
        Vec::new()
    }

    /// The first lines of the regions `line` is in below their first line,
    /// outermost first. Going up from `line`, only a line indented less
    /// than the last one found can begin another.
    fn enclosing(&self, line: usize) -> Vec<usize> {
        let mut chain = Vec::new();
        let mut bound = self.indent_of(line).unwrap_or(usize::MAX);
        let first = line.saturating_sub(BRACKET_SCAN_LINES);
        for start in (first..line).rev() {
            if bound == 0 {
                break;
            }
            let Some(indent) = self.indent_of(start) else {
                continue;
            };
            if indent < bound && self.fold_range(start).is_some_and(|end| end >= line) {
                chain.push(start);
                bound = indent;
            }
        }
        chain.reverse();
        chain
    }

    /// The visual column of `line`'s first char that is not blank; `None`
    /// for a blank line.
    fn indent_of(&self, line: usize) -> Option<usize> {
        let first = self
            .buffer
            .line_chars(line)
            .position(|c| !c.is_whitespace())?;
        Some(crate::text::vcol_of(self.buffer.line_chars(line), first))
    }
}
