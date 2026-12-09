//! Application loop, key bindings and mouse handling.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError},
    time::{Duration, Instant},
};

use notify::{RecursiveMode, Watcher};
use ratatui::{
    DefaultTerminal,
    crossterm::event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    layout::{Position, Rect},
};

use crate::{
    buffer::{DiskState, Encoding, LineEnding},
    clipboard::{Clip, Clipboard},
    commands::Command,
    diff::{DiffDoc, DiffKind},
    editor::{Editor, Resolution, ViewState},
    events::AppEvent,
    explorer::{self, Explorer},
    field::Field,
    fileops::{Done, FileOps},
    find::{Button, Find, Input},
    git::{self, ChangeKind, Git, LineCommit, LineMarker, Op},
    icons::{Activity, IconSet},
    keybindings::{self, Context, Keybindings, Lookup, Stroke},
    layout::{Areas, LayoutState},
    navigation::{Location, Navigation},
    prompt::Prompt,
    quick::{self, Mode, QuickOpen, Target},
    scm::ScmList,
    search::{Row, SearchView},
    session::{GroupState, Session, TabState},
    settings,
    shell::{self, Panel},
    ui,
    workspace::Workspace,
};

mod blame;
mod code_actions;
mod conflicts;
mod inlay_hints;
mod keys;
mod lsp;
mod mouse;
mod outline;
mod problems;
mod recent;
pub mod settings_tab;
mod snippets;
mod source_control;
mod stash;
mod themes;
mod tips;

pub use inlay_hints::hints_for;
pub use lsp::{COMPLETION_ROWS, wrap_lines};
pub use outline::OutlineSort;
pub use problems::{ProblemRow, severity_index};
pub use recent::{left_ago, tilde};
use source_control::CommitAction;
pub use source_control::ScmButton;

/// Presses this close together, on the same cell, make a double or triple
/// click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Editor,
    /// The terminal panel: keys go to its shell.
    Terminal,
}

/// The peek at a change, below its gutter marker: the change's index among
/// the file's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub path: PathBuf,
    pub hunk: usize,
}

/// The peek's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekButton {
    /// Stage Change: the change into the index.
    Stage,
    /// Revert Change: the indexed lines back in its place.
    Revert,
    Previous,
    Next,
    Close,
}

/// The active tab's buttons, right of its group's tabs: a diff's, or a
/// tracked file's history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffButton {
    OpenFile,
    ToggleInline,
    History,
    /// Alt+F5 / Shift+Alt+F5.
    NextChange,
    PreviousChange,
}

/// Where a diff was drawn: its new side's text, and the new line on each
/// row shown (`None`: filler or a removed line).
#[derive(Clone, Debug, Default)]
pub struct DiffHit {
    pub group: usize,
    pub area: Rect,
    pub text: Rect,
    pub lines: Vec<Option<usize>>,
}

/// The terminal panel's header buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelButton {
    New,
    Kill,
    Close,
    /// The Problems view's filter box.
    Filter,
    /// Shows or hides a severity in the Problems view: errors, warnings,
    /// infos.
    Severity(usize),
}

impl View {
    /// Where `at` would be without the inlay hints left of it on its row:
    /// on a hint, at the char it goes before.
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

/// Screen geometry from the last render, for mouse hit-testing.
#[derive(Default)]
pub struct View {
    pub areas: Areas,
    /// Line numbers plus text: clicks here place the cursor.
    pub editor_body: Rect,
    /// The text cells, right of the line numbers.
    pub editor_text: Rect,
    /// The rows of the sidebar's view (explorer tree or changes list), below
    /// its headers.
    pub sidebar_list: Rect,
    pub tabs: Vec<TabHit>,
    /// Each group's tab bar, as the wheel scrolls it.
    pub tab_bars: Vec<TabBar>,
    /// Each breadcrumb and the file or folder it stands for.
    pub breadcrumbs: Vec<(Rect, PathBuf)>,
    /// The breadcrumbs' symbols: the group, and where the symbol's name is.
    pub symbol_crumbs: Vec<(Rect, usize, (usize, usize))>,
    /// The status bar items that react to clicks.
    pub status_items: Vec<(Rect, StatusItem)>,
    /// Set when the visible lines are not all highlighted yet: the loop
    /// keeps drawing (each draw highlights for a few milliseconds) while no
    /// events arrive.
    pub highlight_pending: bool,
    /// Quick Open's result rows.
    pub quick_list: Rect,
    /// The gear's menu, its border included.
    pub menu: Rect,
    /// Help: About, its border included, and its buttons.
    pub about: Rect,
    pub about_buttons: Vec<(Rect, usize)>,
    /// The prompt, its border included, and the row of each choice or
    /// completion shown, by its index.
    pub prompt: Rect,
    pub prompt_rows: Vec<(Rect, usize)>,
    /// The Settings editor's parts.
    pub settings: settings_tab::SettingsHits,
    /// The find widget's buttons and inputs.
    pub find_hits: Vec<(Rect, Button)>,
    /// The explorer header's buttons.
    pub explorer_hits: Vec<(Rect, explorer::Action)>,
    /// The Outline header's buttons: Follow Cursor (`true`), Sort By.
    pub outline_hits: Vec<(Rect, bool)>,
    /// The Search view's input and toggles.
    pub search_hits: Vec<(Rect, Button)>,
    /// The Search view's title buttons.
    pub search_actions: Vec<(Rect, crate::search::Action)>,
    /// The Source Control view's input and buttons.
    pub scm_hits: Vec<(Rect, ScmButton)>,
    /// The Source Control Graph's commits.
    pub graph_list: Rect,
    /// Where the active editor's cursor was drawn: the popups' anchor.
    pub cursor_cell: Option<Position>,
    /// The panel's PROBLEMS and TERMINAL titles (`true`: Problems).
    pub panel_views: Vec<(Rect, bool)>,
    /// The Problems view's rows, by problem.
    pub problem_rows: Vec<(Rect, usize)>,
    /// Each editor group, in order.
    pub groups: Vec<GroupHit>,
    /// The split buttons at the right of each group's tabs.
    pub split_buttons: Vec<(Rect, usize)>,
    /// The diffs drawn, their buttons, and the peek's box and buttons.
    pub diff_hits: Vec<DiffHit>,
    pub diff_buttons: Vec<(Rect, usize, DiffButton)>,
    pub peek: Rect,
    pub peek_buttons: Vec<(Rect, PeekButton)>,
    /// The sticky lines over each editor's top rows: the row, its group
    /// and the line it shows.
    pub sticky: Vec<(Rect, usize, usize)>,
    /// Where the focused editor's line blame was drawn: a click opens its
    /// commit.
    pub blame: Option<Rect>,
    /// Where the lightbulb was drawn: a click shows the code actions.
    pub lightbulb: Option<Rect>,
    /// Where inlay hints were drawn, the text after each pushed right by
    /// its width.
    pub inlays: Vec<Rect>,
    /// Whether the welcome page's cassette was drawn turning: it is drawn
    /// again for its next frame.
    pub welcome_animating: bool,
    /// The welcome page's tapes: where each was drawn, its folder.
    pub tapes: Vec<(Rect, PathBuf)>,
    /// The merge conflicts' actions over each editor: where each was
    /// drawn, its group, its conflict's first line and what it does.
    pub conflict_actions: Vec<(Rect, usize, usize, crate::editor::ConflictAction)>,
    /// The terminal panel, its tabs, header buttons and screen.
    pub panel: Rect,
    pub panel_tabs: Vec<(Rect, usize)>,
    pub panel_buttons: Vec<(Rect, PanelButton)>,
    pub panel_screen: Rect,
    /// The minimap, and the first line it shows.
    pub minimap: Rect,
    pub minimap_top: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    /// The git branch: the branch picker.
    Branch,
    /// The commits to pull and to push: a click syncs.
    Sync,
    /// A branch with no upstream: a click publishes it.
    Publish,
    /// The errors and warnings: the Problems view.
    Problems,
    /// The active file's merge conflicts: the next one.
    Conflicts,
    /// `LF` / `CRLF`: converts the document to the other one.
    LineEnding,
    /// `UTF-8`: reopen or save in another encoding.
    Encoding,
    /// `Ln 3, Col 7`: Go to Line.
    Position,
    /// `Spaces: 4`: the indentation's actions.
    Indentation,
    /// `Rust`: Change Language Mode.
    Language,
    /// A part of the idle hint: its command.
    Run(Command),
    /// The ▶ PLAY / ● REC badge, and a language server's progress: only
    /// a hover.
    Badge,
    Progress,
}

/// What the mouse rests on that has a hover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverTarget {
    Tab {
        group: usize,
        index: usize,
    },
    Breadcrumb(PathBuf),
    /// An icon of the activity bar: what it is.
    Activity(crate::ui::ActivityHit),
    /// The text: diagnostics there, and the language server's hover.
    Text {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    /// A commit of the Source Control Graph: all about it.
    Commit(gix::ObjectId),
    /// A button: what it does (and its key), by where it is.
    Tip {
        area: Rect,
        lines: Vec<String>,
    },
    /// A git change marker in the gutter.
    Marker {
        file: PathBuf,
        marker: LineMarker,
        /// Where the line stood in the git base, to blame.
        base_line: Option<usize>,
    },
}

/// A commit's hover: its summary, who and when, its id, the rest of its
/// message (its first lines) and the branches and tags at it.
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

/// A hover: its target, where the mouse is, and once shown, its lines.
#[derive(Clone, Debug)]
pub struct Hover {
    pub target: HoverTarget,
    pub at: Position,
    since: Instant,
    pub shown: bool,
    pub lines: Vec<String>,
}

/// Where an editor group was drawn, for clicks in it.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroupHit {
    /// The whole group: tabs, breadcrumbs and editor.
    pub area: Rect,
    pub body: Rect,
    pub text: Rect,
    pub minimap: Rect,
    pub minimap_top: usize,
}

/// A group's tab bar: where it was drawn, its first tab shown, and the
/// furthest that can be first with the last tab still whole.
#[derive(Clone, Copy, Debug)]
pub struct TabBar {
    pub group: usize,
    pub area: Rect,
    pub first: usize,
    pub max_first: usize,
    /// With more tabs than fit: the `‹` and `›` at its ends, each a click
    /// scrolling a tab.
    pub arrows: Option<(Rect, Rect)>,
}

/// Where a tab was drawn.
#[derive(Clone, Copy, Debug)]
pub struct TabHit {
    pub group: usize,
    pub index: usize,
    pub area: Rect,
    /// The close button (or the unsaved-changes dot, which takes its place).
    pub close: Rect,
}

/// When documents save by themselves: VS Code's `files.autoSave`, set with
/// `VCRUST_AUTOSAVE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoSave {
    Off,
    /// The document being edited saves when the editor loses focus: another
    /// tab, the sidebar, or another window.
    OnFocusChange,
    /// Every document saves when the terminal window loses focus.
    OnWindowChange,
}

impl AutoSave {
    /// From `VCRUST_AUTOSAVE`: `off` (the default), `onFocusChange` or
    /// `onWindowChange`, in any case.
    /// `VCRUST_AUTOSAVE` where set, else the `files.autoSave` setting.
    pub fn from_settings(settings: &crate::settings::Settings) -> Self {
        let name = std::env::var("VCRUST_AUTOSAVE")
            .ok()
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| settings.auto_save.clone());
        match name.to_ascii_lowercase().as_str() {
            "onfocuschange" => Self::OnFocusChange,
            "onwindowchange" => Self::OnWindowChange,
            _ => Self::Off,
        }
    }
}

/// Which of a group's tabs to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabsToClose {
    Others,
    ToTheRight,
    All,
}

/// What the prompt box asks.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PromptAction {
    SaveAs,
    /// A new file or folder in the explorer.
    NewEntry {
        folder: bool,
    },
    Rename(PathBuf),
    /// Move to the trash, or cancel.
    Delete(PathBuf),
    /// Reopen with Encoding, or Save with Encoding.
    EncodingAction,
    /// The encoding to reopen in (`save`: to save in).
    Encoding {
        save: bool,
    },
    /// The file changed on disk under unsaved changes: reload or keep.
    Conflict(PathBuf),
    /// Discard these changes, or cancel.
    Discard(Vec<git::Change>),
    /// Nothing staged: stage everything and commit it, or cancel.
    CommitAll,
    /// Pull and push, or cancel.
    ConfirmSync,
    /// A graph commit's action (checkout, cherry-pick, revert), or a
    /// stash's drop, or cancel.
    ConfirmGit(git::Op),
    /// The message of the stash to make.
    StashMessage,
    /// The new name of the symbol at `line`, `col` of `path`.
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
    /// The find widget, over the active editor.
    pub find: Find,
    /// The Search view: search in files.
    pub search: SearchView,
    /// Where the cursor has been, for Alt+Left / Alt+Right.
    navigation: Navigation,
    /// The explorer's file operations, for Ctrl+Z there.
    file_ops: FileOps,
    /// A file or folder copied (or cut, `true`) in the explorer.
    file_clipboard: Option<(PathBuf, bool)>,
    /// What a press in the explorer took hold of, to drag.
    explorer_drag: Option<PathBuf>,
    /// The folder a dragged entry would go into, highlighted.
    pub drop_target: Option<PathBuf>,
    /// For work on threads of its own (the search in files).
    tx: Sender<AppEvent>,
    /// The integrated terminal.
    pub panel: Panel,
    /// Each diff tab's state, by file and what it compares.
    pub diffs: HashMap<(PathBuf, DiffKind), DiffDoc>,
    /// Diffs inline rather than side by side (`diffEditor.renderSideBySide`
    /// off).
    pub diff_inline: bool,
    /// The change peeked at, under its gutter marker.
    pub peek: Option<Peek>,
    /// A push, pull or fetch is running.
    remote_busy: bool,
    /// Legacy terminals send Ctrl+Backspace as Ctrl+H: there Ctrl+H deletes
    /// a word, and Ctrl+Alt+F opens replace instead (as on macOS).
    pub ctrl_h_is_backspace: bool,
    /// The view the sidebar shows: Explorer or Source Control.
    pub sidebar_view: Activity,
    pub layout: LayoutState,
    pub focus: Focus,
    pub view: View,
    /// Each group's tab bar as the wheel left it: its first tab, and the
    /// active tab then (another active tab brings the bar back to it).
    pub tab_scroll: Vec<Option<(usize, Option<usize>)>>,
    /// One-shot message shown in the status bar until the next key press.
    pub message: Option<String>,
    /// The prompt box, while it is open; it takes every key.
    pub prompt: Option<Prompt>,
    /// Quick Open, while it is open; it takes every key.
    pub quick: Option<QuickOpen>,
    /// While the theme picker shows its themes: the one to go back to.
    theme_preview: Option<usize>,
    /// The Source Control Graph's commits.
    pub graph: crate::scm_graph::GraphList,
    /// The old and new texts of the files opened from the graph, by file
    /// and commit.
    pub commit_texts: HashMap<(PathBuf, gix::ObjectId), (String, String)>,
    /// The gear's menu, while it is open; it takes every key.
    pub menu: Option<crate::menu::Menu>,
    /// The code actions the lightbulb stands for.
    line_actions: Option<code_actions::LineActions>,
    /// Where the lightbulb's actions were last asked for.
    code_action_asked: Option<crate::lsp::CodeActionSpot>,
    /// The code actions offered in the menu.
    pub code_action_choices: Vec<code_actions::ActionChoice>,
    /// The open files' inlay hints.
    pub inlay_hints: HashMap<PathBuf, inlay_hints::FileHints>,
    /// Since when the welcome page (no tab open) shows: its cassette's
    /// tape plays from then.
    pub welcome_since: Option<Instant>,
    /// The folders on the welcome page's shelf, read as it showed.
    pub welcome_recent: Vec<crate::session::Recent>,
    /// The folder of the tape whose menu is open.
    menu_tape: Option<PathBuf>,
    /// Help: About, while it shows; it takes every key.
    pub about: Option<crate::about::About>,
    /// The Settings editor's search, selection and input (its tab is the
    /// workspace's).
    pub settings_editor: crate::settings_editor::SettingsEditor,
    /// Files opened, the most recent first, for Quick Open.
    recent: Vec<PathBuf>,
    /// Commands run from the palette, the most recent first.
    recent_commands: Vec<Command>,
    /// What the prompt is asking for.
    prompt_action: PromptAction,
    /// Where the branch the picker names goes: a graph commit, or `HEAD`.
    branch_start: Option<gix::ObjectId>,
    /// Files changed on disk under unsaved changes, still to ask about.
    conflicts: Vec<PathBuf>,
    auto_save: AutoSave,
    /// The document being edited when the last event came: the editor has
    /// focus, and so has the window. With `onFocusChange` it saves when
    /// that changes.
    editing: Option<PathBuf>,
    window_focused: bool,
    /// Set after Ctrl+K: the next key finishes the chord.
    chord: bool,
    /// When the settings and keybindings files were last read, to read
    /// them again when saved.
    settings_stamp: Option<std::time::SystemTime>,
    /// settings.json: the config directory's (the tests' own).
    pub settings_path: Option<PathBuf>,
    keybindings_stamp: Option<std::time::SystemTime>,
    /// The hover under the mouse: waiting, or shown.
    pub hover: Option<Hover>,
    /// The current line's blame, at its end.
    blame: blame::LineBlame,
    /// The language servers.
    pub lsp: crate::lsp::Lsp,
    /// The completion popup, while it shows.
    pub completion: Option<lsp::Completion>,
    /// Each open file's symbols, from its language server.
    pub symbols: HashMap<PathBuf, outline::DocSymbols>,
    pub outline: outline::Outline,
    /// The signature popup, while it shows.
    pub signature: Option<lsp::SignatureHelp>,
    /// A save waiting for the server's formatting.
    pending_save: Option<lsp::PendingSave>,
    /// The terminal speaks the kitty keyboard protocol: Ctrl+Space is not
    /// Ctrl+`.
    pub keyboard_enhanced: bool,
    /// The user's keys, from keybindings.json.
    keybindings: Keybindings,
    /// The first key of a chord of the user's, waiting for the second.
    user_chord: Option<Stroke>,
    /// Watches the folders of the open files, wherever they are.
    doc_watcher: Option<Box<dyn Watcher>>,
    watched: HashSet<PathBuf>,
    /// Set after Enter in the prompt on a file that exists: Enter again on
    /// the same path replaces it.
    replace_armed: Option<PathBuf>,
    /// Set while the sidebar border is being dragged.
    resizing_sidebar: bool,
    /// Set while the minimap slider is dragged: where it was grabbed, in
    /// lines below the slider's top.
    minimap_grab: Option<isize>,
    /// Set while a press in the text is held: drags select.
    selecting_text: bool,
    /// The last press in the text, to count double and triple clicks.
    last_click: Option<(Instant, Position, u8)>,
    /// The last press on a tab or an explorer row, to tell a double click.
    last_press: Option<(Instant, Position)>,
    /// Set after Ctrl+Q with unsaved changes; a second Ctrl+Q quits.
    quit_armed: bool,
    /// Set after trying to close a tab with unsaved changes; closing the
    /// same tab again right away discards them.
    close_armed: Option<usize>,
    should_quit: bool,
    /// A folder to open once this one ends (Open Recent): `main` starts
    /// over in it.
    pub reopen: Option<PathBuf>,
    /// A folder asked for with unsaved changes, and the documents'
    /// revisions then: asked again without an edit since, it opens.
    open_armed: Option<(PathBuf, Vec<u64>)>,
    /// Where the sessions are (the platform's state directory).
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
            crate::lsp::builtin(),
        );
        let mut app = Self {
            panel: Panel::new(tx.clone()),
            diffs: HashMap::new(),
            diff_inline: false,
            peek: None,
            remote_busy: false,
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
            tx,
            ctrl_h_is_backspace: false,
            sidebar_view: Activity::Explorer,
            layout: LayoutState::default(),
            focus: Focus::Editor,
            view: View::default(),
            tab_scroll: Vec::new(),
            message: None,
            prompt: None,
            quick: None,
            theme_preview: None,
            menu: None,
            line_actions: None,
            code_action_asked: None,
            code_action_choices: Vec::new(),
            inlay_hints: HashMap::new(),
            welcome_since: None,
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
            window_focused: true,
            chord: false,
            settings_stamp: None,
            settings_path: settings::path(),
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

    /// Draws, then sleeps until events arrive; redraws only when one of them
    /// changed something.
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
                terminal.draw(|frame| ui::render(frame, self))?;
                crate::terminal::set_cursor_blinking(&settings::current().cursor_blinking);
            }
            // Block for one event, then drain the queue so a burst (fast
            // typing, mouse drags) costs a single redraw. While highlighting
            // is unfinished, draw again instead of waiting.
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
                .chain(self.welcome_wait())
                .min()
            {
                // A hover waiting for the mouse to rest, or the line's
                // blame for the cursor to: done when no event comes in time.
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

    /// How long until the welcome page's cassette's next frame, while it
    /// turns.
    fn welcome_wait(&self) -> Option<Duration> {
        let since = self.welcome_since.filter(|_| self.view.welcome_animating)?;
        Some(crate::ui::cassette::Tape::next_frame(since.elapsed()))
    }

    /// Returns whether the screen needs a redraw.
    fn handle(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        let redraw = match event {
            // Windows also reports key releases: act on presses and repeats.
            AppEvent::Input(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                self.on_key(key);
                true
            }
            AppEvent::Input(Event::Mouse(mouse)) => self.on_mouse(mouse),
            AppEvent::Input(Event::Resize(..)) => true,
            // The terminal's own paste (bracketed): one step of undo.
            AppEvent::Input(Event::Paste(text)) if let Some(quick) = &mut self.quick => {
                quick.field.insert(&text);
                quick.update();
                self.preview_line();
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.search_input_focused() => {
                let line = text.lines().next().unwrap_or_default();
                self.search.query.insert(line);
                self.search.start(self.workspace.root(), &self.tx);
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
            // Like VS Code, recheck git when the window gets focus again.
            AppEvent::Input(Event::FocusGained) => {
                self.window_focused = true;
                self.refresh_git();
                false
            }
            AppEvent::Input(Event::FocusLost) => {
                self.window_focused = false;
                if self.auto_save == AutoSave::OnWindowChange {
                    self.auto_save_all();
                }
                self.auto_save == AutoSave::OnWindowChange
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
        // Quick Open's line preview is not a move until it is accepted.
        if self.quick.is_none() {
            let here = self.location();
            self.navigation.track(here);
        }
        let saved = self.auto_save_on_focus_change();
        self.sync_watches();
        let asked = self.ask_next_conflict() || saved;
        if let Some(error) = self.explorer.take_error() {
            self.message = Some(error);
            return Ok(true);
        }
        Ok(redraw || asked)
    }

    /// Find keys: Ctrl+F opens the widget, Ctrl+H with replace (Ctrl+Alt+F
    /// where Ctrl+H is Ctrl+Backspace); while it shows, F3 / Shift+F3 step
    /// through the matches, Alt+C / Alt+W / Alt+R toggle case, whole word and
    /// regex, and Esc closes it. While it has focus it takes the typing:
    /// Enter steps (Shift: back), and in the replace input replaces;
    /// Ctrl+Alt+Enter replaces all, Tab goes between the inputs. Returns
    /// whether the key was for it.
    fn on_find_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let find = &mut self.find;
        let open = match key.code {
            KeyCode::Char('f' | 'F') if ctrl && alt => Some(true),
            KeyCode::Char('f' | 'F') if ctrl => Some(false),
            KeyCode::Char('h' | 'H') if ctrl && !self.ctrl_h_is_backspace => Some(true),
            _ => None,
        };
        if let Some(replacing) = open {
            find.open(ed, replacing);
            return true;
        }
        if !find.visible {
            return false;
        }
        match key.code {
            KeyCode::F(3) => {
                find.step(ed, !shift);
                return true;
            }
            KeyCode::Esc => {
                find.close();
                return true;
            }
            KeyCode::Char(c)
                if alt && !ctrl && matches!(c.to_ascii_lowercase(), 'c' | 'w' | 'r') =>
            {
                let option = match c.to_ascii_lowercase() {
                    'c' => &mut find.options.case,
                    'w' => &mut find.options.word,
                    _ => &mut find.options.regex,
                };
                *option = !*option;
                if find.focused {
                    find.search_from_origin(ed);
                }
                return true;
            }
            _ => {}
        }
        if !find.focused {
            return false;
        }
        let in_replace = find.replacing && find.input == Some(Input::Replace);
        match key.code {
            KeyCode::Enter if (alt && find.replacing || in_replace) && ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
            }
            KeyCode::Enter if alt && find.replacing => {
                let count = find.replace_all(ed);
                self.message = Some(replaced_message(count));
            }
            KeyCode::Enter if in_replace => find.replace_one(ed),
            KeyCode::Enter => {
                find.step(ed, !shift);
            }
            KeyCode::Tab | KeyCode::BackTab => find.switch_input(),
            KeyCode::Char('v') if ctrl => {
                if let Some(clip) = self.clipboard.paste() {
                    self.find_insert(&clip.text);
                }
            }
            _ => {
                if edit_field(find.field(), key) && !in_replace {
                    find.search_from_origin(ed);
                }
            }
        }
        true
    }

    /// Pasted text goes into the find widget's input with the keys, as one
    /// line.
    fn find_insert(&mut self, text: &str) {
        let find = &mut self.find;
        let line = text.lines().next().unwrap_or_default();
        find.field().insert(line);
        if find.input == Some(Input::Find)
            && let Some(ed) = self.workspace.active_mut()
        {
            find.search_from_origin(ed);
        }
    }

    fn click_find(&mut self, button: Button) {
        self.focus = Focus::Editor;
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let find = &mut self.find;
        match button {
            Button::ToggleReplace => {
                find.replacing = !find.replacing;
                find.input = Some(Input::Find);
            }
            Button::FindInput | Button::ReplaceInput => {
                find.focused = true;
                find.input = Some(if button == Button::FindInput {
                    Input::Find
                } else {
                    Input::Replace
                });
            }
            Button::Case => find.options.case = !find.options.case,
            Button::Word => find.options.word = !find.options.word,
            Button::Regex => find.options.regex = !find.options.regex,
            Button::Previous | Button::Next => {
                find.step(ed, button == Button::Next);
            }
            Button::Close => find.close(),
            Button::ReplaceOne | Button::ReplaceAll if ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
            }
            Button::ReplaceOne => find.replace_one(ed),
            Button::ReplaceAll => {
                let count = find.replace_all(ed);
                self.message = Some(replaced_message(count));
            }
        }
    }

    /// Ctrl+Q: quits; with unsaved changes, only when pressed again right
    /// after (`armed`).
    fn quit(&mut self, armed: bool) {
        if !self.workspace.any_dirty() || armed {
            self.should_quit = true;
        } else {
            self.quit_armed = true;
            self.message = Some("Unsaved changes! Ctrl+Q again to eject anyway".into());
        }
    }

    fn toggle_sidebar(&mut self) {
        self.layout.sidebar_visible = !self.layout.sidebar_visible;
        if !self.layout.sidebar_visible {
            self.focus = Focus::Editor;
        }
    }

    /// Runs a command from the palette or the keyboard shortcuts list.
    fn run_command(&mut self, command: Command) {
        if command.edits() {
            if self.workspace.active().is_none() {
                self.message = Some(format!("{}: open a file first", command.title()));
                return;
            }
            self.focus = Focus::Editor;
        }
        if command.changes_text() && self.refuse_read_only() {
            return;
        }
        match command {
            Command::NewFile => {
                self.workspace.new_untitled();
                self.focus = Focus::Editor;
            }
            Command::Save => self.save(),
            Command::SaveAs => self.open_save_as(),
            Command::SaveAll => self.save_all(),
            Command::CloseEditor => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, None);
                }
            }
            Command::Quit => self.quit(false),
            Command::OpenRecent => self.pick_recent_folder(),
            Command::QuickOpen => self.open_quick(""),
            Command::GoToLine => self.open_quick(":"),
            Command::ShowAllCommands => self.open_quick(">"),
            Command::KeyboardShortcuts => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            Command::NextEditor | Command::PreviousEditor => {
                let delta = if command == Command::NextEditor {
                    1
                } else {
                    -1
                };
                self.workspace.cycle(delta);
                self.reveal_active();
            }
            Command::ToggleSidebar => self.toggle_sidebar(),
            Command::ShowExplorer => self.show_explorer(),
            Command::ShowSourceControl => self.show_view(Activity::SourceControl),
            Command::ShowOutline => self.show_view(Activity::Outline),
            Command::OutlineFollowCursor => self.toggle_outline_follow(),
            Command::OutlineSortByPosition => self.sort_outline(OutlineSort::Position),
            Command::OutlineSortByName => self.sort_outline(OutlineSort::Name),
            Command::OutlineSortByCategory => self.sort_outline(OutlineSort::Category),
            Command::GoToSymbol => self.go_to_symbol(),
            Command::InsertSnippet => self.pick_snippet(),
            Command::ConfigureSnippets => self.configure_snippets(),
            Command::Fold | Command::Unfold | Command::ToggleFold => {
                if let Some(ed) = self.workspace.active_mut() {
                    let done = match command {
                        Command::Fold => ed.fold(),
                        Command::Unfold => ed.unfold(),
                        _ => ed.toggle_fold(),
                    };
                    if !done {
                        self.message = Some("No region to fold or unfold here".into());
                    }
                }
            }
            Command::FoldAll => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.fold_all();
                }
            }
            Command::UnfoldAll => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.unfold_all();
                }
            }
            Command::ExplorerNewFile => self.explorer_action(explorer::Action::NewFile),
            Command::ExplorerNewFolder => self.explorer_action(explorer::Action::NewFolder),
            Command::ExplorerCollapse => self.explorer_action(explorer::Action::CollapseAll),
            Command::ExplorerRename => self.open_rename(),
            Command::ExplorerDelete => self.ask_delete(),
            Command::FindInFiles => self.open_search(),
            Command::OpenSettings => self.open_settings_editor(),
            Command::SelectTheme => self.pick_theme(),
            Command::ShowAbout => {
                self.quick = None;
                self.prompt = None;
                self.menu = None;
                self.about = Some(crate::about::About::new(self.keyboard_enhanced));
            }
            Command::OpenSettingsJson => self.open_settings_json(),
            Command::OpenKeybindings => self.open_keybindings(),
            Command::ToggleMinimap => {
                let on = settings::current().minimap;
                self.set_setting("editor.minimap.enabled", Some((!on).into()));
            }
            Command::ToggleWordWrap => {
                let on = settings::current().word_wrap;
                let value = if on { "off" } else { "on" };
                self.set_setting("editor.wordWrap", Some(value.into()));
            }
            Command::KeepEditor => {
                if let Some(tab) = self.workspace.active_index() {
                    self.workspace.keep(tab);
                }
            }
            Command::ToggleBlame => {
                let on = settings::current().blame;
                self.set_setting("git.blame.editorDecoration.enabled", Some((!on).into()));
            }
            Command::ToggleTerminal => self.toggle_terminal(),
            // From Source Control, its selected file's.
            Command::OpenChanges if self.scm_file_focused() => self.open_selected_change(true),
            Command::OpenFileOfDiff if self.scm_file_focused() => {
                if let Some((change, _)) = self.scm.selected_file() {
                    self.open_file(change.path, true);
                }
            }
            Command::OpenChanges => self.open_changes(),
            Command::OpenFileOfDiff => self.open_file_of_diff(),
            Command::ToggleInlineDiff => self.diff_inline = !self.diff_inline,
            Command::NextChange => self.go_to_change(true),
            Command::PreviousChange => self.go_to_change(false),
            Command::NewTerminal => self.new_terminal(),
            Command::KillTerminal => self.kill_terminal(),
            Command::GoBack => self.navigate(false),
            Command::GoForward => self.navigate(true),
            Command::FocusEditor => self.focus_group(0),
            Command::FocusSecondGroup => self.focus_group(1),
            Command::FocusThirdGroup => self.focus_group(2),
            Command::SplitEditor => self.split(false),
            Command::SplitEditorDown => self.split(true),
            Command::ChangeLineEnding => self.click_status_item(StatusItem::LineEnding),
            Command::ChangeEncoding => self.click_status_item(StatusItem::Encoding),
            Command::GitCommit => self.commit(),
            Command::GitCheckout => self.pick_branch(false),
            Command::GitCreateBranch => self.pick_branch(true),
            Command::GitPush => self.run_git(Op::Push),
            Command::GitPull => self.run_git(Op::Pull),
            Command::GitFetch => self.run_git(Op::Fetch),
            Command::GitSync => self.run_git(Op::Sync),
            Command::GitPublish => self.run_git(Op::Publish),
            Command::FocusGraph => self.focus_graph(),
            Command::GitCopyCommitId => self.copy_commit(false),
            Command::GitCopyCommitMessage => self.copy_commit(true),
            Command::GitViewFileHistory => self.view_file_history(),
            Command::GitCheckoutDetached => self.commit_action(CommitAction::CheckoutDetached),
            Command::GitCreateBranchFrom => self.commit_action(CommitAction::CreateBranch),
            Command::GitCherryPick => self.commit_action(CommitAction::CherryPick),
            Command::GitRevertCommit => self.commit_action(CommitAction::Revert),
            Command::GitStash => self.ask_stash(),
            Command::GitStashPop => self.pick_stash(git::StashAction::Pop),
            Command::GitStashApply => self.pick_stash(git::StashAction::Apply),
            Command::GitStashDrop => self.pick_stash(git::StashAction::Drop),
            Command::MergeAcceptCurrent => self.accept_conflict(Resolution::Current, false),
            Command::MergeAcceptIncoming => self.accept_conflict(Resolution::Incoming, false),
            Command::MergeAcceptBoth => self.accept_conflict(Resolution::Both, false),
            Command::MergeAcceptAllCurrent => self.accept_conflict(Resolution::Current, true),
            Command::MergeAcceptAllIncoming => self.accept_conflict(Resolution::Incoming, true),
            Command::MergeAcceptAllBoth => self.accept_conflict(Resolution::Both, true),
            Command::MergeNext => self.go_to_conflict(true),
            Command::MergePrevious => self.go_to_conflict(false),
            Command::MergeCompare => self.compare_conflicts(),
            Command::GitStage => self.stage_target(),
            Command::GitUnstage => self.unstage_target(),
            Command::GitDiscard => self.discard_target(),
            Command::GitStageAll => self.click_scm(ScmButton::StageAll),
            Command::GitUnstageAll => self.click_scm(ScmButton::UnstageAll),
            Command::GitDiscardAll => self.click_scm(ScmButton::DiscardAll),
            Command::GitStageRanges => self.stage_hunks(None),
            Command::GoToDefinition => self.go_to_definition(),
            Command::FindReferences => self.find_references(),
            Command::RenameSymbol => self.rename_symbol(),
            Command::QuickFix => self.quick_fix(),
            Command::FormatDocument => {
                self.format_document(false);
            }
            Command::TriggerSuggest => self.trigger_suggest(),
            Command::TriggerParameterHints => self.request_signature(),
            Command::ShowHover => self.show_hover_at_cursor(),
            Command::NextProblem => self.go_to_problem(true),
            Command::PreviousProblem => self.go_to_problem(false),
            Command::ToggleProblems => self.toggle_problems(),
            Command::GitRevertRanges => self.revert_hunks(None),
            Command::CloseOtherEditors => self.close_tabs(TabsToClose::Others),
            Command::CloseEditorsToRight => self.close_tabs(TabsToClose::ToTheRight),
            Command::CloseAllEditors => self.close_tabs(TabsToClose::All),
            Command::CopyPath => self.copy_active_path(),
            Command::ChangeLanguageMode => self.pick_language(),
            Command::IndentUsingSpaces | Command::IndentUsingTabs => {
                let spaces = command == Command::IndentUsingSpaces;
                if let Some(ed) = self.workspace.active_mut() {
                    ed.set_indent_spaces(spaces);
                }
            }
            Command::ConvertIndentationToSpaces | Command::ConvertIndentationToTabs => {
                let spaces = command == Command::ConvertIndentationToSpaces;
                if let Some(ed) = self.workspace.active_mut() {
                    let lines = ed.convert_indentation(spaces);
                    let noun = if lines == 1 { "line" } else { "lines" };
                    self.message = Some(format!("Converted the indentation of {lines} {noun}"));
                }
            }
            Command::ChangeTabSize => self.pick_tab_size(),
            Command::SearchRefresh => self.search.start(self.workspace.root(), &self.tx),
            Command::SearchClear => {
                self.search.query = crate::field::Field::new("");
                self.search.start(self.workspace.root(), &self.tx);
            }
            Command::SearchCollapseAll => self.search.toggle_all(),
            Command::GitRefresh => {
                self.refresh_git();
                self.graph.reload(&self.git);
            }
            Command::ProblemsGoTo => self.click_problem(self.panel.problem_selected),
            Command::ProblemsCopyMessage => self.copy_problem_message(),
            Command::ExplorerCut => self.copy_entry(true),
            Command::ExplorerCopy => self.copy_entry(false),
            Command::ExplorerPaste => self.paste_entry(),
            Command::ExplorerOpenToSide => self.open_to_side(),
            Command::RevealInExplorer => self.reveal_in_explorer(),
            _ => self.run_edit_command(command),
        }
    }

    /// The commands that work on the active file's text.
    fn run_edit_command(&mut self, command: Command) {
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match command {
            Command::Undo => {
                ed.undo();
            }
            Command::Redo => {
                ed.redo();
            }
            Command::Cut => self.clipboard.copy(ed.cut()),
            Command::Copy => self.clipboard.copy(ed.copy()),
            Command::Paste => {
                if let Some(clip) = self.clipboard.paste() {
                    ed.paste(&clip);
                }
            }
            Command::SelectAll => ed.select_all(),
            Command::Find => self.find.open(ed, false),
            Command::Replace => self.find.open(ed, true),
            Command::FindNext | Command::FindPrevious => {
                if !self.find.visible {
                    self.find.open(ed, false);
                }
                self.find.step(ed, command == Command::FindNext);
            }
            Command::ToggleComment => ed.toggle_comment(),
            Command::GoToBracket => ed.go_to_bracket(),
            Command::DeleteLine => ed.delete_lines(),
            Command::MoveLineUp => ed.move_lines(true),
            Command::MoveLineDown => ed.move_lines(false),
            Command::CopyLineUp => ed.copy_lines(false),
            Command::CopyLineDown => ed.copy_lines(true),
            Command::InsertLineBelow => ed.insert_line(true),
            Command::InsertLineAbove => ed.insert_line(false),
            Command::IndentLine => ed.indent_lines(),
            Command::OutdentLine => ed.outdent(),
            _ => {}
        }
    }

    /// Ctrl+P: Quick Open, over whatever has focus; Ctrl+G opens it with
    /// `:`, to go to a line.
    fn open_quick(&mut self, text: &str) {
        self.prompt = None;
        let mut quick = QuickOpen::new(
            self.workspace.root(),
            text,
            self.recent.clone(),
            self.recent_commands.clone(),
        );
        if let Some(items) = self.symbol_items() {
            quick.set_symbols(items);
        }
        self.quick = Some(quick);
    }

    /// Closes Quick Open; a line it was showing gives way to the view
    /// before.
    fn close_quick(&mut self) {
        if let Some(state) = self.quick.take().and_then(|quick| quick.preview)
            && let Some(ed) = self.workspace.active_mut()
        {
            ed.restore_view(state);
        }
    }

    /// In line mode: shows the line typed, as VS Code previews it.
    fn preview_line(&mut self) {
        let Some(quick) = &mut self.quick else {
            return;
        };
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if quick.mode() != Mode::Line {
            if let Some(state) = quick.preview.take() {
                ed.restore_view(state);
            }
            return;
        }
        match quick.target_line(ed.buffer.len_lines()) {
            Some((line, col)) => {
                quick.preview.get_or_insert(ed.view_state());
                ed.go_to(line, col.unwrap_or(0));
            }
            None => {
                if let Some(state) = quick.preview.take() {
                    ed.restore_view(state);
                }
            }
        }
    }

    /// Quick Open's keys: typing filters, Up / Down (or Ctrl+P again) choose,
    /// Enter opens, Esc closes.
    fn on_quick_key(&mut self, key: KeyEvent) {
        let Some(quick) = &mut self.quick else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = quick::SHOWN as isize;
        match key.code {
            KeyCode::Esc => self.close_quick(),
            KeyCode::Char('q') if ctrl => self.close_quick(),
            KeyCode::Up => quick.move_selection(-1),
            KeyCode::Down => quick.move_selection(1),
            KeyCode::Char('p') if ctrl => quick.move_selection(1),
            KeyCode::PageUp => quick.move_selection(-page),
            KeyCode::PageDown => quick.move_selection(page),
            KeyCode::Enter => self.accept_quick(),
            _ => {
                if edit_field(&mut quick.field, key) {
                    quick.update();
                    self.preview_line();
                }
            }
        }
    }

    /// Opens the chosen file, at the typed line if there is one; in line
    /// mode, stays on the line shown.
    fn accept_quick(&mut self) {
        let Some(quick) = self.quick.take() else {
            return;
        };
        if quick.mode() == Mode::Line {
            if quick.preview.is_some() {
                self.focus = Focus::Editor;
            }
            return;
        }
        let Some(item) = quick.selected_item() else {
            // The new branch's name is still to type: the picker stays.
            if quick.mode() == Mode::Branches {
                self.quick = Some(quick);
            }
            return;
        };
        let path = match &item.target {
            Target::Command(command) => {
                let command = *command;
                self.recent_commands.retain(|&c| c != command);
                self.recent_commands.insert(0, command);
                self.recent_commands.truncate(20);
                return self.run_command(command);
            }
            Target::Branch { name, remote } => {
                let (name, remote) = (name.clone(), *remote);
                return self.run_git(Op::Checkout { name, remote });
            }
            Target::NewBranch(name) if name.is_empty() => {
                // Nothing typed yet: the picker asks for the name.
                let create = QuickOpen::branches(self.workspace.root(), Vec::new(), true);
                self.quick = Some(create);
                return;
            }
            Target::NewBranch(name) => {
                let at = self.branch_start.take().map(|id| id.to_string());
                return self.run_git(Op::CreateBranch {
                    name: name.clone(),
                    at,
                });
            }
            Target::Location { path, line, col } => {
                let (path, line, col) = (path.clone(), *line, *col);
                self.open_file(path.clone(), true);
                if let Some(ed) = self.workspace.active_mut()
                    && ed.buffer.path() == Some(path.as_path())
                {
                    ed.go_to(line, col);
                }
                return;
            }
            Target::CommitFile {
                commit,
                path,
                old_path,
            } => {
                let (commit, path, old_path) = (*commit, path.clone(), old_path.clone());
                return self.open_commit_path(commit, &path, old_path.as_deref(), true);
            }
            &Target::Stash { index, action } => return self.stash_action(index, action),
            Target::Snippet(body) => {
                let body = body.clone();
                self.focus = Focus::Editor;
                return self.insert_snippet(&body);
            }
            &Target::Theme(index) => return self.keep_theme(index),
            &Target::Language(language) => {
                self.focus = Focus::Editor;
                if let Some(ed) = self.workspace.active_mut() {
                    ed.set_language(language);
                }
                return;
            }
            &Target::TabSize(size) => {
                return self.set_setting("editor.tabSize", Some(size.into()));
            }
            Target::Folder(folder) => return self.open_folder(folder.clone()),
            Target::File(path) => path.clone(),
        };
        self.open_file(path, true);
        if let Some((line, col)) = quick.line()
            && let Some(ed) = self.workspace.active_mut()
        {
            ed.go_to(line - 1, col.map_or(0, |c| c - 1));
        }
    }

    /// While Quick Open shows: a click on a result opens it, anywhere else
    /// closes it; the wheel scrolls the results.
    fn on_quick_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let list = self.view.quick_list;
        let Some(quick) = &mut self.quick else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if list.contains(at) => {
                let row = quick.scroll + (at.y - list.y) as usize;
                if row < quick.items.len() {
                    quick.selected = row;
                    self.accept_quick();
                }
                true
            }
            MouseEventKind::Down(_) => {
                self.close_quick();
                true
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if list.contains(at) => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                quick.scroll_wheel(delta, list.height as usize);
                true
            }
            _ => false,
        }
    }

    /// Puts the active file first among the recent ones.
    /// Reads the settings file and puts it in force; an error leaves the
    /// settings as they were and says what is wrong.
    pub fn load_settings(&mut self) {
        self.settings_stamp = stamp_of(self.settings_path.clone());
        match settings::load(self.settings_path.as_deref()) {
            Ok(loaded) => self.put_settings_in_force(loaded),
            Err(err) => self.message = Some(err),
        }
    }

    fn put_settings_in_force(&mut self, settings: settings::Settings) {
        self.auto_save = AutoSave::from_settings(&settings);
        let excludes_changed = settings.files_exclude != settings::current().files_exclude;
        settings::apply(settings);
        if excludes_changed {
            self.explorer.reload();
        }
        // The graph turned on (or off): read (or not) from the start.
        if self.git.snapshot.refs_stamp != 0 {
            self.graph
                .refs_changed(self.git.snapshot.refs_stamp, &self.git);
        }
    }

    /// Sets `key` in settings.json, or takes it out with `None`, and puts
    /// the file's settings in force at once (not read again when its
    /// change is noticed).
    pub fn set_setting(&mut self, key: &str, value: Option<serde_json::Value>) {
        let Some(path) = self.settings_path.clone() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        match settings::write(&path, key, value.as_ref()) {
            Ok(written) => {
                self.settings_stamp = stamp_of(Some(path));
                self.put_settings_in_force(written);
            }
            Err(err) => self.message = Some(err),
        }
    }

    /// The mouse moved: a new target starts its wait; leaving one hides
    /// its hover. Returns whether to redraw.
    fn hover_at(&mut self, at: Position) -> bool {
        let target = self.hover_target(at);
        if let (Some(hover), Some(target)) = (&self.hover, &target)
            && &hover.target == target
        {
            return false;
        }
        let was_shown = self.hover.as_ref().is_some_and(|hover| hover.shown);
        self.hover = target.map(|target| Hover {
            target,
            at,
            since: Instant::now(),
            shown: false,
            lines: Vec::new(),
        });
        was_shown
    }

    /// What the mouse rests on that has a hover, if the settings show
    /// hovers of its kind.
    fn hover_target(&mut self, at: Position) -> Option<HoverTarget> {
        let target = self.find_hover_target(at)?;
        let settings = settings::current();
        let shown = match target {
            HoverTarget::Text { .. } => settings.editor_hover,
            _ => settings.workbench_hovers,
        };
        shown.then_some(target)
    }

    fn find_hover_target(&mut self, at: Position) -> Option<HoverTarget> {
        if self.quick.is_some()
            || self.prompt.is_some()
            || self.menu.is_some()
            || self.about.is_some()
        {
            return None;
        }
        let bar = self.view.areas.activity_bar;
        if bar.contains(at)
            && let Some(hit) = crate::ui::activity_at(bar, at)
        {
            return Some(HoverTarget::Activity(hit));
        }
        if let Some((area, text)) = self.button_tip(at) {
            return Some(HoverTarget::Tip {
                area,
                lines: vec![text],
            });
        }
        if let Some((area, lines)) = self.tape_tip(at) {
            return Some(HoverTarget::Tip { area, lines });
        }
        if let Some(area) = self.view.blame.filter(|r| r.contains(at))
            && let Some(lines) = self.blame_tip()
        {
            return Some(HoverTarget::Tip { area, lines });
        }
        if let Some((area, lines)) = self
            .row_tip(at)
            .or_else(|| self.problem_tip(at))
            .or_else(|| self.chevron_tip(at))
        {
            return Some(HoverTarget::Tip { area, lines });
        }
        if let Some(&(area, item)) = self.view.status_items.iter().find(|(r, _)| r.contains(at)) {
            let lines = self.status_tip(item);
            if !lines.is_empty() {
                return Some(HoverTarget::Tip { area, lines });
            }
        }
        let graph = self.view.graph_list;
        if self.sidebar_view == Activity::SourceControl
            && graph.contains(at)
            && let Some(crate::scm_graph::Item::Commit(i)) =
                self.graph.item_at((at.y - graph.y) as usize)
        {
            return Some(HoverTarget::Commit(self.graph.commits[i].id));
        }
        if let Some(tab) = self.view.tabs.iter().find(|tab| tab.area.contains(at)) {
            return Some(HoverTarget::Tab {
                group: tab.group,
                index: tab.index,
            });
        }
        if let Some((_, path)) = self.view.breadcrumbs.iter().find(|(r, _)| r.contains(at)) {
            return Some(HoverTarget::Breadcrumb(path.clone()));
        }
        // The text, where a server or a diagnostic has something to say.
        if let Some((path, line, col)) = self.text_at(at)
            && (self.lsp.has_server(&path) || !self.lsp.diagnostics(&path).is_empty())
        {
            return Some(HoverTarget::Text { path, line, col });
        }
        // The marker column: right of the line numbers, left of the
        // chevrons.
        let (group, hit) = self.view.groups.iter().enumerate().find(|(_, g)| {
            !g.text.is_empty()
                && at.x + 3 == g.text.x
                && (g.text.y..g.text.bottom()).contains(&at.y)
        })?;
        let row = (at.y - hit.text.y) as usize;
        self.workspace
            .with_group(group, |ed| {
                let line = ed.line_on_row(row)?;
                let marker = ed.line_markers().get(line).copied().flatten()?;
                Some(HoverTarget::Marker {
                    file: ed.buffer.path()?.to_path_buf(),
                    marker,
                    base_line: ed.git_base_line(line),
                })
            })
            .flatten()
    }

    /// How long until the waiting hover shows; `None` without one.
    fn hover_wait(&self) -> Option<Duration> {
        let hover = self.hover.as_ref().filter(|hover| !hover.shown)?;
        // `editor.hover.delay` for the text, `workbench.hover.delay` for
        // the rest.
        let settings = settings::current();
        let delay = match hover.target {
            HoverTarget::Text { .. } => settings.editor_hover_delay,
            _ => settings.workbench_hover_delay,
        };
        Some(Duration::from_millis(delay).saturating_sub(hover.since.elapsed()))
    }

    /// The mouse rested: the hover's text, a marker's commit asked of git.
    fn show_hover(&mut self) {
        let Some(hover) = &mut self.hover else {
            return;
        };
        hover.shown = true;
        if let HoverTarget::Text { path, line, col } = hover.target.clone() {
            let lines = self.text_hover_lines(&path, line, col);
            if let Some(hover) = &mut self.hover {
                hover.lines = lines;
            }
            return;
        }
        hover.lines = match &hover.target {
            HoverTarget::Text { .. } => Vec::new(),
            HoverTarget::Tab { group, index } => {
                let tab = self.workspace.group_tabs(*group).get(*index).copied();
                match tab {
                    Some(Some(doc)) => match self.workspace.docs()[doc].buffer.path() {
                        Some(path) => vec![path.display().to_string()],
                        None => {
                            let name = self.workspace.docs()[doc].buffer.name();
                            vec![format!("{name} (not saved yet)")]
                        }
                    },
                    // A commit's file: where, and which commit.
                    Some(None) if let Some(tab) = self.workspace.tab_commit(*group, *index) => {
                        let summary = self
                            .graph
                            .commits
                            .iter()
                            .find(|c| c.id == tab.commit)
                            .map(|c| c.summary.clone())
                            .unwrap_or_default();
                        vec![
                            format!("{} ({})", tab.path.display(), tab.commit.to_hex_with_len(7)),
                            summary,
                        ]
                    }
                    // The Settings editor: the file it writes.
                    Some(None) => match &self.settings_path {
                        Some(path) => vec!["Settings".into(), path.display().to_string()],
                        None => vec!["Settings".into()],
                    },
                    None => Vec::new(),
                }
            }
            HoverTarget::Breadcrumb(path) => vec![path.display().to_string()],
            HoverTarget::Tip { lines, .. } => lines.clone(),
            HoverTarget::Activity(hit) => {
                let mut lines = vec![
                    match hit {
                        crate::ui::ActivityHit::View(activity) => activity.title(),
                        crate::ui::ActivityHit::Manage => "Manage",
                    }
                    .to_string(),
                ];
                // What the badge counts.
                let count = self.git.snapshot.change_count();
                if *hit == crate::ui::ActivityHit::View(Activity::SourceControl) && count > 0 {
                    let noun = if count == 1 { "change" } else { "changes" };
                    lines.push(format!("{count} pending {noun}"));
                }
                lines
            }
            HoverTarget::Commit(id) => match self.graph.commits.iter().find(|c| c.id == *id) {
                Some(commit) => commit_lines(commit),
                None => Vec::new(),
            },
            HoverTarget::Marker {
                file,
                marker,
                base_line,
            } => {
                let what = match marker {
                    LineMarker::Added => "Added",
                    LineMarker::Modified => "Changed",
                    LineMarker::DeletedAbove | LineMarker::DeletedBelow => "Lines deleted",
                };
                let mut lines = vec![format!("{what}, not committed yet")];
                if let Some(line) = *base_line {
                    lines.push("Looking for the commit...".into());
                    self.git.blame(file.clone(), line);
                }
                lines
            }
        };
    }

    /// A line's commit came: shown in the hover still waiting for it.
    fn blamed(
        &mut self,
        file: PathBuf,
        line: usize,
        result: Result<Option<LineCommit>, String>,
    ) -> bool {
        let Some(hover) = &mut self.hover else {
            return false;
        };
        let HoverTarget::Marker {
            file: hovered,
            base_line,
            ..
        } = &hover.target
        else {
            return false;
        };
        if *hovered != file || *base_line != Some(line) || hover.lines.len() < 2 {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        hover.lines.truncate(1);
        match result {
            Ok(Some(commit)) => {
                hover.lines.push(format!(
                    "Was {} by {}, {}",
                    commit.id,
                    commit.author,
                    git::ago(commit.seconds, now)
                ));
                hover.lines.push(commit.summary);
            }
            Ok(None) => hover.lines.push("Was not committed either".into()),
            Err(err) => hover.lines.push(format!("Blame failed: {err}")),
        }
        true
    }

    /// Reads the keybindings file; an error keeps the keys as they were.
    pub fn load_keybindings(&mut self) {
        self.keybindings_stamp = stamp_of(keybindings::path());
        match keybindings::load() {
            Ok(loaded) => {
                crate::commands::set_user_keys(loaded.labels());
                self.keybindings = loaded;
            }
            Err(err) => self.message = Some(err),
        }
    }

    /// The settings or keybindings file saved (here or by another
    /// program): read again.
    fn check_settings(&mut self) {
        if stamp_of(self.settings_path.clone()) != self.settings_stamp {
            self.load_settings();
            if self.message.is_none() {
                self.message = Some("Settings applied".into());
            }
        }
        if stamp_of(keybindings::path()) != self.keybindings_stamp {
            self.load_keybindings();
            if self.message.is_none() {
                self.message = Some("Keybindings applied".into());
            }
        }
    }

    /// A key by the user's keybindings: returns whether it was theirs.
    /// Their chords take Ctrl+K's second key before the built-in ones.
    fn on_user_key(&mut self, key: KeyEvent) -> bool {
        if self.keybindings.is_empty() {
            return false;
        }
        let Some(stroke) = Stroke::from_event(&key) else {
            return false;
        };
        let context = match self.focus {
            // The Settings editor is no text: the editor's keys stay out.
            Focus::Editor if self.workspace.settings_active() => Context::Anywhere,
            Focus::Editor => Context::Editor,
            Focus::Sidebar if self.sidebar_view == Activity::Explorer => Context::Explorer,
            Focus::Sidebar | Focus::Terminal => Context::Anywhere,
        };
        let ctrl_k = Stroke::parse("ctrl+k");
        let pending = self.user_chord.take();
        let first = pending.clone().or(ctrl_k.clone().filter(|_| self.chord));
        match self.keybindings.lookup(first.as_ref(), &stroke, context) {
            Lookup::Run(command) => {
                self.run_command(command);
                true
            }
            Lookup::Freed => true,
            // Ctrl+K starts the built-in chords too: left to them.
            Lookup::Chord if Some(&stroke) == ctrl_k.as_ref() => false,
            Lookup::Chord => {
                self.message = Some(format!(
                    "({}) was pressed. Waiting for second key of chord...",
                    key_name(&key)
                ));
                self.user_chord = Some(stroke);
                true
            }
            Lookup::None if pending.is_some() => {
                self.message = Some("The key combination is not a command".into());
                true
            }
            Lookup::None => false,
        }
    }

    /// `Preferences: Open User Settings (JSON)`: the settings file, made
    /// from the template the first time.
    fn open_settings_json(&mut self) {
        let Some(path) = self.settings_path.clone() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        self.open_config(path, &settings::template());
    }

    /// `Preferences: Open Keyboard Shortcuts (JSON)`: the keybindings file,
    /// made from the template the first time.
    fn open_keybindings(&mut self) {
        let Some(path) = keybindings::path() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        self.open_config(path, keybindings::TEMPLATE);
    }

    fn open_config(&mut self, path: PathBuf, template: &str) {
        if !path.exists()
            && let Err(err) = crate::paths::write_atomically(&path, template.as_bytes())
        {
            self.message = Some(format!("Cannot make {}: {err}", path.display()));
            return;
        }
        self.open_file(path, true);
    }

    /// The folder as it is now, to come back to.
    pub fn session(&mut self) -> Session {
        let groups = self
            .workspace
            .layout()
            .into_iter()
            .map(|(tabs, active)| GroupState {
                tabs: tabs
                    .into_iter()
                    .map(|(path, view)| {
                        let (line, col) = view.cursor();
                        let (scroll_line, scroll_col) = view.scroll();
                        TabState {
                            path,
                            line,
                            col,
                            scroll_line,
                            scroll_col,
                        }
                    })
                    .collect(),
                active,
            })
            .collect();
        let sidebar_view = match self.sidebar_view {
            Activity::Explorer => "explorer",
            Activity::Search => "search",
            Activity::SourceControl => "scm",
            Activity::Outline => "outline",
        };
        Session {
            root: self.workspace.root().to_path_buf(),
            groups,
            focused: self.workspace.focused_group(),
            stacked: self.workspace.stacked(),
            sidebar_visible: self.layout.sidebar_visible,
            sidebar_width: self.layout.sidebar_width(),
            sidebar_view: sidebar_view.into(),
            expanded: self.explorer.expanded(),
            recent: self.recent.clone(),
            outline_follow_cursor: Some(self.outline.follow_cursor),
            outline_sort: self.outline.sort.name().into(),
        }
    }

    /// Opens the folder as it was left: its tabs where their cursors were,
    /// the sidebar and the explorer's open folders.
    pub fn restore_session(&mut self) {
        if let Some(session) = Session::load(self.workspace.root()) {
            self.apply_session(session);
        }
    }

    fn apply_session(&mut self, session: Session) {
        let layout = session
            .groups
            .into_iter()
            .map(|group| {
                let tabs = group
                    .tabs
                    .into_iter()
                    .map(|tab| {
                        let view =
                            ViewState::at(tab.line, tab.col, tab.scroll_line, tab.scroll_col);
                        (tab.path, view)
                    })
                    .collect();
                (tabs, group.active)
            })
            .collect();
        self.workspace
            .restore_layout(layout, session.focused, session.stacked);
        self.layout.sidebar_visible = session.sidebar_visible;
        if session.sidebar_width > 0 {
            self.layout.set_sidebar_width(session.sidebar_width);
        }
        self.sidebar_view = match session.sidebar_view.as_str() {
            "search" => Activity::Search,
            "scm" => Activity::SourceControl,
            "outline" => Activity::Outline,
            _ => Activity::Explorer,
        };
        self.explorer.restore_expanded(session.expanded);
        self.outline.follow_cursor = session.outline_follow_cursor.unwrap_or(true);
        self.outline.sort = OutlineSort::from_name(&session.outline_sort);
        self.recent = session.recent.into_iter().filter(|p| p.is_file()).collect();
        self.reveal_active();
        self.refresh_git();
    }

    fn track_recent(&mut self) {
        let Some(path) = self.workspace.active().and_then(|ed| ed.buffer.path()) else {
            return;
        };
        if self.recent.first().map(PathBuf::as_path) != Some(path) {
            let path = path.to_path_buf();
            self.recent.retain(|p| p != &path);
            self.recent.insert(0, path);
            self.recent.truncate(50);
        }
    }

    fn click_status_item(&mut self, item: StatusItem) {
        if item == StatusItem::Branch {
            return self.pick_branch(false);
        }
        if item == StatusItem::Sync {
            return self.confirm_sync();
        }
        if item == StatusItem::Publish {
            return self.run_git(Op::Publish);
        }
        if item == StatusItem::Problems {
            return self.toggle_problems();
        }
        if item == StatusItem::Conflicts {
            self.focus = Focus::Editor;
            return self.go_to_conflict(true);
        }
        if item == StatusItem::Position {
            return self.run_command(Command::GoToLine);
        }
        if item == StatusItem::Indentation {
            return self.pick_indentation();
        }
        if item == StatusItem::Language {
            return self.run_command(Command::ChangeLanguageMode);
        }
        if let StatusItem::Run(command) = item {
            return self.run_command(command);
        }
        if item == StatusItem::LineEnding && self.refuse_read_only() {
            return;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match item {
            StatusItem::Branch
            | StatusItem::Sync
            | StatusItem::Publish
            | StatusItem::Problems
            | StatusItem::Conflicts
            | StatusItem::Position
            | StatusItem::Indentation
            | StatusItem::Language
            | StatusItem::Run(_)
            | StatusItem::Badge
            | StatusItem::Progress => {}
            StatusItem::Encoding => {
                self.prompt = Some(Prompt::choice(
                    "Select Action",
                    &["Reopen with Encoding", "Save with Encoding"],
                ));
                self.prompt_action = PromptAction::EncodingAction;
            }
            StatusItem::LineEnding => {
                let ending = match ed.buffer.line_ending() {
                    LineEnding::Lf => LineEnding::Crlf,
                    LineEnding::Crlf => LineEnding::Lf,
                };
                ed.set_line_ending(ending);
                self.message = Some(format!("Line endings changed to {}", ending.label()));
            }
        }
    }

    /// A path as the prompt shows it: relative to the workspace when in it.
    fn shown_path(&self, path: &std::path::Path) -> String {
        match path.strip_prefix(self.workspace.root()) {
            Ok(relative) => relative.display().to_string(),
            Err(_) => path.display().to_string(),
        }
    }

    /// The explorer header's buttons: New File and New Folder ask for a
    /// path in the selected folder; Collapse closes every folder.
    fn explorer_action(&mut self, action: explorer::Action) {
        self.show_explorer();
        if action == explorer::Action::CollapseAll {
            return self.explorer.collapse_all();
        }
        let folder = action == explorer::Action::NewFolder;
        let dir = self.explorer.target_dir();
        let mut text = self.shown_path(&dir);
        if !text.is_empty() {
            text.push(std::path::MAIN_SEPARATOR);
        }
        let title = if folder { "New Folder" } else { "New File" };
        self.prompt = Some(Prompt::new(title, text));
        self.prompt_action = PromptAction::NewEntry { folder };
    }

    /// F2 in the explorer: a new name (or place) for the selected entry.
    fn open_rename(&mut self) {
        let Some(entry) = self.explorer.selected_entry() else {
            return;
        };
        let path = entry.path.clone();
        let title = format!("Rename {}", entry.name);
        self.prompt = Some(Prompt::new(title, self.shown_path(&path)));
        self.prompt_action = PromptAction::Rename(path);
    }

    /// Delete in the explorer: to the trash, once confirmed, as VS Code
    /// asks (`explorer.confirmDelete`).
    fn ask_delete(&mut self) {
        let Some(entry) = self.explorer.selected_entry() else {
            return;
        };
        let what = if entry.is_dir {
            "the folder and its contents"
        } else {
            "the file"
        };
        self.prompt = Some(Prompt::choice(
            format!("Delete '{}'?", entry.name),
            &[
                &format!("Move {what} to the trash (Ctrl+Z restores it)"),
                "Cancel",
            ],
        ));
        self.prompt_action = PromptAction::Delete(entry.path.clone());
    }

    fn copy_entry(&mut self, cut: bool) {
        if let Some(entry) = self.explorer.selected_entry() {
            let verb = if cut { "Cut" } else { "Copied" };
            self.message = Some(format!("{verb} {}: Ctrl+V pastes it", entry.name));
            self.file_clipboard = Some((entry.path.clone(), cut));
        }
    }

    /// Ctrl+V in the explorer: the copied entry into the selected folder
    /// (a free name if taken), or the cut one moved there.
    fn paste_entry(&mut self) {
        let Some((source, cut)) = self.file_clipboard.clone() else {
            return;
        };
        let dir = self.explorer.target_dir();
        if cut {
            if source.parent() == Some(dir.as_path()) {
                return;
            }
            self.file_clipboard = None;
            let result = self.file_ops.move_into(&source, &dir);
            self.apply_file_op(result, "move");
        } else {
            let result = self.file_ops.copy_into(&source, &dir);
            self.apply_file_op(result, "paste");
        }
    }

    /// Ctrl+Z in the explorer: the last file operation taken back.
    fn undo_file_op(&mut self) {
        if !self.file_ops.can_undo() {
            self.message = Some("No file operation to undo".into());
            return;
        }
        match self.file_ops.undo() {
            Ok(Some(done)) => {
                self.follow_file_op(&done);
                let root = self.workspace.root();
                self.message = Some(match &done {
                    Done::Created(path) => format!("Restored {}", shown_in(path, root)),
                    Done::Removed(path) => format!("Undid creating {}", shown_in(path, root)),
                    Done::Moved { from, to } => format!(
                        "Moved {} back to {}",
                        shown_in(from, root),
                        shown_in(to, root)
                    ),
                });
            }
            Ok(None) => {}
            Err(err) => self.message = Some(format!("Cannot undo: {err}")),
        }
    }

    /// Reports an operation's result and follows what it changed.
    fn apply_file_op(&mut self, result: std::io::Result<Done>, verb: &str) {
        match result {
            Ok(done) => {
                self.follow_file_op(&done);
                self.message = Some(describe(&done, self.workspace.root()));
            }
            Err(err) => self.message = Some(format!("Cannot {verb}: {err}")),
        }
    }

    /// Open tabs move with their files; the explorer shows the change at
    /// once, the new place selected.
    fn follow_file_op(&mut self, done: &Done) {
        let changed: Vec<PathBuf> = match done {
            Done::Created(path) | Done::Removed(path) => vec![path.clone()],
            Done::Moved { from, to } => {
                for ed in self.workspace.docs_mut() {
                    let moved = ed
                        .buffer
                        .path()
                        .and_then(|path| path.strip_prefix(from).ok())
                        .map(|rest| {
                            if rest.as_os_str().is_empty() {
                                to.clone()
                            } else {
                                to.join(rest)
                            }
                        });
                    if let Some(path) = moved {
                        ed.moved_to(path);
                    }
                }
                vec![from.clone(), to.clone()]
            }
        };
        let mut paths = changed.clone();
        paths.extend(changed.iter().filter_map(|p| p.parent().map(PathBuf::from)));
        self.explorer.files_changed(&paths);
        match done {
            Done::Created(path) | Done::Moved { to: path, .. } => self.explorer.reveal(path),
            Done::Removed(_) => {}
        }
        self.refresh_git();
    }

    fn show_explorer(&mut self) {
        self.show_view(Activity::Explorer);
    }

    fn show_view(&mut self, view: Activity) {
        // The Outline opens on the symbol the cursor is in.
        if view == Activity::Outline
            && let Some(row) = self.outline_cursor_row()
        {
            self.outline.selected = row;
        }
        self.sidebar_view = view;
        self.layout.sidebar_visible = true;
        self.focus = Focus::Sidebar;
    }

    /// Clicking the shown view's icon hides the sidebar, as in VS Code;
    /// the gear opens its menu, or closes it.
    fn click_activity(&mut self, hit: crate::ui::ActivityHit) {
        let activity = match hit {
            crate::ui::ActivityHit::View(activity) => activity,
            crate::ui::ActivityHit::Manage => {
                self.menu = match self.menu {
                    Some(_) => None,
                    None => Some(crate::menu::Menu::manage()),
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

    fn search_input_focused(&self) -> bool {
        self.focus == Focus::Sidebar
            && self.sidebar_view == Activity::Search
            && self.layout.sidebar_visible
            && self.search.in_input
    }

    /// Ctrl+Shift+F: the Search view, the keys in its input. A selection
    /// within a line becomes the query, as VS Code seeds it.
    fn open_search(&mut self) {
        let seed = self
            .workspace
            .active()
            .filter(|_| self.focus == Focus::Editor)
            .and_then(|ed| match ed.selection() {
                Some((start, end)) if start.line == end.line => ed.selected_text(),
                _ => None,
            });
        self.show_view(Activity::Search);
        self.search.in_input = true;
        match seed {
            Some(seed) if seed != self.search.query.text => {
                self.search.query.set_selected(seed);
                self.search.start(self.workspace.root(), &self.tx);
            }
            _ => {
                let text = std::mem::take(&mut self.search.query.text);
                self.search.query.set_selected(text);
            }
        }
    }

    /// The Search view's keys. In the input: typing searches, Alt+C / Alt+W
    /// / Alt+R toggle case, whole word and regex, Enter searches again, Down
    /// goes to the results. In the results: Enter opens a match (Space
    /// keeps the focus here), Left / Right fold a file, typing goes back to
    /// the input.
    fn on_search_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let search = &mut self.search;
        let root = self.workspace.root().to_path_buf();
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Char(c)
                if alt && !ctrl && matches!(c.to_ascii_lowercase(), 'c' | 'w' | 'r') =>
            {
                let option = match c.to_ascii_lowercase() {
                    'c' => &mut search.options.case,
                    'w' => &mut search.options.word,
                    _ => &mut search.options.regex,
                };
                *option = !*option;
                search.start(&root, &self.tx);
            }
            _ if search.in_input => match key.code {
                KeyCode::Enter => search.start(&root, &self.tx),
                KeyCode::Down => {
                    search.enter_results();
                }
                KeyCode::Char('v') if ctrl => {
                    if let Some(clip) = self.clipboard.paste() {
                        let line = clip.text.lines().next().unwrap_or_default().to_string();
                        search.query.insert(&line);
                        search.start(&root, &self.tx);
                    }
                }
                _ => {
                    if edit_field(&mut search.query, key) {
                        search.start(&root, &self.tx);
                    }
                }
            },
            KeyCode::Up => search.move_selection(-1),
            KeyCode::Down => search.move_selection(1),
            KeyCode::PageUp => search.page(-1),
            KeyCode::PageDown => search.page(1),
            KeyCode::Home => search.move_selection(isize::MIN / 2),
            KeyCode::End => search.move_selection(isize::MAX / 2),
            KeyCode::Left | KeyCode::Right => {
                let expand = key.code == KeyCode::Right;
                match search.selected_row() {
                    Some(Row::File(file)) if search.is_collapsed(file) == expand => {
                        search.toggle(file)
                    }
                    Some(Row::Match(file, _)) if !expand => search.toggle(file),
                    _ => {}
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => match search.selected_row() {
                Some(Row::File(file)) => search.toggle(file),
                Some(row) => self.open_search_row(row, key.code == KeyCode::Enter),
                None => {}
            },
            KeyCode::Char(c) if !ctrl && !alt => {
                search.in_input = true;
                search.query.end();
                search.query.insert(c.encode_utf8(&mut [0; 4]));
                search.start(&root, &self.tx);
            }
            _ => {}
        }
    }

    /// Opens a match's file with the match selected.
    fn open_search_row(&mut self, row: Row, focus_editor: bool) {
        let Some((file, found)) = self.search.row_match(row) else {
            return;
        };
        let (path, line, range) = (file.path.clone(), found.line, found.range.clone());
        self.open_file_preview(path, focus_editor);
        if let Some(ed) = self.workspace.active_mut()
            && line < ed.buffer.len_lines()
        {
            let start = ed
                .buffer
                .char_idx(line, range.start.min(ed.buffer.line_len(line)));
            let end = ed
                .buffer
                .char_idx(line, range.end.min(ed.buffer.line_len(line)));
            ed.select_range(start..end);
        }
    }

    fn click_search(&mut self, button: Button) {
        self.show_view(Activity::Search);
        let search = &mut self.search;
        match button {
            Button::Case => search.options.case = !search.options.case,
            Button::Word => search.options.word = !search.options.word,
            Button::Regex => search.options.regex = !search.options.regex,
            _ => {
                search.in_input = true;
                return;
            }
        }
        search.start(self.workspace.root(), &self.tx);
    }

    /// Starts a git status run that also loads the open files' indexed
    /// content, for their gutter markers.
    fn refresh_git(&mut self) {
        let files = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path().map(PathBuf::from))
            .collect();
        self.git.refresh(files);
    }

    fn apply_git_snapshot(&mut self) {
        self.forget_blame();
        self.graph
            .refs_changed(self.git.snapshot.refs_stamp, &self.git);
        let snapshot = &self.git.snapshot;
        for doc in self.workspace.docs_mut() {
            if let Some(base) = doc.buffer.path().and_then(|p| snapshot.bases.get(p)) {
                doc.set_git_base(base.clone());
            }
        }
        self.scm.update(snapshot);
    }

    /// Opens the selected change, as VS Code's Source Control does: a
    /// changed file as a diff (against the index; a staged one, the index
    /// against `HEAD`), a new one as itself. A deleted file has nothing to
    /// open.
    fn open_selected_change(&mut self, focus_editor: bool) {
        if self.open_stash_row(focus_editor) {
            return;
        }
        let Some((change, staged)) = self.scm.selected_file() else {
            return;
        };
        let path = change.path;
        if !path.exists() {
            let name = path.file_name().unwrap_or(path.as_os_str());
            self.message = Some(format!("{} is deleted", name.to_string_lossy()));
            return;
        }
        let kind = match change.kind {
            // A file in conflict is resolved in itself, its markers' actions
            // over each conflict.
            ChangeKind::Conflict if !staged => None,
            ChangeKind::Modified | ChangeKind::Renamed | ChangeKind::Conflict => Some(if staged {
                DiffKind::Staged
            } else {
                DiffKind::WorkingTree
            }),
            ChangeKind::Added if staged => Some(DiffKind::Staged),
            _ => None,
        };
        match kind {
            Some(kind) => self.open_diff(path, kind, focus_editor),
            None => self.open_file(path, focus_editor),
        }
    }

    /// Opens a diff tab of `path`.
    fn open_diff(&mut self, path: PathBuf, kind: DiffKind, focus_editor: bool) {
        match self.workspace.open_diff(&path, kind) {
            Ok(()) => {
                self.peek = None;
                self.reveal_active();
                self.refresh_git();
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// The file and what it compares, of the diff tab active in `group`.
    fn diff_key(&self, group: usize) -> Option<(PathBuf, DiffKind)> {
        let kind = self.workspace.group_diff(group)?;
        Some((self.workspace.group_diff_path(group)?, kind))
    }

    /// Git: Open Changes: the active file against the index.
    fn open_changes(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        match (ed.buffer.path(), ed.git_base()) {
            (Some(path), Some(_)) => {
                let path = path.to_path_buf();
                self.open_diff(path, DiffKind::WorkingTree, true);
            }
            _ => self.message = Some(format!("{} is not tracked by git", ed.buffer.name())),
        }
    }

    /// Git: Open File: from a diff, the file itself, at the line shown.
    fn open_file_of_diff(&mut self) {
        let group = self.workspace.focused_group();
        let Some(key) = self.diff_key(group) else {
            self.message = Some("Git: Open File works from a diff".into());
            return;
        };
        let line = match key.1 {
            DiffKind::WorkingTree => self.workspace.active().map(|ed| ed.cursor().line),
            DiffKind::Staged | DiffKind::Commit(_) | DiffKind::Conflicts => {
                self.diffs.get(&key).and_then(|doc| {
                    let row = doc.current.unwrap_or(doc.scroll);
                    doc.rows[row.min(doc.rows.len().saturating_sub(1))..]
                        .iter()
                        .find_map(|row| row.new)
                })
            }
        };
        self.open_file(key.0, true);
        if let (Some(line), Some(ed)) = (line, self.workspace.active_mut()) {
            ed.go_to(line, 0);
        }
    }

    /// Alt+F5 / Shift+Alt+F5: the next or previous change, the peek
    /// following it while open.
    fn go_to_change(&mut self, forward: bool) {
        let group = self.workspace.focused_group();
        if self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            let Some(doc) = self
                .diff_key(group)
                .and_then(|key| self.diffs.get_mut(&key))
            else {
                return;
            };
            let starts = doc.hunk_rows();
            let (Some(&first), Some(&last)) = (starts.first(), starts.last()) else {
                self.message = Some("No changes".into());
                return;
            };
            let row = match (doc.current, forward) {
                (None, true) => first,
                (None, false) => last,
                (Some(at), true) => starts.iter().copied().find(|&r| r > at).unwrap_or(first),
                (Some(at), false) => starts.iter().copied().rfind(|&r| r < at).unwrap_or(last),
            };
            doc.reveal(row);
            return;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match ed.go_to_change(forward) {
            Some((index, _)) => {
                if let Some(peek) = &mut self.peek {
                    peek.hunk = index;
                }
            }
            None => self.message = Some("No changes".into()),
        }
    }

    /// A click on a gutter marker peeks at the change (again: closes it).
    /// A press on the chevrons' column (or the space after it), right of
    /// the markers: the region starting on that line folds or unfolds.
    fn press_chevron(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(text) = self.view.groups.get(group).map(|g| g.text) else {
            return false;
        };
        let column = at.x + 2 == text.x || at.x + 1 == text.x;
        if text.is_empty() || !column || !(text.y..text.bottom()).contains(&at.y) {
            return false;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        match ed.line_on_row((at.y - text.y) as usize) {
            Some(line) => ed.toggle_fold_at(line),
            None => false,
        }
    }

    fn press_marker(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(text) = self.view.groups.get(group).map(|g| g.text) else {
            return false;
        };
        if text.is_empty() || at.x + 3 != text.x || !(text.y..text.bottom()).contains(&at.y) {
            return false;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let Some(line) = ed.line_on_row((at.y - text.y) as usize) else {
            return false;
        };
        if ed.line_markers().get(line).copied().flatten().is_none() {
            return false;
        }
        let lines = ed.buffer.len_lines();
        let Some(hunk) = ed
            .change_hunks()
            .iter()
            .position(|h| h.touches(line, lines))
        else {
            return false;
        };
        let Some(path) = ed.buffer.path().map(PathBuf::from) else {
            return false;
        };
        let peek = Peek { path, hunk };
        self.peek = (self.peek.as_ref() != Some(&peek)).then_some(peek);
        true
    }

    /// A staged diff is read-only: keys scroll it, or go between changes.
    fn on_staged_diff_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let group = self.workspace.focused_group();
        let Some(doc) = self
            .diff_key(group)
            .and_then(|key| self.diffs.get_mut(&key))
        else {
            return;
        };
        let page = doc.height.max(2) as isize - 1;
        match key.code {
            KeyCode::Up => doc.scroll_by(-1),
            KeyCode::Down => doc.scroll_by(1),
            KeyCode::PageUp => doc.scroll_by(-page),
            KeyCode::PageDown => doc.scroll_by(page),
            KeyCode::Home if ctrl => doc.scroll = 0,
            KeyCode::End if ctrl => doc.scroll_by(isize::MAX / 2),
            KeyCode::Left => doc.scroll_vcol = doc.scroll_vcol.saturating_sub(4),
            KeyCode::Right => doc.scroll_vcol += 4,
            KeyCode::Home => doc.scroll_vcol = 0,
            _ if key_changes_text(key) => {
                self.message = Some(DIFF_READ_ONLY.into());
            }
            _ => {}
        }
    }

    /// Closes a tab. One with unsaved changes needs a second close, right
    /// after the first (`armed` is the tab the previous action armed).
    /// Ctrl+\ / Ctrl+K Ctrl+\: the file in a new group beside (or
    /// below) the focused one.
    fn split(&mut self, stacked: bool) {
        if self.workspace.active().is_none() {
            return;
        }
        if !self.workspace.split(stacked) {
            self.message = Some(format!(
                "At most {} editor groups",
                crate::workspace::MAX_GROUPS
            ));
        }
        self.find.close();
        self.focus = Focus::Editor;
    }

    /// Ctrl+1..3: the focus to that group; to one past the last, a split.
    fn focus_group(&mut self, group: usize) {
        self.focus = Focus::Editor;
        let count = self.workspace.group_count();
        if group == count && count > 0 {
            return self.split(false);
        }
        if group < count && group != self.workspace.focused_group() {
            self.workspace.focus_group(group);
            self.find.close();
            self.use_group_hits(group);
            self.reveal_active();
        }
    }

    /// The group under `at`, focused, its drawn areas taken for clicks.
    fn focus_group_at(&mut self, at: Position) {
        let Some(group) = self.view.groups.iter().position(|g| g.area.contains(at)) else {
            return;
        };
        if group != self.workspace.focused_group() {
            self.workspace.focus_group(group);
            self.find.close();
            self.reveal_active();
        }
        self.use_group_hits(group);
    }

    fn use_group_hits(&mut self, group: usize) {
        if let Some(hit) = self.view.groups.get(group).copied() {
            self.view.editor_body = hit.body;
            self.view.editor_text = hit.text;
            self.view.minimap = hit.minimap;
            self.view.minimap_top = hit.minimap_top;
        }
    }

    fn close_tab(&mut self, index: usize, armed: Option<usize>) {
        if index >= self.workspace.tab_count() {
            return;
        }
        // The Settings editor has nothing unsaved.
        let Some(doc) = self.workspace.tab_doc(index) else {
            self.workspace.close(index);
            return self.reveal_active();
        };
        // Another tab of the same file keeps the changes open.
        if doc.buffer.is_dirty() && !self.workspace.tab_shared(index) && armed != Some(index) {
            self.close_armed = Some(index);
            self.message = Some(format!(
                "{} has unsaved changes! Close it again to discard them",
                doc.buffer.name()
            ));
            return;
        }
        self.workspace.close(index);
        self.reveal_active();
    }

    /// Closes some of the focused group's tabs, as VS Code's tab menu: a
    /// tab with unsaved changes (and no other tab of its file) stays.
    fn close_tabs(&mut self, which: TabsToClose) {
        let active = self.workspace.active_index();
        let count = self.workspace.tab_count();
        let mut kept = 0;
        for index in (0..count).rev() {
            let close = match which {
                TabsToClose::All => true,
                TabsToClose::Others => Some(index) != active,
                TabsToClose::ToTheRight => active.is_some_and(|a| index > a),
            };
            if !close {
                continue;
            }
            let dirty = self
                .workspace
                .tab_doc(index)
                .is_some_and(|d| d.buffer.is_dirty());
            if dirty && !self.workspace.tab_shared(index) {
                kept += 1;
                continue;
            }
            self.workspace.close(index);
        }
        self.reveal_active();
        if kept > 0 {
            let tabs = if kept == 1 { "tab" } else { "tabs" };
            self.message = Some(format!("Kept {kept} {tabs} with unsaved changes"));
        }
    }

    /// The entry selected in the explorer, when it has the focus.
    fn explorer_target(&self) -> Option<&explorer::Entry> {
        (self.focus == Focus::Sidebar && self.sidebar_view == Activity::Explorer)
            .then(|| self.explorer.selected_entry())
            .flatten()
    }

    /// Explorer: Open to the Side: the selected file in the next group.
    fn open_to_side(&mut self) {
        let Some(path) = self
            .explorer_target()
            .filter(|entry| !entry.is_dir)
            .map(|entry| entry.path.clone())
        else {
            return;
        };
        match self.workspace.open_beside(&path) {
            Ok(()) => {
                self.focus = Focus::Editor;
                self.find.close();
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// Change Language Mode: every language, the active one's first.
    fn pick_language(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let current = ed.language();
        let detected = ed
            .buffer
            .path()
            .map_or("Plain Text", crate::language::language_name);
        let mut languages: Vec<&'static str> = crate::language::LANGUAGES
            .iter()
            .map(|&(name, _)| name)
            .collect();
        languages.sort_by_key(|&name| name != current);
        let items = languages
            .into_iter()
            .map(|name| quick::Item {
                label: name.into(),
                label_hits: Vec::new(),
                description: match name {
                    _ if name == current => "(current)".into(),
                    _ if name == detected => "(its file's)".into(),
                    _ => String::new(),
                },
                description_hits: Vec::new(),
                key: String::new(),
                target: quick::Target::Language(name),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, "Select Language Mode", items));
    }

    /// The indentation item's actions, as VS Code's.
    fn pick_indentation(&mut self) {
        let commands = [
            Command::IndentUsingSpaces,
            Command::IndentUsingTabs,
            Command::ChangeTabSize,
            Command::ConvertIndentationToSpaces,
            Command::ConvertIndentationToTabs,
        ];
        let items = commands
            .into_iter()
            .map(|command| quick::Item {
                label: command.title().into(),
                label_hits: Vec::new(),
                description: String::new(),
                description_hits: Vec::new(),
                key: command.key_label(),
                target: quick::Target::Command(command),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, "Select Action", items));
    }

    /// Change Tab Display Size: 1 to 8, for `editor.tabSize` (every
    /// file's: this editor has one tab size).
    fn pick_tab_size(&mut self) {
        let current = crate::text::tab_size();
        let items = (1..=8)
            .map(|size| quick::Item {
                label: size.to_string(),
                label_hits: Vec::new(),
                description: if size == current {
                    "(current) editor.tabSize".into()
                } else {
                    "editor.tabSize".into()
                },
                description_hits: Vec::new(),
                key: String::new(),
                target: quick::Target::TabSize(size),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        let mut pick = QuickOpen::list(&root, "Select Tab Size", items);
        pick.selected = current - 1;
        self.quick = Some(pick);
    }

    /// File: Copy Path of Active File; from the explorer, its selected
    /// entry's.
    fn copy_active_path(&mut self) {
        let explorer = self.explorer_target().map(|entry| entry.path.as_path());
        let Some(path) =
            explorer.or_else(|| self.workspace.active().and_then(|ed| ed.buffer.path()))
        else {
            self.message = Some("The active editor has no file".into());
            return;
        };
        let text = path.display().to_string();
        self.clipboard.copy(crate::clipboard::Clip {
            text: text.clone(),
            linewise: false,
        });
        self.message = Some(format!("Copied {text}"));
    }

    /// File: Reveal Active File in Explorer View.
    fn reveal_in_explorer(&mut self) {
        let Some(path) = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path().map(std::path::Path::to_path_buf))
        else {
            self.message = Some("The active editor has no file".into());
            return;
        };
        self.show_view(Activity::Explorer);
        self.explorer.reveal(&path);
        self.focus = Focus::Sidebar;
    }

    fn open_file(&mut self, path: PathBuf, focus_editor: bool) {
        self.open_file_as(path, focus_editor, false);
    }

    /// Opens a file as a preview (`workbench.editor.enablePreview`), as the
    /// explorer and search do; a plain tab when previews are off.
    fn open_file_preview(&mut self, path: PathBuf, focus_editor: bool) {
        let preview = settings::current().enable_preview;
        self.open_file_as(path, focus_editor, preview);
    }

    fn open_file_as(&mut self, path: PathBuf, focus_editor: bool, preview: bool) {
        let opened = if preview {
            self.workspace.open_preview(&path)
        } else {
            self.workspace.open(&path)
        };
        match opened {
            Ok(()) => {
                self.reveal_active();
                self.refresh_git();
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// The active file and its cursor; `None` for an untitled tab.
    fn location(&self) -> Option<Location> {
        let ed = self.workspace.active()?;
        Some(Location {
            path: ed.buffer.path()?.to_path_buf(),
            position: ed.cursor(),
        })
    }

    /// Alt+Left / Alt+Right: back or forward to where the cursor was,
    /// opening the file again if it was closed.
    fn navigate(&mut self, forward: bool) {
        let target = if forward {
            self.navigation.forward()
        } else {
            self.navigation.back()
        };
        let Some(target) = target else {
            return;
        };
        let Location { path, position } = target;
        self.open_file(path.clone(), true);
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path.as_path())
        {
            ed.go_to(position.line, position.col);
        }
        let here = self.location();
        self.navigation.arrived(here);
    }

    /// Selects the active document in the explorer (`explorer.autoReveal`).
    fn reveal_active(&mut self) {
        if let Some(path) = self.workspace.active().and_then(|ed| ed.buffer.path()) {
            self.explorer.reveal(path);
        }
    }

    /// The key after Ctrl+K: S saves all, K deletes lines (Ctrl+Shift+K
    /// where the terminal cannot send it), Esc cancels.
    fn on_chord_key(&mut self, key: KeyEvent) {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            // Ctrl+K Ctrl+Alt+S and Ctrl+K Ctrl+R: stage or revert the
            // changes the selection touches, in the editor.
            KeyCode::Char('s' | 'S') if ctrl && alt && self.focus == Focus::Editor => {
                self.stage_hunks(None)
            }
            KeyCode::Char('r' | 'R') if ctrl && self.focus == Focus::Editor => {
                self.revert_hunks(None)
            }
            // Ctrl+K Ctrl+L, Ctrl+K Ctrl+0, Ctrl+K Ctrl+J: toggle the fold
            // at the cursor, fold all, unfold all (legacy terminals send
            // Ctrl+0 as a plain 0).
            KeyCode::Char('l' | 'L') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::ToggleFold)
            }
            KeyCode::Char('0') if self.focus == Focus::Editor => self.run_command(Command::FoldAll),
            KeyCode::Char('j' | 'J') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::UnfoldAll)
            }
            // Ctrl+K Ctrl+I: the hover at the cursor.
            KeyCode::Char('i' | 'I') if ctrl && self.focus == Focus::Editor => {
                self.show_hover_at_cursor()
            }
            KeyCode::Char('s' | 'S') if ctrl => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            KeyCode::Char('t' | 'T') if ctrl => self.run_command(Command::SelectTheme),
            // Ctrl+K Ctrl+Z: stash the changes; Ctrl+K Ctrl+Shift+Z (kitty)
            // pops a stash.
            KeyCode::Char('z' | 'Z')
                if ctrl
                    && (key.modifiers.contains(KeyModifiers::SHIFT)
                        || key.code == KeyCode::Char('Z')) =>
            {
                self.run_command(Command::GitStashPop)
            }
            KeyCode::Char('z') if ctrl => self.run_command(Command::GitStash),
            // Ctrl+K Ctrl+H: the active file's history.
            KeyCode::Char('h' | 'H') if ctrl => self.run_command(Command::GitViewFileHistory),
            // Ctrl+K Ctrl+M (kitty: legacy terminals send Ctrl+M as Enter),
            // Ctrl+K Ctrl+B: the minimap, the blame.
            KeyCode::Char('m' | 'M') if ctrl => self.run_command(Command::ToggleMinimap),
            KeyCode::Char('b' | 'B') if ctrl => self.run_command(Command::ToggleBlame),
            // Ctrl+K Ctrl+D: the active file's changes.
            KeyCode::Char('d' | 'D') if ctrl => self.run_command(Command::OpenChanges),
            // Ctrl+K Ctrl+C: compare the conflicts' sides.
            KeyCode::Char('c' | 'C') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::MergeCompare)
            }
            // Ctrl+K Ctrl+Enter (kitty): commit, from anywhere.
            KeyCode::Enter if ctrl => self.run_command(Command::GitCommit),
            // Ctrl+K Ctrl+Shift+Down / Up: pull, push.
            KeyCode::Down if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPull)
            }
            KeyCode::Up if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPush)
            }
            KeyCode::Char('s' | 'S') if plain => self.save_all(),
            KeyCode::Char('w' | 'W') if plain => self.run_command(Command::CloseAllEditors),
            KeyCode::Char('p' | 'P') if plain => self.run_command(Command::CopyPath),
            KeyCode::Char('m' | 'M') if plain => self.run_command(Command::ChangeLanguageMode),
            // Ctrl+K C / I / B: accept the current, incoming or both
            // changes of the conflict at the cursor.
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
            // Ctrl+K Ctrl+\ splits down; legacy terminals send Ctrl+\ as
            // Ctrl+4.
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
            // Modifier keys alone (kitty) do not end the chord.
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

    /// Ctrl+K S: saves every document with unsaved changes; untitled ones
    /// need a name first.
    fn save_all(&mut self) {
        let mut saved = 0;
        let mut untitled = 0;
        let mut failed = Vec::new();
        for ed in self.workspace.docs_mut() {
            if !ed.buffer.is_dirty() {
                continue;
            }
            if ed.buffer.path().is_none() {
                untitled += 1;
                continue;
            }
            match ed.save() {
                Ok(()) => saved += 1,
                Err(err) => failed.push(format!("{}: {err}", ed.buffer.name())),
            }
        }
        self.message = Some(if !failed.is_empty() {
            format!("Save failed: {}", failed.join(", "))
        } else {
            let files = if saved == 1 { "file" } else { "files" };
            let mut message = format!("Recorded {saved} {files}");
            if untitled > 0 {
                message.push_str(&format!(", {untitled} untitled need a name (Ctrl+S)"));
            }
            message
        });
        self.refresh_git();
    }

    /// Saves a document by itself: one with a name and unsaved edits, not
    /// deleted from disk nor changed there under them (those wait for the
    /// user). Returns whether it saved.
    fn auto_save_doc(&mut self, path: &std::path::Path) -> bool {
        let Some(index) = self.doc_index(path) else {
            return false;
        };
        let in_conflict = self.conflicts.iter().any(|p| p == path)
            || self.prompt_action == PromptAction::Conflict(path.to_path_buf());
        let ed = &mut self.workspace.docs_mut()[index];
        if !ed.buffer.is_edited() || ed.buffer.is_deleted() || in_conflict {
            return false;
        }
        if let Err(err) = ed.save() {
            self.message = Some(format!("Auto save failed: {err}"));
            return false;
        }
        true
    }

    /// `onWindowChange`: every document that can.
    fn auto_save_all(&mut self) {
        let paths: Vec<PathBuf> = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path().map(PathBuf::from))
            .collect();
        let mut any = false;
        for path in paths {
            any |= self.auto_save_doc(&path);
        }
        if any {
            self.refresh_git();
        }
    }

    /// `onFocusChange`: saves the document that was being edited once it is
    /// not anymore. Returns whether it saved.
    fn auto_save_on_focus_change(&mut self) -> bool {
        let editing = (self.focus == Focus::Editor && self.window_focused)
            .then(|| self.workspace.active()?.buffer.path().map(PathBuf::from))
            .flatten();
        let left = std::mem::replace(&mut self.editing, editing.clone());
        match left {
            Some(left)
                if self.auto_save == AutoSave::OnFocusChange && Some(&left) != editing.as_ref() =>
            {
                let saved = self.auto_save_doc(&left);
                if saved {
                    self.refresh_git();
                }
                saved
            }
            _ => false,
        }
    }

    /// Ctrl+S; a file without a name yet asks for one.
    fn save(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(PathBuf::from) else {
            return self.open_save_as();
        };
        // `editor.formatOnSave`: the save waits for the formatting.
        if self.format_before_save() {
            return;
        }
        self.save_doc(&path);
    }

    /// Saves the open document of `path`.
    fn save_doc(&mut self, path: &std::path::Path) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ed = &mut self.workspace.docs_mut()[index];
        self.message = Some(match ed.save() {
            Ok(()) => format!("Recorded {}", ed.buffer.name()),
            Err(err) => format!("Save failed: {err}"),
        });
        self.lsp.saved(path);
        self.refresh_git();
    }

    /// Asks where to save the active document: its own path, relative to the
    /// workspace where it is in it.
    fn open_save_as(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let text = match ed.buffer.path() {
            Some(path) => match path.strip_prefix(self.workspace.root()) {
                Ok(relative) => relative.display().to_string(),
                Err(_) => path.display().to_string(),
            },
            None => String::new(),
        };
        self.prompt = Some(Prompt::new(format!("Save {} As", ed.buffer.name()), text));
        self.prompt_action = PromptAction::SaveAs;
        self.replace_armed = None;
    }

    /// The changed-on-disk question: Up / Down and Enter pick; Esc keeps
    /// yours.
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

    /// A key in the terminal: to the shell, but for the few the workbench
    /// keeps (VS Code's `terminal.integrated.commandsToSkipShell`): the
    /// panel's own keys, quit, Quick Open, the palette, the sidebar and
    /// the editor groups. Returns whether the shell took it.
    fn on_terminal_key(&mut self, key: KeyEvent) -> bool {
        if self.panel.problems {
            return false;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let workbench = match key.code {
            KeyCode::Char('`' | '~' | ' ' | 'q' | 'p' | 'P' | 'b' | '1' | '2' | '3') => ctrl,
            KeyCode::F(1) => true,
            _ => false,
        };
        if workbench {
            return false;
        }
        let Some(shell) = self.panel.active_mut() else {
            return false;
        };
        let application_cursor = shell.with_screen(|screen| screen.application_cursor());
        if let Some(bytes) = shell::key_bytes(key, application_cursor) {
            shell.write(&bytes);
        }
        true
    }

    /// View: Toggle Terminal. Hidden or elsewhere: shows the panel (with a
    /// shell, if none yet) and focuses it; focused: hides it.
    fn toggle_terminal(&mut self) {
        if std::mem::take(&mut self.panel.problems) {
            // From the Problems view to the terminal's.
            if self.panel.shells.is_empty() {
                self.new_terminal();
            } else {
                self.panel.visible = true;
                self.focus = Focus::Terminal;
            }
        } else if self.panel.visible && self.focus == Focus::Terminal {
            self.panel.visible = false;
            self.focus = Focus::Editor;
        } else if self.panel.shells.is_empty() {
            self.new_terminal();
        } else {
            self.panel.visible = true;
            self.focus = Focus::Terminal;
        }
    }

    /// Terminal: Create New Terminal, in the workspace folder.
    fn new_terminal(&mut self) {
        let screen = self.view.panel_screen;
        let size = if screen.is_empty() {
            // Not drawn yet: the size it will have.
            let (_, panel) = crate::layout::split_panel(self.view.areas.editor);
            panel.map_or((10, 80), |p| (p.height.saturating_sub(1), p.width))
        } else {
            (screen.height, screen.width)
        };
        let root = self.workspace.root().to_path_buf();
        match self.panel.create(&root, size) {
            Ok(()) => self.focus = Focus::Terminal,
            Err(err) => self.message = Some(format!("Cannot start a shell: {err}")),
        }
    }

    fn kill_terminal(&mut self) {
        self.panel.kill_active();
        if !self.panel.visible && self.focus == Focus::Terminal {
            self.focus = Focus::Editor;
        }
    }

    /// Clicks and the wheel in the terminal panel. `None` when the mouse is
    /// not on it (or does something else there).
    fn on_panel_mouse(&mut self, mouse: MouseEvent, at: Position) -> Option<bool> {
        if !self.panel.visible || !self.view.panel.contains(at) {
            return None;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(&(_, problems)) =
                    self.view.panel_views.iter().find(|(r, _)| r.contains(at))
                {
                    if problems && !self.panel.problems {
                        self.toggle_problems();
                    } else if !problems && self.panel.problems {
                        self.toggle_terminal();
                    }
                    return Some(true);
                }
                if let Some(&(_, index)) =
                    self.view.problem_rows.iter().find(|(r, _)| r.contains(at))
                {
                    self.click_problem(index);
                    return Some(true);
                }
                let button = self.view.panel_buttons.iter().find(|(r, _)| r.contains(at));
                let tab = self.view.panel_tabs.iter().find(|(r, _)| r.contains(at));
                match (button.map(|&(_, b)| b), tab.map(|&(_, t)| t)) {
                    (Some(PanelButton::New), _) => self.new_terminal(),
                    (Some(PanelButton::Kill), _) => self.kill_terminal(),
                    (Some(PanelButton::Close), _) => {
                        self.panel.visible = false;
                        self.focus = Focus::Editor;
                    }
                    (Some(PanelButton::Filter), _) => {
                        self.panel.problem_filtering = true;
                        self.focus = Focus::Terminal;
                    }
                    (Some(PanelButton::Severity(severity)), _) => {
                        self.toggle_problem_severity(severity);
                        self.focus = Focus::Terminal;
                    }
                    (None, Some(tab)) => {
                        self.panel.active = tab;
                        self.focus = Focus::Terminal;
                    }
                    (None, None) => self.focus = Focus::Terminal,
                }
                Some(true)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let lines = if mouse.kind == MouseEventKind::ScrollUp {
                    3
                } else {
                    -3
                };
                if let Some(shell) = self.panel.active_mut() {
                    shell.scroll(lines);
                }
                Some(true)
            }
            _ => None,
        }
    }

    /// A large file is opened read-only: says so instead of changing it.
    /// Returns whether the change was refused.
    fn refuse_read_only(&mut self) -> bool {
        if self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            self.message = Some(DIFF_READ_ONLY.into());
            return true;
        }
        match self.workspace.active() {
            Some(ed) if ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
                true
            }
            _ => false,
        }
    }

    /// The encoding pickers: reopen or save, then which encoding, the
    /// file's own chosen at first.
    fn on_encoding_key(&mut self, key: KeyEvent) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => {}
            KeyCode::Esc => {
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                return;
            }
            _ => return,
        }
        let chosen = prompt.chosen.unwrap_or(0);
        self.prompt = None;
        let action = std::mem::replace(&mut self.prompt_action, PromptAction::SaveAs);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match action {
            PromptAction::EncodingAction => {
                let save = chosen == 1;
                if !save && ed.buffer.path().is_none() {
                    self.message = Some("Save the file first: it has nothing to reopen".into());
                    return;
                }
                let names: Vec<&str> = Encoding::ALL.iter().map(|e| e.name()).collect();
                let title = if save {
                    "Select File Encoding to Save with"
                } else {
                    "Select File Encoding to Reopen File"
                };
                let mut prompt = Prompt::choice(title, &names);
                prompt.chosen = Encoding::ALL
                    .iter()
                    .position(|&e| e == ed.buffer.encoding());
                self.prompt = Some(prompt);
                self.prompt_action = PromptAction::Encoding { save };
            }
            PromptAction::Encoding { save } => {
                if save && ed.buffer.is_large() {
                    self.message = Some(read_only_message(ed));
                    return;
                }
                let encoding = Encoding::ALL[chosen.min(Encoding::ALL.len() - 1)];
                let name = ed.buffer.name();
                self.message = Some(if save {
                    let previous = ed.buffer.encoding();
                    ed.buffer.set_encoding(encoding);
                    match ed.save() {
                        Ok(()) => format!("Recorded {name} in {}", encoding.label()),
                        Err(err) => {
                            ed.buffer.set_encoding(previous);
                            format!("Cannot save in {}: {err}", encoding.label())
                        }
                    }
                } else {
                    match ed.reopen_with(encoding) {
                        Ok(()) => {
                            format!("Reopened {name} in {} (Ctrl+Z goes back)", encoding.label())
                        }
                        Err(err) => format!("Cannot reopen {name}: {err}"),
                    }
                });
                self.refresh_git();
            }
            _ => {}
        }
    }

    /// The delete question: Enter on the first choice moves to the trash.
    fn on_delete_key(&mut self, key: KeyEvent, path: PathBuf) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let delete = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if delete {
            let result = self.file_ops.trash(&path);
            self.apply_file_op(result, "delete");
        }
    }

    /// Enter in the New File, New Folder or Rename prompt.
    fn accept_path_prompt(&mut self) {
        let Some(prompt) = &self.prompt else {
            return;
        };
        let typed = prompt.field.text.trim();
        if typed.is_empty() {
            return;
        }
        let path = self.workspace.resolve(typed);
        let result = match self.prompt_action.clone() {
            PromptAction::NewEntry { folder: true } => self.file_ops.new_folder(&path),
            PromptAction::NewEntry { folder: false } => self.file_ops.new_file(&path),
            PromptAction::Rename(from) if from == path => {
                self.prompt = None;
                return;
            }
            PromptAction::Rename(from) => self.file_ops.rename(&from, &path),
            _ => return,
        };
        match result {
            Ok(done) => {
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                self.follow_file_op(&done);
                self.message = Some(describe(&done, self.workspace.root()));
                if let Done::Created(path) = done
                    && path.is_file()
                {
                    self.open_file(path, true);
                }
            }
            // The prompt stays open to fix the name.
            Err(err) => self.message = Some(err.to_string()),
        }
    }

    /// Compares the open files among `paths` with the disk: an unedited
    /// one is reloaded, an edited one queued to ask about, a deleted one
    /// marked. Returns whether any changed.
    fn check_disk(&mut self, paths: &[PathBuf]) -> bool {
        let mut any = false;
        for ed in self.workspace.docs_mut() {
            let Some(path) = ed.buffer.path().map(PathBuf::from) else {
                continue;
            };
            if !paths.contains(&path) {
                continue;
            }
            match ed.buffer.disk_state() {
                DiskState::Same => continue,
                DiskState::Changed(_) if !ed.buffer.is_edited() => {
                    if let Err(err) = ed.reload() {
                        self.message = Some(format!("Cannot reload {}: {err}", ed.buffer.name()));
                    }
                }
                DiskState::Changed(disk) => {
                    // Asked once, however many writes it takes: the answer
                    // applies to the file as it is then.
                    ed.buffer.acknowledge_disk(Some(disk));
                    let asking = self.prompt_action == PromptAction::Conflict(path.clone())
                        && self.prompt.is_some();
                    if !asking && !self.conflicts.contains(&path) {
                        self.conflicts.push(path);
                    }
                }
                DiskState::Deleted => ed.buffer.acknowledge_disk(None),
            }
            any = true;
        }
        any
    }

    /// Opens the question for the next file in conflict, if no prompt is
    /// open. Returns whether it opened one.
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

    fn doc_index(&self, path: &std::path::Path) -> Option<usize> {
        self.workspace
            .docs()
            .iter()
            .position(|doc| doc.buffer.path() == Some(path))
    }

    /// Watches the folders of the open files (not the files: many programs
    /// save by writing a new file and renaming it over the old one).
    fn sync_watches(&mut self) {
        let Some(watcher) = &mut self.doc_watcher else {
            return;
        };
        let wanted: HashSet<PathBuf> = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path()?.parent().map(PathBuf::from))
            .collect();
        for gone in self.watched.difference(&wanted) {
            let _ = watcher.unwatch(gone);
        }
        self.watched.retain(|dir| wanted.contains(dir));
        for dir in wanted {
            // A folder that does not exist yet is tried again later.
            if !self.watched.contains(&dir)
                && watcher.watch(&dir, RecursiveMode::NonRecursive).is_ok()
            {
                self.watched.insert(dir);
            }
        }
    }

    fn on_prompt_key(&mut self, key: KeyEvent) {
        match self.prompt_action.clone() {
            PromptAction::Conflict(path) => return self.on_conflict_key(key, path),
            PromptAction::Delete(path) => return self.on_delete_key(key, path),
            PromptAction::Discard(changes) => return self.on_discard_key(key, changes),
            PromptAction::CommitAll => return self.on_commit_all_key(key),
            PromptAction::ConfirmSync => return self.on_confirm_sync_key(key),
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

/// When a file was last written; `None` without one.
fn stamp_of(path: Option<PathBuf>) -> Option<std::time::SystemTime> {
    std::fs::metadata(path?).ok()?.modified().ok()
}

/// A key as the chord message names it: `Ctrl+X`.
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

/// A path relative to the workspace when in it.
fn shown_in(path: &std::path::Path, root: &std::path::Path) -> String {
    match path.strip_prefix(root) {
        Ok(relative) if !relative.as_os_str().is_empty() => relative.display().to_string(),
        _ => path.display().to_string(),
    }
}

/// A file operation, as the status bar reports it.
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

/// Whether a key in the editor changes the text: all but moving, selecting,
/// copying and going to a bracket.
fn key_changes_text(key: KeyEvent) -> bool {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match key.code {
        KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End => false,
        KeyCode::PageUp | KeyCode::PageDown | KeyCode::Esc => false,
        KeyCode::Up | KeyCode::Down => alt,
        KeyCode::Char('a' | 'c' | '4' | '\\' | '|') if ctrl => false,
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

/// Keys that edit a one-line input, wherever one has focus. Returns whether
/// the text changed.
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
