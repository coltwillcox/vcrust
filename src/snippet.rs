//! VS Code's snippet syntax: `$1`, `${1:default}`, `${1|one,two|}`, `$0`,
//! variables as `$TM_FILENAME` or `${TM_FILENAME:default}`, and `\$`,
//! `\}`, `\\` escapes. Parsed into the text to insert and where its tab
//! stops are in it.

// A stop's places are ranges, one or several: a `Vec` of one is no mistake.
#![allow(clippy::single_range_in_vec_init)]

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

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
#[cfg(test)]
pub fn parse(source: &str) -> Snippet {
    parse_with(source, &|_| None)
}

/// Parses `source`; `variable` gives a variable's value (`None`: unknown,
/// its default is used).
pub fn parse_with(source: &str, variable: &dyn Fn(&str) -> Option<String>) -> Snippet {
    let chars: Vec<char> = source.chars().collect();
    let parse = |defaults: HashMap<u32, String>| {
        let mut parser = Parser {
            chars: &chars,
            at: 0,
            text: String::new(),
            len: 0,
            stops: Vec::new(),
            variable,
            defaults,
        };
        parser.parse_until(None);
        parser
    };
    // A stop's mirrors (`$1` again) show its placeholder's text: the first
    // pass finds it, the second puts it in.
    let first = parse(HashMap::new());
    let mut defaults = HashMap::new();
    for (index, range, _) in &first.stops {
        if !range.is_empty() && !defaults.contains_key(index) {
            let text: String = first
                .text
                .chars()
                .skip(range.start)
                .take(range.len())
                .collect();
            defaults.insert(*index, text);
        }
    }
    let parser = if defaults.is_empty() {
        first
    } else {
        parse(defaults)
    };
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
    /// Each stop's placeholder text, which its empty mirrors take.
    defaults: HashMap<u32, String>,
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
                self.push_mirror(index);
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

    /// `$1` or `${1}`: a stop with the text of its placeholder, if it has
    /// one elsewhere.
    fn push_mirror(&mut self, index: u32) {
        let start = self.len;
        if let Some(text) = self.defaults.get(&index).cloned() {
            self.push_str(&text);
        }
        self.stops.push((index, start..self.len, Vec::new()));
    }

    /// `${1}`, `${1:default}` or `${1|a,b|}`, after the number.
    fn parse_stop(&mut self, index: u32) {
        let start = self.len;
        match self.peek() {
            Some('}') => {
                self.at += 1;
                return self.push_mirror(index);
            }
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

impl Snippet {
    /// The snippet as it goes on a line indented with `indent`: each line
    /// after the first indented so too, its tabs as the file indents
    /// (`tab`), its line breaks the file's (`newline`).
    pub fn fitted(&self, indent: &str, tab: &str, newline: &str) -> Snippet {
        let mut text = String::new();
        // Where each char of the text went.
        let mut map = Vec::with_capacity(self.text.len() + 1);
        let mut len = 0;
        for c in self.text.chars() {
            map.push(len);
            let piece = match c {
                '\n' => format!("{newline}{indent}"),
                '\t' => tab.to_string(),
                c => c.to_string(),
            };
            len += piece.chars().count();
            text.push_str(&piece);
        }
        map.push(len);
        let stops = self
            .stops
            .iter()
            .map(|stop| Stop {
                index: stop.index,
                ranges: stop
                    .ranges
                    .iter()
                    .map(|r| map[r.start]..map[r.end])
                    .collect(),
                choices: stop.choices.clone(),
            })
            .collect();
        Snippet { text, stops }
    }
}

/// What a snippet's variables are made of, where it goes.
#[derive(Default)]
pub struct Context {
    pub file: Option<PathBuf>,
    pub root: PathBuf,
    /// The line it goes on, and its index.
    pub line: String,
    pub line_index: usize,
    pub word: String,
    pub selection: String,
    pub clipboard: String,
    pub comment: Option<crate::language::Comment>,
}

/// A variable's value, as VS Code gives them; `None` for one it does not
/// know.
pub fn variable(name: &str, context: &Context) -> Option<String> {
    let file = context.file.as_deref();
    let file_name = || {
        file.and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
    };
    let path_text = |p: &Path| p.to_string_lossy().into_owned();
    let comment = |which: usize| -> Option<String> {
        use crate::language::Comment;
        match (context.comment?, which) {
            (Comment::Line(marker), 0) => Some(marker.into()),
            (Comment::Block(open, _), 1) => Some(open.into()),
            (Comment::Block(_, close), 2) => Some(close.into()),
            _ => None,
        }
    };
    let value = match name {
        "TM_SELECTED_TEXT" => context.selection.clone(),
        "TM_CURRENT_LINE" => context.line.clone(),
        "TM_CURRENT_WORD" => context.word.clone(),
        "TM_LINE_INDEX" => context.line_index.to_string(),
        "TM_LINE_NUMBER" => (context.line_index + 1).to_string(),
        "TM_FILENAME" => file_name()?,
        "TM_FILENAME_BASE" => {
            let name = file_name()?;
            match name.rsplit_once('.') {
                Some((base, _)) if !base.is_empty() => base.to_string(),
                _ => name,
            }
        }
        "TM_DIRECTORY" => path_text(file?.parent()?),
        "TM_FILEPATH" => path_text(file?),
        "RELATIVE_FILEPATH" => path_text(file?.strip_prefix(&context.root).ok()?),
        "CLIPBOARD" => context.clipboard.clone(),
        "WORKSPACE_NAME" => context.root.file_name()?.to_string_lossy().into_owned(),
        "WORKSPACE_FOLDER" => path_text(&context.root),
        "LINE_COMMENT" => comment(0)?,
        "BLOCK_COMMENT_START" => comment(1)?,
        "BLOCK_COMMENT_END" => comment(2)?,
        "RANDOM" => format!("{:06}", random() % 1_000_000),
        "RANDOM_HEX" => format!("{:06x}", random() & 0xff_ffff),
        "UUID" => {
            let (a, b) = (random(), random());
            let b = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
            format!(
                "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
                a >> 32,
                (a >> 16) & 0xffff,
                a & 0xfff,
                b >> 48,
                b & 0xffff_ffff_ffff
            )
        }
        _ => return date_variable(name),
    };
    Some(value)
}

/// A number no one could guess: std's hasher keys are random per process,
/// and a counter makes each call's differ.
fn random() -> u64 {
    use std::{
        hash::BuildHasher,
        sync::atomic::{AtomicU64, Ordering},
    };
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let state = std::collections::hash_map::RandomState::new();
    state.hash_one(COUNTER.fetch_add(1, Ordering::Relaxed))
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// `CURRENT_YEAR` and the rest, in local time.
fn date_variable(name: &str) -> Option<String> {
    let now = gix::date::Time::now_local_or_utc();
    let local = now.seconds + i64::from(now.offset);
    let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let (year, month, day) = civil_from_days(days);
    let weekday = (days + 4).rem_euclid(7) as usize;
    let offset = now.offset.unsigned_abs();
    let sign = if now.offset < 0 { '-' } else { '+' };
    Some(match name {
        "CURRENT_YEAR" => year.to_string(),
        "CURRENT_YEAR_SHORT" => format!("{:02}", year.rem_euclid(100)),
        "CURRENT_MONTH" => format!("{month:02}"),
        "CURRENT_MONTH_NAME" => MONTHS[month as usize - 1].into(),
        "CURRENT_MONTH_NAME_SHORT" => MONTHS[month as usize - 1][..3].into(),
        "CURRENT_DATE" => format!("{day:02}"),
        "CURRENT_DAY_NAME" => DAYS[weekday].into(),
        "CURRENT_DAY_NAME_SHORT" => DAYS[weekday][..3].into(),
        "CURRENT_HOUR" => format!("{:02}", secs / 3600),
        "CURRENT_MINUTE" => format!("{:02}", secs % 3600 / 60),
        "CURRENT_SECOND" => format!("{:02}", secs % 60),
        "CURRENT_SECONDS_UNIX" => now.seconds.to_string(),
        "CURRENT_TIMEZONE_OFFSET" => {
            format!("{sign}{:02}:{:02}", offset / 3600, offset % 3600 / 60)
        }
        _ => return None,
    })
}

/// The date `days` after 1970-01-01 (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// A snippet of the user's, from their snippet files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserSnippet {
    pub name: String,
    pub prefixes: Vec<String>,
    pub body: String,
    pub description: String,
}

/// Where the user's snippets are: `<language id>.json` for one language,
/// `*.code-snippets` for those their `scope` names (all without one).
#[cfg(not(test))]
pub fn user_dir() -> Option<PathBuf> {
    crate::paths::config_dir().map(|dir| dir.join("snippets"))
}

#[cfg(test)]
thread_local! {
    /// The tests' snippet folder: none, unless a test gives one.
    pub static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub fn user_dir() -> Option<PathBuf> {
    TEST_DIR.with(|dir| dir.borrow().clone())
}

/// The user's snippets for the language `language_id`, by name.
pub fn user_snippets(language_id: &str) -> Vec<UserSnippet> {
    let Some(dir) = user_dir() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut snippets = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let global = name.ends_with(".code-snippets");
        if !global && name != format!("{language_id}.json") {
            continue;
        }
        snippets.extend(read_file(&path, global.then_some(language_id)));
    }
    snippets.sort_by(|a, b| a.name.cmp(&b.name));
    snippets
}

/// A snippet file's snippets (JSON with comments, as VS Code's); in a
/// global one, those whose scope takes `scope`.
fn read_file(path: &Path, scope: Option<&str>) -> Vec<UserSnippet> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    parse_file(&text, scope)
}

pub fn parse_file(text: &str, scope: Option<&str>) -> Vec<UserSnippet> {
    let json = crate::settings::strip_jsonc(text);
    let Ok(serde_json::Value::Object(map)) = serde_json::from_str(&json) else {
        return Vec::new();
    };
    let strings = |value: &serde_json::Value| -> Vec<String> {
        match value {
            serde_json::Value::String(s) => vec![s.clone()],
            serde_json::Value::Array(list) => list
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        }
    };
    map.into_iter()
        .filter_map(|(name, value)| {
            if let Some(language) = scope
                && let Some(scopes) = value["scope"].as_str()
                && !scopes.split(',').any(|s| s.trim() == language)
            {
                return None;
            }
            let body = strings(&value["body"]);
            if body.is_empty() {
                return None;
            }
            Some(UserSnippet {
                prefixes: strings(&value["prefix"]),
                body: body.join("\n"),
                description: value["description"].as_str().unwrap_or_default().into(),
                name,
            })
        })
        .collect()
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
        // The mirror takes the placeholder's text.
        assert_eq!(s.text, "a = a; xy one $5 } $");
        assert_eq!(
            stops(&s),
            [
                (1, vec![0..1, 4..5]),
                (2, vec![7..9]),
                (3, vec![8..9]),
                (4, vec![10..13]),
                (0, vec![20..20]),
            ]
        );
        // Before it too.
        assert_eq!(parse("$1 ${1:x}").text, "x x");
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

    #[test]
    fn fitted_to_the_line_and_the_file() {
        let s = parse("if ${1:x} {\n\t$0\n}");
        let fitted = s.fitted("    ", "    ", "\r\n");
        assert_eq!(fitted.text, "if x {\r\n        \r\n    }");
        assert_eq!(stops(&fitted), [(1, vec![3..4]), (0, vec![16..16])]);
    }

    #[test]
    fn variables_of_the_file_and_the_date() {
        let context = Context {
            file: Some(PathBuf::from("/w/src/main.rs")),
            root: PathBuf::from("/w"),
            line: "let x".into(),
            line_index: 4,
            ..Context::default()
        };
        let v = |name: &str| variable(name, &context);
        assert_eq!(v("TM_FILENAME").as_deref(), Some("main.rs"));
        assert_eq!(v("TM_FILENAME_BASE").as_deref(), Some("main"));
        assert_eq!(v("TM_LINE_NUMBER").as_deref(), Some("5"));
        assert_eq!(
            v("RELATIVE_FILEPATH"),
            Some(Path::new("src/main.rs").display().to_string())
        );
        assert_eq!(v("WORKSPACE_NAME").as_deref(), Some("w"));
        assert_eq!(v("NOPE"), None);
        assert_eq!(v("CURRENT_YEAR").unwrap().len(), 4);
        assert_eq!(v("UUID").unwrap().len(), 36);
        assert_ne!(v("RANDOM"), v("RANDOM"));
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_819), (2027, 1, 1));
    }

    #[test]
    fn snippet_files_by_scope() {
        let text = r#"{
            // A comment, as VS Code allows.
            "Print": {"prefix": "pr", "body": ["println!(\"$1\");", "$0"], "description": "Print a line"},
            "Py only": {"scope": "python", "prefix": ["pp"], "body": "print($1)"},
            "Both": {"scope": "rust, python", "prefix": "bb", "body": "b"},
        }"#;
        let names = |scope| -> Vec<String> {
            parse_file(text, scope)
                .into_iter()
                .map(|s| s.name)
                .collect()
        };
        let all = parse_file(text, None);
        let print = all.iter().find(|s| s.name == "Print").unwrap();
        assert_eq!(print.body, "println!(\"$1\");\n$0");
        assert_eq!(print.prefixes, ["pr"]);
        let mut rust = names(Some("rust"));
        rust.sort();
        assert_eq!(rust, ["Both", "Print"]);
    }
}
