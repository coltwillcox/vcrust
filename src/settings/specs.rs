//! The registry of settings: each one's key, group, title, description,
//! kind of value and [`Settings`] field, in Settings editor order.

use serde_json::Value;

use super::Settings;
use crate::theme;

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
            // VS Code's "configuredByTheme" (semantic highlighting): every
            // theme here takes part, so on.
            Self::Flag => value
                .as_bool()
                .or((value == "configuredByTheme").then_some(true))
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
        description: "By name, false turns a server off (rust-analyzer, gopls, Blood, clangd, Pyright, TypeScript) and an object sets its command, args, env, languages ({\"Lua\": \"lua\"}, or {\".zig\": \"zig\"} by extension) and initializationOptions; a new name adds a server.",
        kind: Kind::Servers,
        get: |s| Value::Object(s.language_servers.clone()),
        set: |s, v| s.language_servers = v.as_object().cloned().unwrap_or_default(),
    },
    Spec {
        key: "vcrust.debugAdapters",
        group: Group::TextEditor,
        title: "Debug Adapters",
        description: "By name, false turns an adapter off (gdb, lldb-dap, CodeLLDB; the first found is used) and an object sets its command, args (\"{port}\" for one that listens on a port) and env, with linux, osx or windows objects for one platform; a new name adds one.",
        kind: Kind::Servers,
        get: |s| Value::Object(s.debug_adapters.clone()),
        set: |s, v| s.debug_adapters = v.as_object().cloned().unwrap_or_default(),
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
        key: "vcrust.minimapStyle",
        group: Group::TextEditor,
        title: "Minimap Style",
        description: "How the minimap draws the text: blocks, two lines a cell shaded by how full they are; or dots (braille), a row of dots a line, finer and lighter.",
        kind: Kind::Choice(&["blocks", "dots"]),
        get: |s| Value::from(s.minimap_style.clone()),
        set: |s, v| s.minimap_style = v.as_str().unwrap_or("blocks").to_string(),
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
        key: "editor.semanticHighlighting.enabled",
        group: Group::TextEditor,
        title: "Semantic Highlighting",
        description: "The language server's colors over the grammar's, from what it knows of the code: mutable variables underlined, macros, traits, lifetimes, constants, and unsafe code in the error color. Off by default; VS Code's \"configuredByTheme\" is on: every theme takes part.",
        kind: Kind::Flag,
        get: |s| Value::from(s.semantic_highlighting),
        set: |s, v| s.semantic_highlighting = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "editor.codeLens",
        group: Group::TextEditor,
        title: "Code Lens",
        description: "The language server's actions on a row above a line, as rust-analyzer's ▶ Run over main and tests, or a trait's implementations; a click runs one.",
        kind: Kind::Flag,
        get: |s| Value::from(s.code_lens),
        set: |s, v| s.code_lens = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.todoHighlights",
        group: Group::TextEditor,
        title: "TODO Highlights",
        description: "TODO, FIXME, HACK and XXX in comments in the accent color, marked in the minimap and the scrollbar, and listed in the Problems view (as information, source todo) for the whole workspace.",
        kind: Kind::Flag,
        get: |s| Value::from(s.todo_highlights),
        set: |s, v| s.todo_highlights = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.prepareBackgroundTabs",
        group: Group::TextEditor,
        title: "Prepare Background Tabs",
        description: "Open tabs not shown are made ready while the editor is idle, as if shown before: highlighted as far as they would show (where each was left, a session's deep in a big file too), their git markers and merge conflicts found, and the language server asked for their folding, hints, semantic tokens, code lenses, colors and symbols. One tab at a time, never ahead of the text shown; a click shows one complete in its first frame.",
        kind: Kind::Flag,
        get: |s| Value::from(s.prepare_background_tabs),
        set: |s, v| s.prepare_background_tabs = v.as_bool().unwrap_or(true),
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
        key: "editor.scrollbar.vertical",
        group: Group::TextEditor,
        title: "Vertical Scrollbar",
        description: "The scrollbar at the right of editors, diffs and previews: auto shows its thumb when there is more to scroll, visible its track too, hidden none (the text takes its column).",
        kind: Kind::Choice(&["auto", "visible", "hidden"]),
        get: |s| Value::from(s.scrollbar_vertical.clone()),
        set: |s, v| s.scrollbar_vertical = v.as_str().unwrap_or("auto").to_string(),
    },
    Spec {
        key: "editor.scrollbar.horizontal",
        group: Group::TextEditor,
        title: "Horizontal Scrollbar",
        description: "The scrollbar under the editor's text, when word wrap is off: auto shows its thumb when a line shown is wider than the editor, visible its track too, hidden none (the text takes its row).",
        kind: Kind::Choice(&["auto", "visible", "hidden"]),
        get: |s| Value::from(s.scrollbar_horizontal.clone()),
        set: |s, v| s.scrollbar_horizontal = v.as_str().unwrap_or("auto").to_string(),
    },
    Spec {
        key: "vcrust.scrollbarStyle",
        group: Group::TextEditor,
        title: "Scrollbar Style",
        description: "What scrollbars are drawn with, thumb over track: line ┃ ━ on │ ─, block ▐ ▄, thin │ ─ on ╎ ╌, full █ on ░, shade ▓ on ░, dots ● on ·.",
        kind: Kind::Choice(&["line", "block", "thin", "full", "shade", "dots"]),
        get: |s| Value::from(s.scrollbar_style.clone()),
        set: |s, v| s.scrollbar_style = v.as_str().unwrap_or("line").to_string(),
    },
    Spec {
        key: "vcrust.scrollbarCharacters",
        group: Group::TextEditor,
        title: "Scrollbar Characters",
        description: "Your own scrollbar characters, over the style: thumb and track (as \"█░\"), then the horizontal bar's thumb and track if they differ (as \"▐▕▄▁\"); one cell wide each. Empty for the style's.",
        kind: Kind::Text,
        get: |s| Value::from(s.scrollbar_characters.clone()),
        set: |s, v| s.scrollbar_characters = v.as_str().unwrap_or_default().to_string(),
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
        key: "editor.renderLineHighlight",
        group: Group::TextEditor,
        title: "Render Line Highlight",
        description: "Marks the cursor's line: across the text (line), its number in the gutter (gutter), both (all), or not at all (none). Every cursor's line is marked.",
        kind: Kind::Choice(&["line", "none", "gutter", "all"]),
        get: |s| Value::from(s.render_line_highlight.clone()),
        set: |s, v| s.render_line_highlight = v.as_str().unwrap_or("line").to_string(),
    },
    Spec {
        key: "editor.renderLineHighlightOnlyWhenFocus",
        group: Group::TextEditor,
        title: "Render Line Highlight Only When Focus",
        description: "Marks the cursor's line, and its column, only in the focused editor group.",
        kind: Kind::Flag,
        get: |s| Value::from(s.line_highlight_only_when_focus),
        set: |s, v| s.line_highlight_only_when_focus = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "vcrust.lineHighlightStyle",
        group: Group::TextEditor,
        title: "Line Highlight Style",
        description: "How the cursor's line is marked across the text: a gradient underline, or a faint background tint.",
        kind: Kind::Choice(&["underline", "background"]),
        get: |s| Value::from(s.line_highlight_style.clone()),
        set: |s, v| s.line_highlight_style = v.as_str().unwrap_or("underline").to_string(),
    },
    Spec {
        key: "vcrust.columnHighlight",
        group: Group::TextEditor,
        title: "Column Highlight",
        description: "Tints the cursor's column from top to bottom, as Vim's cursorcolumn: with a background line highlight, a crosshair. The first cursor's only.",
        kind: Kind::Flag,
        get: |s| Value::from(s.column_highlight),
        set: |s, v| s.column_highlight = v.as_bool().unwrap_or(false),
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
        key: "vcrust.tabBorder",
        group: Group::Workbench,
        title: "Tab Border",
        description: "A line under the tabs, joined to the lines between them and open under the active tab, as a folder's front tab. Off, the tab bar is one row.",
        kind: Kind::Flag,
        get: |s| Value::from(s.tab_border),
        set: |s, v| s.tab_border = v.as_bool().unwrap_or(true),
    },
    Spec {
        key: "vcrust.activeTabGradient",
        group: Group::Workbench,
        title: "Active Tab Gradient",
        description: "The active tab is underlined with the gradient of the sidebar's selected row.",
        kind: Kind::Flag,
        get: |s| Value::from(s.active_tab_gradient),
        set: |s, v| s.active_tab_gradient = v.as_bool().unwrap_or(false),
    },
    Spec {
        key: "vcrust.dimUnfocusedGroups",
        group: Group::Workbench,
        title: "Dim Unfocused Groups",
        description: "With the editor split, the text of the groups other than the focused one is drawn a little darker, so the focused one stands out.",
        kind: Kind::Flag,
        get: |s| Value::from(s.dim_unfocused_groups),
        set: |s, v| s.dim_unfocused_groups = v.as_bool().unwrap_or(false),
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
        key: "window.confirmBeforeClose",
        group: Group::Workbench,
        title: "Confirm Before Close",
        description: "Quitting asks first though everything is saved, naming a debug session and terminals still running: never, only when quitting by a key, or always. Unsaved changes are always asked about.",
        kind: Kind::Choice(&["never", "keyboardOnly", "always"]),
        get: |s| Value::from(s.confirm_before_close.clone()),
        set: |s, v| s.confirm_before_close = v.as_str().unwrap_or("never").to_string(),
    },
    Spec {
        key: "vcrust.windowTitle",
        group: Group::Workbench,
        title: "Window Title",
        description: "The title, ▶ VCRUST and the file, folder and app's names, on the outer frame's top edge (a row of its own without the frame). Off, the edge is a plain line; unframed, the row goes to the rest.",
        kind: Kind::Flag,
        get: |s| Value::from(s.window_title),
        set: |s, v| s.window_title = v.as_bool().unwrap_or(true),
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
        key: "vcrust.dropShadows",
        group: Group::Workbench,
        title: "Drop Shadows",
        description: "Popups cast a shadow: the cells right of and below completion lists, signature help, hovers, menus, the palette, prompts, the find widget and About are darkened, their text kept, so they float over the editor.",
        kind: Kind::Flag,
        get: |s| Value::from(s.drop_shadows),
        set: |s, v| s.drop_shadows = v.as_bool().unwrap_or(false),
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
        key: "vcrust.activeIconBorder",
        group: Group::Workbench,
        title: "Active Icon Border",
        description: "The box round the open view's icon in the activity bar (and the gear's, its menu open): gradient, the theme's border gradient from left to right (Synthwave #743ad5, #f222ff, #743ad5, as its VS Code CSS); badge, the badge gradient clockwise; plain, the border color; accent, the accent color; none, no box.",
        kind: Kind::Choice(&["gradient", "badge", "plain", "accent", "none"]),
        get: |s| Value::from(s.active_icon_border.clone()),
        set: |s, v| s.active_icon_border = v.as_str().unwrap_or("gradient").to_string(),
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
        key: "vcrust.popupPosition",
        group: Group::Workbench,
        title: "Popup Position",
        description: "Where Quick Open, the command palette, pickers and prompts open over the editors: top (as VS Code), center or bottom. Placed by their full height, so the line typed in stays put as the list narrows.",
        kind: Kind::Choice(&["top", "center", "bottom"]),
        get: |s| Value::from(s.popup_position.clone()),
        set: |s, v| s.popup_position = v.as_str().unwrap_or("top").to_string(),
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
        description: "Who last changed the current line, when, and the commit's summary: after the line, or in the status bar (Blame Position).",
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
        key: "vcrust.blamePosition",
        group: Group::Git,
        title: "Blame Position",
        description: "Where Inline Blame shows: `line`, after the cursor line, or `statusBar`, on the left of the status bar (a click opens the commit, as on the line).",
        kind: Kind::Choice(&["line", "statusBar"]),
        get: |s| Value::from(s.blame_position.clone()),
        set: |s, v| s.blame_position = v.as_str().unwrap_or("line").to_string(),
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
                | "window.confirmBeforeClose"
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
