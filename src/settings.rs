//! The settings file: `settings.json` in the platform's config directory,
//! with VS Code's names where they apply. JSON with comments and trailing
//! commas, as VS Code reads it. Saved, it applies at once.

use std::{
    fs,
    path::PathBuf,
    sync::{Arc, LazyLock, RwLock},
};

use serde_json::Value;

use crate::{paths, text};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// `editor.tabSize`: a tab's width, and an indentation level in spaces.
    pub tab_size: usize,
    /// `editor.insertSpaces`: Tab and indentation as spaces.
    pub insert_spaces: bool,
    /// `editor.detectIndentation`: a file indented with tabs or spaces
    /// keeps to that, whatever `insertSpaces` says.
    pub detect_indentation: bool,
    /// `editor.minimap.enabled`.
    pub minimap: bool,
    /// `editor.rulers`: columns to draw a line at.
    pub rulers: Vec<usize>,
    /// `files.trimTrailingWhitespace`: on save.
    pub trim_trailing_whitespace: bool,
    /// `files.insertFinalNewline`: on save.
    pub insert_final_newline: bool,
    /// `files.autoSave`: `off`, `onFocusChange` or `onWindowChange`
    /// (`VCRUST_AUTOSAVE` wins).
    pub auto_save: String,
    /// `git.blame.editorDecoration.enabled`: the current line's author and
    /// date at its end.
    pub blame: bool,
    /// `editor.formatOnSave`: the language server formats on Ctrl+S.
    pub format_on_save: bool,
    /// `git.confirmSync`: the sync item asks before it pulls and pushes.
    pub confirm_sync: bool,
    /// `editor.quickSuggestions`: suggestions as words are typed (else
    /// only on trigger characters and Ctrl+Space).
    pub quick_suggestions: bool,
}

impl Default for Settings {
    /// VCRust's own: tabs, as the user's VS Code has them.
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: false,
            detect_indentation: true,
            minimap: true,
            rulers: Vec::new(),
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            auto_save: "off".into(),
            blame: true,
            format_on_save: false,
            confirm_sync: true,
            quick_suggestions: true,
        }
    }
}

/// The file written by `Preferences: Open User Settings (JSON)` when there
/// is none: every setting, at its default, commented out.
pub const TEMPLATE: &str = r#"// VCRust settings, with VS Code's names. Saved, they apply at once.
{
    // "editor.tabSize": 4,
    // "editor.insertSpaces": false,
    // "editor.detectIndentation": true,
    // "editor.minimap.enabled": true,
    // "editor.rulers": [80, 100],
    // "files.trimTrailingWhitespace": false,
    // "files.insertFinalNewline": false,
    // "files.autoSave": "off", // or "onFocusChange", "onWindowChange"
    // "git.blame.editorDecoration.enabled": true,
    // "git.confirmSync": true,
    // "editor.formatOnSave": false,
    // "editor.quickSuggestions": true,
}
"#;

static CURRENT: LazyLock<RwLock<Arc<Settings>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Settings::default())));

/// The settings in force.
pub fn current() -> Arc<Settings> {
    CURRENT.read().map(|s| Arc::clone(&s)).unwrap_or_default()
}

/// Puts settings in force.
pub fn apply(settings: Settings) {
    text::set_tab_size(settings.tab_size);
    if let Ok(mut current) = CURRENT.write() {
        *current = Arc::new(settings);
    }
}

pub fn path() -> Option<PathBuf> {
    paths::config_dir().map(|dir| dir.join("settings.json"))
}

/// Reads the settings file: the defaults without one; an error names the
/// line the JSON breaks on.
pub fn load() -> Result<Settings, String> {
    let Some(path) = path() else {
        return Ok(Settings::default());
    };
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(err) => Err(format!("Cannot read settings.json: {err}")),
    }
}

/// Settings from a `settings.json`; names it does not know are left alone,
/// a value of the wrong kind is an error.
pub fn parse(text: &str) -> Result<Settings, String> {
    let json = strip_jsonc(text);
    if json.trim().is_empty() {
        return Ok(Settings::default());
    }
    let value: Value = serde_json::from_str(&json)
        .map_err(|err| format!("settings.json, line {}: {err}", err.line()))?;
    let Value::Object(map) = value else {
        return Err("settings.json: not an object".into());
    };
    let mut settings = Settings::default();
    let wrong = |name: &str, kind: &str| format!("settings.json: \"{name}\" takes {kind}");
    for (name, value) in &map {
        let flag = || value.as_bool().ok_or_else(|| wrong(name, "true or false"));
        match name.as_str() {
            "editor.tabSize" => {
                settings.tab_size = value
                    .as_u64()
                    .filter(|n| (1..=16).contains(n))
                    .ok_or_else(|| wrong(name, "a number from 1 to 16"))?
                    as usize;
            }
            "editor.insertSpaces" => settings.insert_spaces = flag()?,
            "editor.detectIndentation" => settings.detect_indentation = flag()?,
            "editor.minimap.enabled" => settings.minimap = flag()?,
            "git.blame.editorDecoration.enabled" => settings.blame = flag()?,
            "git.confirmSync" => settings.confirm_sync = flag()?,
            "editor.formatOnSave" => settings.format_on_save = flag()?,
            "editor.quickSuggestions" => settings.quick_suggestions = flag()?,
            "files.trimTrailingWhitespace" => settings.trim_trailing_whitespace = flag()?,
            "files.insertFinalNewline" => settings.insert_final_newline = flag()?,
            "editor.rulers" => {
                // VS Code also takes `{ "column": 80, "color": ... }`.
                let columns = value
                    .as_array()
                    .ok_or_else(|| wrong(name, "a list of columns"))?;
                settings.rulers = columns
                    .iter()
                    .map(|c| c.as_u64().or_else(|| c.get("column")?.as_u64()))
                    .map(|c| c.map(|c| c as usize))
                    .collect::<Option<_>>()
                    .ok_or_else(|| wrong(name, "a list of columns"))?;
            }
            "files.autoSave" => {
                settings.auto_save = value
                    .as_str()
                    .ok_or_else(|| wrong(name, "a name, as \"onFocusChange\""))?
                    .to_string();
            }
            _ => {}
        }
    }
    Ok(settings)
}

/// JSON with comments (`//`, `/* */`) and trailing commas, as plain JSON:
/// comments become spaces (line breaks kept, so errors name the right
/// line), commas before `}` or `]` go.
pub fn strip_jsonc(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 1;
            } else if c == '"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_string = true;
                out.push(c);
                i += 1;
            }
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    out.push(if chars[i] == '\n' { '\n' } else { ' ' });
                    i += 1;
                }
                i += 2;
            }
            (',', _) => {
                // A trailing comma: only whitespace or comments, then a
                // closing bracket.
                let rest = strip_jsonc_tail(&chars[i + 1..]);
                if !matches!(rest, Some('}' | ']')) {
                    out.push(',');
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// The first char after whitespace and comments.
fn strip_jsonc_tail(chars: &[char]) -> Option<char> {
    let mut i = 0;
    while i < chars.len() {
        match (chars[i], chars.get(i + 1)) {
            (c, _) if c.is_whitespace() => i += 1,
            ('/', Some('/')) => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) => {
                i += 2;
                while i < chars.len() && !(chars[i] == '*' && chars.get(i + 1) == Some(&'/')) {
                    i += 1;
                }
                i += 2;
            }
            (c, _) => return Some(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vs_code_settings_with_comments() {
        let text = r##"// mine
        {
            "editor.tabSize": 2, /* two */
            "editor.rulers": [80, {"column": 100, "color": "#f00"}],
            "files.trimTrailingWhitespace": true,
            "workbench.colorTheme": "x // not a comment",
        }"##;
        let settings = parse(text).unwrap();
        assert_eq!(settings.tab_size, 2);
        assert_eq!(settings.rulers, [80, 100]);
        assert!(settings.trim_trailing_whitespace);
        assert!(!settings.insert_final_newline, "the default");
        assert_eq!(parse(TEMPLATE).unwrap(), Settings::default());
        assert_eq!(parse("").unwrap(), Settings::default());
    }

    #[test]
    fn says_what_is_wrong() {
        let err = parse("{\n  \"editor.tabSize\": 0\n}").unwrap_err();
        assert!(err.contains("1 to 16"), "{err}");
        let err = parse("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap_err();
        assert!(err.contains("line 3"), "{err}");
    }
}
