//! VS Code's snippet syntax: `$1`, `${1:default}`, `${1|one,two|}`, `$0`,
//! variables as `$TM_FILENAME` or `${TM_FILENAME:default}`, and `\$`,
//! `\}`, `\\` escapes. Parsed into the text to insert and where its tab
//! stops are in it.

// A stop's places are ranges, one or several: a `Vec` of one is no mistake.
#![allow(clippy::single_range_in_vec_init)]

use std::ops::Range;

/// A tab stop: its number and where its text is (char ranges of the
/// snippet's text; several when it is mirrored), with its choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    pub index: u32,
    pub ranges: Vec<Range<usize>>,
    pub choices: Vec<String>,
}

/// A snippet ready to insert.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snippet {
    pub text: String,
    /// In the order Tab visits them: `$1`, `$2`... and `$0` (the end, or
    /// the text's end when there is none) last.
    pub stops: Vec<Stop>,
}

/// Parses `source`, variables left as their default (or empty).
pub fn parse(source: &str) -> Snippet {
    parse_with(source, &|_| None)
}

/// Parses `source`; `variable` gives a variable's value (`None`: unknown,
/// its default is used).
pub fn parse_with(source: &str, variable: &dyn Fn(&str) -> Option<String>) -> Snippet {
    let chars: Vec<char> = source.chars().collect();
    let mut parser = Parser {
        chars: &chars,
        at: 0,
        text: String::new(),
        len: 0,
        stops: Vec::new(),
        variable,
    };
    parser.parse_until(None);
    let mut stops: Vec<Stop> = Vec::new();
    for (index, range, choices) in parser.stops {
        match stops.iter_mut().find(|s| s.index == index) {
            Some(stop) => {
                stop.ranges.push(range);
                if stop.choices.is_empty() {
                    stop.choices = choices;
                }
            }
            None => stops.push(Stop {
                index,
                ranges: vec![range],
                choices,
            }),
        }
    }
    if !stops.iter().any(|s| s.index == 0) {
        let end = parser.len;
        stops.push(Stop {
            index: 0,
            ranges: vec![end..end],
            choices: Vec::new(),
        });
    }
    stops.sort_by_key(|s| if s.index == 0 { u32::MAX } else { s.index });
    Snippet {
        text: parser.text,
        stops,
    }
}

struct Parser<'a> {
    chars: &'a [char],
    at: usize,
    text: String,
    /// The text's length in chars.
    len: usize,
    stops: Vec<(u32, Range<usize>, Vec<String>)>,
    variable: &'a dyn Fn(&str) -> Option<String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn push(&mut self, c: char) {
        self.text.push(c);
        self.len += 1;
    }

    fn push_str(&mut self, s: &str) {
        self.text.push_str(s);
        self.len += s.chars().count();
    }

    /// Text up to `end` (a `}` closing a placeholder), or the end.
    fn parse_until(&mut self, end: Option<char>) {
        while let Some(c) = self.peek() {
            if Some(c) == end {
                return;
            }
            self.at += 1;
            match c {
                '\\' => match self.peek() {
                    Some(next @ ('$' | '}' | '\\')) => {
                        self.at += 1;
                        self.push(next);
                    }
                    _ => self.push('\\'),
                },
                '$' => self.parse_dollar(),
                _ => self.push(c),
            }
        }
    }

    fn number(&mut self) -> Option<u32> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        let digits: String = self.chars[start..self.at].iter().collect();
        digits.parse().ok()
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    /// After a `$`: a tab stop, a placeholder, a choice or a variable; a
    /// lone `$` stays.
    fn parse_dollar(&mut self) {
        match self.peek() {
            Some(c) if c.is_ascii_digit() => {
                let index = self.number().unwrap_or(0);
                let at = self.len;
                self.stops.push((index, at..at, Vec::new()));
            }
            Some(c) if c.is_ascii_alphabetic() || c == '_' => {
                let name = self.name();
                let value = (self.variable)(&name).unwrap_or_default();
                self.push_str(&value);
            }
            Some('{') => {
                let open = self.at;
                self.at += 1;
                if self.peek().is_some_and(|c| c.is_ascii_digit()) {
                    let index = self.number().unwrap_or(0);
                    self.parse_stop(index);
                } else if self
                    .peek()
                    .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                {
                    let name = self.name();
                    self.parse_variable(&name);
                } else {
                    // Not a snippet construct: the text as it is.
                    self.at = open;
                    self.push('$');
                }
            }
            _ => self.push('$'),
        }
    }

    /// `${1}`, `${1:default}` or `${1|a,b|}`, after the number.
    fn parse_stop(&mut self, index: u32) {
        let start = self.len;
        match self.peek() {
            Some('}') => self.at += 1,
            Some(':') => {
                self.at += 1;
                self.parse_until(Some('}'));
                self.at += 1;
            }
            Some('|') => {
                self.at += 1;
                let mut choices = Vec::new();
                let mut current = String::new();
                while let Some(c) = self.peek() {
                    self.at += 1;
                    match c {
                        '\\' => {
                            if let Some(next) = self.peek() {
                                self.at += 1;
                                current.push(next);
                            }
                        }
                        ',' => choices.push(std::mem::take(&mut current)),
                        '|' => {
                            choices.push(std::mem::take(&mut current));
                            if self.peek() == Some('}') {
                                self.at += 1;
                            }
                            break;
                        }
                        _ => current.push(c),
                    }
                }
                if let Some(first) = choices.first().cloned() {
                    self.push_str(&first);
                }
                self.stops.push((index, start..self.len, choices));
                return;
            }
            _ => {}
        }
        self.stops.push((index, start..self.len, Vec::new()));
    }

    /// `${NAME}` or `${NAME:default}`, after the name. Transforms
    /// (`${NAME/re/fmt/}`) are skipped, leaving the value.
    fn parse_variable(&mut self, name: &str) {
        let value = (self.variable)(name);
        match self.peek() {
            Some(':') => {
                self.at += 1;
                match value {
                    Some(value) => {
                        // The default is not used: skip it, nested parts
                        // and all.
                        let mut depth = 0;
                        while let Some(c) = self.peek() {
                            self.at += 1;
                            match c {
                                '\\' => self.at += 1,
                                '{' => depth += 1,
                                '}' if depth == 0 => break,
                                '}' => depth -= 1,
                                _ => {}
                            }
                        }
                        self.push_str(&value);
                    }
                    None => {
                        self.parse_until(Some('}'));
                        self.at += 1;
                    }
                }
            }
            Some('/') => {
                let mut slashes = 0;
                while let Some(c) = self.peek() {
                    self.at += 1;
                    match c {
                        '\\' => self.at += 1,
                        '/' => slashes += 1,
                        '}' if slashes >= 3 => break,
                        _ => {}
                    }
                }
                self.push_str(&value.unwrap_or_default());
            }
            _ => {
                if self.peek() == Some('}') {
                    self.at += 1;
                }
                self.push_str(&value.unwrap_or_default());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stops(snippet: &Snippet) -> Vec<(u32, Vec<Range<usize>>)> {
        snippet
            .stops
            .iter()
            .map(|s| (s.index, s.ranges.clone()))
            .collect()
    }

    #[test]
    fn tab_stops_placeholders_and_the_end() {
        let s = parse("fn ${1:name}(${2}) {\n\t$0\n}");
        assert_eq!(s.text, "fn name() {\n\t\n}");
        assert_eq!(
            stops(&s),
            [(1, vec![3..7]), (2, vec![8..8]), (0, vec![13..13])]
        );
    }

    #[test]
    fn mirrors_nesting_choices_and_escapes() {
        let s = parse("${1:a} = $1; ${2:x${3:y}} ${4|one,two|} \\$5 \\} $");
        assert_eq!(s.text, "a = ; xy one $5 } $");
        assert_eq!(
            stops(&s),
            [
                (1, vec![0..1, 4..4]),
                (2, vec![6..8]),
                (3, vec![7..8]),
                (4, vec![9..12]),
                (0, vec![19..19]),
            ]
        );
        assert_eq!(s.stops[3].choices, ["one", "two"]);
    }

    #[test]
    fn variables_take_their_value_or_default() {
        let known = |name: &str| (name == "TM_FILENAME").then(|| "main.rs".to_string());
        let s = parse_with(
            "$TM_FILENAME ${TM_FILENAME:x} ${NOPE:dflt} $NOPE ${TM_FILENAME/(.*)/$1/}",
            &known,
        );
        assert_eq!(s.text, "main.rs main.rs dflt  main.rs");
    }
}
