//! The Settings editor, as VS Code's: every setting by group, under a
//! search box, each with its title, what it does and a control for its
//! value. What it changes is written to settings.json at once.

use serde_json::Value;

use crate::{
    commands::match_words,
    field::Field,
    settings::{Group, Kind, SPECS, Settings, Spec},
};

/// Typed in the search box, shows only the settings changed from their
/// defaults, as in VS Code.
pub const MODIFIED: &str = "@modified";

/// A line of the list: a group's heading, or a setting by its index in
/// [`SPECS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Group(Group),
    Setting(usize),
}

#[derive(Debug)]
pub struct SettingsEditor {
    pub search: Field,
    /// Typing goes to the search box; else the arrows go through the list.
    pub in_search: bool,
    /// The setting the list is on, by its index in [`SPECS`].
    pub selected: usize,
    /// The first line of the list shown.
    pub scroll: usize,
    /// The list scrolls to show the selected setting; not after the wheel
    /// moved it, until the next key.
    pub follow: bool,
    /// A number or a list of columns being typed for the selected setting.
    pub editing: Option<Field>,
    /// Why what was typed cannot be the value; shown until the next key.
    pub invalid: Option<String>,
}

impl Default for SettingsEditor {
    fn default() -> Self {
        Self {
            search: Field::new(""),
            in_search: true,
            selected: 0,
            scroll: 0,
            follow: true,
            editing: None,
            invalid: None,
        }
    }
}

/// Whether `spec`'s value differs from its default.
pub fn modified(spec: &Spec, settings: &Settings) -> bool {
    (spec.get)(settings) != (spec.get)(&Settings::default())
}

/// Whether `spec` is one `query` finds: each of its words in the title,
/// the name or the description, `@modified` for a changed one.
fn matches(spec: &Spec, query: &str, settings: &Settings) -> bool {
    let mut words = Vec::new();
    for word in query.split_whitespace() {
        if word.eq_ignore_ascii_case(MODIFIED) {
            if !modified(spec, settings) {
                return false;
            }
        } else {
            words.push(word);
        }
    }
    let text = format!("{} {} {}", spec.title, spec.key, spec.description);
    match_words(&words.join(" "), &text).is_some()
}

/// The value of an input as typed: a number, columns apart by commas or
/// spaces (none: no rulers), or glob patterns apart by commas (VS Code's
/// defaults not typed are turned off, so they stay out).
pub fn typed_value(kind: Kind, text: &str) -> Result<Value, String> {
    let number = |word: &str| {
        word.parse::<u64>()
            .map_err(|_| format!("\"{word}\" is not a number"))
    };
    let value = match kind {
        Kind::Number { .. } => Value::from(number(text.trim())?),
        Kind::Columns => Value::from(
            text.split([',', ' '])
                .filter(|word| !word.is_empty())
                .map(number)
                .collect::<Result<Vec<_>, _>>()?,
        ),
        Kind::Patterns => {
            let typed = split_patterns(text);
            let mut patterns: serde_json::Map<String, Value> = crate::exclude::DEFAULTS
                .iter()
                .filter(|default| !typed.contains(&default.to_string()))
                .map(|default| (default.to_string(), Value::Bool(false)))
                .collect();
            patterns.extend(typed.into_iter().map(|p| (p, Value::Bool(true))));
            Value::Object(patterns)
        }
        Kind::Flag | Kind::Switch { .. } | Kind::Choice(_) => return Err("not typed".into()),
    };
    kind.check(&value)
        .map_err(|what| format!("It takes {what}"))
}

/// Patterns apart by commas, but for those within a `{a,b}`.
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

/// An input's text for a value: `4`, `80, 100`, or the patterns in force.
pub fn input_text(value: &Value) -> String {
    match value {
        Value::Object(patterns) => crate::exclude::patterns(patterns).join(", "),
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(Value::to_string).collect();
            items.join(", ")
        }
        Value::String(text) => text.clone(),
        value => value.to_string(),
    }
}

/// The choice after (or before) `current`; from one not offered, the
/// first (or last).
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
    /// The settings the search finds, by their index in [`SPECS`].
    pub fn shown(&self, settings: &Settings) -> Vec<usize> {
        (0..SPECS.len())
            .filter(|&i| matches(&SPECS[i], &self.search.text, settings))
            .collect()
    }

    /// The list: each group with settings shown, its heading first.
    pub fn rows(&self, settings: &Settings) -> Vec<Row> {
        let mut rows = Vec::new();
        for i in self.shown(settings) {
            let group = SPECS[i].group;
            if rows.last().is_none_or(|row| match row {
                Row::Setting(last) => SPECS[*last].group != group,
                Row::Group(_) => false,
            }) {
                rows.push(Row::Group(group));
            }
            rows.push(Row::Setting(i));
        }
        rows
    }

    /// The selected setting, if the search shows it; else the first shown
    /// becomes the selected one.
    pub fn selected_spec(&mut self, settings: &Settings) -> Option<&'static Spec> {
        let shown = self.shown(settings);
        if !shown.contains(&self.selected) {
            self.selected = *shown.first()?;
        }
        Some(&SPECS[self.selected])
    }

    /// The next (`delta > 0`) or previous setting shown, `delta` away,
    /// kept to the ends. Up from the first goes to the search box.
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

    /// The first (`first`) or the last setting shown.
    pub fn select_end(&mut self, first: bool, settings: &Settings) {
        let shown = self.shown(settings);
        let end = if first { shown.first() } else { shown.last() };
        if let Some(&end) = end {
            self.selected = end;
        }
    }

    /// Starts typing the selected setting's value, its input holding it
    /// selected.
    pub fn start_editing(&mut self, settings: &Settings) {
        let spec = &SPECS[self.selected];
        if matches!(
            spec.kind,
            Kind::Number { .. } | Kind::Columns | Kind::Patterns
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
        assert_eq!(groups, 5);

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
    }

    #[test]
    fn the_selection_goes_through_what_is_shown() {
        let settings = Settings::default();
        let mut editor = SettingsEditor {
            search: Field::new("files"),
            ..SettingsEditor::default()
        };
        let shown = editor.shown(&settings);
        assert_eq!(shown.len(), 4, "{shown:?}");
        assert_eq!(
            editor.selected_spec(&settings).unwrap().key,
            SPECS[shown[0]].key
        );
        editor.in_search = false;
        editor.step(5, &settings);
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
    fn patterns_are_typed_apart_by_commas() {
        let value = typed_value(Kind::Patterns, "**/node_modules, **/.git, *.{js,ts}").unwrap();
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
