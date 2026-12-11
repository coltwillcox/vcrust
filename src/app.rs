//! The app: state, event loop and dispatch.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError},
    time::{Duration, Instant},
};

use notify::Watcher;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Position, Rect},
};

use crate::{
    clipboard::{Clip, Clipboard},
    commands::Command,
    diff::{DiffDoc, DiffKind},
    editor::Editor,
    events::AppEvent,
    explorer::{self, Explorer},
    field::Field,
    fileops::{Done, FileOps},
    find::{Button, Find},
    git::{self, Git, LineMarker},
    icons::{Activity, IconSet},
    keybindings::{Keybindings, Stroke},
    layout::{Areas, LayoutState},
    navigation::Navigation,
    prompt::Prompt,
    quick::QuickOpen,
    scm::ScmList,
    search::SearchView,
    settings,
    shell::Panel,
    ui,
    workspace::Workspace,
};

mod blame;
mod code_actions;
mod config;
mod conflicts;
mod diffs;
mod dispatch;
mod explorer_ops;
mod files;
mod find_bar;
mod groups;
mod hover;
mod inlay_hints;
mod keys;
mod location_peek;
mod lsp;
mod markdown_preview;
mod mouse;
mod notifications;
mod outline;
mod panel;
mod problems;
mod quick_open;
mod recent;
mod replace_in_files;
mod search_view;
mod session_state;
pub mod settings_tab;
mod smart_select;
mod snippets;
mod source_control;
mod stash;
mod status_bar;
mod themes;
mod tips;

pub use inlay_hints::{colors_for, hints_for};
pub use location_peek::{LocationPeek, PeekHit, PeekKind};
pub use lsp::{COMPLETION_ROWS, wrap_lines};
pub use notifications::{TOAST_FADE, TOAST_LIFE, TOAST_SLIDE, Toast};
pub use outline::OutlineSort;
pub use problems::{ProblemRow, severity_index};
pub use recent::{left_ago, tilde};
use source_control::CommitAction;
pub use source_control::ScmButton;

/// Max interval for double and triple clicks on one cell.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// Commands the idle status bar may name, with a word or two for each; three
/// show, a different draw each run. Ctrl+Shift keys kitty keeps are left out.
pub(crate) const KEY_HINTS: &[(Command, &str)] = &[
    (Command::Save, "save"),
    (Command::ToggleSidebar, "sidebar"),
    (Command::Quit, "quit"),
    (Command::QuickOpen, "open file"),
    (Command::GoToLine, "go to line"),
    (Command::ToggleTerminal, "terminal"),
    (Command::SplitEditor, "split"),
    (Command::Find, "find"),
    (Command::Replace, "replace"),
    (Command::ToggleComment, "comment"),
    (Command::ToggleWordWrap, "word wrap"),
    (Command::OpenSettings, "settings"),
    (Command::SelectTheme, "themes"),
    (Command::NewFile, "new file"),
    (Command::OpenRecent, "recent folders"),
    (Command::SaveAll, "save all"),
    (Command::CloseEditor, "close tab"),
    (Command::GoBack, "go back"),
    (Command::MarkdownPreview, "preview"),
    (Command::ToggleMinimap, "minimap"),
    (Command::ToggleBlame, "blame"),
    (Command::GitViewFileHistory, "file history"),
    (Command::GitStash, "stash"),
    (Command::GoToDefinition, "definition"),
    (Command::FormatDocument, "format"),
    (Command::QuickFix, "quick fix"),
    (Command::NextProblem, "next problem"),
    (Command::KeyboardShortcuts, "shortcuts"),
    (Command::AddSelectionToNextFindMatch, "next match"),
    (Command::MoveLineUp, "move line"),
    (Command::ExpandSelection, "expand selection"),
    (Command::ChangeLanguageMode, "language"),
    (Command::ToggleMaximizeEditorGroup, "zoom group"),
];

/// `KEY_HINTS` in a random order (Fisher-Yates, seeded by std's random
/// hasher keys).
pub(crate) fn shuffled_key_hints() -> Vec<(Command, &'static str)> {
    use std::hash::{BuildHasher, Hasher};
    let mut seed = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
        | 1;
    let mut hints = KEY_HINTS.to_vec();
    for i in (1..hints.len()).rev() {
        // xorshift64
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        hints.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    hints
}

/// How long the badge shows a rewind or fast-forward.
const TAPE_FLASH: Duration = Duration::from_millis(800);

/// What the status bar's badge flashes for undo, redo and Ctrl+Home / End.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeFlash {
    Rewind,
    FastForward,
}

impl TapeFlash {
    pub fn badge(self) -> &'static str {
        match self {
            TapeFlash::Rewind => " ◀◀ REW ",
            TapeFlash::FastForward => " ▶▶ FF ",
        }
    }

    /// The flash from now, if `vcrust.tapeFlash` is on.
    pub fn start(self) -> Option<(TapeFlash, Instant)> {
        crate::settings::current()
            .tape_flash
            .then(|| (self, Instant::now()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Editor,
    /// Keys go to the shell.
    Terminal,
}

/// The change peek below a gutter marker, by change index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub path: PathBuf,
    pub hunk: usize,
}

/// Peek buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekButton {
    /// Stage the change.
    Stage,
    /// Revert the change.
    Revert,
    Previous,
    Next,
    Close,
}

/// Active tab buttons: diff controls or file history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffButton {
    OpenFile,
    ToggleInline,
    History,
    /// Alt+F5 / Shift+Alt+F5.
    NextChange,
    PreviousChange,
    /// A Markdown file's preview, beside it.
    Preview,
    /// From a preview to its file.
    PreviewSource,
}

/// A drawn diff: new side text area and the new line per row (`None`: filler or
/// removal).
#[derive(Clone, Debug, Default)]
pub struct DiffHit {
    pub group: usize,
    pub area: Rect,
    pub text: Rect,
    pub lines: Vec<Option<usize>>,
}

/// Terminal panel header buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelButton {
    New,
    Kill,
    /// Maximize the panel, or restore it.
    Maximize,
    Restore,
    Close,
    /// Problems filter box.
    Filter,
    /// Problems severity toggle: errors, warnings, infos.
    Severity(usize),
}

impl View {
    /// `at` without inlay hints to its left; on a hint, the char it precedes.
    pub fn unshift(&self, at: Position) -> Position {
        let row = self.inlays.iter().filter(|r| r.y == at.y);
        let before: u16 = row
            .clone()
            .filter(|r| r.right() <= at.x)
            .map(|r| r.width)
            .sum();
        let x = match row.clone().find(|r| r.contains(at)) {
            Some(hint) => hint.x - before,
            None => at.x - before,
        };
        Position { x, y: at.y }
    }
}

/// Where a link on screen goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// For the system to open.
    Url(String),
    /// A file a Markdown preview links to, for VCRust to open.
    File(PathBuf),
}

/// Last render geometry, for hit testing.
#[derive(Default)]
pub struct View {
    pub areas: Areas,
    /// Line numbers plus text.
    pub editor_body: Rect,
    /// Text cells.
    pub editor_text: Rect,
    /// Sidebar view rows, below headers.
    pub sidebar_list: Rect,
    pub tabs: Vec<TabHit>,
    /// Per-group tab bars.
    pub tab_bars: Vec<TabBar>,
    /// Breadcrumbs and their paths.
    pub breadcrumbs: Vec<(Rect, PathBuf)>,
    /// Symbol breadcrumbs: group and name position.
    pub symbol_crumbs: Vec<(Rect, usize, (usize, usize))>,
    /// Clickable status items.
    pub status_items: Vec<(Rect, StatusItem)>,
    /// Visible lines aren't all highlighted: keep drawing while idle.
    pub highlight_pending: bool,
    /// Quick Open rows.
    pub quick_list: Rect,
    /// Gear menu, with border.
    pub menu: Rect,
    /// About dialog with border, and its buttons.
    pub about: Rect,
    pub about_buttons: Vec<(Rect, usize)>,
    /// Prompt with border, and each choice's row.
    pub prompt: Rect,
    pub prompt_rows: Vec<(Rect, usize)>,
    /// Settings editor parts.
    pub settings: settings_tab::SettingsHits,
    /// Find widget buttons and inputs.
    pub find_hits: Vec<(Rect, Button)>,
    /// Explorer header buttons.
    pub explorer_hits: Vec<(Rect, explorer::Action)>,
    /// Outline header buttons: Follow Cursor (`true`), Sort By.
    pub outline_hits: Vec<(Rect, bool)>,
    /// Search input and toggles.
    pub search_hits: Vec<(Rect, Button)>,
    /// Search title buttons.
    pub search_actions: Vec<(Rect, crate::search::Action)>,
    /// Replace buttons on the selected search row.
    pub search_replace: Vec<(Rect, crate::search::Scope)>,
    /// Source Control input and buttons.
    pub scm_hits: Vec<(Rect, ScmButton)>,
    /// Graph commits.
    pub graph_list: Rect,
    /// Sidebar lists whose row under the mouse is highlighted, and rows in
    /// them that aren't (section headings).
    pub hover_lists: Vec<Rect>,
    pub no_hover: Vec<Rect>,
    /// Links on screen; `true`: in a Markdown preview, where a plain click
    /// follows one (elsewhere Ctrl+click).
    pub links: Vec<(Rect, LinkTarget, bool)>,
    /// The line between the changes and the graph, and what it splits.
    pub graph_sash: Rect,
    pub graph_split: Rect,
    /// Active cursor cell, for popups.
    pub cursor_cell: Option<Position>,
    /// PROBLEMS and TERMINAL titles (`true`: Problems).
    pub panel_views: Vec<(Rect, bool)>,
    /// Problems rows.
    pub problem_rows: Vec<(Rect, usize)>,
    /// Editor groups, in order.
    pub groups: Vec<GroupHit>,
    /// Markdown previews drawn: group, rows shown and lines in all.
    pub markdown_pages: Vec<(usize, usize, usize)>,
    /// Split buttons per group.
    pub split_buttons: Vec<(Rect, usize)>,
    /// Drawn diffs, their buttons, and the peek.
    pub diff_hits: Vec<DiffHit>,
    pub diff_buttons: Vec<(Rect, usize, DiffButton)>,
    pub peek: Rect,
    pub peek_buttons: Vec<(Rect, PeekButton)>,
    /// The definition or references peek, and its parts.
    pub location_peek: Rect,
    pub location_peek_hits: Vec<(Rect, PeekHit)>,
    /// Sticky lines: row, group, line.
    pub sticky: Vec<(Rect, usize, usize)>,
    /// Focused editor's blame; click opens the commit.
    pub blame: Option<Rect>,
    /// Lightbulb; click shows code actions.
    pub lightbulb: Option<Rect>,
    /// Inlay hint areas.
    pub inlays: Vec<Rect>,
    /// The cassette is animating: redraw for its next frame.
    pub welcome_animating: bool,
    /// An editor glides to a new scroll: redraw for its next frame.
    pub gliding: bool,
    /// Zen mode's grid is on screen, scrolling.
    pub zen_grid: bool,
    /// The status bar shows a spinner: redraw for its next frame.
    pub spinning: bool,
    /// Toasts drawn, newest last; a click dismisses one.
    pub toasts: Vec<Rect>,
    /// Welcome tapes and their folders.
    pub tapes: Vec<(Rect, PathBuf)>,
    /// Conflict actions: area, group, conflict start line, action.
    pub conflict_actions: Vec<(Rect, usize, usize, crate::editor::ConflictAction)>,
    /// Terminal panel, tabs, buttons and screen.
    pub panel: Rect,
    pub panel_tabs: Vec<(Rect, usize)>,
    pub panel_buttons: Vec<(Rect, PanelButton)>,
    pub panel_screen: Rect,
    /// Minimap and its first line.
    pub minimap: Rect,
    pub minimap_top: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    /// Opens the branch picker.
    Branch,
    /// Pull/push counts; click syncs.
    Sync,
    /// No upstream; click publishes.
    Publish,
    /// Opens Problems.
    Problems,
    /// Goes to the next conflict.
    Conflicts,
    /// `LF` / `CRLF`; click converts.
    LineEnding,
    /// `UTF-8`; reopen or save with an encoding.
    Encoding,
    /// `Ln 3, Col 7`; Go to Line.
    Position,
    /// `Spaces: 4`; indentation actions.
    Indentation,
    /// `Rust`; Change Language Mode.
    Language,
    /// An idle hint command.
    Run(Command),
    /// PLAY/REC badge and server progress; tooltip only.
    Badge,
    /// The bell; lists notifications.
    Notifications,
    Progress,
}

/// A hover target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverTarget {
    Tab {
        group: usize,
        index: usize,
    },
    Breadcrumb(PathBuf),
    /// An activity bar icon.
    Activity(crate::ui::ActivityHit),
    /// Text: diagnostics and the server's hover.
    Text {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    /// A graph commit.
    Commit(gix::ObjectId),
    /// A button tooltip.
    Tip {
        area: Rect,
        lines: Vec<String>,
    },
    /// A gutter change marker.
    Marker {
        file: PathBuf,
        marker: LineMarker,
        /// What the line was, at its place in `HEAD`, for blame.
        base_line: Option<usize>,
    },
}

/// A commit tooltip: summary, author and date, id, message start, refs.
fn commit_lines(commit: &crate::git::Commit) -> Vec<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mut lines = vec![
        commit.summary.clone(),
        format!(
            "{} <{}>, {}",
            commit.author,
            commit.email,
            crate::git::ago(commit.seconds, now)
        ),
        commit.id.to_string(),
    ];
    if commit.incoming {
        lines.push("Incoming: not pulled yet".into());
    }
    if !commit.refs.is_empty() {
        let names: Vec<&str> = commit.refs.iter().map(|r| r.name.as_str()).collect();
        lines.push(names.join(", "));
    }
    const BODY: usize = 10;
    let body: Vec<&str> = commit
        .message
        .lines()
        .skip(1)
        .skip_while(|l| l.trim().is_empty())
        .collect();
    if !body.is_empty() {
        lines.push(String::new());
        lines.extend(body.iter().take(BODY).map(|l| l.to_string()));
        if body.len() > BODY {
            lines.push("...".into());
        }
    }
    lines.push(String::new());
    lines.push("Right click, ⋯ or Shift+F10: checkout, branch, cherry-pick, revert".into());
    lines
}

/// A hover: target, mouse position, and lines once shown.
#[derive(Clone, Debug)]
pub struct Hover {
    pub target: HoverTarget,
    pub at: Position,
    since: Instant,
    pub shown: bool,
    pub lines: Vec<String>,
}

/// An editor group's drawn area.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroupHit {
    /// Tabs, breadcrumbs and editor.
    pub area: Rect,
    pub body: Rect,
    pub text: Rect,
    pub minimap: Rect,
    pub minimap_top: usize,
}

/// A drawn tab bar: first shown tab, and the furthest first tab that keeps the
/// last whole.
#[derive(Clone, Copy, Debug)]
pub struct TabBar {
    pub group: usize,
    pub area: Rect,
    pub first: usize,
    pub max_first: usize,
    /// Overflow arrows `‹` and `›`.
    pub arrows: Option<(Rect, Rect)>,
}

/// A drawn tab.
#[derive(Clone, Copy, Debug)]
pub struct TabHit {
    pub group: usize,
    pub index: usize,
    pub area: Rect,
    /// Close button (or unsaved dot).
    pub close: Rect,
}

/// `files.autoSave`, overridable with `VCRUST_AUTOSAVE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSave {
    Off,
    /// Save the edited document when the editor loses focus.
    OnFocusChange,
    /// Save all when the terminal window loses focus.
    OnWindowChange,
    /// Save all once editing has paused for `files.autoSaveDelay`.
    AfterDelay,
}

impl AutoSave {
    /// `VCRUST_AUTOSAVE` (any case) if set, else `files.autoSave`.
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        let name = std::env::var("VCRUST_AUTOSAVE")
            .ok()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| settings.auto_save.clone());
        match name.to_ascii_lowercase().as_str() {
            "onfocuschange" => Self::OnFocusChange,
            "onwindowchange" => Self::OnWindowChange,
            "afterdelay" => Self::AfterDelay,
            _ => Self::Off,
        }
    }
}

/// Which tabs to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabsToClose {
    Others,
    ToTheRight,
    All,
    /// Those without unsaved changes.
    Saved,
}

/// What the prompt asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PromptAction {
    SaveAs,
    /// New explorer file or folder.
    NewEntry {
        folder: bool,
    },
    Rename(PathBuf),
    /// Trash or cancel.
    Delete(PathBuf),
    /// Reset every modified setting, or cancel.
    ResetSettings,
    /// Move an explorer entry into a folder, or cancel.
    MoveEntry {
        source: PathBuf,
        dir: PathBuf,
    },
    /// Reopen or save with encoding.
    EncodingAction,
    /// Encoding to reopen in (`save`: save in).
    Encoding {
        save: bool,
    },
    /// Changed on disk with unsaved edits: reload or keep.
    Conflict(PathBuf),
    /// Discard or cancel.
    Discard(Vec<git::Change>),
    /// Nothing staged: commit all or cancel.
    CommitAll,
    /// Sync or cancel.
    ConfirmSync,
    /// A commit action or stash drop, or cancel.
    ConfirmGit(git::Op),
    /// New stash message.
    StashMessage,
    /// Replace All in the Search view, or cancel.
    ReplaceInFiles,
    /// New name for the symbol at `line`, `col` of `path`.
    RenameSymbol {
        path: PathBuf,
        line: usize,
        col: usize,
    },
}

pub struct App {
    pub workspace: Workspace,
    pub explorer: Explorer,
    pub git: Git,
    pub scm: ScmList,
    pub icons: IconSet,
    clipboard: Clipboard,
    /// Find widget.
    pub find: Find,
    /// Search view.
    pub search: SearchView,
    /// Cursor history for Alt+Left / Alt+Right.
    navigation: Navigation,
    /// Explorer operations, for Ctrl+Z.
    file_ops: FileOps,
    /// Explorer clipboard (`true`: cut).
    file_clipboard: Option<(PathBuf, bool)>,
    /// Explorer entry being dragged.
    explorer_drag: Option<PathBuf>,
    /// Highlighted drop folder.
    pub drop_target: Option<PathBuf>,
    /// Tab being dragged: its group, index and where the press was.
    pub tab_drag: Option<(usize, usize, Position)>,
    /// Where the dragged tab would land.
    pub tab_drop: Option<crate::workspace::TabDrop>,
    /// The focused group fills the window, sidebar and panel hidden (View:
    /// Toggle Maximize Editor Group), with the group count when zoomed: a
    /// group coming or going ends it.
    pub zoomed: Option<usize>,
    /// Zen mode (Ctrl+K Z): the focused editor alone, centered, over a
    /// sunset grid.
    pub zen: bool,
    /// Esc pressed in Zen mode: a second leaves it.
    zen_escape: bool,
    /// For background work.
    tx: Sender<AppEvent>,
    /// Integrated terminal.
    pub panel: Panel,
    /// Diff tab states by file and kind.
    pub diffs: HashMap<(PathBuf, DiffKind), DiffDoc>,
    /// Markdown previews as last rendered.
    pub markdown_cache: crate::ui::markdown_view::MarkdownCache,
    /// Inline diffs.
    pub diff_inline: bool,
    /// The peeked change.
    pub peek: Option<Peek>,
    /// The definition or references peek.
    pub location_peek: Option<LocationPeek>,
    /// A push, pull or fetch is running.
    remote_busy: bool,
    /// Its progress text (`Pushing...`), unless it is a quiet autofetch.
    pub remote_progress: Option<&'static str>,
    /// `git.autofetch`: the last fetch's start, and whether one runs now
    /// (quietly).
    fetched_at: Option<Instant>,
    autofetching: bool,
    /// Legacy terminals send Ctrl+Backspace as Ctrl+H: Ctrl+H deletes a word
    /// and Ctrl+Alt+F opens replace.
    pub ctrl_h_is_backspace: bool,
    /// The sidebar's view.
    pub sidebar_view: Activity,
    pub layout: LayoutState,
    pub focus: Focus,
    pub view: View,
    /// Per group tab scroll from the wheel: first tab, and the active tab then
    /// (activating another resets it).
    pub tab_scroll: Vec<Option<(usize, Option<usize>)>>,
    /// Status bar message until the next key.
    pub message: Option<String>,
    /// Messages kept after the status bar moves on (the bell).
    pub notifications: notifications::Notifications,
    /// Open prompt; takes all keys.
    pub prompt: Option<Prompt>,
    /// Open Quick Open; takes all keys.
    pub quick: Option<QuickOpen>,
    /// Theme to revert to while the picker is open.
    theme_preview: Option<usize>,
    /// Graph commits.
    pub graph: crate::scm_graph::GraphList,
    /// Old and new texts of files opened from the graph, by file and commit.
    pub commit_texts: HashMap<(PathBuf, gix::ObjectId), (String, String)>,
    /// Open menu; takes all keys.
    pub menu: Option<crate::menu::Menu>,
    /// Lightbulb actions.
    line_actions: Option<code_actions::LineActions>,
    /// Where lightbulb actions were last requested.
    code_action_asked: Option<crate::lsp::CodeActionSpot>,
    /// Code actions in the menu.
    pub code_action_choices: Vec<code_actions::ActionChoice>,
    /// Open files' inlay hints.
    pub inlay_hints: HashMap<PathBuf, inlay_hints::FileHints>,
    /// The server's colors per file, for swatches.
    pub document_colors: HashMap<PathBuf, inlay_hints::FileColors>,
    /// When the welcome page appeared, for the tape animation.
    pub welcome_since: Option<Instant>,
    /// Tabs were drawn last: the welcome page that follows ejects (slides
    /// the cassette in).
    pub tabs_drawn: bool,
    /// This welcome page slid its cassette in.
    pub welcome_slid: bool,
    /// The badge's rewind or fast-forward, and when it began.
    pub tape_flash: Option<(TapeFlash, Instant)>,
    /// The activity bar entry under the mouse, boxed in the border color.
    pub activity_hover: Option<crate::ui::ActivityHit>,
    /// The sidebar list row under the mouse, highlighted as Quick Open's
    /// selection.
    pub sidebar_hover: Option<Rect>,
    /// The link piece under the mouse while Ctrl is held: its link
    /// underlined, as kitty does its own with Shift.
    pub link_hover: Option<Rect>,
    /// Where the mouse last moved, for Ctrl pressed without moving it.
    mouse_at: Option<Position>,
    /// The status bar's idle key hints, shuffled for this run.
    pub key_hints: Vec<(Command, &'static str)>,
    /// `workbench.startupEditor` `none`: no welcome page till a tab opens.
    pub welcome_hidden: bool,
    /// Welcome shelf folders.
    pub welcome_recent: Vec<crate::session::Recent>,
    /// The tape whose menu is open.
    menu_tape: Option<PathBuf>,
    /// Open About dialog; takes all keys.
    pub about: Option<crate::about::About>,
    /// Settings editor state (its tab is the workspace's).
    pub settings_editor: crate::settings_editor::SettingsEditor,
    /// Recent files, newest first.
    recent: Vec<PathBuf>,
    /// Recent palette commands, newest first.
    recent_commands: Vec<Command>,
    /// The prompt's purpose.
    prompt_action: PromptAction,
    /// Base for a new branch: a graph commit, or `HEAD`.
    branch_start: Option<gix::ObjectId>,
    /// Files changed on disk with unsaved edits, to ask about.
    conflicts: Vec<PathBuf>,
    auto_save: AutoSave,
    /// The document being edited at the last event (editor and window focused);
    /// `onFocusChange` saves it when that changes.
    editing: Option<PathBuf>,
    /// `afterDelay`: the unsaved edits last seen, and since when.
    unsaved_since: Option<(u64, Instant)>,
    pub window_focused: bool,
    /// After Ctrl+K: the next key finishes the chord.
    chord: bool,
    /// Settings and keybindings mtime, to reload on change.
    settings_stamp: Option<std::time::SystemTime>,
    /// settings.json path (tests use their own).
    pub settings_path: Option<PathBuf>,
    /// `.vscode/settings.json`'s mtime.
    workspace_settings_stamp: Option<std::time::SystemTime>,
    /// The user's settings.json alone, and the workspace's, for the Settings
    /// editor; `settings::current()` is the two together.
    pub user_settings: std::sync::Arc<settings::Settings>,
    pub workspace_settings: std::sync::Arc<settings::Settings>,
    /// The keys `.vscode/settings.json` sets.
    pub workspace_keys: Vec<String>,
    keybindings_stamp: Option<std::time::SystemTime>,
    /// Hover under the mouse: pending or shown.
    pub hover: Option<Hover>,
    /// Current line blame.
    blame: blame::LineBlame,
    /// Language servers.
    pub lsp: crate::lsp::Lsp,
    /// Completion popup.
    pub completion: Option<lsp::Completion>,
    /// Open files' symbols.
    pub symbols: HashMap<PathBuf, outline::DocSymbols>,
    pub outline: outline::Outline,
    /// Signature popup.
    pub signature: Option<lsp::SignatureHelp>,
    /// Save awaiting formatting.
    pending_save: Option<lsp::PendingSave>,
    /// Kitty keyboard protocol: Ctrl+Space isn't Ctrl+`.
    pub keyboard_enhanced: bool,
    /// User keybindings.
    keybindings: Keybindings,
    /// First key of a pending user chord.
    user_chord: Option<Stroke>,
    /// Watches open files' folders.
    doc_watcher: Option<Box<dyn Watcher>>,
    watched: HashSet<PathBuf>,
    /// After Enter on an existing path: Enter again overwrites.
    replace_armed: Option<PathBuf>,
    /// Dragging the sidebar border.
    resizing_sidebar: bool,
    /// Dragging the panel's top edge.
    resizing_panel: bool,
    /// Dragging the line above the Source Control Graph.
    pub resizing_graph: bool,
    /// Dragging the minimap slider: grab offset in lines.
    minimap_grab: Option<isize>,
    /// A text press is held: drags select.
    selecting_text: bool,
    /// Last text press, for double and triple clicks.
    last_click: Option<(Instant, Position, u8)>,
    /// Last tab or explorer press, for double clicks.
    last_press: Option<(Instant, Position)>,
    /// Ctrl+Q pressed with unsaved changes: again quits.
    quit_armed: bool,
    /// Close attempted with unsaved changes: again on the same tab discards.
    close_armed: Option<usize>,
    should_quit: bool,
    /// Folder to restart in (Open Recent).
    pub reopen: Option<PathBuf>,
    /// Folder requested with unsaved changes, and revisions then: asked again
    /// with no edit since, it opens.
    open_armed: Option<(PathBuf, Vec<u64>)>,
    /// Sessions directory.
    pub state_dir: Option<PathBuf>,
}

impl App {
    pub fn new(
        workspace: Workspace,
        explorer: Explorer,
        git: Git,
        icons: IconSet,
        doc_watcher: Option<Box<dyn Watcher>>,
        auto_save: AutoSave,
        tx: Sender<AppEvent>,
    ) -> Self {
        let lsp = crate::lsp::Lsp::new(
            workspace.root().to_path_buf(),
            tx.clone(),
            crate::lsp::configs(&settings::current().language_servers),
        );
        let mut app = Self {
            panel: Panel::new(tx.clone()),
            diffs: HashMap::new(),
            markdown_cache: Vec::new(),
            diff_inline: false,
            peek: None,
            location_peek: None,
            remote_busy: false,
            remote_progress: None,
            fetched_at: None,
            autofetching: false,
            workspace,
            explorer,
            git,
            scm: ScmList::default(),
            icons,
            clipboard: Clipboard::new(),
            find: Find::default(),
            search: SearchView::default(),
            navigation: Navigation::default(),
            file_ops: FileOps::default(),
            file_clipboard: None,
            explorer_drag: None,
            drop_target: None,
            tab_drag: None,
            tab_drop: None,
            zoomed: None,
            zen: false,
            zen_escape: false,
            tx,
            ctrl_h_is_backspace: false,
            sidebar_view: Activity::Explorer,
            layout: LayoutState::default(),
            focus: Focus::Editor,
            view: View::default(),
            tab_scroll: Vec::new(),
            message: None,
            notifications: Default::default(),
            prompt: None,
            quick: None,
            theme_preview: None,
            menu: None,
            line_actions: None,
            code_action_asked: None,
            code_action_choices: Vec::new(),
            inlay_hints: HashMap::new(),
            document_colors: HashMap::new(),
            welcome_since: None,
            tabs_drawn: false,
            welcome_slid: false,
            tape_flash: None,
            activity_hover: None,
            sidebar_hover: None,
            link_hover: None,
            mouse_at: None,
            key_hints: shuffled_key_hints(),
            welcome_hidden: false,
            welcome_recent: Vec::new(),
            menu_tape: None,
            about: None,
            graph: Default::default(),
            commit_texts: HashMap::new(),
            settings_editor: Default::default(),
            recent: Vec::new(),
            recent_commands: Vec::new(),
            prompt_action: PromptAction::SaveAs,
            branch_start: None,
            conflicts: Vec::new(),
            doc_watcher,
            watched: HashSet::new(),
            auto_save,
            editing: None,
            unsaved_since: None,
            window_focused: true,
            chord: false,
            settings_stamp: None,
            settings_path: settings::path(),
            workspace_settings_stamp: None,
            user_settings: Default::default(),
            workspace_settings: Default::default(),
            workspace_keys: Vec::new(),
            keybindings_stamp: None,
            keybindings: Keybindings::default(),
            hover: None,
            blame: Default::default(),
            lsp,
            completion: None,
            symbols: HashMap::new(),
            outline: outline::Outline::default(),
            signature: None,
            pending_save: None,
            keyboard_enhanced: false,
            user_chord: None,
            replace_armed: None,
            resizing_sidebar: false,
            resizing_panel: false,
            resizing_graph: false,
            minimap_grab: None,
            selecting_text: false,
            last_click: None,
            last_press: None,
            quit_armed: false,
            close_armed: None,
            should_quit: false,
            reopen: None,
            open_armed: None,
            state_dir: crate::paths::state_dir(),
        };
        app.reveal_active();
        app.refresh_git();
        app.sync_watches();
        app
    }

    /// Draws, then sleeps until events; redraws only on change.
    pub fn run(
        &mut self,
        terminal: &mut DefaultTerminal,
        events: &Receiver<AppEvent>,
    ) -> anyhow::Result<()> {
        let mut redraw = true;
        while !self.should_quit {
            self.track_blame();
            self.sync_lsp();
            self.track_code_actions();
            if redraw {
                // The active file's language may have its own tab size.
                let settings = self
                    .workspace
                    .active()
                    .map_or_else(settings::current, |ed| ed.settings());
                crate::text::set_tab_size(settings.tab_size);
                terminal.draw(|frame| ui::render(frame, self))?;
                crate::terminal::set_cursor(&settings.cursor_style, &settings.cursor_blinking);
            }
            // Block for one event, then drain the queue so a burst costs one
            // redraw. While highlighting is pending, redraw instead of waiting.
            let event = if self.view.highlight_pending {
                match events.try_recv() {
                    Ok(event) => event,
                    Err(TryRecvError::Empty) => {
                        redraw = true;
                        continue;
                    }
                    Err(TryRecvError::Disconnected) => anyhow::bail!("event channel closed"),
                }
            } else if let Some(wait) = self
                .hover_wait()
                .into_iter()
                .chain(self.blame_wait())
                .chain(self.save_wait())
                .chain(self.auto_save_wait())
                .chain(self.autofetch_wait())
                .chain(self.welcome_wait())
                .chain(self.glide_wait())
                .chain(self.zen_wait())
                .chain(self.tape_flash_wait())
                .chain(self.view.spinning.then_some(crate::ui::SPINNER_FRAME))
                .chain(self.notifications.toast_wait(crate::ui::cassette::still()))
                .min()
            {
                // Wait for a resting hover or blame: fires when no event
                // arrives in time.
                match events.recv_timeout(wait) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => {
                        if self.hover_wait().is_some_and(|wait| wait.is_zero()) {
                            self.show_hover();
                        }
                        if self.blame_wait().is_some_and(|wait| wait.is_zero()) {
                            self.look_up_blame();
                        }
                        if self.save_wait().is_some_and(|wait| wait.is_zero()) {
                            self.save_timed_out();
                        }
                        if self.autofetch_wait().is_some_and(|wait| wait.is_zero()) {
                            self.autofetch();
                        }
                        if self.auto_save_wait().is_some_and(|wait| wait.is_zero()) {
                            self.auto_save_timed_out();
                        }
                        redraw = true;
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => anyhow::bail!("event channel closed"),
                }
            } else {
                events.recv()?
            };
            redraw = self.handle(event)?;
            while let Ok(event) = events.try_recv() {
                redraw |= self.handle(event)?;
            }
        }
        Ok(())
    }

    /// The badge's flash, while it lasts.
    /// `vcrust.pauseBadge`: the terminal has lost focus.
    pub fn paused(&self) -> bool {
        !self.window_focused && crate::settings::current().pause_badge
    }

    pub fn tape_flash(&self) -> Option<TapeFlash> {
        let (flash, at) = self.tape_flash?;
        (at.elapsed() < TAPE_FLASH).then_some(flash)
    }

    /// Time till the badge's flash ends, to redraw it.
    fn tape_flash_wait(&self) -> Option<Duration> {
        let (_, at) = self.tape_flash?;
        self.tape_flash()
            .map(|_| TAPE_FLASH.saturating_sub(at.elapsed()))
    }

    /// Time to the next frame of an editor's smooth scroll.
    fn glide_wait(&self) -> Option<Duration> {
        self.view.gliding.then_some(crate::editor::GLIDE_FRAME)
    }

    /// Time to Zen mode's grid's next frame.
    fn zen_wait(&self) -> Option<Duration> {
        (self.view.zen_grid && !crate::ui::cassette::still()).then_some(crate::ui::ZEN_FRAME)
    }

    /// Time to the cassette's next frame, while animating.
    fn welcome_wait(&self) -> Option<Duration> {
        let since = self.welcome_since.filter(|_| self.view.welcome_animating)?;
        Some(crate::ui::cassette::next_frame(
            since.elapsed(),
            self.welcome_slid,
        ))
    }

    /// Returns whether to redraw.
    fn handle(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        // Messages that come on their own are news; replies to input less so.
        let background = !matches!(event, AppEvent::Input(_));
        let result = self.handle_event(event);
        self.note_message(background);
        result
    }

    fn handle_event(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        let redraw = match event {
            // Modifiers alone (while the mouse rests on a link): Ctrl shows
            // the link to Ctrl+click.
            AppEvent::Input(Event::Key(KeyEvent {
                code: KeyCode::Modifier(modifier),
                kind,
                ..
            })) => {
                use ratatui::crossterm::event::ModifierKeyCode::{LeftControl, RightControl};
                if !matches!(modifier, LeftControl | RightControl)
                    || !crate::settings::current().link_underline
                {
                    return Ok(false);
                }
                let link = (kind != KeyEventKind::Release)
                    .then(|| self.mouse_at.and_then(|at| self.link_rect_at(at)))
                    .flatten();
                std::mem::replace(&mut self.link_hover, link) != link
            }
            // Windows also reports releases: handle presses and repeats.
            AppEvent::Input(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                // Typing: keys as text again.
                crate::terminal::report_all_keys(false);
                self.on_key(caps_locked(key));
                true
            }
            AppEvent::Input(Event::Mouse(mouse)) => self.on_mouse(mouse),
            AppEvent::Input(Event::Resize(..)) => true,
            // Bracketed paste: one undo step.
            AppEvent::Input(Event::Paste(text)) if let Some(quick) = &mut self.quick => {
                quick.field.insert(&text);
                quick.update();
                self.preview_line();
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.search_input_focused() => {
                self.search_insert(&text);
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.scm_input_focused() => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                self.scm.message.insert(&line);
                true
            }
            AppEvent::Input(Event::Paste(text)) if let Some(prompt) = &mut self.prompt => {
                prompt.field.insert(&text);
                prompt.edited();
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.focus == Focus::Terminal => {
                if let Some(shell) = self.panel.active_mut() {
                    shell.paste(&text);
                }
                true
            }
            AppEvent::Input(Event::Paste(text))
                if self.focus == Focus::Editor && self.find.visible && self.find.focused =>
            {
                self.find_insert(&text);
                true
            }
            AppEvent::Input(Event::Paste(_))
                if self.focus == Focus::Editor && self.refuse_read_only() =>
            {
                true
            }
            AppEvent::Input(Event::Paste(text)) => match self.workspace.active_mut() {
                Some(ed) if self.focus == Focus::Editor => {
                    ed.paste(&Clip {
                        text,
                        linewise: false,
                    });
                    true
                }
                _ => false,
            },
            // Recheck git on focus; the badge pauses and plays.
            AppEvent::Input(Event::FocusGained) => {
                self.window_focused = true;
                self.refresh_git();
                crate::settings::current().pause_badge
            }
            AppEvent::Input(Event::FocusLost) => {
                self.window_focused = false;
                // Typing elsewhere returns as text.
                crate::terminal::report_all_keys(false);
                self.link_hover = None;
                if self.auto_save == AutoSave::OnWindowChange {
                    self.auto_save_all();
                }
                self.auto_save == AutoSave::OnWindowChange || crate::settings::current().pause_badge
            }
            AppEvent::Input(_) => false,
            AppEvent::InputFailed(err) => return Err(err.into()),
            AppEvent::FilesChanged(paths) => {
                self.refresh_git();
                let docs = self.check_disk(&paths);
                self.explorer.files_changed(&paths) | docs
            }
            AppEvent::Search(event) => {
                self.search.on_event(event);
                true
            }
            AppEvent::Blame { file, line, result } => {
                let inline = match &result {
                    Ok(commit) => self.blamed_line(&file, line, commit.clone()),
                    Err(_) => false,
                };
                self.blamed(file, line, result) | inline
            }
            AppEvent::ShellOutput => {
                for shell in &self.panel.shells {
                    shell.seen();
                }
                self.panel.visible
            }
            AppEvent::ShellExited(id) => {
                self.panel.exited(id);
                if !self.panel.visible && self.focus == Focus::Terminal {
                    self.focus = Focus::Editor;
                }
                true
            }
            AppEvent::Lsp(server, incoming) => self.on_lsp(server, incoming),
            AppEvent::GitOp(done) => {
                self.git_op_done(done);
                true
            }
            AppEvent::History { generation, result } => match result {
                Ok(page) => self.graph.take(generation, page),
                Err(err) => {
                    self.graph.failed(generation);
                    self.message = Some(format!("Git history failed: {err}"));
                    true
                }
            },
            AppEvent::GitStatus(result) => {
                if let Some(error) = self.git.finished(result) {
                    self.message = Some(error);
                }
                self.apply_git_snapshot();
                true
            }
        };
        self.workspace.keep_edited();
        self.track_recent();
        self.check_settings();
        self.preview_theme();
        // Quick Open's line preview isn't a move until accepted.
        if self.quick.is_none() {
            let here = self.location();
            self.navigation.track(here);
        }
        let saved = self.auto_save_on_focus_change();
        self.track_unsaved();
        self.sync_watches();
        let asked = self.ask_next_conflict() || saved;
        if let Some(error) = self.explorer.take_error() {
            self.message = Some(error);
            return Ok(true);
        }
        Ok(redraw || asked)
    }

    /// Ctrl+Q; with unsaved changes, only when `armed`.
    fn quit(&mut self, armed: bool) {
        if !self.workspace.any_dirty() || armed {
            self.should_quit = true;
        } else {
            self.quit_armed = true;
            self.message = Some("Unsaved changes! Ctrl+Q again to eject anyway".into());
        }
    }

    fn toggle_sidebar(&mut self) {
        // Zoomed, the sidebar comes back.
        if self.zoomed.take().is_some() {
            self.layout.sidebar_visible = true;
            return;
        }
        self.layout.sidebar_visible = !self.layout.sidebar_visible;
        if !self.layout.sidebar_visible {
            self.focus = Focus::Editor;
        }
    }

    fn show_view(&mut self, view: Activity) {
        // Outline opens on the symbol at the cursor.
        if view == Activity::Outline
            && let Some(row) = self.outline_cursor_row()
        {
            self.outline.selected = row;
        }
        self.sidebar_view = view;
        self.layout.sidebar_visible = true;
        self.focus = Focus::Sidebar;
    }

    /// Clicking the active view hides the sidebar; the gear toggles its menu.
    fn click_activity(&mut self, hit: crate::ui::ActivityHit) {
        let activity = match hit {
            crate::ui::ActivityHit::View(activity) => activity,
            crate::ui::ActivityHit::Manage => {
                self.menu = match self.menu {
                    Some(_) => None,
                    None => {
                        let settings = crate::settings::current();
                        Some(crate::menu::Menu::manage(settings.minimap, settings.blame))
                    }
                };
                return;
            }
        };
        match activity {
            _ if self.layout.sidebar_visible && self.sidebar_view == activity => {
                self.layout.sidebar_visible = false;
                self.focus = Focus::Editor;
            }
            Activity::Search => self.open_search(),
            _ => self.show_view(activity),
        }
    }

    fn scm_input_focused(&self) -> bool {
        self.focus == Focus::Sidebar
            && self.sidebar_view == Activity::SourceControl
            && self.layout.sidebar_visible
            && self.scm.in_input
            && self.prompt.is_none()
    }

    /// After Ctrl+K: S saves all, K deletes lines, Esc cancels.
    fn on_chord_key(&mut self, key: KeyEvent) {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            // Stage or revert the selected changes.
            KeyCode::Char('s' | 'S') if ctrl && alt && self.focus == Focus::Editor => {
                self.stage_hunks(None)
            }
            KeyCode::Char('r' | 'R') if ctrl && self.focus == Focus::Editor => {
                self.revert_hunks(None)
            }
            // Toggle fold, fold all, unfold all (legacy sends Ctrl+0 as 0).
            KeyCode::Char('l' | 'L') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::ToggleFold)
            }
            KeyCode::Char('0') if self.focus == Focus::Editor => self.run_command(Command::FoldAll),
            KeyCode::Char('j' | 'J') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::UnfoldAll)
            }
            // Hover at the cursor.
            KeyCode::Char('i' | 'I') if ctrl && self.focus == Focus::Editor => {
                self.show_hover_at_cursor()
            }
            KeyCode::Char('s' | 'S') if ctrl => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            KeyCode::Char('t' | 'T') if ctrl => self.run_command(Command::SelectTheme),
            KeyCode::Char('v' | 'V') if !ctrl => self.run_command(Command::MarkdownPreviewToSide),
            KeyCode::Char('z' | 'Z') if plain => self.run_command(Command::ToggleZenMode),
            // Stash; with Shift (kitty), pop; Alt+Z pops where kitty keeps
            // Ctrl+Shift+Z.
            KeyCode::Char('z' | 'Z') if alt && !ctrl => self.run_command(Command::GitStashPop),
            KeyCode::Char('z' | 'Z')
                if ctrl
                    && (key.modifiers.contains(KeyModifiers::SHIFT)
                        || key.code == KeyCode::Char('Z')) =>
            {
                self.run_command(Command::GitStashPop)
            }
            KeyCode::Char('z') if ctrl => self.run_command(Command::GitStash),
            // File history.
            KeyCode::Char('h' | 'H') if ctrl => self.run_command(Command::GitViewFileHistory),
            // Minimap (kitty; legacy Ctrl+M is Enter), blame.
            KeyCode::Char('m' | 'M') if ctrl => self.run_command(Command::ToggleMinimap),
            KeyCode::Char('b' | 'B') if ctrl => self.run_command(Command::ToggleBlame),
            // File changes.
            KeyCode::Char('d' | 'D') if ctrl => self.run_command(Command::OpenChanges),
            // Compare conflicts.
            KeyCode::Char('c' | 'C')
                if ctrl
                    && !key.modifiers.contains(KeyModifiers::SHIFT)
                    && self.focus == Focus::Editor =>
            {
                self.run_command(Command::MergeCompare)
            }
            // Commit (kitty).
            KeyCode::Enter if ctrl => self.run_command(Command::GitCommit),
            // Pull, push.
            KeyCode::Down if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPull)
            }
            KeyCode::Up if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPush)
            }
            KeyCode::Char('s' | 'S') if plain => self.save_all(),
            KeyCode::Char('w' | 'W') if plain => self.run_command(Command::CloseAllEditors),
            // Find in Files, where kitty keeps Ctrl+Shift+F.
            KeyCode::Char('f' | 'F') if plain => self.run_command(Command::FindInFiles),
            KeyCode::Char('u' | 'U') if plain => self.run_command(Command::CloseSavedEditors),
            // Copy Relative Path: Shift+P, or VS Code's Ctrl+Shift+C where
            // it arrives (kitty's own copy takes it unless unmapped).
            KeyCode::Char('P') if !ctrl && !alt => self.run_command(Command::CopyRelativePath),
            KeyCode::Char('p') if plain && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::CopyRelativePath)
            }
            KeyCode::Char('c' | 'C')
                if ctrl && !alt && key.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.run_command(Command::CopyRelativePath)
            }
            KeyCode::Char('p' | 'P') if plain => self.run_command(Command::CopyPath),
            // Zoom the group (Shift; VS Code's Ctrl+K Ctrl+M is the minimap).
            KeyCode::Char('M') if !ctrl && !alt => {
                self.run_command(Command::ToggleMaximizeEditorGroup)
            }
            KeyCode::Char('m') if plain && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::ToggleMaximizeEditorGroup)
            }
            KeyCode::Char('m' | 'M') if plain => self.run_command(Command::ChangeLanguageMode),
            // Accept current, incoming or both.
            KeyCode::Char('c' | 'C') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptCurrent)
            }
            KeyCode::Char('i' | 'I') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptIncoming)
            }
            KeyCode::Char('b' | 'B') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptBoth)
            }
            KeyCode::Enter if plain => self.run_command(Command::KeepEditor),
            // Split down; legacy sends Ctrl+\ as Ctrl+4.
            KeyCode::Char('\\' | '4') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.split(true)
            }
            KeyCode::Char('k' | 'K') if plain => {
                if self.focus == Focus::Editor
                    && let Some(ed) = self.workspace.active_mut()
                {
                    ed.delete_lines();
                }
            }
            KeyCode::Esc => {}
            // Lone modifiers (kitty) don't end the chord.
            KeyCode::Modifier(_) => self.chord = true,
            code => {
                let name = match code {
                    KeyCode::Char(c) => c.to_uppercase().to_string(),
                    other => other.to_string(),
                };
                self.message = Some(format!(
                    "The key combination (Ctrl+K, {name}) is not a command"
                ));
            }
        }
    }

    /// Changed-on-disk prompt: Up / Down and Enter choose; Esc keeps yours.
    fn on_conflict_key(&mut self, key: KeyEvent, path: PathBuf) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let reload = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        let Some(index) = self.doc_index(&path) else {
            return;
        };
        let ed = &mut self.workspace.docs_mut()[index];
        self.message = Some(if !reload {
            format!("Kept your {}", ed.buffer.name())
        } else {
            match ed.reload() {
                Ok(()) => format!("Reloaded {}", ed.buffer.name()),
                Err(err) => format!("Cannot reload {}: {err}", ed.buffer.name()),
            }
        });
    }

    /// Asks about the next conflicting file if no prompt is open. Returns
    /// whether it did.
    fn ask_next_conflict(&mut self) -> bool {
        while self.prompt.is_none() && !self.conflicts.is_empty() {
            let path = self.conflicts.remove(0);
            let Some(index) = self.doc_index(&path) else {
                continue; // Closed meanwhile.
            };
            let name = self.workspace.docs()[index].buffer.name();
            self.prompt = Some(Prompt::choice(
                format!("{name} changed on disk"),
                &[
                    "Reload it (Ctrl+Z brings your changes back)",
                    "Keep yours (Ctrl+S writes them over it)",
                ],
            ));
            self.prompt_action = PromptAction::Conflict(path);
            self.workspace.activate_doc(index);
            self.focus = Focus::Editor;
            return true;
        }
        false
    }

    fn on_prompt_key(&mut self, key: KeyEvent) {
        match self.prompt_action.clone() {
            PromptAction::Conflict(path) => return self.on_conflict_key(key, path),
            PromptAction::Delete(path) => return self.on_delete_key(key, path),
            PromptAction::ResetSettings => return self.on_reset_settings_key(key),
            PromptAction::MoveEntry { source, dir } => {
                return self.on_move_entry_key(key, source, dir);
            }
            PromptAction::Discard(changes) => return self.on_discard_key(key, changes),
            PromptAction::CommitAll => return self.on_commit_all_key(key),
            PromptAction::ConfirmSync => return self.on_confirm_sync_key(key),
            PromptAction::ReplaceInFiles => return self.on_replace_in_files_key(key),
            PromptAction::ConfirmGit(op) => return self.on_confirm_git_key(key, op),
            PromptAction::RenameSymbol { path, line, col } => {
                if self.on_rename_symbol_key(key, path, line, col) {
                    return;
                }
            }
            PromptAction::StashMessage => {
                if self.on_stash_message_key(key) {
                    return;
                }
            }
            PromptAction::EncodingAction | PromptAction::Encoding { .. } => {
                return self.on_encoding_key(key);
            }
            PromptAction::NewEntry { .. } | PromptAction::Rename(_)
                if key.code == KeyCode::Enter =>
            {
                return self.accept_path_prompt();
            }
            _ => {}
        }
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let replace_armed = self.replace_armed.take();
        match key.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Char('q') if ctrl => self.prompt = None,
            KeyCode::Tab => prompt.complete(self.workspace.root()),
            KeyCode::Enter => {
                let typed = prompt.field.text.trim();
                if typed.is_empty() {
                    return;
                }
                let path = self.workspace.resolve(typed);
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned();
                if path.is_dir() {
                    self.message = Some(format!("{name} is a folder"));
                    return;
                }
                let own = self.workspace.active().and_then(|ed| ed.buffer.path());
                if path.exists()
                    && own != Some(path.as_path())
                    && replace_armed.as_ref() != Some(&path)
                {
                    self.message = Some(format!("{name} exists! Enter again to replace it"));
                    self.replace_armed = Some(path);
                    return;
                }
                match self.workspace.save_active_as(path.clone()) {
                    Ok(()) => {
                        self.prompt = None;
                        self.message = Some(format!("Recorded {name}"));
                        self.reveal_active();
                        self.refresh_git();
                    }
                    Err(err) => self.message = Some(format!("Save failed: {err}")),
                }
            }
            _ => {
                if edit_field(&mut prompt.field, key) {
                    prompt.edited();
                }
            }
        }
    }
}

/// A file's mtime.
fn stamp_of(path: Option<PathBuf>) -> Option<std::time::SystemTime> {
    std::fs::metadata(path?).ok()?.modified().ok()
}

/// `Ctrl+X`.
fn key_name(key: &KeyEvent) -> String {
    let mut name = String::new();
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        name.push_str("Ctrl+");
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        name.push_str("Alt+");
    }
    match key.code {
        KeyCode::Char(c) => name.extend(c.to_uppercase()),
        code => name.push_str(&code.to_string()),
    }
    name
}

/// Relative to the workspace when inside.
fn shown_in(path: &std::path::Path, root: &std::path::Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.display().to_string(),
        _ => path.display().to_string(),
    }
}

/// A file operation for the status bar.
fn describe(done: &Done, root: &std::path::Path) -> String {
    let shown = |path: &std::path::Path| shown_in(path, root);
    match done {
        Done::Created(path) => format!("Created {}", shown(path)),
        Done::Moved { from, to } => format!("Moved {} to {}", shown(from), shown(to)),
        Done::Removed(path) => format!("Moved {} to the trash", shown(path)),
    }
}

const DIFF_READ_ONLY: &str = "This diff is read-only: open the file to edit it";

fn read_only_message(ed: &Editor) -> String {
    format!(
        "{} is read-only: files over {} MB are too large to edit",
        ed.buffer.name(),
        crate::buffer::LARGE_FILE >> 20
    )
}

/// Whether an editor key edits (not moves, selects, copies or bracket jumps).
fn key_changes_text(key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End => false,
        KeyCode::PageUp | KeyCode::PageDown | KeyCode::Esc => false,
        KeyCode::Up | KeyCode::Down => alt && !ctrl,
        KeyCode::Char('a' | 'c' | '4' | '\\' | '|') if ctrl => false,
        KeyCode::Char('v' | 'V') if ctrl && alt => false,
        KeyCode::Char(_) if ctrl || alt => {
            matches!(
                key.code,
                KeyCode::Char('z' | 'Z' | 'y' | 'x' | 'v' | 'k' | 'K' | '/' | '7' | 'h')
            )
        }
        KeyCode::Char(_) | KeyCode::Enter | KeyCode::Tab | KeyCode::BackTab => true,
        KeyCode::Backspace | KeyCode::Delete => true,
        _ => false,
    }
}

fn replaced_message(count: usize) -> String {
    match count {
        1 => "Replaced 1 occurrence".into(),
        n => format!("Replaced {n} occurrences"),
    }
}

/// Edits a one-line input. Returns whether the text changed.
fn edit_field(field: &mut Field, key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Char(c) if !ctrl && !alt => {
            field.insert(c.encode_utf8(&mut [0; 4]));
            true
        }
        // Legacy terminals send Ctrl+Backspace as Ctrl+H.
        KeyCode::Backspace if ctrl || alt => field.delete_word(),
        KeyCode::Char('h') if ctrl => field.delete_word(),
        KeyCode::Backspace => field.backspace(),
        KeyCode::Delete => field.delete(),
        KeyCode::Left => {
            field.left();
            false
        }
        KeyCode::Right => {
            field.right();
            false
        }
        KeyCode::Home => {
            field.home();
            false
        }
        KeyCode::End => {
            field.end();
            false
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;

/// A letter typed with Caps Lock on as reported in kitty's "report all keys"
/// mode: as the key, lowercase.
fn caps_locked(mut key: KeyEvent) -> KeyEvent {
    use ratatui::crossterm::event::KeyEventState;
    let plain = !key
        .modifiers
        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SUPER);
    if let KeyCode::Char(c) = key.code
        && plain
        && key.state.contains(KeyEventState::CAPS_LOCK)
        && c.is_lowercase()
        && !key.modifiers.contains(KeyModifiers::SHIFT)
    {
        key.code = KeyCode::Char(c.to_uppercase().next().unwrap_or(c));
    }
    key
}
