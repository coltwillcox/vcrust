//! Sticky scroll (`editor.stickyScroll.enabled`): the first lines of the blocks
//! enclosing the top of the view stay pinned. Blocks are fold regions.

use super::{BRACKET_SCAN_LINES, Editor};

impl Editor {
    /// Lines to pin, outermost first, at most `max`: blocks begun above the
    /// view and still open at the first visible row below them.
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

    /// First lines of the regions enclosing `line`, outermost first. Walking
    /// up, only a less-indented line can start one.
    pub(super) fn enclosing(&self, line: usize) -> Vec<usize> {
        let mut chain = Vec::new();
        let first = line.saturating_sub(BRACKET_SCAN_LINES);
        // A blank line is in what the line above it is in, or what that line
        // opens: no deeper than one past its indent. Unbounded, every line
        // above would be tried.
        let mut bound = match self.indent_of(line) {
            Some(indent) => indent,
            None => (first..line)
                .rev()
                .find_map(|l| self.indent_of(l))
                .map_or(0, |indent| indent + 1),
        };
        for start in (first..line).rev() {
            if bound == 0 {
                break;
            }
            let Some(indent) = self.indent_of(start) else {
                continue;
            };
            if indent >= bound {
                continue;
            }
            match self.fold_range(start) {
                Some(end) if end >= line => {
                    chain.push(start);
                    bound = indent;
                }
                // A block closed above: what encloses this line encloses it
                // too, so starts less indented than it.
                Some(_) => bound = indent,
                None => {}
            }
        }
        chain.reverse();
        chain
    }

    /// Visual column of `line`'s first non-blank char; `None` if blank.
    fn indent_of(&self, line: usize) -> Option<usize> {
        let first = self
            .buffer
            .line_chars(line)
            .position(|c| !c.is_whitespace())?;
        Some(crate::text::vcol_of(self.buffer.line_chars(line), first))
    }
}
