//! The Run and Debug view: a toolbar, the launch configurations (or, while
//! debugging, the variables and the call stack), watch expressions and every
//! breakpoint, each section folding. The values' rows are in `run_values`.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::Position;

use super::{App, Focus, debug::LaunchChoice};
use crate::{commands::Command, dap::State, editor::Breakpoint};

/// A section of the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunSection {
    /// What F5 can launch, while not debugging.
    Launch,
    Variables,
    Watch,
    CallStack,
    Breakpoints,
}

impl RunSection {
    pub fn title(self) -> &'static str {
        match self {
            Self::Launch => "CONFIGURATIONS",
            Self::Variables => "VARIABLES",
            Self::Watch => "WATCH",
            Self::CallStack => "CALL STACK",
            Self::Breakpoints => "BREAKPOINTS",
        }
    }
}

/// A row of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunRow {
    Header(RunSection),
    /// The `n`th launch choice.
    Launch(usize),
    Thread {
        id: i64,
        name: String,
        stopped: bool,
    },
    /// The stopped thread's `n`th frame.
    Frame(usize),
    /// `path`'s `n`th breakpoint.
    Breakpoint(PathBuf, usize),
    /// A scope or a variable (`value` empty for a scope), `depth` in, folded
    /// or not by `key`; `reference` non-zero when it has children.
    Value {
        key: String,
        depth: usize,
        name: String,
        value: String,
        kind: Option<String>,
        reference: i64,
        /// A page of an array's elements (`[100..199]`), not a value.
        page: bool,
        /// Its container's reference (its scope's, its struct's): where its
        /// value is set.
        parent: i64,
    },
    /// Children being fetched: `reference`'s, those `children`.
    Loading {
        depth: usize,
        reference: i64,
        children: crate::dap::Children,
    },
    /// The `n`th watch expression.
    Watch(usize),
    /// Frame `n` of another thread, by its id: shown once it is opened.
    OtherFrame(i64, usize),
    /// An exception entry, by id: a filter's, or "Rust: on panic".
    Exception(String),
    /// Said where a section has nothing.
    Note(String),
}

/// A button of the view's toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DebugButton {
    Start,
    Continue,
    Pause,
    StepOver,
    StepInto,
    StepOut,
    Restart,
    Stop,
}

impl DebugButton {
    pub fn command(self) -> Command {
        match self {
            Self::Start => Command::StartDebugging,
            Self::Continue => Command::ContinueDebugging,
            Self::Pause => Command::PauseDebugging,
            Self::StepOver => Command::StepOver,
            Self::StepInto => Command::StepInto,
            Self::StepOut => Command::StepOut,
            Self::Restart => Command::RestartDebugging,
            Self::Stop => Command::StopDebugging,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Start => "Start Debugging",
            Self::Continue => "Continue",
            Self::Pause => "Pause",
            Self::StepOver => "Step Over",
            Self::StepInto => "Step Into",
            Self::StepOut => "Step Out",
            Self::Restart => "Restart",
            Self::Stop => "Stop",
        }
    }
}

/// The view's selection, scroll and folded sections; the launch choices'
/// error, if launch.json cannot be read.
#[derive(Default)]
pub struct RunView {
    pub selected: usize,
    pub scroll: usize,
    pub folded: Vec<RunSection>,
    pub error: Option<String>,
    /// Watch expressions, kept per folder in the session.
    pub watches: Vec<String>,
    /// Values whose open state differs from their default, by key.
    pub toggled: std::collections::HashSet<String>,
    /// Values shown this stop, and at the last, by key.
    pub seen: std::collections::HashMap<String, String>,
    pub before: std::collections::HashMap<String, String>,
    /// Exception entries turned on or off, by id: kept per folder.
    pub exceptions: std::collections::BTreeMap<String, bool>,
}

impl App {
    /// Before drawing: the breakpoints of open files taken in, and the
    /// launch choices read again while not debugging.
    pub(crate) fn refresh_run_view(&mut self) {
        self.sync_breakpoints();
        if self.debugging() {
            self.fetch_values();
            return;
        }
        match self.launch_choices() {
            Ok(choices) => {
                self.launch_choices = choices;
                self.run_view.error = None;
            }
            Err(why) => {
                self.launch_choices.clear();
                self.run_view.error = Some(why);
            }
        }
    }

    pub fn run_rows(&self) -> Vec<RunRow> {
        let folded = |s| self.run_view.folded.contains(&s);
        let mut rows = Vec::new();
        if self.debugging() {
            rows.push(RunRow::Header(RunSection::Variables));
            if !folded(RunSection::Variables) {
                self.variable_rows(&mut rows);
            }
            rows.push(RunRow::Header(RunSection::Watch));
            if !folded(RunSection::Watch) {
                self.watch_rows(&mut rows);
            }
            rows.push(RunRow::Header(RunSection::CallStack));
            if !folded(RunSection::CallStack) {
                let (threads, stopped, _) = self.dap.threads();
                if threads.is_empty() {
                    rows.push(RunRow::Note("Running".into()));
                }
                for thread in threads {
                    let is_stopped = Some(thread.id) == stopped;
                    rows.push(RunRow::Thread {
                        id: thread.id,
                        name: thread.name,
                        stopped: is_stopped,
                    });
                    if is_stopped {
                        rows.extend((0..self.dap.frames().len()).map(RunRow::Frame));
                    } else if stopped.is_some() && self.dap.thread_open(thread.id) {
                        match self.dap.thread_frames(thread.id) {
                            None => rows.push(RunRow::Note("Loading…".into())),
                            Some(Err(why)) => rows.push(RunRow::Note(why.to_string())),
                            Some(Ok(frames)) => rows.extend(
                                (0..frames.len()).map(|i| RunRow::OtherFrame(thread.id, i)),
                            ),
                        }
                    }
                }
            }
        } else {
            rows.push(RunRow::Header(RunSection::Launch));
            if !folded(RunSection::Launch) {
                match &self.run_view.error {
                    Some(why) => rows.push(RunRow::Note(why.clone())),
                    None if self.launch_choices.is_empty() => rows.push(RunRow::Note(
                        "Nothing to debug: add .vscode/launch.json, or open a Cargo project".into(),
                    )),
                    None => rows.extend((0..self.launch_choices.len()).map(RunRow::Launch)),
                }
            }
            rows.push(RunRow::Header(RunSection::Watch));
            if !folded(RunSection::Watch) {
                self.watch_rows(&mut rows);
            }
        }
        rows.push(RunRow::Header(RunSection::Breakpoints));
        if !folded(RunSection::Breakpoints) {
            rows.extend(
                self.dap
                    .exception_entries()
                    .into_iter()
                    .map(|e| RunRow::Exception(e.id)),
            );
            if self.breakpoints.is_empty() {
                rows.push(RunRow::Note(
                    "None yet: F9 sets one on the cursor's line".into(),
                ));
            }
            for (path, list) in &self.breakpoints {
                rows.extend((0..list.len()).map(|i| RunRow::Breakpoint(path.clone(), i)));
            }
        }
        rows
    }

    /// The toolbar's buttons, and whether each can be pressed now.
    pub fn debug_buttons(&self) -> Vec<(DebugButton, bool)> {
        let stopped = self.dap.state() == Some(State::Stopped);
        match self.dap.state() {
            None => vec![(DebugButton::Start, true)],
            Some(_) => vec![
                match stopped {
                    true => (DebugButton::Continue, true),
                    false => (DebugButton::Pause, self.dap.state() == Some(State::Running)),
                },
                (DebugButton::StepOver, stopped),
                (DebugButton::StepInto, stopped),
                (DebugButton::StepOut, stopped),
                (DebugButton::Restart, true),
                (DebugButton::Stop, true),
            ],
        }
    }

    /// The one F5 launches: the last chosen, else the first.
    pub fn default_launch(&self) -> Option<usize> {
        let choices = &self.launch_choices;
        choices
            .iter()
            .position(|c| Some(c.label()) == self.last_launch)
            .or((!choices.is_empty()).then_some(0))
    }

    /// The `index`th launch choice's name.
    pub fn launch_label(&self, index: usize) -> Option<String> {
        self.launch_choices.get(index).map(LaunchChoice::label)
    }

    /// The launch choice's description: where it comes from.
    pub fn launch_description(&self, index: usize) -> String {
        match self.launch_choices.get(index) {
            Some(LaunchChoice::Config(config)) => format!("launch.json, {}", config.kind),
            Some(LaunchChoice::Cargo) => "Cargo.toml".into(),
            None => String::new(),
        }
    }

    /// `path`'s `index`th breakpoint.
    pub fn run_breakpoint(&self, path: &Path, index: usize) -> Option<&Breakpoint> {
        self.breakpoints.get(path)?.get(index)
    }

    /// Whether the adapter placed the breakpoint; `None` while not debugging.
    pub fn breakpoint_placed(&self, path: &Path, line: usize) -> Option<bool> {
        let placed = self.dap.placed(path)?;
        Some(placed.iter().any(|p| p.line == line && p.verified))
    }

    fn selected_run_row(&self) -> usize {
        self.run_view
            .selected
            .min(self.run_rows().len().saturating_sub(1))
    }

    pub(super) fn on_run_key(&mut self, key: KeyEvent) {
        let rows = self.run_rows();
        let last = rows.len().saturating_sub(1);
        let selected = self.selected_run_row();
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let row = rows.get(selected).cloned();
        self.run_view.selected = match key.code {
            KeyCode::Up => selected.saturating_sub(1),
            KeyCode::Down => (selected + 1).min(last),
            KeyCode::PageUp => selected.saturating_sub(10),
            KeyCode::PageDown => (selected + 10).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Left | KeyCode::Right => {
                let open = key.code == KeyCode::Right;
                match row {
                    Some(RunRow::Header(section)) => self.fold_run_section(section, !open),
                    Some(RunRow::Thread {
                        id, stopped: false, ..
                    }) => self.dap.toggle_thread(id, open),
                    Some(RunRow::Value { key, reference, .. })
                        if reference != 0 && self.value_open(&key) != open =>
                    {
                        self.toggle_value(&key);
                    }
                    Some(RunRow::Watch(i)) => {
                        if let Some(key) = self.watch_key(i)
                            && self.value_open(&key) != open
                        {
                            self.toggle_value(&key);
                        }
                    }
                    _ => {}
                }
                selected
            }
            KeyCode::Insert => {
                self.add_watch_expression();
                selected
            }
            // A variable's value, a watch's expression.
            KeyCode::F(2) => {
                match row {
                    Some(RunRow::Value { .. }) => self.set_value(),
                    _ => self.edit_watch_expression(),
                }
                selected
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.copy_value();
                selected
            }
            KeyCode::Enter => {
                if let Some(row) = row {
                    self.activate_run_row(&row, true);
                }
                return;
            }
            // A breakpoint's checkbox; else as Enter, staying here.
            KeyCode::Char(' ') => {
                match row {
                    Some(RunRow::Exception(id)) => self.toggle_exception(&id),
                    Some(RunRow::Breakpoint(path, index)) => {
                        self.edit_listed_breakpoints(&path, |list| {
                            list[index].enabled = !list[index].enabled;
                        });
                    }
                    Some(row) => self.activate_run_row(&row, false),
                    None => {}
                }
                return;
            }
            KeyCode::Delete | KeyCode::Backspace => {
                match row {
                    Some(RunRow::Breakpoint(path, index)) => {
                        self.edit_listed_breakpoints(&path, |list| {
                            list.remove(index);
                        });
                    }
                    Some(RunRow::Watch(_)) => self.remove_watch_expression(),
                    _ => {}
                }
                selected
            }
            KeyCode::F(10) | KeyCode::Menu if shift || key.code == KeyCode::Menu => {
                let list = self.view.sidebar_list;
                let at = selected.saturating_sub(self.run_view.scroll) as u16;
                self.right_press_run(at as usize, (list.x + 2, list.y + at + 1));
                return;
            }
            KeyCode::Esc => {
                self.focus = Focus::Editor;
                selected
            }
            _ => selected,
        };
    }

    fn fold_run_section(&mut self, section: RunSection, fold: bool) {
        let folded = &mut self.run_view.folded;
        folded.retain(|&s| s != section);
        if fold {
            folded.push(section);
        }
    }

    /// Enter on a row (a click, with `leave` false): a header folds, a
    /// configuration launches, a frame is chosen and a breakpoint gone to.
    fn activate_run_row(&mut self, row: &RunRow, leave: bool) {
        match row {
            RunRow::Header(section) => {
                let fold = !self.run_view.folded.contains(section);
                self.fold_run_section(*section, fold);
            }
            &RunRow::Launch(index) => self.launch_chosen(index),
            &RunRow::Frame(index) => {
                self.dap.select_frame(index);
                let frame = self.dap.frames().get(index).cloned();
                match frame.and_then(|f| f.path.clone().map(|p| (p, f))) {
                    Some((path, frame)) => {
                        self.open_file(path, true);
                        if let Some(ed) = self.workspace.active_mut() {
                            ed.go_to(frame.line, frame.column);
                        }
                        if leave {
                            self.focus = Focus::Editor;
                        }
                    }
                    None => self.message = Some("No source for this frame".into()),
                }
            }
            RunRow::Breakpoint(path, index) => {
                if self.go_to_listed_breakpoint(path, *index) && leave {
                    self.focus = Focus::Editor;
                }
            }
            RunRow::Value { key, reference, .. } if *reference != 0 => self.toggle_value(key),
            &RunRow::Watch(index) => match self.dap.evaluated(&self.run_view.watches[index]) {
                Some(Ok(v)) if v.reference != 0 => {
                    if let Some(key) = self.watch_key(index) {
                        self.toggle_value(&key);
                    }
                }
                _ if leave => self.edit_watch_expression(),
                _ => {}
            },
            RunRow::Exception(id) => self.toggle_exception(id),
            &RunRow::Thread { id, stopped, .. } => {
                if !stopped {
                    let open = !self.dap.thread_open(id);
                    self.dap.toggle_thread(id, open);
                }
            }
            &RunRow::OtherFrame(thread, index) => {
                if self.dap.choose_thread_frame(thread, index) {
                    let frame = self.dap.frames().get(index).cloned();
                    self.run_view.before.clear();
                    match frame.and_then(|f| f.path.clone().map(|p| (p, f))) {
                        Some((path, frame)) => {
                            self.open_file(path, true);
                            if let Some(ed) = self.workspace.active_mut() {
                                ed.go_to(frame.line, frame.column);
                            }
                            if leave {
                                self.focus = Focus::Editor;
                            }
                        }
                        None => self.message = Some("No source for this frame".into()),
                    }
                }
            }
            RunRow::Note(_) | RunRow::Value { .. } | RunRow::Loading { .. } => {}
        }
    }

    /// Turns exception entry `id` on or off, and sends it.
    fn toggle_exception(&mut self, id: &str) {
        let on = self
            .dap
            .exception_entries()
            .iter()
            .find(|e| e.id == id)
            .is_some_and(|e| e.on);
        self.run_view.exceptions.insert(id.to_string(), !on);
        self.dap.set_exceptions(&self.run_view.exceptions);
    }

    /// The exception entry `id`, as listed.
    pub fn exception_entry(&self, id: &str) -> Option<crate::dap::ExceptionEntry> {
        self.dap
            .exception_entries()
            .into_iter()
            .find(|e| e.id == id)
    }

    /// What the program stopped on (a panic's message), while stopped.
    pub fn pause_description(&self) -> Option<&str> {
        self.pause_description.as_deref()
    }

    /// Opens `path` at its `index`th breakpoint's line.
    fn go_to_listed_breakpoint(&mut self, path: &Path, index: usize) -> bool {
        let Some(line) = self.run_breakpoint(path, index).map(|b| b.line) else {
            return false;
        };
        if !path.exists() {
            self.message = Some(format!(
                "{} no longer exists: Delete removes its breakpoint",
                path.strip_prefix(self.workspace.root())
                    .unwrap_or(path)
                    .display()
            ));
            return false;
        }
        self.open_file(path.to_path_buf(), true);
        self.sync_breakpoints();
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path)
        {
            ed.go_to(line, 0);
            return true;
        }
        false
    }

    /// Changes `path`'s breakpoints, open or not, and sends them.
    fn edit_listed_breakpoints(&mut self, path: &Path, edit: impl FnOnce(&mut Vec<Breakpoint>)) {
        self.sync_breakpoints();
        let mut list = self.breakpoints.get(path).cloned().unwrap_or_default();
        if list.is_empty() {
            return;
        }
        edit(&mut list);
        if let Some(ed) = self
            .workspace
            .docs_mut()
            .iter_mut()
            .find(|ed| ed.buffer.path() == Some(path) && ed.breakpoints_restored())
        {
            ed.set_breakpoints(list.clone());
        }
        match list.is_empty() {
            true => self.breakpoints.remove(path),
            false => self.breakpoints.insert(path.to_path_buf(), list),
        };
        self.sync_breakpoints();
    }

    /// A click on the list's `row`th row: a breakpoint's icon turns it on or
    /// off; else as Space.
    pub(super) fn click_run(&mut self, row: usize, at: Position) {
        let index = self.run_view.scroll + row;
        let Some(row) = self.run_rows().get(index).cloned() else {
            return;
        };
        self.run_view.selected = index;
        let list = self.view.sidebar_list;
        match row {
            RunRow::Breakpoint(path, i) if at.x < list.x + 4 => {
                self.edit_listed_breakpoints(&path, |list| {
                    list[i].enabled = !list[i].enabled;
                });
            }
            row => self.activate_run_row(&row, false),
        }
    }

    /// A right click (or Shift+F10) on the list's `row`th row: a breakpoint's
    /// menu, the cursor taken to it.
    pub(super) fn right_press_run(&mut self, row: usize, menu_at: (u16, u16)) {
        let index = self.run_view.scroll + row;
        let row = self.run_rows().get(index).cloned();
        match row {
            Some(RunRow::Watch(_)) => {
                self.run_view.selected = index;
                self.menu = Some(crate::menu::Menu::watch(menu_at, true));
                return;
            }
            Some(RunRow::Value { depth, .. }) if depth > 0 => {
                self.run_view.selected = index;
                self.menu = Some(crate::menu::Menu::watch(menu_at, false));
                return;
            }
            Some(RunRow::Header(RunSection::Watch)) => {
                self.run_view.selected = index;
                self.menu = Some(crate::menu::Menu::watch(menu_at, true));
                return;
            }
            _ => {}
        }
        let Some(RunRow::Breakpoint(path, i)) = row else {
            return;
        };
        self.run_view.selected = index;
        if self.go_to_listed_breakpoint(&path, i) {
            let current = self.run_breakpoint(&path, i).cloned();
            self.menu = Some(crate::menu::Menu::breakpoint(menu_at, current.as_ref()));
        }
    }

    pub(super) fn scroll_run(&mut self, delta: isize) {
        let last = self.run_rows().len().saturating_sub(1);
        self.run_view.scroll = self.run_view.scroll.saturating_add_signed(delta).min(last);
    }

    /// What resting on the list's `row`th row says.
    pub(super) fn run_row_tip(&self, row: usize) -> Option<Vec<String>> {
        let rows = self.run_rows();
        let root = self.workspace.root();
        let relative = |path: &Path| {
            path.strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string()
        };
        Some(match rows.get(self.run_view.scroll + row)? {
            RunRow::Header(_) | RunRow::Loading { .. } => return None,
            RunRow::Note(text) => vec![text.trim().to_string()],
            row @ (RunRow::Value { .. } | RunRow::Watch(_)) => return self.value_tip(row),
            RunRow::Exception(id) => {
                let entry = self.exception_entry(id)?;
                let mut tip = vec![entry.label.clone()];
                if entry.id == crate::dap::PANIC {
                    tip.push("A function breakpoint on std's rust_panic".into());
                }
                tip.push(match entry.on {
                    true => "On · Space or a click turns it off".into(),
                    false => "Off · Space or a click turns it on".into(),
                });
                tip
            }
            &RunRow::Launch(index) => {
                let mut tip = vec![
                    self.launch_choices.get(index)?.label(),
                    self.launch_description(index),
                ];
                if self.default_launch() == Some(index) {
                    tip.push("F5 launches it".into());
                }
                tip
            }
            RunRow::Thread { id, name, stopped } => {
                let (_, _, reason) = self.dap.threads();
                let hit = self.dap.stopped_thread() == Some(*id);
                let state = match (hit, reason) {
                    (true, Some(reason)) => match self.pause_description() {
                        Some(what) => format!("Paused on {reason}: {what}"),
                        None => format!("Paused on {reason}"),
                    },
                    (true, None) | (false, _) if self.dap.state() == Some(State::Stopped) => {
                        "Paused".into()
                    }
                    _ => "Running".into(),
                };
                let mut tip = vec![name.clone(), format!("Thread {id} · {state}")];
                if !stopped && self.dap.state() == Some(State::Stopped) {
                    tip.push(match self.dap.thread_open(*id) {
                        true => "Enter or a click hides its frames".into(),
                        false => "Enter or a click shows its frames".into(),
                    });
                }
                tip
            }
            &RunRow::OtherFrame(thread, index) => {
                let frame = self.dap.thread_frames(thread)?.ok()?.get(index)?;
                let place = match &frame.path {
                    Some(path) => format!("{}:{}", relative(path), frame.line + 1),
                    None => "No source".into(),
                };
                vec![
                    frame.name.clone(),
                    place,
                    "Choosing it steps this thread and shows its values".into(),
                ]
            }
            &RunRow::Frame(index) => {
                let frame = self.dap.frames().get(index)?;
                let place = match &frame.path {
                    Some(path) => format!("{}:{}", relative(path), frame.line + 1),
                    None => "No source".into(),
                };
                vec![frame.name.clone(), place]
            }
            RunRow::Breakpoint(path, index) => {
                let b = self.run_breakpoint(path, *index)?;
                let mut tip = vec![format!("{}:{}", relative(path), b.line + 1)];
                if !b.condition.is_empty() {
                    tip.push(format!("Condition: {}", b.condition));
                }
                if !b.hit_condition.is_empty() {
                    tip.push(format!("Hit count: {}", b.hit_condition));
                }
                if !b.log_message.is_empty() {
                    tip.push(format!("Logs: {}", b.log_message));
                }
                if !b.enabled {
                    tip.push("Disabled · Space or a click on it enables it".into());
                } else if self.breakpoint_placed(path, b.line) == Some(false) {
                    tip.push("Not placed by the debugger: no code on this line".into());
                }
                tip
            }
        })
    }
}

impl App {
    /// How many breakpoints, in every file.
    pub fn run_breakpoint_count(&self) -> usize {
        self.breakpoints.values().map(Vec::len).sum()
    }
}
