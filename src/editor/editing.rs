//! Typing and deleting: characters, newlines with auto-indent, pairs,
//! the clipboard.

use super::{Editor, Position, closer_of, is_quote, opener_of};
use crate::{
    buffer::LineEnding,
    clipboard::Clip,
    history::{Change, EditKind},
    text,
};

impl Editor {
    /// Ctrl+C: the selection, or the whole line with its break.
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

    /// Ctrl+X: copies, then removes. A whole line keeps the column.
    pub fn cut(&mut self) -> Clip {
        let clip = self.copy();
        if self.replace_selection(EditKind::Other, "") {
            return clip;
        }
        // An empty selection's anchor would be left past the line.
        self.anchor = None;
        let before = self.cursor;
        let line = self.cursor.line;
        let (mut from, to) = self.line_range(line);
        if line == self.last_line() && line > 0 {
            // The last line has no break: take the previous one.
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

    /// Pastes as one undo step with the file's line breaks. Whole-line clips go
    /// above the cursor line; others at the cursor or over the selection.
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

    /// A line's char range with its break.
    fn line_range(&self, line: usize) -> (usize, usize) {
        let from = self.buffer.char_idx(line, 0);
        let to = if line < self.last_line() {
            self.buffer.char_idx(line + 1, 0)
        } else {
            from + self.buffer.line_len(line)
        };
        (from, to)
    }

    /// Inserts a char (`'\t'` is a real tab). A closing bracket first on a line
    /// takes its opener's line indent. Brackets and quotes auto-close before
    /// non-text and wrap selections; typing an existing closer steps over it.
    /// A line break typed as a char (as a terminal may send Enter) is Enter.
    pub fn insert_char(&mut self, c: char) {
        if matches!(c, '\n' | '\r') {
            return self.insert_newline();
        }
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
        let settings = self.settings();
        let mode = |quote: bool| {
            if quote {
                settings.auto_closing_quotes.as_str()
            } else {
                settings.auto_closing_brackets.as_str()
            }
        };
        let overtypes = (opener_of(c).is_some() && mode(false) != "never")
            || (is_quote(c) && mode(true) != "never");
        if next == Some(c) && overtypes {
            self.set_col(self.cursor.col + 1);
            return;
        }
        let word_before = prev.is_some_and(|p| p.is_alphanumeric() || p == '_');
        let closes_here = match mode(is_quote(c)) {
            "never" => false,
            "always" => true,
            "beforeWhitespace" => next.is_none_or(char::is_whitespace),
            // languageDefined: before non-text, and quotes not after a word.
            _ => {
                next.is_none_or(|n| n.is_whitespace() || ";:.,=}])>\"'`".contains(n))
                    && !(is_quote(c) && (word_before || prev == Some(c)))
            }
        };
        if let Some(close) = self.pair_of(c)
            && closes_here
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

    /// Enter: the document's line break, over the selection. Keeps indentation,
    /// one more after an opener; between a pair the closer gets its own line.
    /// Trailing spaces after the cursor go.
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
        // Drop spaces after the cursor or selection.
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

    /// Auto-closing pair for `c`: brackets and quotes; `'` only in languages
    /// with comments, not Rust, Markdown or plain text.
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

    /// Wraps the selection in `open` and `close`, keeping it selected; one undo
    /// step.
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

    /// Spaces for indentation: the file's way if detected
    /// (`editor.detectIndentation`), else `editor.insertSpaces`.
    pub fn indents_with_spaces(&self) -> bool {
        if let Some(spaces) = self.indent_spaces {
            return spaces;
        }
        let settings = self.settings();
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

    /// One indent level.
    pub(super) fn indent_unit(&self) -> String {
        if self.indents_with_spaces() {
            " ".repeat(text::tab_size())
        } else {
            "\t".into()
        }
    }

    /// Indent for closer `c` typed after only whitespace: its opener's line
    /// indent.
    fn closing_indent(&self, c: char) -> Option<String> {
        let open = opener_of(c)?;
        let line: Vec<char> = self.buffer.line_chars(self.cursor.line).collect();
        let before = &line[..self.cursor.col];
        if before.is_empty() || !before.iter().all(|&c| c == ' ' || c == '\t') {
            return None;
        }
        // Back to the unmatched opener.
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
            // Inside an empty pair: delete both.
            let idx = self.cursor_idx();
            self.set_col(self.cursor.col - 1);
            idx - 1..idx + 1
        } else if self.cursor.col > 0 {
            let idx = self.cursor_idx();
            self.set_col(self.cursor.col - 1);
            idx - 1..idx
        } else if self.cursor.line > 0 {
            // Join with the previous line (break is 1 or 2 chars).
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
}
