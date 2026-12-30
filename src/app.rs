//! The app: state, event loop and dispatch.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError},
    time::{Duration, Instant},
};

use notify::Watcher;
use ratatui::{
    crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Position, Rect},
};

use crate::{
    clipboard::{Clip, Clipboard},
    commands::Command,
    diff::{DiffDoc, DiffKind},
    editor::Editor,
    events::AppEvent,
    explorer::Explorer,
    field::Field,
    fileops::{Done, FileOps},
    find::Find,
    git::{self, Git},
    icons::{Activity, IconSet},
    keybindings::{Keybindings, Stroke},
    layout::LayoutState,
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
mod bookmarks;
mod breakpoints;
mod call_hierarchy;
mod code_actions;
mod code_lens;
mod completion;
mod config;
mod conflicts;
mod debug;
mod diffs;
mod dispatch;
mod events;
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
mod prompt;
mod quick_open;
mod recent;
mod replace_in_files;
mod run_values;
mod run_view;
mod search_view;
mod semantic;
mod session_state;
pub mod settings_tab;
mod smart_select;
mod snippets;
mod source_control;
mod stash;
mod status_bar;
mod themes;
mod tips;
mod todos;
mod view;

pub use bookmarks::BookmarkRow;
pub use call_hierarchy::{CallTree, Children, place_label};
pub use completion::COMPLETION_ROWS;
pub use debug::Built;
pub use hover::{Hover, HoverTarget, commit_lines};
pub use inlay_hints::{colors_for, hints_for};
pub use location_peek::{LocationPeek, PeekFile, PeekHit, PeekKind, PeekTarget};
pub use lsp::wrap_lines;
pub use notifications::{TOAST_FADE, TOAST_LIFE, TOAST_SLIDE, Toast};
pub use outline::OutlineSort;
pub use problems::{ProblemRow, severity_index};
use prompt::PromptAction;
pub use recent::{left_ago, tilde};
pub use run_view::{DebugButton, RunRow, RunSection};
use source_control::CommitAction;
pub use source_control::{ScmAction, ScmButton, scm_action};
pub use status_bar::TapeFlash;
use status_bar::shuffled_key_hints;
pub use view::*;

/// Redraws while a worker highlights, to show its lines as they come.
const HIGHLIGHT_FRAME: Duration = Duration::from_millis(30);

/// Tabs not shown: the time each slice of their highlighting takes on this
/// thread, and the pause between steps of readying them, for keys to come
/// first.
const BACKGROUND_HIGHLIGHT_BUDGET: Duration = Duration::from_millis(4);
const BACKGROUND_PAUSE: Duration = Duration::from_millis(15);

/// A step of readying a tab not shown.
enum Background {
    /// Highlighting, as far as it would show from `top`.
    Highlight { doc: usize, top: usize },
    /// Gutter markers and merge conflicts.
    Prepare { doc: usize },
    /// The language server's folding, hints, tokens, lenses, colors and
    /// symbols.
    Language { path: PathBuf, revision: u64 },
}

/// Rows a tab not yet drawn is prepared for, before any editor is.
const BACKGROUND_ROWS: usize = 60;

/// Something the event loop waits for when no event comes: the time till it is
/// due (`None`: not pending), and what to do then. Every timer redraws when
/// due; one without `fire` only redraws, as an animation's next frame.
struct Timer {
    wait: fn(&App) -> Option<Duration>,
    fire: Option<fn(&mut App)>,
}

/// The event loop's timers, fired in this order when due together.
const TIMERS: &[Timer] = &[
    // A resting hover or blame.
    Timer {
        wait: App::hover_wait,
        fire: Some(App::show_hover),
    },
    Timer {
        wait: App::blame_wait,
        fire: Some(App::look_up_blame),
    },
    // The lightbulb's actions, where the cursor rests.
    Timer {
        wait: App::code_action_wait,
        fire: Some(App::ask_code_actions),
    },
    Timer {
        wait: App::save_wait,
        fire: Some(App::save_timed_out),
    },
    Timer {
        wait: App::autofetch_wait,
        fire: Some(App::autofetch),
    },
    Timer {
        wait: App::auto_save_wait,
        fire: Some(App::auto_save_timed_out),
    },
    // The session, saved now and then, against a crash.
    Timer {
        wait: App::session_save_wait,
        fire: Some(App::save_session_now),
    },
    // Tabs not shown, made ready while idle.
    Timer {
        wait: App::background_wait,
        fire: Some(App::prepare_background),
    },
    // A big file's gutter markers, diffed whole once edits pause.
    Timer {
        wait: App::markers_wait,
        fire: Some(App::settle_markers),
    },
    // Animation frames.
    Timer {
        wait: App::welcome_wait,
        fire: None,
    },
    Timer {
        wait: App::glide_wait,
        fire: None,
    },
    Timer {
        wait: App::zen_wait,
        fire: None,
    },
    Timer {
        wait: App::tape_flash_wait,
        fire: None,
    },
    Timer {
        wait: |app| {
            (app.view.spinning || app.view.location_peek_spinning)
                .then_some(crate::ui::SPINNER_FRAME)
        },
        fire: None,
    },
    Timer {
        wait: |app| app.notifications.toast_wait(crate::ui::cassette::still()),
        fire: None,
    },
];

/// Max interval for double and triple clicks on one cell.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Editor,
    /// Keys go to the shell.
    Terminal,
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
    pub navigation: Navigation,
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
    /// The diagnostics they were asked with.
    code_action_context: Vec<crate::lsp::Diagnostic>,
    /// Where they are to be, once the cursor has rested there since then.
    code_action_due: Option<(crate::lsp::CodeActionSpot, Instant)>,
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
    /// The changed block under the mouse in a diff: its group and index.
    pub diff_block_hover: Option<(usize, usize)>,
    /// The focused file's line whose breakpoint cell the mouse is over.
    pub breakpoint_hover: Option<usize>,
    /// TODO tags by file: the workspace scan's, open files' as edited.
    pub todos: std::collections::BTreeMap<PathBuf, Vec<crate::lsp::Diagnostic>>,
    /// Open files' revisions their tags were read at.
    todo_revisions: std::collections::HashMap<PathBuf, u64>,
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
    /// Bookmarked lines by file: open files' copied from them.
    bookmarks: std::collections::BTreeMap<PathBuf, Vec<usize>>,
    /// Breakpoints by file: open files' copied from them.
    breakpoints: std::collections::BTreeMap<PathBuf, Vec<crate::editor::Breakpoint>>,
    /// Debug adapters and the session.
    pub dap: crate::dap::Dap,
    /// The program's output.
    pub debug_console: debug::DebugConsole,
    pub run_view: run_view::RunView,
    debug_hover: Option<run_values::DebugHover>,
    /// The terminal tab gdb's program was last given.
    debug_tty: Option<PathBuf>,
    /// What the program stopped on (a panic's message), while stopped.
    pause_description: Option<String>,
    /// What F5 last launched, by label; the choices last listed; a build's
    /// executables to pick from.
    last_launch: Option<String>,
    launch_choices: Vec<debug::LaunchChoice>,
    built: Option<(crate::dap::LaunchPlan, Vec<crate::dap::launch::Artifact>)>,
    /// The Bookmarks view.
    pub bookmark_list: bookmarks::BookmarkList,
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
    settings_stamp: Option<Stamp>,
    /// settings.json path (tests use their own).
    pub settings_path: Option<PathBuf>,
    /// `.vscode/settings.json`'s mtime.
    workspace_settings_stamp: Option<Stamp>,
    /// The user's settings.json alone, and the workspace's, for the Settings
    /// editor; `settings::current()` is the two together.
    pub user_settings: std::sync::Arc<settings::Settings>,
    pub workspace_settings: std::sync::Arc<settings::Settings>,
    /// The keys `.vscode/settings.json` sets.
    pub workspace_keys: Vec<String>,
    keybindings_stamp: Option<Stamp>,
    /// Hover under the mouse: pending or shown.
    pub hover: Option<Hover>,
    /// Current line blame.
    blame: blame::LineBlame,
    /// Language servers.
    pub lsp: crate::lsp::Lsp,
    /// Completion popup.
    pub completion: Option<completion::Completion>,
    /// Open files' symbols.
    pub symbols: HashMap<PathBuf, outline::DocSymbols>,
    /// Files not shown whose language server requests were made, and for
    /// which text: asked once per edit (see [`App::prepare_background`]).
    prepared_language: HashMap<PathBuf, u64>,
    /// When the last step of readying a tab not shown was taken.
    background_stepped: Instant,
    pub outline: outline::Outline,
    /// Signature popup.
    pub signature: Option<completion::SignatureHelp>,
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
    /// Dragging a group's scrollbar thumb: the group, which bar, and the
    /// grab's offset into the thumb in cells.
    scrollbar_grab: Option<(usize, crate::scrollbar::Axis, usize)>,
    /// A text press is held: drags select.
    selecting_text: bool,
    /// A Shift+Alt or middle-button press is held: drags grow the column
    /// selection.
    selecting_columns: bool,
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
    /// The session last saved while running, and when it was last looked at.
    session_saved: Option<crate::session::Session>,
    session_checked: Instant,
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
        let dap = crate::dap::Dap::new(
            workspace.root().to_path_buf(),
            tx.clone(),
            crate::dap::configs(&settings::current().debug_adapters),
        );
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
            code_action_due: None,
            code_action_context: Vec::new(),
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
            diff_block_hover: None,
            breakpoint_hover: None,
            todos: Default::default(),
            todo_revisions: Default::default(),
            key_hints: shuffled_key_hints(),
            welcome_hidden: false,
            welcome_recent: Vec::new(),
            menu_tape: None,
            about: None,
            graph: Default::default(),
            commit_texts: HashMap::new(),
            settings_editor: Default::default(),
            recent: Vec::new(),
            bookmarks: Default::default(),
            breakpoints: Default::default(),
            dap,
            debug_console: Default::default(),
            run_view: Default::default(),
            debug_hover: None,
            debug_tty: None,
            pause_description: None,
            last_launch: None,
            launch_choices: Vec::new(),
            built: None,
            bookmark_list: Default::default(),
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
            prepared_language: HashMap::new(),
            background_stepped: Instant::now(),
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
            scrollbar_grab: None,
            selecting_text: false,
            selecting_columns: false,
            last_click: None,
            last_press: None,
            quit_armed: false,
            close_armed: None,
            should_quit: false,
            reopen: None,
            open_armed: None,
            state_dir: crate::paths::state_dir(),
            session_saved: None,
            session_checked: Instant::now(),
        };
        app.reveal_active();
        app.refresh_git();
        app.scan_todos();
        app.sync_watches();
        app
    }

    /// Draws, then sleeps until events; redraws only on change.
    pub fn run(
        &mut self,
        terminal: &mut crate::backend::Screen,
        events: &Receiver<AppEvent>,
    ) -> anyhow::Result<()> {
        let mut redraw = true;
        // Workers' batches as of the last frame.
        let mut highlighted = crate::syntax::progress();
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
                highlighted = crate::syntax::progress();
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
            } else if let Some(wait) = TIMERS
                .iter()
                .filter_map(|timer| (timer.wait)(self))
                .chain(
                    (crate::syntax::busy() || crate::syntax::progress() != highlighted)
                        .then_some(HIGHLIGHT_FRAME),
                )
                .min()
            {
                // Timers fire when no event arrives in time.
                match events.recv_timeout(wait) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => {
                        self.fire_due_timers();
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

    /// What a tab not shown still lacks, to be ready as if shown before;
    /// while nothing shown waits for highlighting and no worker runs
    /// (`vcrust.prepareBackgroundTabs`). Colors come first, for every tab.
    fn background_work(&self) -> Option<Background> {
        if !crate::settings::current().prepare_background_tabs
            || self.view.highlight_pending
            || crate::syntax::busy()
        {
            return None;
        }
        let rows = self.background_rows();
        let docs = self.workspace.docs();
        let hidden = self.workspace.hidden_docs();
        if let Some(&(doc, top)) = hidden
            .iter()
            .find(|&&(doc, top)| docs[doc].highlight_ahead_pending(top, rows))
        {
            return Some(Background::Highlight { doc, top });
        }
        if let Some(&(doc, _)) = hidden.iter().find(|&&(doc, _)| docs[doc].prepare_pending()) {
            return Some(Background::Prepare { doc });
        }
        hidden.iter().find_map(|&(doc, _)| {
            let path = docs[doc].buffer.path()?;
            let revision = docs[doc].buffer.revision();
            let asked = self.prepared_language.get(path) == Some(&revision);
            (!asked && self.lsp.has_server(path)).then(|| Background::Language {
                path: path.to_path_buf(),
                revision,
            })
        })
    }

    /// Rows a tab not yet drawn is prepared for: as many as the tallest
    /// editor shown, else the editor area's (Settings shown, or the
    /// welcome page).
    fn background_rows(&self) -> usize {
        self.workspace
            .shown_docs()
            .iter()
            .map(|&doc| self.workspace.docs()[doc].viewport_height())
            .max()
            .filter(|&rows| rows > 1)
            .unwrap_or(match self.view.areas.editor.height {
                0 => BACKGROUND_ROWS,
                rows => rows as usize,
            })
    }

    /// Time to the next step of readying a tab not shown: a pause after the
    /// last, counted down as timers must be, to fire at zero.
    fn background_wait(&self) -> Option<Duration> {
        self.background_work()?;
        Some(BACKGROUND_PAUSE.saturating_sub(self.background_stepped.elapsed()))
    }

    /// One step of readying a tab not shown: a slice of its highlighting (or
    /// a worker started for it), its markers and conflicts, or its language
    /// server requests.
    fn prepare_background(&mut self) {
        self.background_stepped = Instant::now();
        match self.background_work() {
            Some(Background::Highlight { doc, top }) => {
                let rows = self.background_rows();
                let deadline = Instant::now() + BACKGROUND_HIGHLIGHT_BUDGET;
                self.workspace.docs_mut()[doc].highlight_ahead(top, rows, deadline);
            }
            Some(Background::Prepare { doc }) => self.workspace.docs_mut()[doc].prepare(),
            Some(Background::Language { path, revision }) => {
                self.refresh_language(&path, revision);
                self.prepared_language.insert(path, revision);
                let docs = self.workspace.docs();
                self.prepared_language
                    .retain(|path, _| docs.iter().any(|ed| ed.buffer.path() == Some(path)));
            }
            None => {}
        }
    }

    /// Fires the timers that are due (a wait of zero): the event loop's,
    /// when no event came in time.
    fn fire_due_timers(&mut self) {
        for timer in TIMERS {
            if let Some(fire) = timer.fire
                && (timer.wait)(self).is_some_and(|wait| wait.is_zero())
            {
                fire(self);
            }
        }
    }

    /// Time until an editor's followed gutter markers are diffed whole.
    fn markers_wait(&self) -> Option<Duration> {
        self.workspace
            .docs()
            .iter()
            .filter_map(crate::editor::Editor::markers_wait)
            .min()
    }

    /// Edits paused: followed gutter markers diffed whole.
    fn settle_markers(&mut self) {
        for ed in self.workspace.docs_mut() {
            if ed.markers_wait().is_some_and(|wait| wait.is_zero()) {
                ed.settle_markers();
            }
        }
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
        // Outline opens on the symbol at the cursor;
        if view == Activity::Outline
            && let Some(row) = self.outline_cursor_row()
        {
            self.outline.selected = row;
        }
        // Bookmarks, on the one at the cursor.
        if view == Activity::Bookmarks
            && let Some(row) = self.bookmark_cursor_row()
        {
            self.bookmark_list.selected = row;
        }
        self.sidebar_view = view;
        self.layout.sidebar_visible = true;
        self.focus = Focus::Sidebar;
    }

    /// The view open in the sidebar, if shown.
    pub fn open_view(&self) -> Option<Activity> {
        self.view
            .areas
            .sidebar
            .is_some()
            .then_some(self.sidebar_view)
    }

    /// Clicking the active view hides the sidebar; the gear toggles its menu,
    /// `⋯` a menu of the views with no room, beside it.
    fn click_activity(&mut self, hit: crate::ui::ActivityHit) {
        let activity = match hit {
            crate::ui::ActivityHit::View(activity) => activity,
            crate::ui::ActivityHit::More => {
                let bar = self.view.areas.activity_bar;
                let layout = crate::ui::bar_layout(bar, self.open_view());
                let top = layout.slots.last().map_or(bar.y, |s| s.0);
                let row = top + crate::layout::ActivityBarSize::current().icon_row;
                self.menu = Some(crate::menu::Menu::views(&layout.hidden, (bar.right(), row)));
                return;
            }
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
}

/// A file's mtime.
/// A file's modification time, size and (on Unix) inode: a change to any
/// says it was written. The time alone misses a second write within its
/// granularity (a second on FAT and HFS+), which a safe write's new file or a
/// new size still shows. Elsewhere (Windows) no inode: a hash of the text,
/// a config file being small; not its creation time, which NTFS gives back
/// to a file renamed over one within 15 seconds.
fn stamp_of(path: Option<PathBuf>) -> Option<Stamp> {
    let path = path?;
    let meta = std::fs::metadata(&path).ok()?;
    #[cfg(unix)]
    let file = std::os::unix::fs::MetadataExt::ino(&meta);
    #[cfg(not(unix))]
    let file = {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        std::fs::read(&path).ok()?.hash(&mut hasher);
        hasher.finish()
    };
    Some((meta.modified().ok()?, meta.len(), file))
}

/// See [`stamp_of`].
type Stamp = (std::time::SystemTime, u64, u64);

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
