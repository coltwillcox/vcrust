//! The settings file: `settings.json` in the platform's config directory,
//! with VS Code's names where they apply. JSON with comments and trailing
//! commas, as VS Code reads it. Saved, it applies at once.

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
    /// `editor.tabSize`: a tab's width, and an indentation level in spaces.
    pub tab_size: usize,
    /// `editor.insertSpaces`: Tab and indentation as spaces.
    pub insert_spaces: bool,
    /// `editor.detectIndentation`: a file indented with tabs or spaces
    /// keeps to that, whatever `insertSpaces` says.
    pub detect_indentation: bool,
    /// `editor.minimap.enabled`.
    pub minimap: bool,
    /// `editor.lineNumbers`: `on`, `off` or `relative` (to the cursor's
    /// line, which keeps its own number).
    pub line_numbers: String,
    /// `editor.rulers`: columns to draw a line at.
    pub rulers: Vec<usize>,
    /// `editor.renderWhitespace`: where spaces and tabs show as `·` and
    /// `→`: `none`, `selection`, `boundary`, `trailing` or `all`.
    pub render_whitespace: String,
    /// `editor.cursorBlinking`: `blink`, `smooth`, `phase`, `expand` or
    /// `solid`; a terminal's cursor only blinks or not.
    pub cursor_blinking: String,
    /// `editor.wordWrap` (`on` or `off`): long lines go on in the rows
    /// below, at the view's edge.
    pub word_wrap: bool,
    /// `editor.stickyScroll.enabled`: the first lines of the blocks the
    /// top of the view is in stay at the top.
    pub sticky_scroll: bool,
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
    /// `scm.showHistoryGraph`: the Source Control view's Graph, under the
    /// changes.
    pub show_history_graph: bool,
    /// `workbench.colorTheme`: a theme's name (one not known means the
    /// first).
    pub color_theme: String,
    /// `files.exclude`: glob patterns left out of the explorer, Quick Open
    /// and search, each `true` (in force) or not; VS Code's defaults with
    /// settings.json's over them.
    pub files_exclude: serde_json::Map<String, Value>,
    /// `workbench.editor.enablePreview`: files opened from the explorer
    /// and search show in a preview tab (in italics), which the next one
    /// takes, until it is kept. Off by default, unlike VS Code.
    pub enable_preview: bool,
    /// `vcrust.terminalBackground`: the terminal's own background shows
    /// where the theme's would (VCRust's own setting).
    pub terminal_background: bool,
    /// `vcrust.outerFrame`: a line around the whole screen, as fm84's
    /// (VCRust's own setting).
    pub outer_frame: bool,
    /// `editor.hover.enabled` (`on` or `off`): the text's hover, its
    /// problems and the language server's docs (Ctrl+K Ctrl+I shows it
    /// anyway).
    pub editor_hover: bool,
    /// `vcrust.workbenchHovers`: every other hover: the buttons' tooltips,
    /// the status bar's, the rows', the tabs', the commits'... (VCRust's
    /// own setting).
    pub workbench_hovers: bool,
    /// `editor.hover.delay`: how long the mouse rests on the text before
    /// its hover shows, in milliseconds.
    pub editor_hover_delay: u64,
    /// `workbench.hover.delay`: the same for every other hover.
    pub workbench_hover_delay: u64,
    /// `editor.inlayHints.enabled` (`on` or `off`): the language server's
    /// type and parameter hints between the text.
    pub inlay_hints: bool,
    /// `workbench.reduceMotion` (`auto`, `on` or `off`): `on` keeps the
    /// welcome page's cassette still (a terminal cannot tell the system's
    /// wish: `auto` moves).
    pub reduce_motion: String,
    /// `vcrust.recentFolders`: how many recent folders the welcome page's
    /// shelf shows (0: no shelf; VCRust's own setting).
    pub recent_folders: u64,
}

impl Default for Settings {
    /// VCRust's own: tabs, as the user's VS Code has them.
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
            word_wrap: false,
            sticky_scroll: true,
            trim_trailing_whitespace: false,
            insert_final_newline: false,
            auto_save: "off".into(),
            blame: true,
            format_on_save: false,
            confirm_sync: true,
            quick_suggestions: true,
            show_history_graph: true,
            color_theme: theme::NAMES[0].into(),
            terminal_background: false,
            outer_frame: true,
            files_exclude: crate::exclude::defaults(),
            enable_preview: false,
            editor_hover: true,
            workbench_hovers: true,
            editor_hover_delay: 500,
            inlay_hints: true,
            reduce_motion: "auto".into(),
            recent_folders: 5,
            workbench_hover_delay: 500,
        }
    }
}

/// The groups of settings, as VS Code's Settings editor shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    TextEditor,
    Workbench,
    Files,
    SourceControl,
    Git,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::TextEditor => "Text Editor",
            Self::Workbench => "Workbench",
            Self::Files => "Files",
            Self::SourceControl => "Source Control",
            Self::Git => "Git",
        }
    }
}

/// What a setting takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `true` or `false`.
    Flag,
    /// On or off, as VS Code writes it in words: `"on"` or `"off"`.
    /// Shown and changed as a flag; another word (VS Code's own, such as
    /// `bounded`) is kept, and means off.
    Switch { off: &'static str, on: &'static str },
    /// A whole number from `min` to `max`.
    Number { min: u64, max: u64 },
    /// A name, one of these as offered; others are kept (VS Code's own,
    /// such as `afterDelay`, are no error) and mean the first.
    Choice(&'static [&'static str]),
    /// Columns: a list of numbers, or of VS Code's `{"column": 80, ...}`.
    Columns,
    /// Glob patterns, each on or off: `{"**/.git": true}`.
    Patterns,
}

impl Kind {
    /// Whether a flag or a switch's `value` is on.
    pub fn is_on(self, value: &Value) -> bool {
        match self {
            Self::Switch { on, .. } => value.as_str() == Some(on),
            _ => value.as_bool().unwrap_or_default(),
        }
    }

    /// A flag or a switch's value, on or off.
    pub fn switched(self, value: bool) -> Value {
        match self {
            Self::Switch { off, on } => Value::from(if value { on } else { off }),
            _ => Value::Bool(value),
        }
    }

    /// `value` as the setting keeps it (columns as plain numbers), or
    /// what it should have been.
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
            Self::Switch { off, on } => value
                .as_str()
                .map(Value::from)
                .ok_or_else(|| format!("\"{on}\" or \"{off}\"")),
            Self::Choice(names) => value.as_str().map(Value::from).ok_or_else(|| {
                let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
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
            Self::Patterns => value
                .as_object()
                .map(|patterns| Value::Object(patterns.clone()))
                .ok_or_else(|| "patterns, as {\"**/.git\": true}".into()),
        }
    }
}

/// A setting: its name in settings.json, how the Settings editor shows
/// it, what it takes, and the field of [`Settings`] it fills.
pub struct Spec {
    pub key: &'static str,
    pub group: Group,
    /// As VS Code's Settings editor titles it.
    pub title: &'static str,
    pub description: &'static str,
    pub kind: Kind,
    /// The setting's value in `settings`, as settings.json writes it.
    pub get: fn(&Settings) -> Value,
    /// Puts a value [`Kind::check`] took into `settings`.
    set: fn(&mut Settings, &Value),
}

/// Every setting VCRust reads, in the order the Settings editor and the
/// template list them.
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
        key: "editor.wordWrap",
        group: Group::TextEditor,
        title: "Word Wrap",
        description: "Lines longer than the editor is wide go on in the rows below, from their indentation (Alt+Z).",
        kind: Kind::Switch {
            off: "off",
            on: "on",
        },
        get: |s| Value::from(if s.word_wrap { "on" } else { "off" }),
        set: |s, v| s.word_wrap = v.as_str() == Some("on"),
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
        key: "workbench.reduceMotion",
        group: Group::Workbench,
        title: "Reduce Motion",
        description: "On: the welcome page's cassette stays still. Auto moves, as a terminal cannot tell what the system asks.",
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
        key: "files.autoSave",
        group: Group::Files,
        title: "Auto Save",
        description: "Saves by itself: the file being edited when the editor loses focus, or every file when the window does.",
        kind: Kind::Choice(&["off", "onFocusChange", "onWindowChange"]),
        get: |s| Value::from(s.auto_save.clone()),
        set: |s, v| s.auto_save = v.as_str().unwrap_or("off").to_string(),
    },
    Spec {
        key: "files.exclude",
        group: Group::Files,
        title: "Exclude",
        description: "Glob patterns of files and folders the explorer, Quick Open and search leave out, from the workspace's folder (**/ for any folder).",
        kind: Kind::Patterns,
        get: |s| Value::Object(s.files_exclude.clone()),
        set: |s, v| {
            // Over VS Code's defaults, as VS Code merges them: `false`
            // takes one out.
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
        key: "git.confirmSync",
        group: Group::Git,
        title: "Confirm Sync",
        description: "The sync item asks before it pulls and pushes.",
        kind: Kind::Flag,
        get: |s| Value::from(s.confirm_sync),
        set: |s, v| s.confirm_sync = v.as_bool().unwrap_or_default(),
    },
];

/// The setting named `key`.
pub fn spec(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.key == key)
}

/// The file written by `Preferences: Open User Settings (JSON)` when there
/// is none: every setting, at its default, commented out under its title
/// and what it does, by group.
pub fn template() -> String {
    let defaults = Settings::default();
    let mut text =
        String::from("// VCRust settings, with VS Code's names. Saved, they apply at once.\n{");
    let mut group = None;
    for spec in SPECS {
        if group != Some(spec.group) {
            group = Some(spec.group);
            text.push_str(&format!("\n    // ── {} ──\n", spec.group.title()));
        }
        text.push_str(&format!("\n    // {}: {}\n", spec.title, spec.description));
        let value = match (spec.kind, (spec.get)(&defaults)) {
            // An empty list says nothing: an example says more.
            (Kind::Columns, Value::Array(columns)) if columns.is_empty() => "[80, 100]".into(),
            (_, value) => value.to_string(),
        };
        text.push_str(&format!("    // \"{}\": {value},", spec.key));
        match spec.kind {
            Kind::Choice(names) => {
                let others: Vec<String> = names[1..].iter().map(|n| format!("\"{n}\"")).collect();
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

/// The settings in force.
#[cfg(not(test))]
pub fn current() -> Arc<Settings> {
    CURRENT.read().map(|s| Arc::clone(&s)).unwrap_or_default()
}

/// Puts settings in force.
#[cfg(not(test))]
pub fn apply(settings: Settings) {
    text::set_tab_size(settings.tab_size);
    theme::set(theme::find(&settings.color_theme).unwrap_or(0));
    if let Ok(mut current) = CURRENT.write() {
        *current = Arc::new(settings);
    }
}

// Tests run side by side, each on a thread of its own: settings one puts
// in force are its own (the tab size stays everyone's: left alone).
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

/// Reads the settings file: the defaults without one; an error names the
/// line the JSON breaks on.
pub fn load(path: Option<&Path>) -> Result<Settings, String> {
    let Some(path) = path else {
        return Ok(Settings::default());
    };
    match fs::read_to_string(path) {
        Ok(text) => parse(&text),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(err) => Err(format!("Cannot read settings.json: {err}")),
    }
}

/// Sets `key` in settings.json to `value`, or takes it out (back to its
/// default) with `None`, as VS Code's Settings editor does: the rest of
/// the file, comments and all, stays as it is; without a file, it is made
/// from the template. The settings the file now holds.
pub fn write(path: &Path, key: &str, value: Option<&Value>) -> Result<Settings, String> {
    let spec = spec(key).ok_or_else(|| format!("No setting \"{key}\""))?;
    let value = value
        .map(|value| spec.kind.check(value))
        .transpose()
        .map_err(|kind| format!("\"{key}\" takes {kind}"))?;
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(err) => return Err(format!("Cannot read settings.json: {err}")),
    };
    // A file in error is the user's to mend: it is not written over.
    parse(&text).map_err(|err| format!("{err} (mend it to change settings)"))?;
    let text = if strip_jsonc(&text).trim().is_empty() {
        template()
    } else {
        text
    };
    let edited = jsonc::set_member(&text, key, value.as_ref().map(json_text).as_deref())?;
    let settings = parse(&edited)?;
    paths::write_atomically(path, edited.as_bytes())
        .map_err(|err| format!("Cannot write settings.json: {err}"))?;
    Ok(settings)
}

/// A value as settings.json writes it: lists with a space after their
/// commas, `[80, 100]`.
fn json_text(value: &Value) -> String {
    match value {
        Value::Array(items) => {
            let items: Vec<String> = items.iter().map(json_text).collect();
            format!("[{}]", items.join(", "))
        }
        value => value.to_string(),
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
    for (name, value) in &map {
        // Names VCRust does not know (VS Code's others) are left alone.
        let Some(spec) = spec(name) else {
            continue;
        };
        let value = spec
            .kind
            .check(value)
            .map_err(|kind| format!("settings.json: \"{name}\" takes {kind}"))?;
        (spec.set)(&mut settings, &value);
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
                Kind::Number { max, .. } => Value::from(max),
                Kind::Choice(names) => Value::from(names[1]),
                Kind::Columns => serde_json::json!([7, {"column": 9}]),
                Kind::Patterns => {
                    let mut patterns = crate::exclude::defaults();
                    patterns.insert("**/node_modules".into(), Value::Bool(true));
                    Value::Object(patterns)
                }
            };
            let value = spec.kind.check(&value).unwrap();
            (spec.set)(&mut changed, &value);
            assert_eq!((spec.get)(&changed), value, "{} reads back", spec.key);
        }
        // Every field (a new one fails to build here) took its change:
        // each has a setting.
        let Settings {
            tab_size,
            insert_spaces,
            detect_indentation,
            minimap,
            line_numbers,
            rulers,
            render_whitespace,
            cursor_blinking,
            word_wrap,
            sticky_scroll,
            trim_trailing_whitespace,
            insert_final_newline,
            auto_save,
            blame,
            format_on_save,
            confirm_sync,
            quick_suggestions,
            show_history_graph,
            color_theme,
            terminal_background,
            outer_frame,
            files_exclude,
            enable_preview,
            editor_hover,
            workbench_hovers,
            editor_hover_delay,
            workbench_hover_delay,
            inlay_hints,
            reduce_motion,
            recent_folders,
        } = &changed;
        assert_ne!(*tab_size, defaults.tab_size);
        assert_ne!(*insert_spaces, defaults.insert_spaces);
        assert_ne!(*detect_indentation, defaults.detect_indentation);
        assert_ne!(*minimap, defaults.minimap);
        assert_ne!(*line_numbers, defaults.line_numbers);
        assert_eq!(*rulers, [7, 9]);
        assert_ne!(*word_wrap, defaults.word_wrap);
        assert_ne!(*render_whitespace, defaults.render_whitespace);
        assert_ne!(*cursor_blinking, defaults.cursor_blinking);
        assert_ne!(*sticky_scroll, defaults.sticky_scroll);
        assert_ne!(*trim_trailing_whitespace, defaults.trim_trailing_whitespace);
        assert_ne!(*insert_final_newline, defaults.insert_final_newline);
        assert_ne!(*auto_save, defaults.auto_save);
        assert_ne!(*blame, defaults.blame);
        assert_ne!(*format_on_save, defaults.format_on_save);
        assert_ne!(*confirm_sync, defaults.confirm_sync);
        assert_ne!(*quick_suggestions, defaults.quick_suggestions);
        assert_ne!(*show_history_graph, defaults.show_history_graph);
        assert_ne!(*editor_hover, defaults.editor_hover);
        assert_ne!(*workbench_hovers, defaults.workbench_hovers);
        assert_ne!(*editor_hover_delay, defaults.editor_hover_delay);
        assert_ne!(*workbench_hover_delay, defaults.workbench_hover_delay);
        assert_ne!(*inlay_hints, defaults.inlay_hints);
        assert_ne!(*reduce_motion, defaults.reduce_motion);
        assert_ne!(*recent_folders, defaults.recent_folders);
        assert_ne!(*color_theme, defaults.color_theme);
        assert_ne!(*terminal_background, defaults.terminal_background);
        assert_ne!(*outer_frame, defaults.outer_frame);
        assert_ne!(*files_exclude, defaults.files_exclude);
        assert_ne!(*enable_preview, defaults.enable_preview);
        // And settings.json fills them as the table does.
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
        assert!(
            template
                .contains(r#"// "files.autoSave": "off", // or "onFocusChange", "onWindowChange""#)
        );
    }

    #[test]
    fn writes_one_setting_and_keeps_the_rest() {
        let dir = std::env::temp_dir().join(format!("vcrust-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("settings.json");

        // No file: the template, its line for the setting uncommented.
        let settings = write(&path, "editor.tabSize", Some(&Value::from(2))).unwrap();
        assert_eq!(settings.tab_size, 2);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\n    \"editor.tabSize\": 2,\n"), "{text}");
        assert!(text.contains("// Tab Size: "), "the description kept");
        assert_eq!(parse(&text).unwrap(), settings);

        let settings = write(
            &path,
            "editor.rulers",
            Some(&serde_json::json!([80, {"column": 100}])),
        );
        assert_eq!(settings.unwrap().rulers, [80, 100]);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"editor.rulers\": [80, 100],"), "{text}");

        // Back to the default: the line goes, the rest stays.
        let settings = write(&path, "editor.tabSize", None).unwrap();
        assert_eq!(settings.tab_size, Settings::default().tab_size);
        assert_eq!(settings.rulers, [80, 100]);
        let after = fs::read_to_string(&path).unwrap();
        assert!(!after.contains("\"editor.tabSize\": 2"), "{after}");
        assert_eq!(after.lines().count() + 1, text.lines().count());

        // Wrong values, and a file in error, are refused.
        let err = write(&path, "editor.tabSize", Some(&Value::from(0))).unwrap_err();
        assert!(err.contains("1 to 16"), "{err}");
        assert!(write(&path, "no.such", Some(&Value::from(1))).is_err());
        fs::write(&path, "{ \"editor.tabSize\": }").unwrap();
        let err = write(&path, "editor.minimap.enabled", Some(&Value::from(false)));
        assert!(err.unwrap_err().contains("mend it"));
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "{ \"editor.tabSize\": }"
        );

        // A file of comments only is as none.
        fs::write(&path, "// nothing yet\n").unwrap();
        write(&path, "editor.minimap.enabled", Some(&Value::from(false))).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("\"editor.minimap.enabled\": false,"),
            "{text}"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn says_what_is_wrong() {
        let err = parse("{\n  \"editor.tabSize\": 0\n}").unwrap_err();
        assert!(err.contains("1 to 16"), "{err}");
        let err = parse("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap_err();
        assert!(err.contains("line 3"), "{err}");
        let err = parse(r#"{"files.autoSave": 1}"#).unwrap_err();
        assert!(
            err.contains(r#""off", "onFocusChange", "onWindowChange""#),
            "{err}"
        );
        // VS Code's own choices are kept: they mean off here.
        let settings = parse(r#"{"files.autoSave": "afterDelay"}"#).unwrap();
        assert_eq!(settings.auto_save, "afterDelay");
    }
}
