//! The keybindings file: `keybindings.json` in the platform's config
//! directory, in VS Code's own format, so a VS Code file carries over:
//!
//! ```json
//! [
//!     { "key": "ctrl+shift+d", "command": "editor.action.copyLinesDownAction" },
//!     { "key": "ctrl+k ctrl+c", "command": "editor.action.commentLine" },
//!     { "key": "ctrl+shift+k", "command": "-editor.action.deleteLines" }
//! ]
//! ```
//!
//! Commands VCRust does not have are passed over. A `when` naming the
//! editor (`editorTextFocus`, `editorFocus`) holds the key to the editor,
//! one naming the explorer (`explorerViewletFocus`, `filesExplorerFocus`)
//! to the explorer; other conditions are not checked. A `-command` frees
//! the command's key. Later entries win, as in VS Code.

use std::{collections::HashMap, fs, path::PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

use crate::{commands::Command, paths, settings::strip_jsonc};

/// One key press, as the file names it: `ctrl+shift+d`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Stroke {
    ctrl: bool,
    shift: bool,
    alt: bool,
    /// Lowercase: `d`, `f2`, `pagedown`, `\`.
    key: String,
}

impl Stroke {
    /// Parses `ctrl+shift+d` (`cmd` and `meta` count as Ctrl, as macOS
    /// files carry them to a terminal).
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        // `ctrl++` binds the plus key.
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
        Some(stroke)
    }

    /// The stroke a key event is. Legacy terminals send no Shift with Ctrl
    /// and a letter, so `ctrl+shift+x` needs the kitty protocol.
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
        // A shifted symbol is its own key (`?`, not `shift+/`).
        let symbol = key.chars().count() == 1 && !key.chars().all(char::is_alphanumeric);
        Some(Self {
            ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
            shift: shift && !symbol,
            alt: event.modifiers.contains(KeyModifiers::ALT),
            key,
        })
    }

    /// As the keyboard shortcuts list shows keys: `Ctrl+Shift+D`.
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

/// VS Code's key names, and their other spellings.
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

/// Where a binding holds.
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
    /// `None`: a `-command` entry, freeing the key.
    command: Option<Command>,
    context: Context,
}

/// What a key does by the user's bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    Run(Command),
    /// The first key of a chord: wait for the second.
    Chord,
    /// Freed by a `-command` entry: nothing.
    Freed,
    /// Not bound here: the built-in keys apply.
    None,
}

#[derive(Default)]
pub struct Keybindings {
    bindings: Vec<Binding>,
}

/// The file written by `Preferences: Open Keyboard Shortcuts (JSON)` when
/// there is none.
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

/// Reads the keybindings file: none without one.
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

    /// What `stroke` does, after `first` when it ends a chord; the last
    /// matching entry wins.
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

    /// The keys as the keyboard shortcuts list shows them: each command's
    /// latest binding, `""` for one freed and not bound again.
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
        // A freed default key no longer shows by its command.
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
        assert!(Stroke::parse("hyper+x").is_none());
        assert!(Keybindings::parse(r#"[{"key": "ctrl+nope", "command": "undo"}]"#).is_err());
        assert!(Keybindings::parse(TEMPLATE).unwrap().is_empty());
    }
}
