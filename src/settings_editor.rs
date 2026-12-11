//! The Settings editor: settings by group under a search box, each with a
//! control. Changes save to settings.json immediately.

use serde_json::Value;

use crate::{
    commands::match_words,
    field::Field,
    settings::{Group, Kind, SPECS, Settings, Spec},
};

/// Search term that shows only changed settings.
pub const MODIFIED: &str = "@modified";

/// Search term prefix for a group's settings: `@group:git`.
pub const GROUP: &str = "@group:";

/// A list line: a group heading, a setting's [`SPECS`] index, or after them
/// the keys settings.json sets that VCRust doesn't use, by their
/// [`Settings::unknown`] index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Group(Group),
    Setting(usize),
    Unused,
    Unknown(usize),
}

#[derive(Debug)]
pub struct SettingsEditor {
    pub search: Field,
    /// Typing goes to the search box; else arrows move in the list.
    pub in_search: bool,
    /// Selected [`SPECS`] index.
    pub selected: usize,
    /// First visible line.
    pub scroll: usize,
    /// Scroll to the selection; off after the wheel until the next key.
    pub follow: bool,
    /// A number or column list being typed.
    pub editing: Option<Field>,
    /// Why the typed value is invalid; cleared on the next key.
    pub invalid: Option<String>,
    /// The user's settings.json or the workspace's.
    pub scope: crate::settings::File,
}

impl Default for SettingsEditor {
    fn default() -> Self {
        Self {
            search: Field::new(""),
            in_search: true,
            scope: crate::settings::File::User,
            selected: 0,
            scroll: 0,
            follow: true,
            editing: None,
            invalid: None,
        }
    }
}

/// Whether `spec` differs from its default, or settings.json gets it wrong.
pub fn modified(spec: &Spec, settings: &Settings) -> bool {
    (spec.get)(settings) != (spec.get)(&Settings::default()) || invalid(spec, settings).is_some()
}

/// Why settings.json's value for `spec` is wrong, if it is.
pub fn invalid<'a>(spec: &Spec, settings: &'a Settings) -> Option<&'a str> {
    settings
        .invalid
        .iter()
        .find(|(key, _)| key == spec.key)
        .map(|(_, why)| why.as_str())
}

/// Whether every `query` word is in the title, name or description; `@modified`
/// matches changed ones, `@group:git` (or its start) a group's.
fn matches(spec: &Spec, query: &str, settings: &Settings) -> bool {
    let mut words = Vec::new();
    for word in query.split_whitespace() {
        let group = word
            .get(..GROUP.len())
            .filter(|prefix| prefix.eq_ignore_ascii_case(GROUP))
            .map(|_| word[GROUP.len()..].to_lowercase());
        if word.eq_ignore_ascii_case(MODIFIED) {
            if !modified(spec, settings) {
                return false;
            }
        } else if let Some(group) = group {
            if !spec.group.id().starts_with(&group) {
                return false;
            }
        } else {
            words.push(word);
        }
    }
    let text = format!("{} {} {}", spec.title, spec.key, spec.description);
    match_words(&words.join(" "), &text).is_some()
}

/// Parses typed input: a number, columns split by commas or spaces (empty:
/// none), or comma-split globs (untyped defaults are turned off).
pub fn typed_value(kind: Kind, text: &str) -> Result<Value, String> {
    let number = |word: &str| {
        word.parse::<u64>()
            .map_err(|_| format!("\"{word}\" is not a number"))
    };
    let value = match kind {
        Kind::Number { .. } => Value::from(number(text.trim())?),
        Kind::Decimal { .. } => {
            let text = text.trim();
            let n = text
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("\"{text}\" is not a number"))?;
            crate::settings::decimal(n)
        }
        Kind::Columns => Value::from(
            text.split([',', ' '])
                .filter(|word| !word.is_empty())
                .map(number)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Kind::Patterns(defaults) => {
            let typed = split_patterns(text);
            let mut patterns: serde_json::Map<String, Value> = defaults
                .iter()
                .filter(|default| !typed.contains(&default.to_string()))
                .map(|default| (default.to_string(), Value::Bool(false)))
                .collect();
            patterns.extend(typed.into_iter().map(|p| (p, Value::Bool(true))));
            Value::Object(patterns)
        }
        Kind::Text => Value::from(text.trim()),
        Kind::Strings => Value::from(split_words(text)?),
        Kind::Flag | Kind::Switch { .. } | Kind::Choice(_) | Kind::Servers => {
            return Err("not typed".into());
        }
    };
    kind.check(&value)
        .map_err(|what| format!("It takes {what}"))
}

/// Splits on spaces outside double quotes; `\"` is a quote.
fn split_words(text: &str) -> Result<Vec<String>, String> {
    let mut words = Vec::new();
    let mut current: Option<String> = None;
    let mut quoted = false;
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => {
                let next = chars.next().unwrap_or('\\');
                current.get_or_insert_default().push(next);
            }
            '"' => {
                quoted = !quoted;
                current.get_or_insert_default();
            }
            c if c.is_whitespace() && !quoted => words.extend(current.take()),
            c => current.get_or_insert_default().push(c),
        }
    }
    if quoted {
        return Err("A quote is not closed".into());
    }
    words.extend(current);
    Ok(words)
}

/// A word as [`split_words`] reads it back.
fn quote_word(word: &str) -> String {
    if !word.is_empty() && !word.contains(|c: char| c.is_whitespace() || c == '"') {
        return word.to_string();
    }
    format!("\"{}\"", word.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Splits on commas outside `{a,b}`.
fn split_patterns(text: &str) -> Vec<String> {
    let mut patterns = Vec::new();
    let mut current = String::new();
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                patterns.push(std::mem::take(&mut current));
                continue;
            }
            _ => {}
        }
        current.push(c);
    }
    patterns.push(current);
    patterns
        .into_iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

/// `vcrust.languageServers` in short: `gopls off, lua`.
pub fn servers_text(value: &Value) -> String {
    let names: Vec<String> = value
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, on)| match on {
            Value::Bool(false) => format!("{name} off"),
            _ => name.clone(),
        })
        .collect();
    names.join(", ")
}

/// Input text for a value: `4`, `80, 100`, or the enabled patterns.
pub fn input_text(value: &Value) -> String {
    match value {
        Value::Object(patterns) => crate::exclude::patterns(patterns).join(", "),
        Value::Array(items) if items.iter().all(Value::is_string) && !items.is_empty() => {
            let words: Vec<String> = items
                .iter()
                .filter_map(Value::as_str)
                .map(quote_word)
                .collect();
            words.join(" ")
        }
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(Value::to_string).collect();
            items.join(", ")
        }
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

/// The choice after or before `current`; first or last if unknown.
pub fn next_choice(names: &[&'static str], current: &str, forward: bool) -> &'static str {
    let len = names.len();
    let next = match names.iter().position(|name| *name == current) {
        Some(i) if forward => (i + 1) % len,
        Some(i) => (i + len - 1) % len,
        None if forward => 0,
        None => len - 1,
    };
    names[next]
}

impl SettingsEditor {
    /// The settings in the shown file that differ from their defaults (or
    /// are wrong), to reset.
    pub fn modified_specs(&self, settings: &Settings) -> Vec<&'static Spec> {
        let user = self.scope == crate::settings::File::User;
        SPECS
            .iter()
            .filter(|spec| (user || spec.workspace_ok()) && modified(spec, settings))
            .collect()
    }

    /// [`SPECS`] indexes matching the search.
    pub fn shown(&self, settings: &Settings) -> Vec<usize> {
        let user = self.scope == crate::settings::File::User;
        (0..SPECS.len())
            .filter(|&i| user || SPECS[i].workspace_ok())
            .filter(|&i| matches(&SPECS[i], &self.search.text, settings))
            .collect()
    }

    /// The list: each non-empty group's heading, then its settings; then
    /// the unknown keys the search's words match (none for `@` terms).
    pub fn rows(&self, settings: &Settings) -> Vec<Row> {
        let mut rows = Vec::new();
        for i in self.shown(settings) {
            let group = SPECS[i].group;
            if rows.last().is_none_or(|row| match row {
                Row::Setting(last) => SPECS[*last].group != group,
                _ => false,
            }) {
                rows.push(Row::Group(group));
            }
            rows.push(Row::Setting(i));
        }
        let query = &self.search.text;
        if !query.contains('@') {
            let unknown: Vec<usize> = (0..settings.unknown.len())
                .filter(|&i| match_words(query, &settings.unknown[i]).is_some())
                .collect();
            if !unknown.is_empty() {
                rows.push(Row::Unused);
                rows.extend(unknown.into_iter().map(Row::Unknown));
            }
        }
        rows
    }

    /// The selected setting, or the first shown if it's filtered out.
    pub fn selected_spec(&mut self, settings: &Settings) -> Option<&'static Spec> {
        let shown = self.shown(settings);
        if !shown.contains(&self.selected) {
            self.selected = *shown.first()?;
        }
        Some(&SPECS[self.selected])
    }

    /// Moves `delta` settings, clamped. Up from the first goes to search.
    pub fn step(&mut self, delta: isize, settings: &Settings) {
        let shown = self.shown(settings);
        let Some(at) = shown.iter().position(|&i| i == self.selected) else {
            self.selected = shown.first().copied().unwrap_or(0);
            return;
        };
        if delta < 0 && at == 0 {
            self.in_search = true;
            return;
        }
        let to = at.saturating_add_signed(delta).min(shown.len() - 1);
        self.selected = shown[to];
    }

    /// Selects the first or last setting.
    pub fn select_end(&mut self, first: bool, settings: &Settings) {
        let shown = self.shown(settings);
        let end = if first { shown.first() } else { shown.last() };
        if let Some(&end) = end {
            self.selected = end;
        }
    }

    /// Starts editing the selected value, all selected.
    pub fn start_editing(&mut self, settings: &Settings) {
        let spec = &SPECS[self.selected];
        if matches!(
            spec.kind,
            Kind::Number { .. }
                | Kind::Decimal { .. }
                | Kind::Columns
                | Kind::Patterns(_)
                | Kind::Text
                | Kind::Strings
        ) {
            let mut field = Field::new("");
            field.set_selected(input_text(&(spec.get)(settings)));
            self.editing = Some(field);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::spec;

    fn index(key: &str) -> usize {
        SPECS.iter().position(|spec| spec.key == key).unwrap()
    }

    #[test]
    fn search_finds_by_words_and_modified() {
        let settings = Settings::default();
        let mut editor = SettingsEditor::default();
        assert_eq!(editor.shown(&settings).len(), SPECS.len());
        assert_eq!(
            editor.rows(&settings).first(),
            Some(&Row::Group(Group::TextEditor))
        );
        let groups = editor
            .rows(&settings)
            .iter()
            .filter(|r| matches!(r, Row::Group(_)))
            .count();
        assert_eq!(groups, 8);

        editor.search = Field::new("tab SIZE");
        assert_eq!(editor.shown(&settings), [index("editor.tabSize")]);
        editor.search = Field::new("git confirm");
        assert_eq!(
            editor.rows(&settings),
            [
                Row::Group(Group::Git),
                Row::Setting(index("git.confirmSync"))
            ],
            "by its name too"
        );
        editor.search = Field::new("@modified");
        assert!(editor.shown(&settings).is_empty());
        let changed = Settings {
            minimap: false,
            ..Settings::default()
        };
        assert_eq!(editor.shown(&changed), [index("editor.minimap.enabled")]);
        editor.search = Field::new("@modified tab");
        assert!(editor.shown(&changed).is_empty());

        editor.search = Field::new("@GROUP:source");
        assert_eq!(editor.shown(&settings), [index("scm.showHistoryGraph")]);
        editor.search = Field::new("@group:git confirm sync");
        assert_eq!(editor.shown(&settings), [index("git.confirmSync")]);
        editor.search = Field::new("@group:texteditor");
        assert!(
            editor
                .shown(&settings)
                .iter()
                .all(|&i| SPECS[i].group == Group::TextEditor)
        );
    }

    #[test]
    fn unknown_keys_come_last_when_searched_for() {
        let settings = Settings {
            unknown: vec!["editor.fontSize".into(), "git.enableSmartCommit".into()],
            ..Settings::default()
        };
        let mut editor = SettingsEditor::default();
        let rows = editor.rows(&settings);
        assert_eq!(
            rows[rows.len() - 3..],
            [Row::Unused, Row::Unknown(0), Row::Unknown(1)]
        );
        editor.search = Field::new("font");
        assert_eq!(editor.rows(&settings), [Row::Unused, Row::Unknown(0)]);
        editor.search = Field::new("@modified");
        assert!(editor.rows(&settings).is_empty());
    }

    #[test]
    fn the_selection_goes_through_what_is_shown() {
        let settings = Settings::default();
        let mut editor = SettingsEditor {
            search: Field::new("files"),
            ..SettingsEditor::default()
        };
        let shown = editor.shown(&settings);
        assert!(shown.len() > 2, "{shown:?}");
        assert_eq!(
            editor.selected_spec(&settings).unwrap().key,
            SPECS[shown[0]].key
        );
        editor.in_search = false;
        editor.step(shown.len() as isize + 5, &settings);
        assert_eq!(editor.selected, *shown.last().unwrap(), "kept to the end");
        editor.select_end(true, &settings);
        editor.step(-1, &settings);
        assert!(editor.in_search, "up from the first: the search box");
        editor.search = Field::new("zzz");
        assert!(editor.selected_spec(&settings).is_none());
    }

    #[test]
    fn typed_values_and_choices() {
        let tab_size = spec("editor.tabSize").unwrap().kind;
        assert_eq!(typed_value(tab_size, " 2 "), Ok(Value::from(2)));
        assert!(typed_value(tab_size, "0").unwrap_err().contains("1 to 16"));
        assert!(
            typed_value(tab_size, "two")
                .unwrap_err()
                .contains("not a number")
        );
        let rulers = spec("editor.rulers").unwrap().kind;
        assert_eq!(
            typed_value(rulers, "80, 100 120"),
            Ok(serde_json::json!([80, 100, 120]))
        );
        assert_eq!(typed_value(rulers, ""), Ok(serde_json::json!([])));
        let wheel = spec("editor.mouseWheelScrollSensitivity").unwrap().kind;
        assert_eq!(typed_value(wheel, "1.5"), Ok(serde_json::json!(1.5)));
        assert_eq!(typed_value(wheel, "2.0"), Ok(serde_json::json!(2)));
        assert!(typed_value(wheel, "0").unwrap_err().contains("over 0"));
        assert_eq!(input_text(&serde_json::json!([80, 100])), "80, 100");

        let names = ["off", "onFocusChange", "onWindowChange"];
        assert_eq!(next_choice(&names, "off", true), "onFocusChange");
        assert_eq!(next_choice(&names, "off", false), "onWindowChange");
        assert_eq!(next_choice(&names, "afterDelay", true), "off");

        let mut editor = SettingsEditor {
            selected: index("editor.rulers"),
            ..SettingsEditor::default()
        };
        let settings = Settings {
            rulers: vec![80],
            ..Settings::default()
        };
        editor.start_editing(&settings);
        let field = editor.editing.as_ref().unwrap();
        assert_eq!((field.text.as_str(), field.all_selected), ("80", true));
        editor.editing = None;
        editor.selected = index("editor.minimap.enabled");
        editor.start_editing(&settings);
        assert!(editor.editing.is_none(), "a flag is not typed");
    }

    #[test]
    fn texts_are_typed_as_is_and_words_apart_by_spaces() {
        assert_eq!(
            typed_value(Kind::Text, " /bin/zsh "),
            Ok(Value::from("/bin/zsh"))
        );
        let words = typed_value(Kind::Strings, r#"-l  -c "echo \"hi\" there" """#).unwrap();
        assert_eq!(
            words,
            serde_json::json!(["-l", "-c", "echo \"hi\" there", ""])
        );
        assert_eq!(input_text(&words), r#"-l -c "echo \"hi\" there" """#);
        assert_eq!(typed_value(Kind::Strings, ""), Ok(serde_json::json!([])));
        assert!(typed_value(Kind::Strings, "\"open").is_err());
    }

    #[test]
    fn patterns_are_typed_apart_by_commas() {
        let value = typed_value(
            Kind::Patterns(crate::exclude::DEFAULTS),
            "**/node_modules, **/.git, *.{js,ts}",
        )
        .unwrap();
        let map = value.as_object().unwrap();
        assert_eq!(map["**/node_modules"], Value::Bool(true));
        assert_eq!(map["**/.git"], Value::Bool(true));
        assert_eq!(map["*.{js,ts}"], Value::Bool(true), "a comma in braces");
        assert_eq!(
            map["**/.hg"],
            Value::Bool(false),
            "a default not typed goes"
        );
        let defaults = (spec("files.exclude").unwrap().get)(&Settings::default());
        let mut sorted = crate::exclude::DEFAULTS.to_vec();
        sorted.sort();
        assert_eq!(input_text(&defaults), sorted.join(", "));
    }
}
