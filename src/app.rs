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
    editor::{Editor, ViewState},
    events::AppEvent,
    explorer::{self, Explorer},
    field::Field,
    fileops::{Done, FileOps},
    find::{Button, Find, Input},
    git::{self, ChangeKind, Git, LineCommit, LineMarker},
    icons::{Activity, IconSet},
    keybindings::{self, Context, Keybindings, Lookup, Stroke},
    layout::{Areas, LayoutState},
    minimap,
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
    Previous,
    Next,
    Close,
}

/// A diff tab's buttons, right of its group's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffButton {
    OpenFile,
    ToggleInline,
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
    /// Each breadcrumb and the file or folder it stands for.
    pub breadcrumbs: Vec<(Rect, PathBuf)>,
    /// The status bar items that react to clicks.
    pub status_items: Vec<(Rect, StatusItem)>,
    /// Set when the visible lines are not all highlighted yet: the loop
    /// keeps drawing (each draw highlights for a few milliseconds) while no
    /// events arrive.
    pub highlight_pending: bool,
    /// Quick Open's result rows.
    pub quick_list: Rect,
    /// The find widget's buttons and inputs.
    pub find_hits: Vec<(Rect, Button)>,
    /// The explorer header's buttons.
    pub explorer_hits: Vec<(Rect, explorer::Action)>,
    /// The Search view's input and toggles.
    pub search_hits: Vec<(Rect, Button)>,
    /// Each editor group, in order.
    pub groups: Vec<GroupHit>,
    /// The split buttons at the right of each group's tabs.
    pub split_buttons: Vec<(Rect, usize)>,
    /// The diffs drawn, their buttons, and the peek's box and buttons.
    pub diff_hits: Vec<DiffHit>,
    pub diff_buttons: Vec<(Rect, usize, DiffButton)>,
    pub peek: Rect,
    pub peek_buttons: Vec<(Rect, PeekButton)>,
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
    /// The git branch: shows the Source Control view.
    Branch,
    /// `LF` / `CRLF`: converts the document to the other one.
    LineEnding,
    /// `UTF-8`: reopen or save in another encoding.
    Encoding,
}

/// How long the mouse rests on something before its hover shows
/// (`workbench.hover.delay`).
const HOVER_DELAY: Duration = Duration::from_millis(500);

/// What the mouse rests on that has a hover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverTarget {
    Tab {
        group: usize,
        index: usize,
    },
    Breadcrumb(PathBuf),
    /// A git change marker in the gutter.
    Marker {
        file: PathBuf,
        marker: LineMarker,
        /// Where the line stood in the git base, to blame.
        base_line: Option<usize>,
    },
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
    /// Legacy terminals send Ctrl+Backspace as Ctrl+H: there Ctrl+H deletes
    /// a word, and Ctrl+Alt+F opens replace instead (as on macOS).
    pub ctrl_h_is_backspace: bool,
    /// The view the sidebar shows: Explorer or Source Control.
    pub sidebar_view: Activity,
    pub layout: LayoutState,
    pub focus: Focus,
    pub view: View,
    /// One-shot message shown in the status bar until the next key press.
    pub message: Option<String>,
    /// The prompt box, while it is open; it takes every key.
    pub prompt: Option<Prompt>,
    /// Quick Open, while it is open; it takes every key.
    pub quick: Option<QuickOpen>,
    /// Files opened, the most recent first, for Quick Open.
    recent: Vec<PathBuf>,
    /// Commands run from the palette, the most recent first.
    recent_commands: Vec<Command>,
    /// What the prompt is asking for.
    prompt_action: PromptAction,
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
    keybindings_stamp: Option<std::time::SystemTime>,
    /// The hover under the mouse: waiting, or shown.
    pub hover: Option<Hover>,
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
    /// Set after Ctrl+Q with unsaved changes; a second Ctrl+Q quits.
    quit_armed: bool,
    /// Set after trying to close a tab with unsaved changes; closing the
    /// same tab again right away discards them.
    close_armed: Option<usize>,
    should_quit: bool,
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
        let mut app = Self {
            panel: Panel::new(tx.clone()),
            diffs: HashMap::new(),
            diff_inline: false,
            peek: None,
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
            message: None,
            prompt: None,
            quick: None,
            recent: Vec::new(),
            recent_commands: Vec::new(),
            prompt_action: PromptAction::SaveAs,
            conflicts: Vec::new(),
            doc_watcher,
            watched: HashSet::new(),
            auto_save,
            editing: None,
            window_focused: true,
            chord: false,
            settings_stamp: None,
            keybindings_stamp: None,
            keybindings: Keybindings::default(),
            hover: None,
            user_chord: None,
            replace_armed: None,
            resizing_sidebar: false,
            minimap_grab: None,
            selecting_text: false,
            last_click: None,
            quit_armed: false,
            close_armed: None,
            should_quit: false,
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
            if redraw {
                terminal.draw(|frame| ui::render(frame, self))?;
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
            } else if let Some(wait) = self.hover_wait() {
                // A hover waiting for the mouse to rest: shown when no
                // event comes in time.
                match events.recv_timeout(wait) {
                    Ok(event) => event,
                    Err(RecvTimeoutError::Timeout) => {
                        self.show_hover();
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
            AppEvent::Blame { file, line, result } => self.blamed(file, line, result),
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
            AppEvent::GitStatus(result) => {
                if let Some(error) = self.git.finished(result) {
                    self.message = Some(error);
                }
                self.apply_git_snapshot();
                true
            }
        };
        self.track_recent();
        self.check_settings();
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

    fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        self.hover = None;
        if self.quick.is_some() {
            return self.on_quick_key(key);
        }
        if self.prompt.is_some() {
            return self.on_prompt_key(key);
        }
        if self.focus == Focus::Terminal && self.on_terminal_key(key) {
            return;
        }
        if self.on_user_key(key) {
            self.chord = false;
            return;
        }
        if std::mem::take(&mut self.chord) {
            return self.on_chord_key(key);
        }
        let quit_armed = std::mem::take(&mut self.quit_armed);
        let close_armed = self.close_armed.take();
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        // Workbench keys work in every part.
        match key.code {
            // Ctrl+K starts a chord, as in VS Code: Ctrl+K S saves all.
            // (Ctrl+Shift+K, which legacy terminals send as Ctrl+K, deletes
            // lines; there it is Ctrl+K K.)
            KeyCode::Char('k') if ctrl && !key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.chord = true;
                self.message =
                    Some("(Ctrl+K) was pressed. Waiting for second key of chord...".into());
                return;
            }
            KeyCode::Char('q') if ctrl => return self.quit(quit_armed),
            // Alt+F5 / Shift+Alt+F5: the next / previous change.
            KeyCode::F(5) if alt && self.focus == Focus::Editor => {
                return self.go_to_change(!key.modifiers.contains(KeyModifiers::SHIFT));
            }
            // Ctrl+Shift+` (kitty) starts another shell; Ctrl+` (sent as
            // Ctrl+Space by legacy terminals) shows or hides the panel.
            KeyCode::Char('`' | '~') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.new_terminal();
            }
            KeyCode::Char('`' | ' ') if ctrl => return self.toggle_terminal(),
            // Ctrl+Shift+S needs the kitty protocol; Ctrl+Alt+S works
            // everywhere.
            KeyCode::Char('s' | 'S')
                if ctrl && (alt || key.modifiers.contains(KeyModifiers::SHIFT)) =>
            {
                return self.open_save_as();
            }
            KeyCode::Char('s') if ctrl => return self.save(),
            // The command palette; legacy terminals send Ctrl+Shift+P as
            // Ctrl+P, where `>` typed in Quick Open (or F1) gets there.
            KeyCode::Char('p' | 'P') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.open_quick(">");
            }
            KeyCode::F(1) => return self.open_quick(">"),
            // VS Code's Ctrl+, (kitty): the settings file.
            KeyCode::Char(',') if ctrl => return self.open_settings(),
            KeyCode::Char('f' | 'F') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.open_search();
            }
            KeyCode::Char('p') if ctrl && !alt => return self.open_quick(""),
            KeyCode::Char('g') if ctrl && !alt && !key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.open_quick(":");
            }
            KeyCode::Char('n') if ctrl => {
                self.workspace.new_untitled();
                self.focus = Focus::Editor;
                return;
            }
            KeyCode::Char('b') if ctrl => return self.toggle_sidebar(),
            KeyCode::Left | KeyCode::Right
                if alt && !ctrl && !key.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                return self.navigate(key.code == KeyCode::Right);
            }
            // Ctrl+Shift+E is VS Code's "show explorer".
            KeyCode::Char('0') if ctrl => return self.show_explorer(),
            KeyCode::Char('e' | 'E') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.show_explorer();
            }
            // VS Code's "show source control" (needs the kitty protocol).
            KeyCode::Char('g' | 'G') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.show_view(Activity::SourceControl);
            }
            // Ctrl+1..3 focus that group (Ctrl+2 and Ctrl+3: kitty, as legacy
            // terminals send them as Ctrl+Space and Esc); one past the last
            // splits, as VS Code does.
            KeyCode::Char(c @ '1'..='3') if ctrl => {
                return self.focus_group(c as usize - '1' as usize);
            }
            // Ctrl+\ (kitty: legacy terminals send it as Ctrl+4, the key
            // to go to the bracket there).
            KeyCode::Char('\\') if ctrl && !key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.split(false);
            }
            KeyCode::Char('w') if ctrl => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, close_armed);
                }
                return;
            }
            // Ctrl+Tab and Ctrl+Shift+Tab need the kitty keyboard protocol;
            // Ctrl+PgUp/PgDn work everywhere.
            KeyCode::PageUp | KeyCode::BackTab if ctrl => {
                self.workspace.cycle(-1);
                return self.reveal_active();
            }
            KeyCode::PageDown | KeyCode::Tab if ctrl => {
                self.workspace.cycle(1);
                return self.reveal_active();
            }
            // Alt+1..8 go to that tab, Alt+9 to the last one.
            KeyCode::Char(c @ '1'..='9') if alt => {
                let count = self.workspace.tab_count();
                let index = match c {
                    '9' => count.saturating_sub(1),
                    _ => c as usize - '1' as usize,
                };
                self.workspace.activate(index);
                return self.reveal_active();
            }
            _ => {}
        }

        if self.focus == Focus::Editor && self.on_find_key(key) {
            return;
        }

        match self.focus {
            Focus::Terminal => {}
            Focus::Sidebar if self.sidebar_view == Activity::Search => self.on_search_key(key),
            Focus::Sidebar if self.sidebar_view == Activity::SourceControl => {
                let scm = &mut self.scm;
                match key.code {
                    KeyCode::Esc => self.focus = Focus::Editor,
                    KeyCode::Up => scm.move_selection(-1),
                    KeyCode::Down => scm.move_selection(1),
                    KeyCode::PageUp => scm.page(-1),
                    KeyCode::PageDown => scm.page(1),
                    KeyCode::Home => scm.move_selection(isize::MIN),
                    KeyCode::End => scm.move_selection(isize::MAX),
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.open_selected_change(key.code == KeyCode::Enter);
                    }
                    _ => {}
                }
            }
            Focus::Sidebar => {
                let ex = &mut self.explorer;
                match key.code {
                    KeyCode::Esc => self.focus = Focus::Editor,
                    KeyCode::Up => ex.move_selection(-1),
                    KeyCode::Down => ex.move_selection(1),
                    KeyCode::PageUp => ex.page(-1),
                    KeyCode::PageDown => ex.page(1),
                    KeyCode::Home => ex.select_first(),
                    KeyCode::End => ex.select_last(),
                    KeyCode::Right => ex.expand_or_enter(),
                    KeyCode::Left => ex.collapse_or_leave(),
                    KeyCode::F(2) => self.open_rename(),
                    KeyCode::Delete => self.ask_delete(),
                    KeyCode::Char('c') if ctrl => self.copy_entry(false),
                    KeyCode::Char('x') if ctrl => self.copy_entry(true),
                    KeyCode::Char('v') if ctrl => self.paste_entry(),
                    KeyCode::Char('z') if ctrl => self.undo_file_op(),
                    // Enter opens and moves to the editor; Space opens and
                    // stays in the tree.
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(path) = ex.activate() {
                            self.open_file(path, key.code == KeyCode::Enter);
                        }
                    }
                    _ => {}
                }
            }
            Focus::Editor => {
                if key.code == KeyCode::Esc && self.peek.take().is_some() {
                    return;
                }
                if self.workspace.active_diff() == Some(DiffKind::Staged) {
                    return self.on_staged_diff_key(key);
                }
                if key_changes_text(key) && self.refuse_read_only() {
                    return;
                }
                let Some(ed) = self.workspace.active_mut() else {
                    return;
                };
                let shift = key.modifiers.contains(KeyModifiers::SHIFT);
                match key.code {
                    // Ctrl+Shift+Z needs the kitty protocol; Ctrl+Y works
                    // everywhere.
                    KeyCode::Char('z' | 'Z') if ctrl && shift => {
                        ed.redo();
                    }
                    KeyCode::Char('z') if ctrl => {
                        ed.undo();
                    }
                    KeyCode::Char('y') if ctrl => {
                        ed.redo();
                    }
                    KeyCode::Char('a') if ctrl => ed.select_all(),
                    KeyCode::Up if alt && shift => ed.copy_lines(false),
                    KeyCode::Down if alt && shift => ed.copy_lines(true),
                    KeyCode::Up if alt => ed.move_lines(true),
                    KeyCode::Down if alt => ed.move_lines(false),
                    // Ctrl+Shift+K (Ctrl+K K in legacy terminals). Legacy
                    // terminals send Ctrl+/ as Ctrl+7 (the same byte as
                    // Ctrl+_).
                    KeyCode::Char('k' | 'K') if ctrl => ed.delete_lines(),
                    KeyCode::Char('/' | '7') if ctrl => ed.toggle_comment(),
                    // Ctrl+Shift+\; legacy terminals send Ctrl+\ (with or
                    // without Shift) as the byte Ctrl+4 sends too.
                    KeyCode::Char('\\' | '|') if ctrl && shift => ed.go_to_bracket(),
                    KeyCode::Char('4') if ctrl => ed.go_to_bracket(),
                    // Ctrl+Enter needs the kitty protocol; others send Enter.
                    KeyCode::Enter if ctrl => ed.insert_line(!shift),
                    // Legacy terminals send Ctrl+Backspace as Ctrl+H; macOS
                    // habit is Option+Backspace.
                    KeyCode::Backspace if ctrl || alt => ed.delete_word_left(),
                    KeyCode::Char('h') if ctrl => ed.delete_word_left(),
                    KeyCode::Delete if ctrl => ed.delete_word_right(),
                    KeyCode::Left if ctrl => ed.motion(shift, Editor::move_word_left),
                    KeyCode::Right if ctrl => ed.motion(shift, Editor::move_word_right),
                    KeyCode::Char('c') if ctrl => self.clipboard.copy(ed.copy()),
                    KeyCode::Char('x') if ctrl => self.clipboard.copy(ed.cut()),
                    KeyCode::Char('v') if ctrl => {
                        if let Some(clip) = self.clipboard.paste() {
                            ed.paste(&clip);
                        }
                    }
                    KeyCode::Char(c) if !ctrl && !alt => ed.insert_char(c),
                    KeyCode::Enter => ed.insert_newline(),
                    KeyCode::Tab => ed.indent(),
                    KeyCode::BackTab => ed.outdent(),
                    KeyCode::Backspace => ed.backspace(),
                    KeyCode::Delete => ed.delete(),
                    KeyCode::Esc => ed.clear_selection(),
                    // Shift extends the selection with every move.
                    KeyCode::Left => ed.left(shift),
                    KeyCode::Right => ed.right(shift),
                    KeyCode::Up => ed.motion(shift, Editor::move_up),
                    KeyCode::Down => ed.motion(shift, Editor::move_down),
                    KeyCode::Home if ctrl => ed.motion(shift, Editor::move_doc_start),
                    KeyCode::End if ctrl => ed.motion(shift, Editor::move_doc_end),
                    KeyCode::Home => ed.motion(shift, Editor::move_home),
                    KeyCode::End => ed.motion(shift, Editor::move_end),
                    KeyCode::PageUp => ed.motion(shift, Editor::page_up),
                    KeyCode::PageDown => ed.motion(shift, Editor::page_down),
                    _ => {}
                }
            }
        }
    }

    /// Returns whether the screen needs a redraw.
    fn on_mouse(&mut self, mouse: MouseEvent) -> bool {
        let at = Position::new(mouse.column, mouse.row);
        if mouse.kind == MouseEventKind::Moved {
            return self.hover_at(at);
        }
        // Anything else the mouse does closes a hover.
        self.hover = None;
        if self.quick.is_some() {
            return self.on_quick_mouse(mouse, at);
        }
        // As VS Code's quick input, the prompt closes on a click elsewhere.
        if self.prompt.is_some() {
            if !matches!(mouse.kind, MouseEventKind::Down(_)) {
                return false;
            }
            self.prompt = None;
        }
        let areas = self.view.areas;
        let hits = |rect: Option<Rect>| rect.is_some_and(|r| r.contains(at));
        if let Some(redraw) = self.on_panel_mouse(mouse, at) {
            return redraw;
        }

        let close_armed = match mouse.kind {
            MouseEventKind::Down(_) => self.close_armed.take(),
            _ => None,
        };
        let tab_at = self
            .view
            .tabs
            .iter()
            .find(|tab| tab.area.contains(at))
            .copied();

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, group)) =
                    self.view.split_buttons.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.focus_group(group);
                self.split(false);
                true
            }
            MouseEventKind::Down(MouseButton::Left) if let Some(tab) = tab_at => {
                let index = tab.index;
                let group = tab.group;
                if group != self.workspace.focused_group() {
                    self.focus_group(group);
                }
                if tab.close.contains(at) {
                    self.close_tab(index, close_armed);
                } else {
                    self.workspace.activate(index);
                    self.focus = Focus::Editor;
                    self.reveal_active();
                }
                true
            }
            MouseEventKind::Down(MouseButton::Middle) if let Some(tab) = tab_at => {
                let index = tab.index;
                if tab.group != self.workspace.focused_group() {
                    self.focus_group(tab.group);
                }
                self.close_tab(index, close_armed);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, button)) =
                    self.view.search_hits.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.click_search(button);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, action)) =
                    self.view.explorer_hits.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.focus = Focus::Sidebar;
                self.explorer_action(action);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, button)) =
                    self.view.find_hits.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.click_find(button);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, item)) =
                    self.view.status_items.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.click_status_item(item);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some((_, path)) =
                    self.view.breadcrumbs.iter().find(|(r, _)| r.contains(at)) =>
            {
                // VS Code opens a picker; showing the place in the explorer
                // serves the same purpose here.
                let path = path.clone();
                self.explorer.reveal(&path);
                self.show_explorer();
                true
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if hits(areas.sidebar_border()) {
                    self.resizing_sidebar = true;
                    false
                } else if areas.activity_bar.contains(at) {
                    match ui::activity_at(areas.activity_bar, at) {
                        Some(activity) => {
                            self.click_activity(activity);
                            true
                        }
                        None => false,
                    }
                } else if hits(areas.sidebar) {
                    self.focus = Focus::Sidebar;
                    let list = self.view.sidebar_list;
                    if list.contains(at) {
                        // A single click opens a file, as in VS Code, and
                        // keeps the focus in the sidebar.
                        let row = (at.y - list.y) as usize;
                        if self.sidebar_view == Activity::Search {
                            match self.search.click(row) {
                                Some(Row::File(file)) => self.search.toggle(file),
                                Some(row) => self.open_search_row(row, false),
                                None => {}
                            }
                        } else if self.sidebar_view == Activity::SourceControl {
                            if self.scm.click(row).is_some() {
                                self.open_selected_change(false);
                            }
                        } else {
                            let opened = self.explorer.click(row);
                            self.explorer_drag = self
                                .explorer
                                .selected_entry()
                                .map(|entry| entry.path.clone());
                            if let Some(path) = opened {
                                self.open_file(path, false);
                            }
                        }
                    }
                    true
                } else if areas.editor.contains(at) {
                    if let Some(&(_, button)) =
                        self.view.peek_buttons.iter().find(|(r, _)| r.contains(at))
                    {
                        match button {
                            PeekButton::Close => self.peek = None,
                            PeekButton::Previous => self.go_to_change(false),
                            PeekButton::Next => self.go_to_change(true),
                        }
                        return true;
                    }
                    if self.view.peek.contains(at) {
                        return false;
                    }
                    if let Some(&(_, group, button)) =
                        self.view.diff_buttons.iter().find(|(r, ..)| r.contains(at))
                    {
                        self.focus_group(group);
                        match button {
                            DiffButton::OpenFile => self.open_file_of_diff(),
                            DiffButton::ToggleInline => self.diff_inline = !self.diff_inline,
                        }
                        return true;
                    }
                    self.focus_group_at(at);
                    self.focus = Focus::Editor;
                    if self.press_marker(at) {
                        return true;
                    }
                    if self.view.minimap.contains(at) {
                        self.press_minimap(at);
                        return true;
                    }
                    let shift = mouse.modifiers.contains(KeyModifiers::SHIFT);
                    self.press_editor(at, shift);
                    true
                } else {
                    false
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if let Some(grab) = self.minimap_grab {
                    self.drag_minimap(at, grab);
                    true
                } else if self.resizing_sidebar {
                    if let Some(sidebar) = areas.sidebar {
                        let width = at.x.saturating_sub(sidebar.x) + 1;
                        self.layout.set_sidebar_width(width);
                    }
                    true
                } else if self.selecting_text {
                    self.click_editor(at, true);
                    true
                } else if let Some(source) = &self.explorer_drag {
                    let list = self.view.sidebar_list;
                    let target = list
                        .contains(at)
                        .then(|| self.explorer.row_at((at.y - list.y) as usize))
                        .flatten()
                        .map(|row| match row.entry.is_dir {
                            true => row.entry.path.clone(),
                            false => row.entry.path.parent().unwrap_or(&row.entry.path).into(),
                        })
                        .filter(|dir| {
                            !dir.starts_with(source) && source.parent() != Some(dir.as_path())
                        });
                    let changed = target != self.drop_target;
                    self.drop_target = target;
                    changed
                } else {
                    false
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let dropped = match (self.explorer_drag.take(), self.drop_target.take()) {
                    (Some(source), Some(dir)) => {
                        let result = self.file_ops.move_into(&source, &dir);
                        self.apply_file_op(result, "move");
                        true
                    }
                    _ => false,
                };
                self.resizing_sidebar = false;
                self.minimap_grab = None;
                self.selecting_text = false;
                dropped
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                if hits(areas.sidebar) {
                    match self.sidebar_view {
                        Activity::SourceControl => self.scm.scroll_wheel(delta),
                        Activity::Search => self.search.scroll_wheel(delta),
                        _ => self.explorer.scroll_wheel(delta),
                    }
                    true
                } else if areas.editor.contains(at) {
                    let group = self.view.groups.iter().position(|g| g.area.contains(at));
                    let group = group.unwrap_or(self.workspace.focused_group());
                    if let Some(key) = self.diff_key(group) {
                        if let Some(doc) = self.diffs.get_mut(&key) {
                            doc.scroll_by(delta * 3);
                        }
                        return true;
                    }
                    self.workspace
                        .with_group(group, |ed| ed.scroll_wheel(delta))
                        .is_some()
                } else {
                    false
                }
            }
            // Plain mouse moves arrive constantly: never redraw for them.
            _ => false,
        }
    }

    /// A press on the slider grabs it; elsewhere the slider jumps to center
    /// on the press, and stays grabbed there, as in VS Code.
    fn press_minimap(&mut self, at: Position) {
        let top = self.view.minimap_top as isize;
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let line = 2 * (at.y - self.view.minimap.y) as isize;
        let slider_top = ed.scroll_line() as isize - top;
        let height = ed.viewport_height() as isize;
        let grab = if (slider_top..slider_top + height).contains(&line) {
            line - slider_top
        } else {
            height / 2
        };
        self.minimap_grab = Some(grab);
        self.drag_minimap(at, grab);
    }

    fn drag_minimap(&mut self, at: Position, grab: isize) {
        let area = self.view.minimap;
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let line = 2 * (at.y as isize - area.y as isize);
        let capacity = area.height as usize * 2;
        let total = ed.buffer.len_lines();
        ed.scroll_to(minimap::scroll_for_slider(line - grab, total, capacity));
    }

    /// Clicks left of the text (on line numbers) go to the first visible column.
    /// A press in the text: one click places the cursor (Shift: extends the
    /// selection), a second selects the word, a third the line.
    fn press_editor(&mut self, at: Position, shift: bool) {
        if !self.view.editor_body.contains(at) {
            return;
        }
        let now = Instant::now();
        let count = match self.last_click {
            Some((time, place, count)) if place == at && now - time < DOUBLE_CLICK => count % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, at, count));
        self.selecting_text = true;
        self.find.focused = false;
        self.click_editor(at, shift && count == 1);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match count {
            2 => ed.select_word(),
            3 => ed.select_line(),
            _ => {}
        }
    }

    /// Places the cursor at a cell of the text (left of the text: its first
    /// column). Outside the text, as while dragging past its edges, the
    /// nearest cell.
    fn click_editor(&mut self, at: Position, extend: bool) {
        let group = self.workspace.focused_group();
        if let Some(hit) = self.view.diff_hits.iter().find(|h| h.group == group) {
            let text = hit.text;
            if text.is_empty() || !hit.area.contains(at) && !extend {
                return;
            }
            let row = (at.y.clamp(text.y, text.bottom() - 1) - text.y) as usize;
            let cell = at.x.saturating_sub(text.x).min(text.width - 1) as usize;
            let line = hit.lines.get(row).copied().flatten();
            if let (Some(line), Some(ed)) = (line, self.workspace.active_mut()) {
                ed.click_line(line, cell, extend);
            }
            return;
        }
        let text = self.view.editor_text;
        if text.is_empty() {
            return;
        }
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x).min(text.width - 1);
        if let Some(ed) = self.workspace.active_mut() {
            ed.click(row as usize, cell as usize, extend);
        }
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
            Command::ExplorerNewFile => self.explorer_action(explorer::Action::NewFile),
            Command::ExplorerNewFolder => self.explorer_action(explorer::Action::NewFolder),
            Command::ExplorerCollapse => self.explorer_action(explorer::Action::CollapseAll),
            Command::ExplorerRename => self.open_rename(),
            Command::ExplorerDelete => self.ask_delete(),
            Command::FindInFiles => self.open_search(),
            Command::OpenSettings => self.open_settings(),
            Command::OpenKeybindings => self.open_keybindings(),
            Command::ToggleTerminal => self.toggle_terminal(),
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
        self.quick = Some(QuickOpen::new(
            self.workspace.root(),
            text,
            self.recent.clone(),
            self.recent_commands.clone(),
        ));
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
        self.settings_stamp = stamp_of(settings::path());
        match settings::load() {
            Ok(loaded) => {
                self.auto_save = AutoSave::from_settings(&loaded);
                settings::apply(loaded);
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

    fn hover_target(&mut self, at: Position) -> Option<HoverTarget> {
        if self.quick.is_some() || self.prompt.is_some() {
            return None;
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
        // The marker column: right of the line numbers.
        let (group, hit) = self.view.groups.iter().enumerate().find(|(_, g)| {
            !g.text.is_empty()
                && at.x + 1 == g.text.x
                && (g.text.y..g.text.bottom()).contains(&at.y)
        })?;
        let row = (at.y - hit.text.y) as usize;
        self.workspace
            .with_group(group, |ed| {
                let line = ed.scroll_line() + row;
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
        Some(HOVER_DELAY.saturating_sub(hover.since.elapsed()))
    }

    /// The mouse rested: the hover's text, a marker's commit asked of git.
    fn show_hover(&mut self) {
        let Some(hover) = &mut self.hover else {
            return;
        };
        hover.shown = true;
        hover.lines = match &hover.target {
            HoverTarget::Tab { group, index } => {
                let doc = self.workspace.group_tabs(*group).get(*index).copied();
                let ed = doc.and_then(|doc| self.workspace.docs().get(doc));
                match ed {
                    Some(ed) => match ed.buffer.path() {
                        Some(path) => vec![path.display().to_string()],
                        None => vec![format!("{} (not saved yet)", ed.buffer.name())],
                    },
                    None => Vec::new(),
                }
            }
            HoverTarget::Breadcrumb(path) => vec![path.display().to_string()],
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
        if stamp_of(settings::path()) != self.settings_stamp {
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
    fn open_settings(&mut self) {
        let Some(path) = settings::path() else {
            self.message = Some("No config directory (HOME is not set)".into());
            return;
        };
        self.open_config(path, settings::TEMPLATE);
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
        }
    }

    /// Opens the folder as it was left: its tabs where their cursors were,
    /// the sidebar and the explorer's open folders.
    pub fn restore_session(&mut self) {
        let Some(session) = Session::load(self.workspace.root()) else {
            return;
        };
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
            _ => Activity::Explorer,
        };
        self.explorer.restore_expanded(session.expanded);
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
            return self.show_view(Activity::SourceControl);
        }
        if item == StatusItem::LineEnding && self.refuse_read_only() {
            return;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match item {
            StatusItem::Branch => {}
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
        self.sidebar_view = view;
        self.layout.sidebar_visible = true;
        self.focus = Focus::Sidebar;
    }

    /// Clicking the shown view's icon hides the sidebar, as in VS Code.
    fn click_activity(&mut self, activity: Activity) {
        match activity {
            _ if self.layout.sidebar_visible && self.sidebar_view == activity => {
                self.layout.sidebar_visible = false;
                self.focus = Focus::Editor;
            }
            Activity::Search => self.open_search(),
            _ => self.show_view(activity),
        }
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
        self.open_file(path, focus_editor);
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
        let path = self.workspace.group_editor(group)?.buffer.path()?;
        Some((path.to_path_buf(), kind))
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
            DiffKind::Staged => self.diffs.get(&key).and_then(|doc| {
                let row = doc.current.unwrap_or(doc.scroll);
                doc.rows[row.min(doc.rows.len().saturating_sub(1))..]
                    .iter()
                    .find_map(|row| row.new)
            }),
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
        if self.workspace.active_diff() == Some(DiffKind::Staged) {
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
    fn press_marker(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(text) = self.view.groups.get(group).map(|g| g.text) else {
            return false;
        };
        if text.is_empty() || at.x + 1 != text.x || !(text.y..text.bottom()).contains(&at.y) {
            return false;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let line = ed.scroll_line() + (at.y - text.y) as usize;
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
                self.message = Some(STAGED_READ_ONLY.into());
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
        let Some(doc) = self.workspace.tab_doc(index) else {
            return;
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

    fn open_file(&mut self, path: PathBuf, focus_editor: bool) {
        match self.workspace.open(&path) {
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
        match key.code {
            KeyCode::Char('s' | 'S') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            KeyCode::Char('s' | 'S') if plain => self.save_all(),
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
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if ed.buffer.path().is_none() {
            return self.open_save_as();
        }
        self.message = Some(match ed.save() {
            Ok(()) => format!("Recorded {}", ed.buffer.name()),
            Err(err) => format!("Save failed: {err}"),
        });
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
        if self.panel.visible && self.focus == Focus::Terminal {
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
                let button = self.view.panel_buttons.iter().find(|(r, _)| r.contains(at));
                let tab = self.view.panel_tabs.iter().find(|(r, _)| r.contains(at));
                match (button.map(|&(_, b)| b), tab.map(|&(_, t)| t)) {
                    (Some(PanelButton::New), _) => self.new_terminal(),
                    (Some(PanelButton::Kill), _) => self.kill_terminal(),
                    (Some(PanelButton::Close), _) => {
                        self.panel.visible = false;
                        self.focus = Focus::Editor;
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
        if self.workspace.active_diff() == Some(DiffKind::Staged) {
            self.message = Some(STAGED_READ_ONLY.into());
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

const STAGED_READ_ONLY: &str = "Staged changes are read-only here: open the file to edit it";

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
