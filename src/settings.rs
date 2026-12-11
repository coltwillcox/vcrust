//! `settings.json` in the config dir, VS Code names where they apply, JSON with
//! comments and trailing commas. Applies on save.

#[cfg(not(test))]
use std::sync::{LazyLock, RwLock};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use serde_json::Value;

#[cfg(not(test))]
use crate::text;
use crate::{paths, theme};

mod jsonc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Tab width and indent size.
    pub tab_size: usize,
    /// Indent with spaces.
    pub insert_spaces: bool,
    /// Follow a file's existing indentation.
    pub detect_indentation: bool,
    /// `editor.minimap.enabled`.
    pub minimap: bool,
    /// `on`, `off` or `relative`.
    pub line_numbers: String,
    /// Ruler columns.
    pub rulers: Vec<usize>,
    /// Where to show `·` and `→`: `none`, `selection`, `boundary`, `trailing`
    /// or `all`.
    pub render_whitespace: String,
    /// `blink`, `smooth`, `phase`, `expand` or `solid`; terminals only blink or
    /// not.
    pub cursor_blinking: String,
    /// `line`, `block`, `underline` or their thin and outline kinds.
    pub cursor_style: String,
    /// `off`, `on`, `wordWrapColumn` or `bounded`.
    pub word_wrap: String,
    /// Where `wordWrapColumn` and `bounded` wrap.
    pub word_wrap_column: usize,
    /// `languageDefined`, `always`, `beforeWhitespace` or `never`.
    pub auto_closing_brackets: String,
    /// As brackets, for quotes.
    pub auto_closing_quotes: String,
    /// `editor.stickyScroll.enabled`: the first lines of the blocks the
    /// top of the view is in stay at the top.
    pub sticky_scroll: bool,
    /// Lines kept in view above and below the cursor.
    pub cursor_surrounding_lines: usize,
    /// `always`, `near` or `never`: tint the bracket pair at the cursor.
    pub match_brackets: String,
    /// `editor.mouseWheelScrollSensitivity`, in hundredths (Settings stays
    /// `Eq`).
    pub wheel_sensitivity: u64,
    /// `singleFile`, `multiFile` or `off`: tint the word at the cursor where
    /// else it is.
    pub occurrences_highlight: String,
    /// The last line can scroll up to the top.
    pub scroll_beyond_last_line: bool,
    /// Jumps and pages glide rather than snap.
    pub smooth_scrolling: bool,
    /// Indent guides in the bracket pair colors by depth.
    pub rainbow_indent_guides: bool,
    /// On save.
    pub trim_trailing_whitespace: bool,
    /// On save.
    pub insert_final_newline: bool,
    /// New files' line break: `\n`, `\r\n` or `auto` (the platform's).
    pub eol: String,
    /// New files' encoding, and invalid UTF-8's if a single-byte one.
    pub encoding: String,
    /// On save: blank lines at the end go.
    pub trim_final_newlines: bool,
    /// `off`, `afterDelay`, `onFocusChange` or `onWindowChange`
    /// (`VCRUST_AUTOSAVE` overrides).
    pub auto_save: String,
    /// `afterDelay`'s pause, ms.
    pub auto_save_delay: u64,
    /// Current line blame.
    pub blame: bool,
    /// Its text, with `${authorName}` and the like.
    pub blame_template: String,
    /// Format on Ctrl+S.
    pub format_on_save: bool,
    /// Confirm before syncing.
    pub confirm_sync: bool,
    /// Ask before discarding changes.
    pub confirm_discard: bool,
    /// `none`, `push` or `sync` after a commit.
    pub post_commit_command: String,
    /// Fetch every `autofetch_period` seconds.
    pub autofetch: bool,
    pub autofetch_period: u64,
    /// Suggest while typing (else only on trigger chars and Ctrl+Space).
    pub quick_suggestions: bool,
    /// Source Control Graph.
    pub show_history_graph: bool,
    /// Ask before trashing from the explorer.
    pub confirm_delete: bool,
    /// Ask before moving a dragged explorer entry.
    pub confirm_drag_and_drop: bool,
    /// The terminal's shell for this system; empty for the default.
    pub shell: String,
    /// Its arguments.
    pub shell_args: Vec<String>,
    /// Lines a terminal keeps above its screen.
    pub scrollback: usize,
    /// `vcrust.languageServers`: changes to the known servers, and new ones.
    pub language_servers: serde_json::Map<String, Value>,
    /// Theme name (unknown means the first).
    pub color_theme: String,
    /// Globs hidden from explorer, Quick Open and search; settings.json's over
    /// VS Code's defaults.
    pub files_exclude: serde_json::Map<String, Value>,
    /// Globs the Search view leaves out besides `files_exclude`, over VS
    /// Code's defaults.
    pub search_exclude: serde_json::Map<String, Value>,
    /// Preview tabs for explorer and search opens. Off by default.
    pub enable_preview: bool,
    /// `multiple`, `single` (the active tab) or `none` (no tab bar).
    pub show_tabs: String,
    /// Tabs other than the active one in a darker font color.
    pub dim_inactive_tabs: bool,
    /// Close the least recently used tabs past `editor_limit_value`.
    pub editor_limit: bool,
    /// Tabs a group keeps.
    pub editor_limit_value: usize,
    /// What shows at startup when no file was given or restored.
    pub startup_editor: String,
    /// Use the terminal's background instead of the theme's.
    pub terminal_background: bool,
    /// Border around the screen.
    pub outer_frame: bool,
    /// Boxes' corners rounded.
    pub rounded_corners: bool,
    /// Closing the last tab slides the cassette in.
    pub eject_animation: bool,
    /// Undo and Ctrl+Home flash ◀◀ REW in the badge, redo and Ctrl+End ▶▶ FF.
    pub tape_flash: bool,
    /// ❚❚ PAUSE in the badge while the terminal has lost focus.
    pub pause_badge: bool,
    /// URLs as OSC 8 links the terminal opens.
    pub hyperlinks: bool,
    /// The link under the mouse underlined while Ctrl is held.
    pub link_underline: bool,
    /// Diagnostics and the Ctrl-hovered link underlined wavy where the
    /// terminal draws it.
    pub undercurl: bool,
    /// Zen mode's sunset grid below the text.
    pub zen_grid: bool,
    /// A spinner before a running push, pull or fetch and a busy server.
    pub spinners: bool,
    /// Notifications pop up at the bottom right for a few seconds.
    pub toasts: bool,
    /// Key hints in the idle status bar.
    pub key_hints: bool,
    /// `default`, `compact` or `wide` (labels under the icons).
    pub activity_bar_size: String,
    /// `on` or `off`: text hovers (Ctrl+K Ctrl+I still works).
    pub editor_hover: bool,
    /// Tooltips everywhere else.
    pub workbench_hovers: bool,
    /// Text hover delay, ms.
    pub editor_hover_delay: u64,
    /// Other hovers' delay, ms.
    pub workbench_hover_delay: u64,
    /// `on` or `off`.
    pub inlay_hints: bool,
    /// A swatch before color literals.
    pub color_decorators: bool,
    /// `auto`, `on` or `off`; `on` stills the cassette (terminals can't read
    /// the system preference).
    pub reduce_motion: String,
    /// Welcome shelf size (0: none).
    pub recent_folders: u64,
    /// `"[markdown]": {...}`: language ids, and the editor and file settings
    /// they change, as checked.
    pub languages: Vec<(Vec<String>, serde_json::Map<String, Value>)>,
    /// Keys whose values settings.json gets wrong, kept at their defaults,
    /// and why.
    pub invalid: Vec<(String, String)>,
    /// Keys in settings.json VCRust doesn't use (VS Code's others).
    pub unknown: Vec<String>,
}

impl Settings {
    /// These with `"[id]"`'s changes for the language `id` (as
    /// [`crate::language::language_id`] makes), if any.
    pub fn for_language(self: &Arc<Self>, id: &str) -> Arc<Self> {
        let mut overrides = self
            .languages
            .iter()
            .filter(|(ids, _)| ids.iter().any(|i| i == id))
            .peekable();
        if overrides.peek().is_none() {
            return Arc::clone(self);
        }
        let mut settings = Self::clone(self);
        for (_, values) in overrides {
            for (key, value) in values {
                if let Some(spec) = spec(key) {
                    (spec.set)(&mut settings, value);
                }
            }
        }
        Arc::new(settings)
    }

    /// Where `editor.wordWrap` wraps: `None` off, else the column (or
    /// `usize::MAX` for the edge).
    pub fn wrap_width(&self) -> Option<usize> {
        match self.word_wrap.as_str() {
            "on" => Some(usize::MAX),
            "wordWrapColumn" | "bounded" => Some(self.word_wrap_column),
            _ => None,
        }
    }
}

impl Default for Settings {
    /// Tabs by default.
    fn default() -> Self {
        Self {
            tab_size: 4,
            insert_spaces: false,
            detect_indentation: true,
            minimap: true,
            line_numbers: "on".into(),
            rulers: Vec::new(),
            render_whitespace: "none".into(),
            cursor_blinking: "blink".into(),
            cursor_style: "line".into(),
            word_wrap: "off".into(),
            word_wrap_column: 80,
            auto_closing_brackets: "languageDefined".into(),
            auto_closing_quotes: "languageDefined".into(),
            sticky_scroll: true,
            scroll_beyond_last_line: true,
            smooth_scrolling: false,
            rainbow_indent_guides: false,
            cursor_surrounding_lines: 0,
            match_brackets: "always".into(),
            occurrences_highlight: "singleFile".into(),
            wheel_sensitivity: 100,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            trim_final_newlines: false,
            eol: "auto".into(),
            encoding: "utf8".into(),
            auto_save: "off".into(),
            auto_save_delay: 1000,
            blame: true,
            blame_template: "${authorName}, ${authorDateAgo} • ${subject}".into(),
            format_on_save: false,
            confirm_sync: true,
            confirm_discard: true,
            post_commit_command: "none".into(),
            autofetch: false,
            autofetch_period: 180,
            quick_suggestions: true,
            show_history_graph: true,
            color_theme: theme::NAMES[0].into(),
            language_servers: serde_json::Map::new(),
            shell: String::new(),
            shell_args: Vec::new(),
            scrollback: 5000,
            confirm_delete: true,
            confirm_drag_and_drop: true,
            terminal_background: false,
            outer_frame: true,
            rounded_corners: false,
            eject_animation: false,
            tape_flash: true,
            pause_badge: true,
            hyperlinks: true,
            link_underline: true,
            undercurl: true,
            zen_grid: true,
            spinners: true,
            toasts: true,
            key_hints: true,
            activity_bar_size: "default".into(),
            files_exclude: crate::exclude::defaults(),
            search_exclude: crate::exclude::on(crate::exclude::SEARCH_DEFAULTS),
            enable_preview: false,
            show_tabs: "multiple".into(),
            dim_inactive_tabs: true,
            startup_editor: "welcomePage".into(),
            editor_limit: false,
            editor_limit_value: 10,
            editor_hover: true,
            workbench_hovers: true,
            editor_hover_delay: 500,
            inlay_hints: true,
            color_decorators: true,
            reduce_motion: "auto".into(),
            recent_folders: 5,
            workbench_hover_delay: 500,
            languages: Vec::new(),
            invalid: Vec::new(),
            unknown: Vec::new(),
        }
    }
}

/// Settings editor groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    TextEditor,
    Workbench,
    Terminal,
    Files,
    Search,
    Explorer,
    SourceControl,
    Git,
}

impl Group {
    /// Its `@group:` name: `texteditor`, `git`.
    pub fn id(self) -> String {
        self.title().to_lowercase().replace(' ', "")
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::TextEditor => "Text Editor",
            Self::Workbench => "Workbench",
            Self::Terminal => "Terminal",
            Self::Files => "Files",
            Self::Explorer => "Explorer",
            Self::Search => "Search",
            Self::SourceControl => "Source Control",
            Self::Git => "Git",
        }
    }
}

/// A setting's value type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `true` or `false`.
    Flag,
    /// `"on"` / `"off"`, shown as a flag; other words (e.g. `bounded`) are kept
    /// and mean off.
    Switch { off: &'static str, on: &'static str },
    /// An integer in `min..=max`.
    Number { min: u64, max: u64 },
    /// A number over 0 and up to `max`, fractions too.
    Decimal { max: u64 },
    /// One of these; others (e.g. `afterDelay`) are kept and mean the first.
    Choice(&'static [&'static str]),
    /// Numbers, or VS Code's `{"column": 80, ...}`.
    Columns,
    /// `{"**/.git": true}`, over these defaults.
    Patterns(&'static [&'static str]),
    /// Any text.
    Text,
    /// A list of texts, as a command's arguments.
    Strings,
    /// Language servers by name: `false`, or an object of their fields.
    Servers,
}

impl Kind {
    /// A flag or switch `value` is on.
    pub fn is_on(self, value: &Value) -> bool {
        match self {
            Self::Switch { on, .. } => value.as_str() == Some(on),
            _ => value.as_bool().unwrap_or_default(),
        }
    }

    /// A flag or switch value.
    pub fn switched(self, value: bool) -> Value {
        match self {
            Self::Switch { off, on } => Value::from(if value { on } else { off }),
            _ => Value::Bool(value),
        }
    }

    /// `value` normalized (columns as numbers), or an error.
    pub fn check(self, value: &Value) -> Result<Value, String> {
        match self {
            Self::Flag => value
                .as_bool()
                .map(Value::Bool)
                .ok_or_else(|| "true or false".into()),
            Self::Number { min, max } => value
                .as_u64()
                .filter(|n| (min..=max).contains(n))
                .map(Value::from)
                .ok_or_else(|| format!("a number from {min} to {max}")),
            Self::Decimal { max } => value
                .as_f64()
                .filter(|n| *n > 0.0 && *n <= max as f64)
                .map(decimal)
                .ok_or_else(|| format!("a number over 0, up to {max}")),
            Self::Switch { off, on } => value
                .as_str()
                .map(Value::from)
                .ok_or_else(|| format!("\"{on}\" or \"{off}\"")),
            // VS Code's older true and false: the first and the last choice.
            Self::Choice(names @ ["multiple", .., "none"]) if value.is_boolean() => {
                let on = value.as_bool() == Some(true);
                Ok(Value::from(if on { names[0] } else { "none" }))
            }
            // VS Code's older true and false, where off is a choice.
            Self::Choice(names) if value.is_boolean() && names.contains(&"off") => {
                let on = value.as_bool() == Some(true);
                Ok(Value::from(if on { names[0] } else { "off" }))
            }
            Self::Choice(names) => value.as_str().map(Value::from).ok_or_else(|| {
                let quoted: Vec<String> =
                    names.iter().map(|n| Value::from(*n).to_string()).collect();
                format!("a name: {}", quoted.join(", "))
            }),
            Self::Columns => value
                .as_array()
                .and_then(|columns| {
                    columns
                        .iter()
                        .map(|c| c.as_u64().or_else(|| c.get("column")?.as_u64()))
                        .map(|c| c.map(Value::from))
                        .collect::<Option<Vec<_>>>()
                })
                .map(Value::Array)
                .ok_or_else(|| "a list of columns".into()),
            Self::Text => value
                .as_str()
                .map(Value::from)
                .ok_or_else(|| "a text, in quotes".into()),
            Self::Strings => value
                .as_array()
                .filter(|items| items.iter().all(Value::is_string))
                .map(|items| Value::Array(items.clone()))
                .ok_or_else(|| "a list of texts, as [\"-l\"]".into()),
            Self::Servers => value
                .as_object()
                .filter(|servers| servers.values().all(server_ok))
                .map(|servers| Value::Object(servers.clone()))
                .ok_or_else(|| {
                    "servers by name, as {\"gopls\": false} or {\"lua\": {\"command\": \"lua-language-server\", \"languages\": {\"Lua\": \"lua\"}}}".into()
                }),
            Self::Patterns(_) => value
                .as_object()
                .map(|patterns| Value::Object(patterns.clone()))
                .ok_or_else(|| "patterns, as {\"**/.git\": true}".into()),
        }
    }
}

/// A setting: key, display, kind, and [`Settings`] field.
pub struct Spec {
    pub key: &'static str,
    pub group: Group,
    /// Settings editor title.
    pub title: &'static str,
    pub description: &'static str,
    pub kind: Kind,
    /// Reads the value as settings.json writes it.
    pub get: fn(&Settings) -> Value,
    /// Stores a [`Kind::check`]ed value.
    pub set: fn(&mut Settings, &Value),
}

/// `editor.autoClosingBrackets` and `editor.autoClosingQuotes`.
const AUTO_CLOSING: &[&str] = &["languageDefined", "always", "beforeWhitespace", "never"];

/// VS Code's shell setting for this system.
const SHELL_KEY: &str = if cfg!(windows) {
    "terminal.integrated.shell.windows"
} else if cfg!(target_os = "macos") {
    "terminal.integrated.shell.osx"
} else {
    "terminal.integrated.shell.linux"
};

/// Its arguments' setting.
const SHELL_ARGS_KEY: &str = if cfg!(windows) {
    "terminal.integrated.shellArgs.windows"
} else if cfg!(target_os = "macos") {
    "terminal.integrated.shellArgs.osx"
} else {
    "terminal.integrated.shellArgs.linux"
};

/// A `vcrust.languageServers` entry: on or off, or its fields of the right
/// types.
fn server_ok(value: &Value) -> bool {
    let texts = |v: &Value| {
        v.as_object()
            .is_some_and(|m| m.values().all(Value::is_string))
    };
    match value {
        Value::Bool(_) => true,
        Value::Object(fields) => fields.iter().all(|(name, v)| match name.as_str() {
            "command" => v.is_string(),
            "args" => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)),
            "env" | "languages" => texts(v),
            _ => true,
        }),
        _ => false,
    }
}

/// A [`Kind::Strings`] value's texts.
fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(String::from))
        .collect()
}

/// All settings, in Settings editor and template order.
pub static SPECS: &[Spec] = &[
    Spec {
        key: "editor.tabSize",
        group: Group::TextEditor,
        title: "Tab Size",
        description: "A tab's width, and an indentation level in spaces.",
        kind: Kind::Number { min: 1, max: 16 },
        get: |s| Value::from(s.tab_size),
        set: |s, v| s.tab_size = v.as_u64().unwrap_or(4) as usize,
    },
    Spec {
        key: "editor.insertSpaces",
        group: Group::TextEditor,
        title: "Insert Spaces",
        description: "Tab and indentation insert spaces rather than a tab.",
        kind: Kind::Flag,
        get: |s| Value::from(s.insert_spaces),
        set: |s, v| s.insert_spaces = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "editor.detectIndentation",
        group: Group::TextEditor,
        title: "Detect Indentation",
        description: "A file indented with tabs or spaces keeps to that, whatever Insert Spaces says.",
        kind: Kind::Flag,
        get: |s| Value::from(s.detect_indentation),
        set: |s, v| s.detect_indentation = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "editor.formatOnSave",
        group: Group::TextEditor,
        title: "Format On Save",
        description: "The language server formats the file when it is saved.",
        kind: Kind::Flag,
        get: |s| Value::from(s.format_on_save),
        set: |s, v| s.format_on_save = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "editor.quickSuggestions",
        group: Group::TextEditor,
        title: "Quick Suggestions",
        description: "Suggestions as words are typed; else only after trigger characters and on Ctrl+Space.",
        kind: Kind::Flag,
        get: |s| Value::from(s.quick_suggestions),
        set: |s, v| s.quick_suggestions = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "vcrust.languageServers",
        group: Group::TextEditor,
        title: "Language Servers",
        description: "By name, false turns a server off (rust-analyzer, gopls, clangd, Pyright, TypeScript) and an object sets its command, args, env, languages ({\"Lua\": \"lua\"}, or {\".zig\": \"zig\"} by extension) and initializationOptions; a new name adds a server.",
        kind: Kind::Servers,
        get: |s| Value::Object(s.language_servers.clone()),
        set: |s, v| s.language_servers = v.as_object().cloned().unwrap_or_default(),
    },
    Spec {
        key: "editor.lineNumbers",
        group: Group::TextEditor,
        title: "Line Numbers",
        description: "The numbers left of the lines: each line's, none, or how far each is from the cursor's line.",
        kind: Kind::Choice(&["on", "off", "relative"]),
        get: |s| Value::from(s.line_numbers.clone()),
        set: |s, v| s.line_numbers = v.as_str().unwrap_or("on").to_string(),
    },
    Spec {
        key: "editor.minimap.enabled",
        group: Group::TextEditor,
        title: "Minimap",
        description: "The minimap at the editor's right edge.",
        kind: Kind::Flag,
        get: |s| Value::from(s.minimap),
        set: |s, v| s.minimap = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "editor.hover.enabled",
        group: Group::TextEditor,
        title: "Hover",
        description: "Resting the mouse on the text shows its problems and the language server's types and docs (Ctrl+K Ctrl+I shows them anyway).",
        kind: Kind::Switch {
            off: "off",
            on: "on",
        },
        get: |s| Value::from(if s.editor_hover { "on" } else { "off" }),
        set: |s, v| s.editor_hover = v.as_str() == Some("on"),
    },
    Spec {
        key: "editor.inlayHints.enabled",
        group: Group::TextEditor,
        title: "Inlay Hints",
        description: "The language server's hints between the text: the types it infers, the names of a call's parameters.",
        kind: Kind::Switch {
            off: "off",
            on: "on",
        },
        get: |s| Value::from(if s.inlay_hints { "on" } else { "off" }),
        set: |s, v| s.inlay_hints = v.as_str() == Some("on"),
    },
    Spec {
        key: "editor.colorDecorators",
        group: Group::TextEditor,
        title: "Color Decorators",
        description: "A swatch of the color before #rrggbb, #rgb, rgb() and hsl() literals, and the language server's colors.",
        kind: Kind::Flag,
        get: |s| Value::from(s.color_decorators),
        set: |s, v| s.color_decorators = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "editor.hover.delay",
        group: Group::TextEditor,
        title: "Hover Delay",
        description: "How long, in milliseconds, the mouse rests on the text before its hover shows.",
        kind: Kind::Number { min: 0, max: 10000 },
        get: |s| Value::from(s.editor_hover_delay),
        set: |s, v| s.editor_hover_delay = v.as_u64().unwrap_or(500),
    },
    Spec {
        key: "editor.rulers",
        group: Group::TextEditor,
        title: "Rulers",
        description: "Columns to draw a vertical line at.",
        kind: Kind::Columns,
        get: |s| Value::from(s.rulers.clone()),
        set: |s, v| {
            s.rulers = v
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|c| c.as_u64().map(|c| c as usize))
                .collect();
        },
    },
    Spec {
        key: "editor.stickyScroll.enabled",
        group: Group::TextEditor,
        title: "Sticky Scroll",
        description: "The first lines of the blocks the top of the editor is in stay at the top as it scrolls; a click goes to one.",
        kind: Kind::Flag,
        get: |s| Value::from(s.sticky_scroll),
        set: |s, v| s.sticky_scroll = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "editor.scrollBeyondLastLine",
        group: Group::TextEditor,
        title: "Scroll Beyond Last Line",
        description: "The editor scrolls on till the last line is at the top; off, it stops with the last line at the bottom.",
        kind: Kind::Flag,
        get: |s| Value::from(s.scroll_beyond_last_line),
        set: |s, v| s.scroll_beyond_last_line = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "editor.smoothScrolling",
        group: Group::TextEditor,
        title: "Smooth Scrolling",
        description: "Pages, jumps and minimap clicks glide to where they go rather than snap; the wheel stays immediate. Reduce Motion on keeps it off.",
        kind: Kind::Flag,
        get: |s| Value::from(s.smooth_scrolling),
        set: |s, v| s.smooth_scrolling = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "vcrust.rainbowIndentGuides",
        group: Group::TextEditor,
        title: "Rainbow Indent Guides",
        description: "Indent guides take the bracket pair colors by depth (gold, orchid, blue in Synthwave), faint, the cursor's block brighter.",
        kind: Kind::Flag,
        get: |s| Value::from(s.rainbow_indent_guides),
        set: |s, v| s.rainbow_indent_guides = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "editor.cursorSurroundingLines",
        group: Group::TextEditor,
        title: "Cursor Surrounding Lines",
        description: "How many lines stay in view above and below the cursor as keys move it, up to half the editor.",
        kind: Kind::Number { min: 0, max: 100 },
        get: |s| Value::from(s.cursor_surrounding_lines),
        set: |s, v| s.cursor_surrounding_lines = v.as_u64().unwrap_or(0) as usize,
    },
    Spec {
        key: "editor.matchBrackets",
        group: Group::TextEditor,
        title: "Match Brackets",
        description: "Tints the bracket at the cursor and its match: always (near is the same here) or never.",
        kind: Kind::Choice(&["always", "near", "never"]),
        get: |s| Value::from(s.match_brackets.clone()),
        set: |s, v| s.match_brackets = v.as_str().unwrap_or("always").to_string(),
    },
    Spec {
        key: "editor.occurrencesHighlight",
        group: Group::TextEditor,
        title: "Occurrences Highlight",
        description: "Tints the word at the cursor wherever else it is in the file, and marks them in the minimap (multiFile is the same here), or off.",
        kind: Kind::Choice(&["singleFile", "multiFile", "off"]),
        get: |s| Value::from(s.occurrences_highlight.clone()),
        set: |s, v| s.occurrences_highlight = v.as_str().unwrap_or("singleFile").to_string(),
    },
    Spec {
        key: "editor.mouseWheelScrollSensitivity",
        group: Group::TextEditor,
        title: "Mouse Wheel Scroll Sensitivity",
        description: "How far a notch of the wheel scrolls the editor: three lines times this.",
        kind: Kind::Decimal { max: 100 },
        get: |s| decimal(s.wheel_sensitivity as f64 / 100.0),
        set: |s, v| s.wheel_sensitivity = (v.as_f64().unwrap_or(1.0) * 100.0).round() as u64,
    },
    Spec {
        key: "editor.renderWhitespace",
        group: Group::TextEditor,
        title: "Render Whitespace",
        description: "Where spaces and tabs show, as · and →: nowhere, in the selection, all but single spaces between words, at the ends of lines, or everywhere.",
        kind: Kind::Choice(&["none", "selection", "boundary", "trailing", "all"]),
        get: |s| Value::from(s.render_whitespace.clone()),
        set: |s, v| s.render_whitespace = v.as_str().unwrap_or("none").to_string(),
    },
    Spec {
        key: "editor.cursorBlinking",
        group: Group::TextEditor,
        title: "Cursor Blinking",
        description: "Whether the cursor blinks: solid keeps it still; the terminal blinks it its own way for the others.",
        kind: Kind::Choice(&["blink", "solid", "smooth", "phase", "expand"]),
        get: |s| Value::from(s.cursor_blinking.clone()),
        set: |s, v| s.cursor_blinking = v.as_str().unwrap_or("blink").to_string(),
    },
    Spec {
        key: "editor.cursorStyle",
        group: Group::TextEditor,
        title: "Cursor Style",
        description: "The cursor's shape: a bar, a block or an underline; the thin and outline ones as the nearest the terminal draws.",
        kind: Kind::Choice(&[
            "line",
            "block",
            "underline",
            "line-thin",
            "block-outline",
            "underline-thin",
        ]),
        get: |s| Value::from(s.cursor_style.clone()),
        set: |s, v| s.cursor_style = v.as_str().unwrap_or("line").to_string(),
    },
    Spec {
        key: "editor.wordWrap",
        group: Group::TextEditor,
        title: "Word Wrap",
        description: "Long lines go on in the rows below, from their indentation (Alt+Z): at the editor's edge (on), or at Word Wrap Column or the edge, whichever is nearer (wordWrapColumn, bounded).",
        kind: Kind::Choice(&["off", "on", "wordWrapColumn", "bounded"]),
        get: |s| Value::from(s.word_wrap.clone()),
        set: |s, v| s.word_wrap = v.as_str().unwrap_or("off").to_string(),
    },
    Spec {
        key: "editor.wordWrapColumn",
        group: Group::TextEditor,
        title: "Word Wrap Column",
        description: "The column Word Wrap's wordWrapColumn and bounded wrap at.",
        kind: Kind::Number { min: 1, max: 10000 },
        get: |s| Value::from(s.word_wrap_column),
        set: |s, v| s.word_wrap_column = v.as_u64().unwrap_or(80) as usize,
    },
    Spec {
        key: "editor.autoClosingBrackets",
        group: Group::TextEditor,
        title: "Auto Closing Brackets",
        description: "When typing an opening bracket adds its closer: before spaces, punctuation or the line's end; anywhere; only before spaces or the line's end; or never.",
        kind: Kind::Choice(AUTO_CLOSING),
        get: |s| Value::from(s.auto_closing_brackets.clone()),
        set: |s, v| s.auto_closing_brackets = v.as_str().unwrap_or(AUTO_CLOSING[0]).to_string(),
    },
    Spec {
        key: "editor.autoClosingQuotes",
        group: Group::TextEditor,
        title: "Auto Closing Quotes",
        description: "When typing a quote adds its closer, as Auto Closing Brackets; the language's way also leaves one after a word alone.",
        kind: Kind::Choice(AUTO_CLOSING),
        get: |s| Value::from(s.auto_closing_quotes.clone()),
        set: |s, v| s.auto_closing_quotes = v.as_str().unwrap_or(AUTO_CLOSING[0]).to_string(),
    },
    Spec {
        key: "workbench.colorTheme",
        group: Group::Workbench,
        title: "Color Theme",
        description: "The colors of the editor, its text and every panel around it.",
        kind: Kind::Choice(&theme::NAMES),
        get: |s| Value::from(s.color_theme.clone()),
        set: |s, v| s.color_theme = v.as_str().unwrap_or(theme::NAMES[0]).to_string(),
    },
    Spec {
        key: "workbench.editor.enablePreview",
        group: Group::Workbench,
        title: "Enable Preview",
        description: "A file opened from the explorer or search shows in a preview tab, in italics, which the next one takes until it is edited, double-clicked or kept (Ctrl+K Enter).",
        kind: Kind::Flag,
        get: |s| Value::from(s.enable_preview),
        set: |s, v| s.enable_preview = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "workbench.startupEditor",
        group: Group::Workbench,
        title: "Startup Editor",
        description: "What shows at startup when no file is given or kept from last time: the welcome page, nothing, a new untitled file, the folder's README, or a terminal.",
        kind: Kind::Choice(&[
            "welcomePage",
            "none",
            "newUntitledFile",
            "readme",
            "terminal",
            "welcomePageInEmptyWorkbench",
        ]),
        get: |s| Value::from(s.startup_editor.clone()),
        set: |s, v| s.startup_editor = v.as_str().unwrap_or("welcomePage").to_string(),
    },
    Spec {
        key: "workbench.editor.showTabs",
        group: Group::Workbench,
        title: "Show Tabs",
        description: "The tabs over each editor: all of them, only the active one, or none (no bar, nor its buttons; Ctrl+Tab still goes through them).",
        kind: Kind::Choice(&["multiple", "single", "none"]),
        get: |s| Value::from(s.show_tabs.clone()),
        set: |s, v| s.show_tabs = v.as_str().unwrap_or("multiple").to_string(),
    },
    Spec {
        key: "vcrust.dimInactiveTabs",
        group: Group::Workbench,
        title: "Dim Inactive Tabs",
        description: "The names of tabs other than the active one are drawn darker, so the active one stands out.",
        kind: Kind::Flag,
        get: |s| Value::from(s.dim_inactive_tabs),
        set: |s, v| s.dim_inactive_tabs = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "workbench.editor.limit.enabled",
        group: Group::Workbench,
        title: "Limit Open Editors",
        description: "Past Limit Value tabs in a group, opening one closes the least recently used, never one with unsaved changes (Ctrl+Shift+T reopens them).",
        kind: Kind::Flag,
        get: |s| Value::from(s.editor_limit),
        set: |s, v| s.editor_limit = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "workbench.editor.limit.value",
        group: Group::Workbench,
        title: "Limit Value",
        description: "How many tabs a group keeps when Limit Open Editors is on.",
        kind: Kind::Number { min: 1, max: 1000 },
        get: |s| Value::from(s.editor_limit_value),
        set: |s, v| s.editor_limit_value = v.as_u64().unwrap_or(10) as usize,
    },
    Spec {
        key: "workbench.reduceMotion",
        group: Group::Workbench,
        title: "Reduce Motion",
        description: "On: the welcome page's cassette stays still and the editor doesn't glide as it scrolls. Auto moves, as a terminal cannot tell what the system asks.",
        kind: Kind::Choice(&["auto", "on", "off"]),
        get: |s| Value::from(s.reduce_motion.clone()),
        set: |s, v| s.reduce_motion = v.as_str().unwrap_or("auto").to_string(),
    },
    Spec {
        key: "vcrust.recentFolders",
        group: Group::Workbench,
        title: "Recent Folders",
        description: "How many recent folders the welcome page's shelf shows, a tape each (0: no shelf). Ctrl+R lists them all.",
        kind: Kind::Number { min: 0, max: 10 },
        get: |s| Value::from(s.recent_folders),
        set: |s, v| s.recent_folders = v.as_u64().unwrap_or(5),
    },
    Spec {
        key: "vcrust.terminalBackground",
        group: Group::Workbench,
        title: "Terminal Background",
        description: "The terminal's own background (a picture, a tint, transparency) shows where the theme's would.",
        kind: Kind::Flag,
        get: |s| Value::from(s.terminal_background),
        set: |s, v| s.terminal_background = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "vcrust.outerFrame",
        group: Group::Workbench,
        title: "Outer Frame",
        description: "A line around the whole screen, the title written on its top edge, the lines inside joined to it.",
        kind: Kind::Flag,
        get: |s| Value::from(s.outer_frame),
        set: |s, v| s.outer_frame = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.roundedCorners",
        group: Group::Workbench,
        title: "Rounded Corners",
        description: "Boxes get round corners, ╭╮╰╯ rather than ┌┐└┘: popups, menus, the find widget, hovers, the outer frame and the open view's box in the activity bar. Where lines join, they stay square.",
        kind: Kind::Flag,
        get: |s| Value::from(s.rounded_corners),
        set: |s, v| s.rounded_corners = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "vcrust.ejectAnimation",
        group: Group::Workbench,
        title: "Eject Animation",
        description: "Closing the last tab slides the welcome page's cassette in from above before its reels start turning. Off with Reduce Motion on.",
        kind: Kind::Flag,
        get: |s| Value::from(s.eject_animation),
        set: |s, v| s.eject_animation = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "vcrust.tapeFlash",
        group: Group::Workbench,
        title: "Tape Flash",
        description: "Undo and Ctrl+Home flash ◀◀ REW in the status bar's badge for a moment, redo and Ctrl+End ▶▶ FF.",
        kind: Kind::Flag,
        get: |s| Value::from(s.tape_flash),
        set: |s, v| s.tape_flash = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.pauseBadge",
        group: Group::Workbench,
        title: "Pause Badge",
        description: "The status bar's badge shows ❚❚ PAUSE while the terminal is in the background, as long as it reports that.",
        kind: Kind::Flag,
        get: |s| Value::from(s.pause_badge),
        set: |s, v| s.pause_badge = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.hyperlinks",
        group: Group::Workbench,
        title: "Hyperlinks",
        description: "URLs in the editor, the Markdown preview and hovers are also links the terminal itself opens (OSC 8; kitty: Ctrl+Shift+click). Ctrl+click opens them from VCRust either way. Off for terminals that show the sequences garbled.",
        kind: Kind::Flag,
        get: |s| Value::from(s.hyperlinks),
        set: |s, v| s.hyperlinks = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.linkUnderline",
        group: Group::Workbench,
        title: "Link Underline",
        description: "With Ctrl held, the link under the mouse is underlined, as the one Ctrl+click opens: wavy in kitty, WezTerm and Ghostty.",
        kind: Kind::Flag,
        get: |s| Value::from(s.link_underline),
        set: |s, v| s.link_underline = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.undercurl",
        group: Group::Workbench,
        title: "Undercurl",
        description: "Errors, warnings and the Ctrl-hovered link are underlined with a wavy line in kitty, WezTerm and Ghostty (not through tmux); straight elsewhere, or when off.",
        kind: Kind::Flag,
        get: |s| Value::from(s.undercurl),
        set: |s, v| s.undercurl = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.zenGrid",
        group: Group::Workbench,
        title: "Zen Grid",
        description: "In Zen mode (Ctrl+K Z), a sunset grid below the last line, scrolling slowly toward you (held with reduced motion).",
        kind: Kind::Flag,
        get: |s| Value::from(s.zen_grid),
        set: |s, v| s.zen_grid = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.spinners",
        group: Group::Workbench,
        title: "Spinners",
        description: "A spinner turns in the status bar before a running push, pull, fetch or sync and a busy language server's progress; held still with Reduce Motion on.",
        kind: Kind::Flag,
        get: |s| Value::from(s.spinners),
        set: |s, v| s.spinners = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.toasts",
        group: Group::Workbench,
        title: "Toasts",
        description: "Notifications that come on their own (a push's result, hook output, a language server's failure) slide in at the bottom right and fade after a few seconds; a click dismisses one, the bell keeps them all.",
        kind: Kind::Flag,
        get: |s| Value::from(s.toasts),
        set: |s, v| s.toasts = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.keyHints",
        group: Group::Workbench,
        title: "Key Hints",
        description: "With nothing else to say, the status bar names three keys and what they do, a different draw each run; a click runs one.",
        kind: Kind::Flag,
        get: |s| Value::from(s.key_hints),
        set: |s, v| s.key_hints = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.activityBarSize",
        group: Group::Workbench,
        title: "Activity Bar Size",
        description: "Default: six columns, icons two rows apart. Compact: four columns, two rows apart, for small terminals. Wide: ten columns, three rows apart, a word under each icon.",
        kind: Kind::Choice(&["default", "compact", "wide"]),
        get: |s| Value::from(s.activity_bar_size.clone()),
        set: |s, v| s.activity_bar_size = v.as_str().unwrap_or("default").to_string(),
    },
    Spec {
        key: "vcrust.workbenchHovers",
        group: Group::Workbench,
        title: "Workbench Hovers",
        description: "Resting the mouse on a button says what it does and its key; on a status bar item, a row, a tab, a commit or the blame, what it is in full.",
        kind: Kind::Flag,
        get: |s| Value::from(s.workbench_hovers),
        set: |s, v| s.workbench_hovers = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "workbench.hover.delay",
        group: Group::Workbench,
        title: "Hover Delay",
        description: "How long, in milliseconds, the mouse rests on a button, an item or a row before its hover shows.",
        kind: Kind::Number { min: 0, max: 10000 },
        get: |s| Value::from(s.workbench_hover_delay),
        set: |s, v| s.workbench_hover_delay = v.as_u64().unwrap_or(500),
    },
    Spec {
        key: SHELL_KEY,
        group: Group::Terminal,
        title: "Shell",
        description: "The program a new terminal runs, its path or name; empty for $SHELL (%COMSPEC% on Windows).",
        kind: Kind::Text,
        get: |s| Value::from(s.shell.clone()),
        set: |s, v| s.shell = v.as_str().unwrap_or_default().to_string(),
    },
    Spec {
        key: SHELL_ARGS_KEY,
        group: Group::Terminal,
        title: "Shell Args",
        description: "Arguments the Shell setting's program starts with, such as -l for a login shell.",
        kind: Kind::Strings,
        get: |s| Value::from(s.shell_args.clone()),
        set: |s, v| s.shell_args = strings(v),
    },
    Spec {
        key: "terminal.integrated.scrollback",
        group: Group::Terminal,
        title: "Scrollback",
        description: "How many lines a new terminal keeps above its screen to scroll back to.",
        kind: Kind::Number {
            min: 0,
            max: 100_000,
        },
        get: |s| Value::from(s.scrollback),
        set: |s, v| s.scrollback = v.as_u64().unwrap_or(5000) as usize,
    },
    Spec {
        key: "files.autoSave",
        group: Group::Files,
        title: "Auto Save",
        description: "Saves by itself: every file once typing pauses for Auto Save Delay, the file being edited when the editor loses focus, or every file when the window does.",
        kind: Kind::Choice(&["off", "afterDelay", "onFocusChange", "onWindowChange"]),
        get: |s| Value::from(s.auto_save.clone()),
        set: |s, v| s.auto_save = v.as_str().unwrap_or("off").to_string(),
    },
    Spec {
        key: "files.autoSaveDelay",
        group: Group::Files,
        title: "Auto Save Delay",
        description: "How long, in milliseconds, editing pauses before Auto Save's afterDelay saves.",
        kind: Kind::Number {
            min: 0,
            max: 3_600_000,
        },
        get: |s| Value::from(s.auto_save_delay),
        set: |s, v| s.auto_save_delay = v.as_u64().unwrap_or(1000),
    },
    Spec {
        key: "files.exclude",
        group: Group::Files,
        title: "Exclude",
        description: "Glob patterns of files and folders the explorer, Quick Open and search leave out, from the workspace's folder (**/ for any folder).",
        kind: Kind::Patterns(crate::exclude::DEFAULTS),
        get: |s| Value::Object(s.files_exclude.clone()),
        set: |s, v| {
            // Merged over VS Code's defaults; `false` removes one.
            let mut patterns = crate::exclude::defaults();
            if let Some(map) = v.as_object() {
                patterns.extend(map.clone());
            }
            s.files_exclude = patterns;
        },
    },
    Spec {
        key: "files.trimTrailingWhitespace",
        group: Group::Files,
        title: "Trim Trailing Whitespace",
        description: "Takes the spaces and tabs off the ends of lines when saving.",
        kind: Kind::Flag,
        get: |s| Value::from(s.trim_trailing_whitespace),
        set: |s, v| s.trim_trailing_whitespace = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "files.insertFinalNewline",
        group: Group::Files,
        title: "Insert Final Newline",
        description: "Ends the file with a line break when saving.",
        kind: Kind::Flag,
        get: |s| Value::from(s.insert_final_newline),
        set: |s, v| s.insert_final_newline = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "files.trimFinalNewlines",
        group: Group::Files,
        title: "Trim Final Newlines",
        description: "Takes the blank lines off the end of the file when saving, keeping the line break after its last text.",
        kind: Kind::Flag,
        get: |s| Value::from(s.trim_final_newlines),
        set: |s, v| s.trim_final_newlines = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "files.eol",
        group: Group::Files,
        title: "Eol",
        description: "The line break of new files and files without one: \\n (LF), \\r\\n (CRLF), or auto, the system's.",
        kind: Kind::Choice(&["auto", "\n", "\r\n"]),
        get: |s| Value::from(s.eol.clone()),
        set: |s, v| s.eol = v.as_str().unwrap_or("auto").to_string(),
    },
    Spec {
        key: "files.encoding",
        group: Group::Files,
        title: "Encoding",
        description: "The encoding of new files. Others are read by their BOM, else as UTF-8 if they are, else as this if ISO 8859-1, else Windows 1252.",
        kind: Kind::Choice(&[
            "utf8",
            "utf8bom",
            "utf16le",
            "utf16be",
            "iso88591",
            "windows1252",
        ]),
        get: |s| Value::from(s.encoding.clone()),
        set: |s, v| s.encoding = v.as_str().unwrap_or("utf8").to_string(),
    },
    Spec {
        key: "search.exclude",
        group: Group::Search,
        title: "Exclude",
        description: "Glob patterns the Search view leaves out besides Files: Exclude's, from the workspace's folder; the explorer and Quick Open still show them.",
        kind: Kind::Patterns(crate::exclude::SEARCH_DEFAULTS),
        get: |s| Value::Object(s.search_exclude.clone()),
        set: |s, v| {
            let mut patterns = crate::exclude::on(crate::exclude::SEARCH_DEFAULTS);
            if let Some(map) = v.as_object() {
                patterns.extend(map.clone());
            }
            s.search_exclude = patterns;
        },
    },
    Spec {
        key: "explorer.confirmDelete",
        group: Group::Explorer,
        title: "Confirm Delete",
        description: "The explorer asks before moving a file or folder to the trash.",
        kind: Kind::Flag,
        get: |s| Value::from(s.confirm_delete),
        set: |s, v| s.confirm_delete = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "explorer.confirmDragAndDrop",
        group: Group::Explorer,
        title: "Confirm Drag And Drop",
        description: "The explorer asks before moving a file or folder dropped on another folder.",
        kind: Kind::Flag,
        get: |s| Value::from(s.confirm_drag_and_drop),
        set: |s, v| s.confirm_drag_and_drop = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "scm.showHistoryGraph",
        group: Group::SourceControl,
        title: "Show History Graph",
        description: "The commits as a graph under the changes, in the Source Control view.",
        kind: Kind::Flag,
        get: |s| Value::from(s.show_history_graph),
        set: |s, v| s.show_history_graph = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "git.blame.editorDecoration.enabled",
        group: Group::Git,
        title: "Inline Blame",
        description: "The current line ends with who last changed it, when, and the commit's summary.",
        kind: Kind::Flag,
        get: |s| Value::from(s.blame),
        set: |s, v| s.blame = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "git.blame.editorDecoration.template",
        group: Group::Git,
        title: "Inline Blame Template",
        description: "Inline Blame's text: ${authorName}, ${authorDateAgo}, ${authorDate}, ${subject}, ${hash} and ${hashShort} are the commit's.",
        kind: Kind::Text,
        get: |s| Value::from(s.blame_template.clone()),
        set: |s, v| {
            s.blame_template = v
                .as_str()
                .map_or_else(|| Settings::default().blame_template, String::from);
        },
    },
    Spec {
        key: "git.confirmSync",
        group: Group::Git,
        title: "Confirm Sync",
        description: "The sync item asks before it pulls and pushes.",
        kind: Kind::Flag,
        get: |s| Value::from(s.confirm_sync),
        set: |s, v| s.confirm_sync = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "vcrust.confirmDiscard",
        group: Group::Git,
        title: "Confirm Discard",
        description: "Discard Changes asks first. Off, it discards at once: changes to tracked files are lost for good, untracked files go to the trash.",
        kind: Kind::Flag,
        get: |s| Value::from(s.confirm_discard),
        set: |s, v| s.confirm_discard = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "git.postCommitCommand",
        group: Group::Git,
        title: "Post Commit Command",
        description: "What follows a commit: nothing, a push, or a sync (pull, then push), without asking.",
        kind: Kind::Choice(&["none", "push", "sync"]),
        get: |s| Value::from(s.post_commit_command.clone()),
        set: |s, v| s.post_commit_command = v.as_str().unwrap_or("none").to_string(),
    },
    Spec {
        key: "git.autofetch",
        group: Group::Git,
        title: "Autofetch",
        description: "Fetches from the remotes in the background every Autofetch Period, so the sync item's counts stay current.",
        kind: Kind::Flag,
        get: |s| Value::from(s.autofetch),
        set: |s, v| s.autofetch = v.as_bool().unwrap_or_default(),
    },
    Spec {
        key: "git.autofetchPeriod",
        group: Group::Git,
        title: "Autofetch Period",
        description: "Seconds between Autofetch's fetches.",
        kind: Kind::Number {
            min: 1,
            max: 86_400,
        },
        get: |s| Value::from(s.autofetch_period),
        set: |s, v| s.autofetch_period = v.as_u64().unwrap_or(180),
    },
];

/// `n` as JSON: whole numbers without a fraction, so `2.0` reads back as `2`.
pub fn decimal(n: f64) -> Value {
    if n.fract() == 0.0 && n >= 0.0 && n < u64::MAX as f64 {
        Value::from(n as u64)
    } else {
        Value::from(n)
    }
}

impl Spec {
    /// It applies from the workspace's settings.json: not those that run
    /// programs, push, or skip a question before losing work.
    pub fn workspace_ok(&self) -> bool {
        !matches!(
            self.key,
            "vcrust.languageServers"
                | "git.postCommitCommand"
                | "vcrust.confirmDiscard"
                | "explorer.confirmDelete"
                | "explorer.confirmDragAndDrop"
        ) && self.key != SHELL_KEY
            && self.key != SHELL_ARGS_KEY
    }

    /// It can differ by language, in `"[id]"`: the editor's and files'
    /// settings but language servers, auto save, excludes, and those of new
    /// files (which have no language yet).
    pub fn by_language(&self) -> bool {
        matches!(self.group, Group::TextEditor | Group::Files)
            && !matches!(
                self.key,
                "vcrust.languageServers"
                    | "files.autoSave"
                    | "files.autoSaveDelay"
                    | "files.exclude"
                    | "files.eol"
                    | "files.encoding"
            )
    }
}

/// The setting `key`.
pub fn spec(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.key == key)
}

/// Written by `Preferences: Open User Settings (JSON)` when missing: every
/// setting commented out at its default, by group.
pub fn template() -> String {
    let defaults = Settings::default();
    let mut text = String::from(concat!(
        "// VCRust settings, with VS Code's names. Saved, they apply at once.\n",
        "// A language's own editor and file settings go in its id's brackets:\n",
        "// \"[markdown]\": {\"editor.wordWrap\": \"on\"},\n{",
    ));
    let mut group = None;
    for spec in SPECS {
        if group != Some(spec.group) {
            group = Some(spec.group);
            text.push_str(&format!("\n    // ── {} ──\n", spec.group.title()));
        }
        text.push_str(&format!("\n    // {}: {}\n", spec.title, spec.description));
        let value = match (spec.kind, (spec.get)(&defaults)) {
            // Show an example instead of an empty list.
            (Kind::Columns, Value::Array(columns)) if columns.is_empty() => "[80, 100]".into(),
            (_, value) => value.to_string(),
        };
        text.push_str(&format!("    // \"{}\": {value},", spec.key));
        match spec.kind {
            Kind::Choice(names) => {
                let others: Vec<String> = names[1..]
                    .iter()
                    .map(|n| Value::from(*n).to_string())
                    .collect();
                text.push_str(&format!(" // or {}", others.join(", ")));
            }
            Kind::Switch { on, .. } => text.push_str(&format!(" // or \"{on}\"")),
            _ => {}
        }
        text.push('\n');
    }
    text.push_str("}\n");
    text
}

#[cfg(not(test))]
static CURRENT: LazyLock<RwLock<Arc<Settings>>> =
    LazyLock::new(|| RwLock::new(Arc::new(Settings::default())));

/// Current settings.
#[cfg(not(test))]
pub fn current() -> Arc<Settings> {
    CURRENT.read().map(|s| Arc::clone(&s)).unwrap_or_default()
}

/// Applies settings.
#[cfg(not(test))]
pub fn apply(settings: Settings) {
    text::set_tab_size(settings.tab_size);
    theme::set(theme::find(&settings.color_theme).unwrap_or(0));
    if let Ok(mut current) = CURRENT.write() {
        *current = Arc::new(settings);
    }
}

// Tests run in parallel threads with per-thread settings (except the shared tab
// size).
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::RefCell<Arc<Settings>> = Default::default();
}

#[cfg(test)]
pub fn current() -> Arc<Settings> {
    CURRENT.with(|current| Arc::clone(&current.borrow()))
}

#[cfg(test)]
pub fn apply(settings: Settings) {
    theme::set(theme::find(&settings.color_theme).unwrap_or(0));
    CURRENT.with(|current| *current.borrow_mut() = Arc::new(settings));
}

pub fn path() -> Option<PathBuf> {
    paths::config_dir().map(|dir| dir.join("settings.json"))
}

/// Sets or (with `None`) removes `key` in `file`'s settings.json at `path`,
/// preserving the rest, or creates it (the user's from the template). Returns
/// the file's settings.
pub fn write(
    path: &Path,
    file: File,
    key: &str,
    value: Option<&Value>,
) -> Result<Settings, String> {
    let value = checked(key, value)?;
    let value = value.as_ref().map(json_text);
    edit_file(path, file, |text| {
        jsonc::set_member(text, key, value.as_deref())
    })
}

/// Sets or removes `key` in the language block `block` (`"[markdown]"`) of
/// `file`'s settings.json at `path`, as [`write`].
pub fn write_in_block(
    path: &Path,
    file: File,
    block: &str,
    key: &str,
    value: Option<&Value>,
) -> Result<Settings, String> {
    let value = checked(key, value)?;
    let value = value.as_ref().map(json_text);
    edit_file(path, file, |text| {
        jsonc::set_nested(text, block, key, value.as_deref())
    })
}

/// `value` as `key` takes it.
fn checked(key: &str, value: Option<&Value>) -> Result<Option<Value>, String> {
    let spec = spec(key).ok_or_else(|| format!("No setting \"{key}\""))?;
    value
        .map(|value| spec.kind.check(value))
        .transpose()
        .map_err(|kind| format!("\"{key}\" takes {kind}"))
}

/// The last block of `text` that holds `key` for language `id`.
pub fn language_block(text: &str, id: &str, key: &str) -> Option<String> {
    let map = to_map(text, File::User).ok()?;
    map.iter()
        .rfind(|(name, value)| {
            language_ids(name).is_some_and(|ids| ids.iter().any(|i| i == id))
                && value.get(key).is_some()
        })
        .map(|(name, _)| name.clone())
}

/// Edits `file`'s settings.json at `path` with `edit`, unless it's broken,
/// creating it (the user's from the template). Returns the file's settings.
fn edit_file(
    path: &Path,
    file: File,
    edit: impl FnOnce(&str) -> Result<String, String>,
) -> Result<Settings, String> {
    let label = file.label();
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("Cannot read {label}: {err}")),
    };
    // Never overwrite a broken file.
    to_map(&text, file).map_err(|err| format!("{err} (mend it to change settings)"))?;
    let text = match (strip_jsonc(&text).trim().is_empty(), file) {
        (false, _) => text,
        (true, File::User) => template(),
        (true, File::Workspace) => "{\n}\n".into(),
    };
    let edited = edit(&text)?;
    let settings = from_map(&to_map(&edited, file)?, file);
    paths::write_atomically(path, edited.as_bytes())
        .map_err(|err| format!("Cannot write {label}: {err}"))?;
    Ok(settings)
}

/// The 0-based line where the top-level `key` is set in `text` (the last,
/// which applies), not in comments or a language's block.
pub fn line_of(text: &str, key: &str) -> Option<usize> {
    let start = jsonc::member_start(text, key)?;
    Some(text[..start].matches('\n').count())
}

/// Lists with spaces: `[80, 100]`.
fn json_text(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(json_text).collect();
            format!("[{}]", items.join(", "))
        }
        value => value.to_string(),
    }
}

/// Which settings.json.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    /// The user's, in the config folder.
    User,
    /// The workspace's `.vscode/settings.json`.
    Workspace,
}

impl File {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "settings.json",
            Self::Workspace => ".vscode/settings.json",
        }
    }

    /// What becomes of a wrong value.
    fn instead(self) -> &'static str {
        match self {
            Self::User => "the default is used",
            Self::Workspace => "it is left out",
        }
    }
}

/// Parses the user's settings; unknown keys are listed, wrong values keep
/// their defaults and are listed. Errors name the line.
#[cfg(test)]
pub fn parse(text: &str) -> Result<Settings, String> {
    Ok(from_map(&to_map(text, File::User)?, File::User))
}

/// The members of `text`, `file`'s.
fn to_map(text: &str, file: File) -> Result<serde_json::Map<String, Value>, String> {
    let json = strip_jsonc(text);
    if json.trim().is_empty() {
        return Ok(serde_json::Map::new());
    }
    let label = file.label();
    let value: Value = serde_json::from_str(&json)
        .map_err(|err| format!("{label}, line {}: {err}", err.line()))?;
    match value {
        Value::Object(map) => Ok(map),
        _ => Err(format!("{label}: not an object")),
    }
}

/// Settings from `file`'s members.
fn from_map(map: &serde_json::Map<String, Value>, file: File) -> Settings {
    let mut settings = Settings::default();
    for (name, value) in map {
        if let Some(ids) = language_ids(name) {
            let values = language_settings(name, value, file, &mut settings.invalid);
            settings.languages.push((ids, values));
            continue;
        }
        // Unknown keys are listed, not used.
        let Some(spec) = spec(name) else {
            settings.unknown.push(name.clone());
            continue;
        };
        // A wrong value keeps the default, and is listed.
        match spec.kind.check(value) {
            Ok(value) => (spec.set)(&mut settings, &value),
            Err(kind) => settings.invalid.push((
                name.clone(),
                format!(
                    "{}: \"{name}\" takes {kind}; {}",
                    file.label(),
                    file.instead()
                ),
            )),
        }
    }
    settings
}

/// The user's settings, the workspace's, and the two together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layers {
    pub user: Settings,
    pub workspace: Settings,
    /// The workspace's over the user's: what applies.
    pub merged: Settings,
    /// The keys the workspace's sets.
    pub workspace_keys: Vec<String>,
}

/// Reads the user's settings.json and the workspace's over it. Lists, as
/// `files.exclude`, and language brackets join the user's; settings that
/// could run programs or skip a question apply only from the user's.
pub fn load_layers(user: Option<&Path>, workspace: Option<&Path>) -> Result<Layers, String> {
    let read = |path: Option<&Path>, file: File| match path.map(fs::read_to_string) {
        None => Ok(serde_json::Map::new()),
        Some(Ok(text)) => to_map(&text, file),
        Some(Err(err)) if err.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Map::new()),
        Some(Err(err)) => Err(format!("Cannot read {}: {err}", file.label())),
    };
    let user_map = read(user, File::User)?;
    let workspace_map = read(workspace, File::Workspace)?;
    let mut merged_map = user_map.clone();
    let mut left_out = Vec::new();
    for (key, value) in &workspace_map {
        let value = match spec(key) {
            Some(spec) if !spec.workspace_ok() => {
                let why = format!(
                    ".vscode/settings.json: \"{key}\" applies only from the user's settings.json"
                );
                left_out.push((key.clone(), why));
                continue;
            }
            Some(spec) => match spec.kind.check(value) {
                Ok(value) => value,
                // Listed by the workspace's own.
                Err(_) => continue,
            },
            None => value.clone(),
        };
        let joined = match (merged_map.get(key), &value) {
            (Some(Value::Object(mine)), Value::Object(theirs)) => {
                let mut joined = mine.clone();
                joined.extend(theirs.clone());
                Value::Object(joined)
            }
            _ => value,
        };
        merged_map.insert(key.clone(), joined);
    }
    let mut workspace = from_map(&workspace_map, File::Workspace);
    workspace.invalid.extend(left_out);
    let mut merged = from_map(&merged_map, File::User);
    // The user's wrong values, then the workspace's.
    merged
        .invalid
        .retain(|(key, _)| !workspace_map.contains_key(key));
    merged.invalid.extend(workspace.invalid.iter().cloned());
    merged.unknown = user_map.keys().cloned().collect();
    for key in workspace_map.keys() {
        if !user_map.contains_key(key) {
            merged.unknown.push(key.clone());
        }
    }
    merged
        .unknown
        .retain(|key| spec(key).is_none() && language_ids(key).is_none());
    Ok(Layers {
        user: from_map(&user_map, File::User),
        workspace,
        merged,
        workspace_keys: workspace_map.keys().cloned().collect(),
    })
}

/// `"[markdown][python]"`'s language ids.
fn language_ids(name: &str) -> Option<Vec<String>> {
    let inner = name.strip_prefix('[')?.strip_suffix(']')?;
    let ids: Vec<String> = inner.split("][").map(|id| id.trim().to_string()).collect();
    ids.iter().all(|id| !id.is_empty()).then_some(ids)
}

/// A language's settings, checked; those it can't change are left out (VS Code
/// has more), wrong ones listed in `invalid`.
fn language_settings(
    name: &str,
    value: &Value,
    file: File,
    invalid: &mut Vec<(String, String)>,
) -> serde_json::Map<String, Value> {
    let mut checked = serde_json::Map::new();
    let label = file.label();
    let Some(values) = value.as_object() else {
        let why = format!("{label}: \"{name}\" takes settings, as {{\"editor.tabSize\": 2}}");
        invalid.push((name.to_string(), why));
        return checked;
    };
    for (key, value) in values {
        let Some(spec) = spec(key).filter(|spec| spec.by_language()) else {
            continue;
        };
        match spec.kind.check(value) {
            Ok(value) => {
                checked.insert(key.clone(), value);
            }
            Err(kind) => {
                let why = format!(
                    "{label}: \"{key}\" in \"{name}\" takes {kind}; {}",
                    file.instead()
                );
                invalid.push((name.to_string(), why));
            }
        }
    }
    checked
}

/// JSONC to JSON: comments become spaces (keeping lines for errors), trailing
/// commas go.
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
                // Trailing comma: only whitespace or comments before a closing
                // bracket.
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

/// First char after whitespace and comments.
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
        assert!(settings.unknown.is_empty());
        assert_eq!(settings.tab_size, 2);
        assert_eq!(settings.rulers, [80, 100]);
        assert!(settings.trim_trailing_whitespace);
        assert!(!settings.insert_final_newline, "the default");
        assert_eq!(parse(&template()).unwrap(), Settings::default());
        assert_eq!(parse("").unwrap(), Settings::default());
    }

    #[test]
    fn every_field_has_its_setting() {
        let defaults = Settings::default();
        let mut changed = Settings::default();
        let mut keys = Vec::new();
        for spec in SPECS {
            assert!(!keys.contains(&spec.key), "{} twice", spec.key);
            keys.push(spec.key);
            let value = match spec.kind {
                Kind::Flag | Kind::Switch { .. } => {
                    spec.kind.switched(!spec.kind.is_on(&(spec.get)(&defaults)))
                }
                Kind::Number { max, .. } | Kind::Decimal { max } => Value::from(max),
                Kind::Choice(names) => Value::from(names[1]),
                Kind::Columns => serde_json::json!([7, {"column": 9}]),
                Kind::Text => Value::from("fish"),
                Kind::Servers => serde_json::json!({"gopls": false}),
                Kind::Strings => serde_json::json!(["-l", "-i"]),
                Kind::Patterns(defaults) => {
                    let mut patterns = crate::exclude::on(defaults);
                    patterns.insert("**/elsewhere".into(), Value::Bool(true));
                    Value::Object(patterns)
                }
            };
            let value = spec.kind.check(&value).unwrap();
            (spec.set)(&mut changed, &value);
            assert_eq!((spec.get)(&changed), value, "{} reads back", spec.key);
        }
        // Every field changed (new fields fail to build here).
        let Settings {
            tab_size,
            insert_spaces,
            detect_indentation,
            minimap,
            line_numbers,
            rulers,
            render_whitespace,
            cursor_blinking,
            cursor_style,
            word_wrap,
            word_wrap_column,
            auto_closing_brackets,
            auto_closing_quotes,
            sticky_scroll,
            scroll_beyond_last_line,
            smooth_scrolling,
            rainbow_indent_guides,
            cursor_surrounding_lines,
            match_brackets,
            occurrences_highlight,
            wheel_sensitivity,
            trim_trailing_whitespace,
            insert_final_newline,
            trim_final_newlines,
            eol,
            encoding,
            auto_save,
            auto_save_delay,
            blame,
            blame_template,
            format_on_save,
            confirm_sync,
            confirm_discard,
            post_commit_command,
            autofetch,
            autofetch_period,
            quick_suggestions,
            show_history_graph,
            color_theme,
            language_servers,
            shell,
            shell_args,
            scrollback,
            confirm_delete,
            confirm_drag_and_drop,
            terminal_background,
            outer_frame,
            rounded_corners,
            eject_animation,
            tape_flash,
            pause_badge,
            hyperlinks,
            link_underline,
            undercurl,
            zen_grid,
            spinners,
            toasts,
            key_hints,
            activity_bar_size,
            files_exclude,
            search_exclude,
            enable_preview,
            show_tabs,
            dim_inactive_tabs,
            startup_editor,
            editor_limit,
            editor_limit_value,
            editor_hover,
            workbench_hovers,
            editor_hover_delay,
            workbench_hover_delay,
            inlay_hints,
            color_decorators,
            reduce_motion,
            recent_folders,
            languages: _,
            invalid: _,
            unknown: _,
        } = &changed;
        assert_ne!(*tab_size, defaults.tab_size);
        assert_ne!(*insert_spaces, defaults.insert_spaces);
        assert_ne!(*detect_indentation, defaults.detect_indentation);
        assert_ne!(*minimap, defaults.minimap);
        assert_ne!(*line_numbers, defaults.line_numbers);
        assert_eq!(*rulers, [7, 9]);
        assert_ne!(*word_wrap, defaults.word_wrap);
        assert_ne!(*word_wrap_column, defaults.word_wrap_column);
        assert_ne!(*auto_closing_brackets, defaults.auto_closing_brackets);
        assert_ne!(*auto_closing_quotes, defaults.auto_closing_quotes);
        assert_ne!(*render_whitespace, defaults.render_whitespace);
        assert_ne!(*cursor_blinking, defaults.cursor_blinking);
        assert_ne!(*cursor_style, defaults.cursor_style);
        assert_ne!(*sticky_scroll, defaults.sticky_scroll);
        assert_ne!(*scroll_beyond_last_line, defaults.scroll_beyond_last_line);
        assert_ne!(*smooth_scrolling, defaults.smooth_scrolling);
        assert_ne!(*rainbow_indent_guides, defaults.rainbow_indent_guides);
        assert_ne!(*cursor_surrounding_lines, defaults.cursor_surrounding_lines);
        assert_ne!(*match_brackets, defaults.match_brackets);
        assert_ne!(*occurrences_highlight, defaults.occurrences_highlight);
        assert_ne!(*wheel_sensitivity, defaults.wheel_sensitivity);
        assert_ne!(*trim_trailing_whitespace, defaults.trim_trailing_whitespace);
        assert_ne!(*insert_final_newline, defaults.insert_final_newline);
        assert_ne!(*trim_final_newlines, defaults.trim_final_newlines);
        assert_ne!(*eol, defaults.eol);
        assert_ne!(*encoding, defaults.encoding);
        assert_ne!(*auto_save, defaults.auto_save);
        assert_ne!(*auto_save_delay, defaults.auto_save_delay);
        assert_ne!(*blame, defaults.blame);
        assert_ne!(*blame_template, defaults.blame_template);
        assert_ne!(*format_on_save, defaults.format_on_save);
        assert_ne!(*confirm_sync, defaults.confirm_sync);
        assert_ne!(*confirm_discard, defaults.confirm_discard);
        assert_ne!(*post_commit_command, defaults.post_commit_command);
        assert_ne!(*autofetch, defaults.autofetch);
        assert_ne!(*autofetch_period, defaults.autofetch_period);
        assert_ne!(*quick_suggestions, defaults.quick_suggestions);
        assert_ne!(*show_history_graph, defaults.show_history_graph);
        assert_ne!(*editor_hover, defaults.editor_hover);
        assert_ne!(*workbench_hovers, defaults.workbench_hovers);
        assert_ne!(*editor_hover_delay, defaults.editor_hover_delay);
        assert_ne!(*workbench_hover_delay, defaults.workbench_hover_delay);
        assert_ne!(*inlay_hints, defaults.inlay_hints);
        assert_ne!(*color_decorators, defaults.color_decorators);
        assert_ne!(*reduce_motion, defaults.reduce_motion);
        assert_ne!(*recent_folders, defaults.recent_folders);
        assert_ne!(*color_theme, defaults.color_theme);
        assert_ne!(*language_servers, defaults.language_servers);
        assert_ne!(*shell, defaults.shell);
        assert_ne!(*shell_args, defaults.shell_args);
        assert_ne!(*scrollback, defaults.scrollback);
        assert_ne!(*confirm_delete, defaults.confirm_delete);
        assert_ne!(*confirm_drag_and_drop, defaults.confirm_drag_and_drop);
        assert_ne!(*terminal_background, defaults.terminal_background);
        assert_ne!(*outer_frame, defaults.outer_frame);
        assert_ne!(*rounded_corners, defaults.rounded_corners);
        assert_ne!(*eject_animation, defaults.eject_animation);
        assert_ne!(*tape_flash, defaults.tape_flash);
        assert_ne!(*pause_badge, defaults.pause_badge);
        assert_ne!(*hyperlinks, defaults.hyperlinks);
        assert_ne!(*link_underline, defaults.link_underline);
        assert_ne!(*undercurl, defaults.undercurl);
        assert_ne!(*zen_grid, defaults.zen_grid);
        assert_ne!(*spinners, defaults.spinners);
        assert_ne!(*toasts, defaults.toasts);
        assert_ne!(*key_hints, defaults.key_hints);
        assert_ne!(*activity_bar_size, defaults.activity_bar_size);
        assert_ne!(*files_exclude, defaults.files_exclude);
        assert_ne!(*search_exclude, defaults.search_exclude);
        assert_ne!(*enable_preview, defaults.enable_preview);
        assert_ne!(*show_tabs, defaults.show_tabs);
        assert_ne!(*dim_inactive_tabs, defaults.dim_inactive_tabs);
        assert_ne!(*startup_editor, defaults.startup_editor);
        assert_ne!(*editor_limit, defaults.editor_limit);
        assert_ne!(*editor_limit_value, defaults.editor_limit_value);
        // And settings.json fills them the same.
        let json: serde_json::Map<String, Value> = SPECS
            .iter()
            .map(|spec| (spec.key.to_string(), (spec.get)(&changed)))
            .collect();
        assert_eq!(parse(&Value::Object(json).to_string()).unwrap(), changed);
    }

    #[test]
    fn the_template_lists_every_setting() {
        let template = template();
        for spec in SPECS {
            assert!(
                template.contains(&format!("// \"{}\": ", spec.key)),
                "{}",
                spec.key
            );
        }
        assert!(template.contains(r#"// "editor.rulers": [80, 100],"#));
        assert!(template.contains(r#"// "files.eol": "auto", // or "\n", "\r\n""#));
        assert!(template.contains(
            r#"// "files.autoSave": "off", // or "afterDelay", "onFocusChange", "onWindowChange""#
        ));
    }

    #[test]
    fn writes_one_setting_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("vcrust-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        // No file: template with the line uncommented.
        let settings = write(&path, File::User, "editor.tabSize", Some(&Value::from(2))).unwrap();
        assert_eq!(settings.tab_size, 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\n    \"editor.tabSize\": 2,\n"), "{text}");
        assert!(text.contains("// Tab Size: "), "the description kept");
        assert_eq!(parse(&text).unwrap(), settings);

        let settings = write(
            &path,
            File::User,
            "editor.rulers",
            Some(&serde_json::json!([80, {"column": 100}])),
        );
        assert_eq!(settings.unwrap().rulers, [80, 100]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"editor.rulers\": [80, 100],"), "{text}");

        // Reset: the line goes, the rest stays.
        let settings = write(&path, File::User, "editor.tabSize", None).unwrap();
        assert_eq!(settings.tab_size, Settings::default().tab_size);
        assert_eq!(settings.rulers, [80, 100]);
        let after = fs::read_to_string(&path).unwrap();
        assert!(!after.contains("\"editor.tabSize\": 2"), "{after}");
        assert_eq!(after.lines().count() + 1, text.lines().count());

        // Invalid values and broken files are refused.
        let err = write(&path, File::User, "editor.tabSize", Some(&Value::from(0))).unwrap_err();
        assert!(err.contains("1 to 16"), "{err}");
        assert!(write(&path, File::User, "no.such", Some(&Value::from(1))).is_err());
        fs::write(&path, "{ \"editor.tabSize\": }").unwrap();
        let err = write(
            &path,
            File::User,
            "editor.minimap.enabled",
            Some(&Value::from(false)),
        );
        assert!(err.unwrap_err().contains("mend it"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{ \"editor.tabSize\": }"
        );

        // Comments only: same as none.
        fs::write(&path, "// nothing yet\n").unwrap();
        write(
            &path,
            File::User,
            "editor.minimap.enabled",
            Some(&Value::from(false)),
        )
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"editor.minimap.enabled\": false,"),
            "{text}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn languages_have_their_own_editor_and_file_settings() {
        let text = r#"{
            "editor.wordWrap": "off",
            "[markdown][plaintext]": {"editor.wordWrap": "on", "files.trimTrailingWhitespace": true},
            "[makefile]": {"editor.insertSpaces": false, "workbench.colorTheme": "Nord", "x.y": 1},
        }"#;
        let settings = Arc::new(parse(text).unwrap());
        assert_eq!(settings.word_wrap, "off");
        let markdown = settings.for_language("markdown");
        assert_eq!(markdown.word_wrap, "on");
        assert!(markdown.trim_trailing_whitespace);
        assert_eq!(settings.for_language("plaintext").word_wrap, "on");
        let rust = settings.for_language("rust");
        assert!(Arc::ptr_eq(&rust, &settings), "untouched: the same");
        let makefile = settings.for_language("makefile");
        assert_eq!(
            makefile.color_theme, settings.color_theme,
            "the workbench's aren't by language"
        );
        let err = problem(r#"{"[go]": {"editor.tabSize": 0}}"#);
        assert!(err.contains(r#""editor.tabSize" in "[go]""#), "{err}");
        assert!(problem(r#"{"[go]": 4}"#).contains("takes settings"));
    }

    /// The syntax error, or why the values are wrong.
    fn problem(text: &str) -> String {
        match parse(text) {
            Err(err) => err,
            Ok(settings) => {
                let why: Vec<String> = settings.invalid.into_iter().map(|(_, why)| why).collect();
                why.join("\n")
            }
        }
    }

    #[test]
    fn the_workspace_s_settings_go_over_the_user_s() {
        let dir = std::env::temp_dir().join(format!("vcrust-layers-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (user, workspace) = (dir.join("user.json"), dir.join("workspace.json"));
        fs::write(
            &user,
            r#"{"editor.tabSize": 2, "editor.rulers": [80], "files.exclude": {"a": true},
                "editor.fontSize": 12}"#,
        )
        .unwrap();
        fs::write(
            &workspace,
            r#"{"editor.tabSize": 8, "files.exclude": {"b": true}, "git.postCommitCommand": "push",
                "editor.fontSize": 3, "editor.wordWrap": 1}"#,
        )
        .unwrap();
        let layers = load_layers(Some(&user), Some(&workspace)).unwrap();
        let merged = &layers.merged;
        assert_eq!(merged.tab_size, 8);
        assert_eq!(merged.rulers, [80]);
        let exclude = &merged.files_exclude;
        assert!(
            exclude.contains_key("a") && exclude.contains_key("b"),
            "{exclude:?}"
        );
        assert_eq!(merged.post_commit_command, "none", "user's only");
        assert_eq!(merged.unknown, ["editor.fontSize"]);
        let why: Vec<&str> = merged.invalid.iter().map(|(_, why)| why.as_str()).collect();
        assert_eq!(why.len(), 2, "{why:?}");
        assert!(
            why.iter()
                .all(|why| why.starts_with(".vscode/settings.json:"))
        );
        assert_eq!(layers.user.tab_size, 2);
        assert_eq!(layers.workspace.tab_size, 8);
        assert!(
            layers
                .workspace_keys
                .contains(&"editor.tabSize".to_string())
        );
        assert!(
            load_layers(Some(&user), None)
                .unwrap()
                .workspace_keys
                .is_empty()
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_the_line_of_a_key() {
        let text = "{\n  // \"a.b\": 1,\n  \"x\": \"a.b\",\n  \"[go]\": {\n    \"a.b\": 3\n  },\n  \"a.b\" : 2\n}";
        assert_eq!(line_of(text, "a.b"), Some(6));
        assert_eq!(line_of(text, "none"), None);
    }

    #[test]
    fn says_what_is_wrong() {
        let settings =
            parse("{\n  \"editor.tabSize\": 0, \"editor.insertSpaces\": true\n}").unwrap();
        assert_eq!(settings.tab_size, 4, "the default");
        assert!(settings.insert_spaces, "the rest read");
        assert_eq!(settings.invalid[0].0, "editor.tabSize");
        let err = problem("{\n  \"editor.tabSize\": 0\n}");
        assert!(err.contains("1 to 16"), "{err}");
        let err = parse("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap_err();
        assert!(err.contains("line 3"), "{err}");
        let err = problem(r#"{"terminal.integrated.shellArgs.linux": [1]}"#);
        assert!(!err.is_empty() || cfg!(not(target_os = "linux")));
        let err = problem(r#"{"files.autoSave": 1}"#);
        assert!(
            err.contains(r#""off", "afterDelay", "onFocusChange", "onWindowChange""#),
            "{err}"
        );
        let settings = parse(r#"{"editor.mouseWheelScrollSensitivity": 0.5}"#).unwrap();
        assert_eq!(settings.wheel_sensitivity, 50);
        let err = problem(r#"{"editor.mouseWheelScrollSensitivity": 0}"#);
        assert!(err.contains("over 0"), "{err}");
        let err = problem(r#"{"vcrust.languageServers": {"x": {"args": "-l"}}}"#);
        assert!(err.contains("servers by name"), "{err}");
        let settings = parse(r#"{"editor.fontSize": 14, "[go]": {}}"#).unwrap();
        assert_eq!(settings.unknown, ["editor.fontSize"]);
        // Older true and false, for choices with off.
        let settings = parse(r#"{"editor.occurrencesHighlight": false}"#).unwrap();
        assert_eq!(settings.occurrences_highlight, "off");
        let settings = parse(r#"{"editor.occurrencesHighlight": true}"#).unwrap();
        assert_eq!(settings.occurrences_highlight, "singleFile");
        // Unknown choices are kept and mean the first.
        let settings = parse(r#"{"files.autoSave": "later"}"#).unwrap();
        assert_eq!(settings.auto_save, "later");
    }
}
