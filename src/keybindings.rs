//! `keybindings.json` in the config dir, in VS Code's format:
//!
//! ```json
//! [
//!     { "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" },
//!     { "key": "ctrl+k ctrl+c", "command": "editor.action.commentLine" },
//!     { "key": "ctrl+shift+k", "command": "-editor.action.deleteLines" }
//! ]
//! ```
//!
//! Unknown commands are skipped. `when` is honored only for editor and explorer
//! focus. `-command` unbinds. Later entries win.

use std::{collections::HashMap, fs, path::PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

use crate::{commands::Command, paths, settings::strip_jsonc};

/// One key press: `ctrl+shift+d`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stroke {
    ctrl: bool,
    shift: bool,
    alt: bool,
    /// Lowercase: `d`, `f2`, `pagedown`, `\`.
    key: String,
}

impl Stroke {
    /// Parses `ctrl+shift+d`; `cmd` and `meta` mean Ctrl.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        // `ctrl++` is the plus key.
        let (mods, key) = match text.strip_suffix("++") {
            Some(mods) => (mods, "+"),
            None => text.rsplit_once('+').unwrap_or(("", &text)),
        };
        let mut stroke = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: normalize(key)?,
        };
        for modifier in mods.split('+').filter(|m| !m.is_empty()) {
            match modifier {
                "ctrl" | "cmd" | "meta" | "win" | "super" => stroke.ctrl = true,
                "shift" => stroke.shift = true,
                "alt" | "option" => stroke.alt = true,
                _ => return None,
            }
        }
        if stroke.shift
            && let Some(symbol) = shifted(&stroke.key)
        {
            stroke.key = symbol;
            stroke.shift = false;
        }
        Some(stroke)
    }

    /// The stroke for a key event. Legacy terminals drop Shift with
    /// Ctrl+letter, so `ctrl+shift+x` needs the kitty protocol.
    pub fn from_event(event: &KeyEvent) -> Option<Self> {
        let mut shift = event.modifiers.contains(KeyModifiers::SHIFT);
        let key = match event.code {
            KeyCode::Char(c) => {
                if c.is_uppercase() {
                    shift = true;
                }
                let lower: String = c.to_lowercase().collect();
                normalize(&lower)?
            }
            KeyCode::F(n) => format!("f{n}"),
            KeyCode::Up => "up".into(),
            KeyCode::Down => "down".into(),
            KeyCode::Left => "left".into(),
            KeyCode::Right => "right".into(),
            KeyCode::PageUp => "pageup".into(),
            KeyCode::PageDown => "pagedown".into(),
            KeyCode::Home => "home".into(),
            KeyCode::End => "end".into(),
            KeyCode::Enter => "enter".into(),
            KeyCode::Esc => "escape".into(),
            KeyCode::Tab => "tab".into(),
            KeyCode::BackTab => {
                shift = true;
                "tab".into()
            }
            KeyCode::Backspace => "backspace".into(),
            KeyCode::Delete => "delete".into(),
            KeyCode::Insert => "insert".into(),
            _ => return None,
        };
        // Shifted symbols are their own key (`?`, not `shift+/`, as kitty
        // sends it with Ctrl).
        let key = shifted(&key).filter(|_| shift).unwrap_or(key);
        let symbol = key.chars().count() == 1 && !key.chars().all(char::is_alphanumeric);
        Some(Self {
            ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
            shift: shift && !symbol,
            alt: event.modifiers.contains(KeyModifiers::ALT),
            key,
        })
    }

    /// Display form: `Ctrl+Shift+D`.
    fn label(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl".to_string());
        }
        if self.shift {
            parts.push("Shift".into());
        }
        if self.alt {
            parts.push("Alt".into());
        }
        let key = match self.key.as_str() {
            "pageup" => "PgUp".to_string(),
            "pagedown" => "PgDn".into(),
            "escape" => "Esc".into(),
            key => {
                let mut chars = key.chars();
                chars.next().map_or_else(String::new, |first| {
                    first.to_uppercase().chain(chars).collect()
                })
            }
        };
        parts.push(key);
        parts.join("+")
    }
}

/// What Shift makes of a symbol key, on a US keyboard, as VS Code's
/// keybindings name keys.
fn shifted(key: &str) -> Option<String> {
    const PLAIN: &str = "`-=[]\\;',./";
    const SHIFTED: &str = "~_+{}|:\"<>?";
    let mut chars = key.chars();
    let (c, None) = (chars.next()?, chars.next()) else {
        return None;
    };
    let at = PLAIN.find(c)?;
    Some(SHIFTED[at..=at].to_string())
}

/// Canonical key names and aliases.
fn normalize(key: &str) -> Option<String> {
    let key = match key {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        "uparrow" => "up",
        "downarrow" => "down",
        "leftarrow" => "left",
        "rightarrow" => "right",
        " " => "space",
        key => key,
    };
    let named = [
        "escape",
        "enter",
        "tab",
        "space",
        "backspace",
        "delete",
        "insert",
        "up",
        "down",
        "left",
        "right",
        "pageup",
        "pagedown",
        "home",
        "end",
    ];
    let function = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=24).contains(&n));
    (named.contains(&key) || function || key.chars().count() == 1).then(|| key.to_string())
}

/// Binding scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    Anywhere,
    Editor,
    Explorer,
}

impl Context {
    fn from_when(when: &str) -> Self {
        if when.contains("editorTextFocus") || when.contains("editorFocus") {
            Self::Editor
        } else if when.contains("explorerViewletFocus") || when.contains("filesExplorerFocus") {
            Self::Explorer
        } else {
            Self::Anywhere
        }
    }

    fn holds(self, now: Context) -> bool {
        self == Self::Anywhere || self == now
    }
}

#[derive(Clone, Debug)]
struct Binding {
    keys: Vec<Stroke>,
    /// `None`: an unbinding.
    command: Option<Command>,
    context: Context,
}

/// A key's meaning in user bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    Run(Command),
    /// First key of a chord.
    Chord,
    /// Unbound by `-command`.
    Freed,
    /// Not bound: built-in keys apply.
    None,
}

#[derive(Default)]
pub struct Keybindings {
    bindings: Vec<Binding>,
}

/// Written by `Preferences: Open Keyboard Shortcuts (JSON)` if missing.
pub const TEMPLATE: &str = r#"// VCRust keybindings, in VS Code's format. Saved, they apply at once.
// The command names are VS Code's; Ctrl+K Ctrl+S lists the commands.
[
    // { "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" },
    // { "key": "ctrl+shift+k", "command": "-editor.action.deleteLines" },
]
"#;

pub fn path() -> Option<PathBuf> {
    paths::config_dir().map(|dir| dir.join("keybindings.json"))
}

/// Reads the keybindings file; empty if absent.
pub fn load() -> Result<Keybindings, String> {
    let Some(path) = path() else {
        return Ok(Keybindings::default());
    };
    match fs::read_to_string(&path) {
        Ok(text) => Keybindings::parse(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Keybindings::default()),
        Err(err) => Err(format!("Cannot read keybindings.json: {err}")),
    }
}

impl Keybindings {
    pub fn parse(text: &str) -> Result<Self, String> {
        let json = strip_jsonc(text);
        if json.trim().is_empty() {
            return Ok(Self::default());
        }
        let value: Value = serde_json::from_str(&json)
            .map_err(|err| format!("keybindings.json, line {}: {err}", err.line()))?;
        let Value::Array(entries) = value else {
            return Err("keybindings.json: not a list".into());
        };
        let mut bindings = Vec::new();
        for entry in entries {
            let (Some(key), Some(command)) = (
                entry.get("key").and_then(Value::as_str),
                entry.get("command").and_then(Value::as_str),
            ) else {
                continue;
            };
            let keys: Option<Vec<Stroke>> = key.split_whitespace().map(Stroke::parse).collect();
            let Some(keys) = keys.filter(|keys| (1..=2).contains(&keys.len())) else {
                return Err(format!("keybindings.json: cannot read the key \"{key}\""));
            };
            let (removal, id) = match command.strip_prefix('-') {
                Some(id) => (true, id),
                None => (false, command),
            };
            let Some(found) = Command::from_id(id) else {
                continue; // Not a VCRust command.
            };
            let when = entry.get("when").and_then(Value::as_str).unwrap_or("");
            bindings.push(Binding {
                keys,
                command: (!removal).then_some(found),
                context: Context::from_when(when),
            });
        }
        Ok(Self { bindings })
    }

    /// What `stroke` does, after `first` in a chord; the last match wins.
    pub fn lookup(&self, first: Option<&Stroke>, stroke: &Stroke, now: Context) -> Lookup {
        for binding in self.bindings.iter().rev() {
            if !binding.context.holds(now) {
                continue;
            }
            let matched = match (first, binding.keys.as_slice()) {
                (None, [only]) => only == stroke,
                (None, [start, _]) if start == stroke => return Lookup::Chord,
                (Some(first), [start, end]) => start == first && end == stroke,
                _ => false,
            };
            if matched {
                return binding.command.map_or(Lookup::Freed, Lookup::Run);
            }
        }
        Lookup::None
    }

    /// Each command's latest key for display; `""` if unbound.
    pub fn labels(&self) -> HashMap<Command, String> {
        let mut labels = HashMap::new();
        let mut freed = Vec::new();
        for binding in &self.bindings {
            let label = binding
                .keys
                .iter()
                .map(Stroke::label)
                .collect::<Vec<_>>()
                .join(" ");
            match binding.command {
                Some(command) => {
                    labels.insert(command, label);
                }
                None => freed.push(label),
            }
        }
        // Hide unbound default keys.
        for command in Command::ALL {
            if !labels.contains_key(&command) && freed.iter().any(|f| f == command.key()) {
                labels.insert(command, String::new());
            }
        }
        labels
    }

    pub fn is_empty(&self) -> bool {
        self.bindings.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(code: KeyCode, modifiers: KeyModifiers) -> Stroke {
        Stroke::from_event(&KeyEvent::new(code, modifiers)).unwrap()
    }

    #[test]
    fn reads_a_vs_code_file() {
        let text = r#"[
            // comments too
            { "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" },
            { "key": "ctrl+k ctrl+c", "command": "editor.action.commentLine", "when": "editorTextFocus" },
            { "key": "ctrl+shift+k", "command": "-editor.action.deleteLines" },
            { "key": "ctrl+alt+x", "command": "some.extension.command" },
        ]"#;
        let kb = Keybindings::parse(text).unwrap();
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        let d = press(KeyCode::Char('D'), KeyModifiers::CONTROL);
        assert_eq!(
            d,
            press(KeyCode::Char('d'), ctrl_shift),
            "kitty spells it either way"
        );
        assert_eq!(
            kb.lookup(None, &d, Context::Explorer),
            Lookup::Run(Command::CopyLineDown)
        );
        let k = press(KeyCode::Char('k'), KeyModifiers::CONTROL);
        let c = press(KeyCode::Char('c'), KeyModifiers::CONTROL);
        assert_eq!(kb.lookup(None, &k, Context::Editor), Lookup::Chord);
        assert_eq!(
            kb.lookup(None, &k, Context::Explorer),
            Lookup::None,
            "editor only"
        );
        assert_eq!(
            kb.lookup(Some(&k), &c, Context::Editor),
            Lookup::Run(Command::ToggleComment)
        );
        let shift_k = press(KeyCode::Char('k'), ctrl_shift);
        assert_eq!(kb.lookup(None, &shift_k, Context::Editor), Lookup::Freed);
        let labels = kb.labels();
        assert_eq!(labels[&Command::CopyLineDown], "Ctrl+Shift+D");
        assert_eq!(labels[&Command::ToggleComment], "Ctrl+K Ctrl+C");
        assert_eq!(labels[&Command::DeleteLine], "", "its key freed");
        assert_eq!(kb.bindings.len(), 3, "the unknown command passed over");
    }

    #[test]
    fn keys_by_their_names() {
        assert_eq!(Stroke::parse("ctrl+pgdn"), Stroke::parse("Ctrl+PageDown"));
        assert_eq!(
            Stroke::parse("alt+left").unwrap(),
            press(KeyCode::Left, KeyModifiers::ALT)
        );
        assert_eq!(
            Stroke::parse("ctrl+\\").unwrap(),
            press(KeyCode::Char('\\'), KeyModifiers::CONTROL)
        );
        assert_eq!(Stroke::parse("ctrl+?").unwrap().label(), "Ctrl+?");
        // Shift with a symbol, however it is written or sent.
        let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;
        let slash = press(KeyCode::Char('/'), ctrl_shift);
        assert_eq!(Stroke::parse("ctrl+shift+/").unwrap(), slash);
        assert_eq!(Stroke::parse("ctrl+?").unwrap(), slash);
        assert_eq!(press(KeyCode::Char('?'), KeyModifiers::CONTROL), slash);
        assert_ne!(Stroke::parse("ctrl+/").unwrap(), slash);
        assert_eq!(
            Stroke::parse("ctrl+shift+[").unwrap(),
            press(KeyCode::Char('['), ctrl_shift)
        );
        assert!(Stroke::parse("hyper+x").is_none());
        assert!(Keybindings::parse(r#"[{"key": "ctrl+nope", "command": "undo"}]"#).is_err());
        assert!(Keybindings::parse(TEMPLATE).unwrap().is_empty());
    }
}
