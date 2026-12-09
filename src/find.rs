//! Find and replace in the active file, as VS Code's find widget: the
//! matches of what is typed, the current one selected in the editor, with
//! case, whole word and regex toggles (the regex crate, pure Rust).

use std::ops::Range;

use regex::{Regex, RegexBuilder};

use crate::{editor::Editor, field::Field};

/// VS Code stops counting and highlighting matches here.
pub const LIMIT: usize = 19_999;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Alt+C: match case.
    pub case: bool,
    /// Alt+W: whole words only.
    pub word: bool,
    /// Alt+R: the query is a regular expression.
    pub regex: bool,
}

/// Which of the widget's inputs takes the typing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Find,
    Replace,
}

/// What a click on the widget hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// The chevron that shows or hides the replace row.
    ToggleReplace,
    FindInput,
    ReplaceInput,
    Case,
    Word,
    Regex,
    Previous,
    Next,
    Close,
    ReplaceOne,
    ReplaceAll,
}

#[derive(Default)]
pub struct Find {
    pub query: Field,
    pub replacement: Field,
    pub options: Options,
    /// Whether the widget shows.
    pub visible: bool,
    /// Whether the widget has the keys (else the text has them).
    pub focused: bool,
    /// Whether the replace row shows.
    pub replacing: bool,
    pub input: Option<Input>,
    /// Where typing searches from: the selection's start when the widget
    /// opened.
    origin: usize,
    /// Char ranges of the matches, in order, in the text searched last.
    matches: Vec<Range<usize>>,
    /// The query does not compile as a regex.
    pub invalid: bool,
    /// What `matches` were found for: the buffer revision, the query and
    /// the options.
    searched: Option<(u64, String, Options)>,
}

impl Find {
    /// Ctrl+F / Ctrl+H: shows the widget with the find input focused, its
    /// text all selected. A selection within a line, or else the word at
    /// the cursor, becomes the query (`seedSearchStringFromSelection`).
    pub fn open(&mut self, ed: &Editor, replacing: bool) {
        let word = ed.word_range_at_cursor();
        let seed = match ed.selection() {
            Some((start, end)) if start.line == end.line => ed.selected_text(),
            Some(_) => None,
            None => word.clone().map(|range| ed.buffer.slice(range)),
        };
        if let Some(seed) = seed {
            let seed = if self.options.regex {
                regex::escape(&seed)
            } else {
                seed
            };
            self.query.set_selected(seed);
        } else {
            let text = std::mem::take(&mut self.query.text);
            self.query.set_selected(text);
        }
        self.visible = true;
        self.focused = true;
        self.replacing |= replacing;
        self.input = Some(Input::Find);
        self.origin = match (ed.selection_range(), word) {
            (Some(range), _) | (None, Some(range)) => range.start,
            (None, None) => ed.cursor_index(),
        };
    }

    pub fn close(&mut self) {
        self.visible = false;
        self.focused = false;
    }

    /// The input with the keys.
    pub fn field(&mut self) -> &mut Field {
        match self.input {
            Some(Input::Replace) if self.replacing => &mut self.replacement,
            _ => &mut self.query,
        }
    }

    /// Tab: the other input, when the replace row shows.
    pub fn switch_input(&mut self) {
        self.input = match self.input {
            Some(Input::Find) if self.replacing => Some(Input::Replace),
            _ => Some(Input::Find),
        };
    }

    /// The matches in `ed`'s text, searched again when the text, the query
    /// or the options changed.
    pub fn matches(&mut self, ed: &Editor) -> &[Range<usize>] {
        let key = (ed.buffer.revision(), self.query.text.clone(), self.options);
        if self.searched.as_ref() != Some(&key) {
            let text = ed.buffer.contents();
            let found = build(&self.query.text, self.options)
                .map(|re| search(&re, &text, self.options, LIMIT));
            self.invalid = found.is_err();
            self.matches = found.unwrap_or_default();
            self.searched = Some(key);
        }
        &self.matches
    }

    /// The match the editor has selected, if it has one selected.
    pub fn current(&mut self, ed: &Editor) -> Option<usize> {
        let selected = ed.selection_range()?;
        let matches = self.matches(ed);
        let i = matches.partition_point(|m| m.start < selected.start);
        (matches.get(i) == Some(&selected)).then_some(i)
    }

    /// "3 of 17", "? of 17" when no match is selected, or "No results".
    pub fn count(&mut self, ed: &Editor) -> String {
        let current = self.current(ed);
        let total = self.matches(ed).len();
        let total_text = if total >= LIMIT {
            format!("{LIMIT}+")
        } else {
            total.to_string()
        };
        match (current, total) {
            _ if self.query.text.is_empty() => "No results".into(),
            (_, 0) => "No results".into(),
            (Some(i), _) => format!("{} of {total_text}", i + 1),
            (None, _) => format!("? of {total_text}"),
        }
    }

    /// After the query or an option changed: selects the first match from
    /// where the search started, as VS Code does while typing.
    pub fn search_from_origin(&mut self, ed: &mut Editor) {
        let origin = self.origin;
        let matches = self.matches(ed);
        let next = matches
            .iter()
            .find(|m| m.start >= origin)
            .or(matches.first())
            .cloned();
        if let Some(range) = next {
            ed.select_range(range);
        }
    }

    /// Enter / F3, Shift+Enter / Shift+F3: selects the next match after
    /// the selection (or the cursor), or the previous one, wrapping around.
    /// Returns whether there was one.
    pub fn step(&mut self, ed: &mut Editor, forward: bool) -> bool {
        let here = ed
            .selection_range()
            .unwrap_or_else(|| ed.cursor_index()..ed.cursor_index());
        let matches = self.matches(ed);
        let range = if forward {
            let selected_match = matches
                .binary_search_by_key(&here.start, |m| m.start)
                .is_ok();
            let from = if selected_match {
                here.start + 1
            } else {
                here.start
            };
            matches.iter().find(|m| m.start >= from).or(matches.first())
        } else {
            matches
                .iter()
                .rev()
                .find(|m| m.start < here.start)
                .or(matches.last())
        }
        .cloned();
        let Some(range) = range else {
            return false;
        };
        self.origin = range.start;
        ed.select_range(range);
        true
    }

    /// The replacement for the match at `range` (with `$1` and `$<name>`
    /// groups filled in, in regex mode).
    fn replacement_for(&self, re: &Regex, text: &str, byte: usize) -> String {
        if !self.options.regex {
            return self.replacement.text.clone();
        }
        let mut out = String::new();
        if let Some(caps) = re.captures_at(text, byte) {
            caps.expand(&expansion(&self.replacement.text), &mut out);
        }
        out
    }

    /// Enter in the replace input: replaces the selected match and selects
    /// the next one; without a match selected, only selects the next.
    pub fn replace_one(&mut self, ed: &mut Editor) {
        let Some(i) = self.current(ed) else {
            self.step(ed, true);
            return;
        };
        let Ok(re) = build(&self.query.text, self.options) else {
            return;
        };
        let range = self.matches[i].clone();
        let text = ed.buffer.contents();
        let byte = byte_of(&text, range.start);
        let with = self.replacement_for(&re, &text, byte);
        let after = range.start + with.chars().count();
        ed.replace_ranges(vec![(range, with)]);
        // On from the replaced text.
        let matches = self.matches(ed);
        let next = matches
            .iter()
            .find(|m| m.start >= after)
            .or(matches.first())
            .cloned();
        match next {
            Some(next) => ed.select_range(next),
            None => ed.clear_selection(),
        }
    }

    /// Ctrl+Alt+Enter: replaces every match, as one undo step, those past
    /// [`LIMIT`] too. Returns how many.
    pub fn replace_all(&mut self, ed: &mut Editor) -> usize {
        let Ok(re) = build(&self.query.text, self.options) else {
            return 0;
        };
        let text = ed.buffer.contents();
        let matches = search(&re, &text, self.options, usize::MAX);
        let starts: Vec<usize> = matches.iter().map(|m| m.start).collect();
        let mut bytes = byte_offsets(&text, starts.into_iter());
        let edits: Vec<(Range<usize>, String)> = matches
            .into_iter()
            .map(|range| {
                let with = self.replacement_for(&re, &text, bytes.next().unwrap_or(0));
                (range, with)
            })
            .collect();
        let count = edits.len();
        ed.replace_ranges(edits);
        count
    }
}

/// The regex for `query`: escaped unless it is one already; `^` and `$`
/// match at line breaks, `\r\n` ones too.
fn build(query: &str, options: Options) -> Result<Regex, regex::Error> {
    let pattern = if options.regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    RegexBuilder::new(&pattern)
        .case_insensitive(!options.case)
        .multi_line(true)
        .crlf(true)
        .build()
}

/// A replacement as VS Code reads it, in the regex crate's terms: `$1` to
/// `$99` a group however the text goes on (`$1foo` is group 1, then
/// `foo`), `$0` and `$&` the whole match, `$<name>` a named group, `$$` a
/// `$`, and any other `$` itself. `${1}` and `${name}` stay groups.
fn expansion(replacement: &str) -> String {
    let mut out = String::with_capacity(replacement.len());
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '$' {
            out.push(c);
            continue;
        }
        match chars.peek().copied() {
            Some('$') => {
                chars.next();
                out.push_str("$$");
            }
            Some('&') => {
                chars.next();
                out.push_str("${0}");
            }
            Some(d) if d.is_ascii_digit() => {
                let mut group = String::new();
                while group.len() < 2
                    && let Some(d) = chars.next_if(char::is_ascii_digit)
                {
                    group.push(d);
                }
                out.push_str(&format!("${{{group}}}"));
            }
            Some('<') => {
                let rest: String = chars.clone().skip(1).collect();
                match rest.find('>') {
                    Some(end) if end > 0 => {
                        let name = &rest[..end];
                        out.push_str(&format!("${{{name}}}"));
                        for _ in 0..name.chars().count() + 2 {
                            chars.next();
                        }
                    }
                    _ => out.push_str("$$"),
                }
            }
            Some('{') => out.push('$'),
            _ => out.push_str("$$"),
        }
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// VS Code's whole word test: no word char runs on past either end of the
/// match (an end that is not a word char itself is a boundary already).
fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let matched = &text[start..end];
    let left = match (text[..start].chars().next_back(), matched.chars().next()) {
        (Some(before), Some(first)) => !(is_word(before) && is_word(first)),
        _ => true,
    };
    let right = match (matched.chars().next_back(), text[end..].chars().next()) {
        (Some(last), Some(after)) => !(is_word(last) && is_word(after)),
        _ => true,
    };
    left && right
}

/// The matches of `re` in `text`, as char ranges, at most `limit`; empty
/// ones are skipped.
fn search(re: &Regex, text: &str, options: Options, limit: usize) -> Vec<Range<usize>> {
    let mut matches = Vec::new();
    let (mut chars, mut byte) = (0, 0);
    for m in re.find_iter(text) {
        if m.is_empty() || (options.word && !is_whole_word(text, m.start(), m.end())) {
            continue;
        }
        chars += text[byte..m.start()].chars().count();
        let start = chars;
        chars += m.as_str().chars().count();
        byte = m.end();
        matches.push(start..chars);
        if matches.len() >= limit {
            break;
        }
    }
    matches
}

fn byte_of(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map_or(text.len(), |(i, _)| i)
}

/// The byte offsets of ascending char offsets, in one pass.
fn byte_offsets(text: &str, chars: impl Iterator<Item = usize>) -> impl Iterator<Item = usize> {
    let mut indices = text
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(text.len()));
    let mut at = 0;
    chars.map(move |target| {
        let skip = target - at;
        at = target + 1;
        indices.nth(skip).unwrap_or(text.len())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    #[allow(clippy::single_range_in_vec_init)]
    fn found(text: &str, query: &str, options: Options) -> Vec<Range<usize>> {
        search(&build(query, options).unwrap(), text, options, LIMIT)
    }

    fn editor(text: &str) -> Editor {
        Editor::new(Buffer::from_str(text))
    }

    #[test]
    fn options_change_what_matches() {
        let text = "Ab ab abc ä.ab";
        let plain = Options::default();
        assert_eq!(found(text, "ab", plain), [0..2, 3..5, 6..8, 12..14]);
        let case = Options {
            case: true,
            ..plain
        };
        assert_eq!(found(text, "ab", case), [3..5, 6..8, 12..14]);
        let word = Options {
            word: true,
            ..plain
        };
        assert_eq!(
            found(text, "ab", word),
            [0..2, 3..5, 12..14],
            "chars, not bytes"
        );
        assert_eq!(found(text, ".", plain), vec![11..12], "escaped");
        let regex = Options {
            regex: true,
            ..plain
        };
        assert_eq!(found(text, "a.c", regex), vec![6..9]);
        assert_eq!(found("x\r\ny", "x$", regex), vec![0..1], "$ before \\r\\n");
        assert!(build("(", regex).is_err());
        assert!(
            found(text, "^", regex).is_empty(),
            "empty matches are skipped"
        );
    }

    #[test]
    fn steps_through_matches_and_wraps() {
        let mut ed = editor("one two one two one");
        let mut find = Find::default();
        find.open(&ed, false);
        assert_eq!(find.query.text, "one", "the word at the cursor");
        find.search_from_origin(&mut ed);
        assert_eq!(find.count(&ed), "1 of 3");
        find.step(&mut ed, true);
        assert_eq!(ed.selection_range(), Some(8..11));
        find.step(&mut ed, true);
        find.step(&mut ed, true);
        assert_eq!(find.count(&ed), "1 of 3", "wraps");
        find.step(&mut ed, false);
        assert_eq!(find.count(&ed), "3 of 3", "back around");
        ed.clear_selection();
        assert_eq!(find.count(&ed), "? of 3");
        find.query.set_selected("zzz");
        assert_eq!(find.count(&ed), "No results");
    }

    #[test]
    fn replaces_one_then_all_in_one_undo_step() {
        let mut ed = editor("let a = 1; let b = 22;");
        let mut find = Find::default();
        find.options.regex = true;
        find.query = Field::new(r"(\d+)");
        find.replacement = Field::new("<$1>");
        find.search_from_origin(&mut ed);
        find.replace_one(&mut ed);
        assert_eq!(ed.buffer.contents(), "let a = <1>; let b = 22;");
        assert_eq!(ed.selected_text().as_deref(), Some("22"), "on to the next");
        ed.undo();
        assert_eq!(ed.buffer.contents(), "let a = 1; let b = 22;");
        assert_eq!(find.replace_all(&mut ed), 2);
        assert_eq!(ed.buffer.contents(), "let a = <1>; let b = <22>;");
        ed.undo();
        assert_eq!(ed.buffer.contents(), "let a = 1; let b = 22;");
    }

    #[test]
    fn replace_all_goes_past_the_limit_of_matches_counted() {
        let mut ed = editor(&"x ".repeat(LIMIT + 10));
        let mut find = Find {
            query: Field::new("x"),
            replacement: Field::new("y"),
            ..Find::default()
        };
        assert_eq!(find.matches(&ed).len(), LIMIT, "counted up to the limit");
        assert_eq!(find.replace_all(&mut ed), LIMIT + 10);
        assert!(!ed.buffer.contents().contains('x'));
    }

    #[test]
    fn replacements_read_groups_as_vs_code() {
        let replaced = |query: &str, with: &str, text: &str| {
            let mut ed = editor(text);
            let mut find = Find::default();
            find.options.regex = true;
            find.query = Field::new(query);
            find.replacement = Field::new(with);
            find.search_from_origin(&mut ed);
            find.replace_all(&mut ed);
            ed.buffer.contents()
        };
        assert_eq!(replaced(r"(\w+)=", "$1foo", "a=1"), "afoo1");
        assert_eq!(replaced(r"(\w+)=", "$1_$0|$&", "a=1"), "a_a=|a=1");
        assert_eq!(replaced(r"(?<key>\w+)=", "[$<key>]", "a=1"), "[a]1");
        assert_eq!(replaced(r"(\w+)=", "${1}x", "a=1"), "ax1");
        assert_eq!(replaced("=", "$$ $x $", "a=1"), "a$ $x $1");
        assert_eq!(replaced(r"(\w)", "$12", "ab"), "", "two digits: group 12");
    }

    #[test]
    fn byte_offsets_of_chars() {
        let text = "aé日b";
        let bytes: Vec<usize> = byte_offsets(text, [0, 1, 2, 3, 4].into_iter()).collect();
        assert_eq!(bytes, [0, 1, 3, 6, 7]);
        let bytes: Vec<usize> = byte_offsets(text, [1, 3].into_iter()).collect();
        assert_eq!(bytes, [1, 6]);
    }
}
