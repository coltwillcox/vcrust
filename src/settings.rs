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

pub(crate) mod jsonc;
mod specs;

pub use specs::*;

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
    /// `blocks` (half blocks, colored) or `dots` (braille).
    pub minimap_style: String,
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
    /// `editor.renderLineHighlight`: the cursor line marked in the text
    /// (`line`), its number (`gutter`), both (`all`) or neither (`none`).
    pub render_line_highlight: String,
    /// `editor.renderLineHighlightOnlyWhenFocus`.
    pub line_highlight_only_when_focus: bool,
    /// `vcrust.lineHighlightStyle`: `underline` or `background`.
    pub line_highlight_style: String,
    /// `vcrust.columnHighlight`: the cursor's column tinted top to bottom.
    pub column_highlight: bool,
    /// The last line can scroll up to the top.
    pub scroll_beyond_last_line: bool,
    /// Jumps and pages glide rather than snap.
    pub smooth_scrolling: bool,
    /// `editor.scrollbar.vertical` and `.horizontal`: `auto`, `visible` or
    /// `hidden`.
    pub scrollbar_vertical: String,
    pub scrollbar_horizontal: String,
    /// `vcrust.scrollbarStyle`: the characters scrollbars are drawn with.
    pub scrollbar_style: String,
    /// `vcrust.activeIconBorder`: how the open view's box in the activity bar
    /// is drawn: `gradient`, `badge`, `plain`, `accent` or `none`.
    pub active_icon_border: String,
    /// `vcrust.scrollbarCharacters`: thumb and track (then the horizontal
    /// bar's), over the style; empty for the style's.
    pub scrollbar_characters: String,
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
    /// Where it shows: `line`, after the cursor line, or `statusBar`.
    pub blame_position: String,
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
    /// Ask before quitting with all saved: `never`, `keyboardOnly`, `always`.
    pub confirm_before_close: String,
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
    /// `vcrust.debugAdapters`: off, changed or added, by name.
    pub debug_adapters: serde_json::Map<String, Value>,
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
    /// `vcrust.tabBorder`: a line under the tabs, open under the active one.
    pub tab_border: bool,
    /// The focused group's active tab underlined with the selected sidebar
    /// row's gradient.
    pub active_tab_gradient: bool,
    /// The text of groups other than the focused one blended a little toward
    /// the background.
    pub dim_unfocused_groups: bool,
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
    /// `vcrust.windowTitle`: the title bar (on the frame's top edge).
    pub window_title: bool,
    /// Boxes' corners rounded.
    pub rounded_corners: bool,
    /// Shadows right of and below popups.
    pub drop_shadows: bool,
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
    /// Where Quick Open, the palette and prompts open: `top`, `center` or
    /// `bottom`.
    pub popup_position: String,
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
    /// The language server's semantic tokens over the grammar's colors.
    pub semantic_highlighting: bool,
    /// `editor.codeLens`: language servers' lenses over lines.
    pub code_lens: bool,
    /// `vcrust.todoHighlights`: TODO, FIXME, HACK and XXX in comments.
    pub todo_highlights: bool,
    /// `vcrust.prepareBackgroundTabs`: tabs not shown made ready while the
    /// editor is idle, as if shown before.
    pub prepare_background_tabs: bool,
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
    /// Blame goes in the status bar rather than after the cursor line.
    pub fn blame_in_status_bar(&self) -> bool {
        self.blame_position == "statusBar"
    }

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
            minimap_style: "blocks".into(),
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
            scrollbar_vertical: "auto".into(),
            scrollbar_horizontal: "auto".into(),
            scrollbar_style: "line".into(),
            scrollbar_characters: String::new(),
            active_icon_border: "gradient".into(),
            rainbow_indent_guides: false,
            cursor_surrounding_lines: 0,
            match_brackets: "always".into(),
            occurrences_highlight: "singleFile".into(),
            render_line_highlight: "line".into(),
            line_highlight_only_when_focus: false,
            line_highlight_style: "underline".into(),
            column_highlight: false,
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
            blame_position: "line".into(),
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
            debug_adapters: serde_json::Map::new(),
            shell: String::new(),
            shell_args: Vec::new(),
            scrollback: 5000,
            confirm_before_close: "never".into(),
            confirm_delete: true,
            confirm_drag_and_drop: true,
            terminal_background: false,
            outer_frame: true,
            window_title: true,
            rounded_corners: false,
            drop_shadows: false,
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
            popup_position: "top".into(),
            files_exclude: crate::exclude::defaults(),
            search_exclude: crate::exclude::on(crate::exclude::SEARCH_DEFAULTS),
            enable_preview: false,
            show_tabs: "multiple".into(),
            dim_inactive_tabs: true,
            tab_border: true,
            active_tab_gradient: false,
            dim_unfocused_groups: false,
            startup_editor: "welcomePage".into(),
            editor_limit: false,
            editor_limit_value: 10,
            editor_hover: true,
            workbench_hovers: true,
            editor_hover_delay: 500,
            inlay_hints: true,
            semantic_highlighting: false,
            code_lens: true,
            todo_highlights: true,
            prepare_background_tabs: true,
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
mod tests;
