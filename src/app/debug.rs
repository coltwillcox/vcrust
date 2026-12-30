//! Running and debugging: F5 launches (launch.json's configuration, or the
//! Cargo binary, built first) and continues; F10 / F11 / Shift+F11 step,
//! F6 pauses, Shift+F5 stops. Where it stops, the file opens at the line,
//! tinted; the program's output goes to the Debug Console in the panel.

use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use super::{App, Focus};
use crate::{
    dap::{
        LaunchPlan, State, Step, Update,
        launch::{self, Artifact, CargoBuild, Config, Context},
    },
    events::AppEvent,
    quick::{Item, QuickOpen, Target},
};

/// Lines kept in the Debug Console.
const CONSOLE_LINES: usize = 10_000;

/// Something F5 can launch.
#[derive(Clone, Debug, PartialEq)]
pub enum LaunchChoice {
    /// A launch.json configuration.
    Config(Config),
    /// The Cargo project's binary, built first.
    Cargo,
}

impl LaunchChoice {
    pub fn label(&self) -> String {
        match self {
            Self::Config(config) => config.name.clone(),
            Self::Cargo => "Cargo: build and debug".into(),
        }
    }
}

/// A plan waiting for its program to be built: its fields but `program`.
#[derive(Clone, Debug, PartialEq)]
pub struct AfterBuild {
    pub plan: LaunchPlan,
    pub filter: launch::Filter,
}

/// A Cargo build's end.
#[derive(Debug)]
pub struct Built {
    pub after: AfterBuild,
    pub result: Result<Vec<Artifact>, String>,
}

/// What the Debug Console shows: output lines by category.
#[derive(Default)]
pub struct DebugConsole {
    pub lines: Vec<(String, String)>,
    /// The last line goes on with the next output.
    open: bool,
    /// Rows scrolled up from the end.
    pub scroll: usize,
    /// What is typed, to evaluate; what was, and where `↑` is in it.
    pub input: crate::field::Field,
    pub history: Vec<String>,
    history_at: Option<usize>,
}

impl DebugConsole {
    /// Output, in pieces as it comes: a line goes on until its break.
    pub fn push(&mut self, category: &str, text: &str) {
        let parts: Vec<&str> = text.split('\n').collect();
        let last = parts.len() - 1;
        for (i, piece) in parts.iter().enumerate() {
            let piece = piece.trim_end_matches('\r');
            if i == last && piece.is_empty() {
                if i > 0 {
                    self.open = false;
                }
                break;
            }
            match self.lines.last_mut() {
                Some((_, line)) if i == 0 && self.open => line.push_str(piece),
                _ => self.lines.push((category.to_string(), piece.to_string())),
            }
            self.open = true;
        }
        if self.lines.len() > CONSOLE_LINES {
            self.lines.drain(..self.lines.len() - CONSOLE_LINES);
        }
    }

    /// The output gone; what is typed and was is kept.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.open = false;
        self.scroll = 0;
    }

    /// A whole line of its own: what was typed, or what it gave.
    fn say(&mut self, category: &str, text: &str) {
        self.open = false;
        self.push(category, &format!("{text}\n"));
        self.scroll = 0;
    }
}

impl App {
    /// F5: continues if stopped, else launches the last configuration chosen
    /// (or the first).
    pub(super) fn start_debugging(&mut self) {
        match self.dap.state() {
            Some(State::Stopped) => {
                self.dap.resume();
                return;
            }
            Some(_) => {
                self.message = Some("Already debugging: Shift+F5 stops".into());
                return;
            }
            None => {}
        }
        let choices = match self.launch_choices() {
            Ok(choices) => choices,
            Err(why) => {
                self.message = Some(why);
                return;
            }
        };
        let choice = choices
            .iter()
            .find(|c| Some(c.label()) == self.last_launch)
            .or(choices.first())
            .cloned();
        match choice {
            Some(choice) => self.launch(choice),
            None => {
                self.message = Some(
                    "Nothing to debug: add .vscode/launch.json, or open a Cargo project".into(),
                )
            }
        }
    }

    /// Debug: Select and Start Debugging.
    pub(super) fn select_and_start_debugging(&mut self) {
        let choices = match self.launch_choices() {
            Ok(choices) if !choices.is_empty() => choices,
            Ok(_) => {
                self.message = Some(
                    "Nothing to debug: add .vscode/launch.json, or open a Cargo project".into(),
                );
                return;
            }
            Err(why) => {
                self.message = Some(why);
                return;
            }
        };
        let items = choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let description = match choice {
                    LaunchChoice::Config(config) => format!("launch.json, {}", config.kind),
                    LaunchChoice::Cargo => "Cargo.toml".into(),
                };
                plain_item(choice.label(), description, Target::Launch(index))
            })
            .collect();
        self.launch_choices = choices;
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(
            &root,
            "Select a launch configuration",
            items,
        ));
    }

    /// Picked from the list.
    pub(super) fn launch_chosen(&mut self, index: usize) {
        if let Some(choice) = self.launch_choices.get(index).cloned() {
            self.launch(choice);
        }
    }

    /// launch.json's configurations, then the Cargo project's binary.
    pub(super) fn launch_choices(&self) -> Result<Vec<LaunchChoice>, String> {
        let root = self.workspace.root();
        let ed = self.workspace.active();
        let context = Context {
            root,
            file: ed.and_then(|ed| ed.buffer.path()),
            line: ed.map(|ed| ed.cursor().line),
        };
        let mut choices: Vec<LaunchChoice> = launch::read_launch_json(&context)?
            .into_iter()
            .filter(|c| c.request == "launch" || c.request == "attach")
            .map(LaunchChoice::Config)
            .collect();
        if root.join("Cargo.toml").is_file() {
            choices.push(LaunchChoice::Cargo);
        }
        Ok(choices)
    }

    /// Launches `choice`, building it first if it needs it.
    fn launch(&mut self, choice: LaunchChoice) {
        self.last_launch = Some(choice.label());
        let root = self.workspace.root().to_path_buf();
        match choice {
            LaunchChoice::Config(config) => {
                if let Some(why) = config.error {
                    self.message = Some(why);
                    return;
                }
                let plan = LaunchPlan {
                    label: config.name.clone(),
                    adapter: launch::adapter_for(&config.kind).map(String::from),
                    request: config.request.clone(),
                    fields: config.fields.clone(),
                    rust: config.cargo.is_some() || root.join("Cargo.toml").is_file(),
                    device: None,
                };
                match config.cargo {
                    Some(cargo) => self.build_then_debug(cargo, plan),
                    None => self.start_plan(plan),
                }
            }
            LaunchChoice::Cargo => {
                let mut fields = serde_json::Map::new();
                fields.insert("cwd".into(), Value::from(crate::dap::adapter_path(&root)));
                let plan = LaunchPlan {
                    label: "Cargo".into(),
                    adapter: None,
                    request: "launch".into(),
                    fields,
                    rust: true,
                    device: None,
                };
                let cargo = CargoBuild {
                    args: launch::build_args(&[]),
                    filter: launch::filter_for(&[]),
                };
                self.build_then_debug(cargo, plan);
            }
        }
    }

    /// A lens's Debug (rust-analyzer.debugSingle): builds its test or binary,
    /// then debugs it with its arguments.
    pub(super) fn debug_runnable(&mut self, runnable: &Value) {
        let Some((cargo, args, cwd)) = launch::runnable_build(runnable) else {
            self.message = Some("Debug: nothing to build".into());
            return;
        };
        let label = runnable["label"].as_str().unwrap_or("Debug").to_string();
        let mut fields = serde_json::Map::new();
        fields.insert("args".into(), json!(args));
        fields.insert("cwd".into(), Value::from(crate::dap::adapter_path(&cwd)));
        let plan = LaunchPlan {
            label,
            adapter: None,
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        self.build_then_debug(cargo, plan);
    }

    /// Runs `cargo` on a thread; the executable it builds is debugged.
    fn build_then_debug(&mut self, cargo: CargoBuild, plan: LaunchPlan) {
        if let Some(why) = self.dap_missing(&plan) {
            self.message = Some(why);
            return;
        }
        let mut args = cargo.args.clone();
        if !args.iter().any(|a| a.starts_with("--message-format")) {
            args = launch::build_args(&args);
        }
        self.message = Some(format!(
            "Building {}: cargo {}…",
            plan.label,
            args.join(" ")
        ));
        let root = self.workspace.root().to_path_buf();
        let tx = self.tx.clone();
        let after = AfterBuild {
            plan,
            filter: cargo.filter,
        };
        std::thread::spawn(move || {
            let result = run_cargo(&root, &args);
            let _ = tx.send(AppEvent::CargoBuilt(Box::new(Built { after, result })));
        });
    }

    /// No adapter to debug with: why, before building for nothing.
    fn dap_missing(&self, plan: &LaunchPlan) -> Option<String> {
        let found = self.dap.found();
        let ok = match &plan.adapter {
            Some(wanted) => found
                .iter()
                .any(|f| f.config.name.eq_ignore_ascii_case(wanted)),
            None => !found.is_empty(),
        };
        (!ok).then(|| match &plan.adapter {
            Some(wanted) => format!(
                "{} needs {wanted}, not found: {}",
                plan.label,
                crate::dap::install_hint()
            ),
            None => format!("No debug adapter found: {}", crate::dap::install_hint()),
        })
    }

    /// The build ended: debugs its executable, or asks which.
    pub(super) fn cargo_built(&mut self, built: Built) -> bool {
        let artifacts = match built.result {
            Ok(artifacts) => launch::filtered(artifacts, &built.after.filter),
            Err(why) => {
                self.message = Some(format!("Build failed: {why}"));
                return true;
            }
        };
        match artifacts.len() {
            0 => self.message = Some("The build made nothing to debug".into()),
            1 => self.debug_artifact(built.after.plan, &artifacts[0]),
            _ => {
                let items = artifacts
                    .iter()
                    .enumerate()
                    .map(|(index, a)| {
                        let path = a.executable.display().to_string();
                        plain_item(a.label(), path, Target::Artifact(index))
                    })
                    .collect();
                let root = self.workspace.root().to_path_buf();
                self.quick = Some(QuickOpen::list(&root, "Select what to debug", items));
                self.built = Some((built.after.plan, artifacts));
            }
        }
        true
    }

    /// Picked from the build's executables.
    pub(super) fn artifact_chosen(&mut self, index: usize) {
        if let Some((plan, artifacts)) = self.built.take()
            && let Some(artifact) = artifacts.get(index)
        {
            self.debug_artifact(plan, artifact);
        }
    }

    fn debug_artifact(&mut self, mut plan: LaunchPlan, artifact: &Artifact) {
        let program = crate::dap::adapter_path(&artifact.executable);
        plan.fields.insert("program".into(), Value::from(program));
        if plan.label == "Cargo" {
            plan.label = artifact.label();
        }
        self.start_plan(plan);
    }

    fn start_plan(&mut self, mut plan: LaunchPlan) {
        self.sync_breakpoints();
        // gdb, on Unix: the program gets a terminal tab of its own, its input
        // and output there (an open one is used again).
        plan.device = None;
        if cfg!(unix)
            && self.dap.adapter_for(&plan).as_deref() == Ok("gdb")
            && launch::wants_terminal(&plan.fields)
        {
            plan.device = self.debug_device(&plan.label);
        }
        self.message = Some(match self.dap.start(plan, &self.breakpoints) {
            Ok(adapter) => format!("Starting {adapter}…"),
            Err(why) => why,
        });
    }

    /// Shift+F5.
    pub(super) fn stop_debugging(&mut self) {
        if self.dap.state().is_none() {
            self.message = Some("Not debugging".into());
            return;
        }
        if let Some(update) = self.dap.stop() {
            self.on_dap_updates(vec![update]);
        }
    }

    /// Debug: Restart.
    pub(super) fn restart_debugging(&mut self) {
        let Some(plan) = self.dap.last_plan().cloned() else {
            self.message = Some("Nothing to restart: F5 starts".into());
            return;
        };
        let _ = self.dap.stop();
        self.start_plan(plan);
    }

    /// A terminal tab for gdb's program, its device: the last one if still
    /// open, else a new one.
    fn debug_device(&mut self, label: &str) -> Option<std::path::PathBuf> {
        if let Some(device) = &self.debug_tty
            && self.panel.with_device(device).is_some()
        {
            return Some(device.clone());
        }
        let size = self.terminal_size();
        let run = crate::shell::Run::Device {
            title: format!("Debug: {label}"),
        };
        match self.panel.run(run, size) {
            Ok(shell) => {
                self.debug_tty = shell.device.clone();
                self.debug_tty.clone()
            }
            Err(err) => {
                self.message = Some(format!("Cannot open a terminal for the program: {err}"));
                None
            }
        }
    }

    /// The message of the panic just stopped on, as std's hook printed it
    /// (`thread 'main' panicked at src/main.rs:3:5:` then the message): in
    /// the Debug Console, or the program's terminal tab.
    fn panic_message(&self) -> Option<String> {
        let from = |lines: &[String]| {
            let at = lines.iter().rposition(|l| l.contains("panicked at"))?;
            let message = lines.get(at + 1).map(|l| l.trim().to_string());
            message.filter(|m| !m.is_empty())
        };
        let console: Vec<String> = self
            .debug_console
            .lines
            .iter()
            .rev()
            .take(50)
            .rev()
            .map(|(_, t)| t.clone())
            .collect();
        from(&console).or_else(|| {
            let shell = &self.panel.shells[self
                .panel
                .active
                .min(self.panel.shells.len().checked_sub(1)?)];
            shell.keep.then_some(())?;
            let text = shell.with_screen(|screen| screen.contents());
            let lines: Vec<String> = text.lines().map(String::from).collect();
            from(&lines)
        })
    }

    /// The adapter asked for its program to run in a terminal: a tab of its
    /// own (ended ones closed first).
    fn run_in_terminal(
        &mut self,
        seq: i64,
        args: Vec<String>,
        cwd: Option<std::path::PathBuf>,
        env: Vec<(String, Option<String>)>,
        title: Option<String>,
    ) {
        self.panel.close_ended();
        let size = self.terminal_size();
        let run = crate::shell::Run::Program {
            args,
            cwd: cwd.unwrap_or_else(|| self.workspace.root().to_path_buf()),
            env,
            title: title.unwrap_or_else(|| "Debug".into()),
        };
        let result = self.panel.run(run, size).map(|shell| shell.pid());
        if let Err(err) = &result {
            self.message = Some(format!("Cannot run the program in a terminal: {err}"));
        }
        self.dap
            .ran_in_terminal(seq, result.map_err(|err| err.to_string()));
    }

    /// F10 / F11 / Shift+F11.
    pub(super) fn debug_step(&mut self, step: Step) {
        if !self.dap.step(step) {
            self.message = Some(self.not_stopped());
        }
    }

    /// F6.
    pub(super) fn pause_debugging(&mut self) {
        if !self.dap.pause() {
            self.message = Some(match self.dap.state() {
                Some(State::Stopped) => "Already paused".into(),
                _ => "Not debugging: F5 starts".into(),
            });
        }
    }

    fn not_stopped(&self) -> String {
        match self.dap.state() {
            None => "Not debugging: F5 starts".into(),
            Some(_) => "The program is running: F6 pauses it".into(),
        }
    }

    /// Whether a debugging session is on, so F-keys are the debugger's even in
    /// the terminal.
    pub fn debugging(&self) -> bool {
        self.dap.state().is_some()
    }

    /// Whether F5, F6, F10 and F11 are the debugger's: not in a shell unless
    /// debugging.
    pub(super) fn debug_key_ok(&self) -> bool {
        let shell = self.focus == Focus::Terminal && !self.panel.problems && !self.panel.console;
        !shell || self.debugging()
    }

    /// Debug: Check Debug Adapter.
    pub(super) fn check_debug_adapter(&mut self) {
        self.message = Some(match self.dap.check() {
            Ok(name) => format!("Starting {name}…"),
            Err(why) => why,
        });
    }

    /// What came from the adapter. Returns whether to redraw.
    pub(super) fn on_dap_updates(&mut self, updates: Vec<Update>) -> bool {
        let redraw = !updates.is_empty();
        for update in updates {
            match update {
                Update::Checked {
                    name,
                    path,
                    banner,
                    capabilities,
                } => {
                    let others: Vec<String> = self
                        .dap
                        .found()
                        .into_iter()
                        .map(|f| f.config.name)
                        .filter(|other| *other != name)
                        .collect();
                    let what = banner.unwrap_or_else(|| path.display().to_string());
                    let mut text =
                        format!("{name} ({what}) is ready: {}", capabilities.breakpoints());
                    if !others.is_empty() {
                        text.push_str(&format!("; also found {}", others.join(", ")));
                    }
                    self.message = Some(text);
                }
                Update::Failed { why, .. } => self.message = Some(why),
                Update::Started { label, adapter } => {
                    self.debug_console.clear();
                    self.message = Some(format!("Debugging {label} with {adapter}"));
                    // The console shows (or the program's terminal), the
                    // editor keeps the keys.
                    self.panel.visible = true;
                    self.panel.problems = false;
                    let device = self.dap.last_plan().and_then(|p| p.device.clone());
                    match device.and_then(|d| self.panel.with_device(&d)) {
                        Some(tab) => {
                            self.panel.active = tab;
                            self.panel.console = false;
                        }
                        None => self.panel.console = true,
                    }
                }
                Update::RunInTerminal {
                    seq,
                    args,
                    cwd,
                    env,
                    title,
                } => self.run_in_terminal(seq, args, cwd, env, title),
                Update::Output { category, text } => self.debug_console.push(&category, &text),
                Update::Values => self.refresh_debug_hover(),
                Update::ValueSet { name, result } => self.value_set(name, result),
                Update::Evaluated { value, .. } => self.console_evaluated(value),
                Update::Completions { text, items } => self.console_completions(text, items),
                Update::Hovered { expression, value } => self.debug_hovered(expression, value),
                Update::Continued => self.pause_description = None,
                Update::Breakpoints | Update::Threads => {}
                Update::Exception { description } => {
                    if let Some(description) = description {
                        self.pause_description = Some(description.clone());
                        if let Some(message) = &mut self.message
                            && message.starts_with("Paused on exception")
                            && !message.contains(&description)
                        {
                            *message = message.replacen(
                                "Paused on exception",
                                &format!("Paused on exception: {description}"),
                                1,
                            );
                        }
                    }
                }
                Update::Stopped {
                    reason,
                    description,
                    frame,
                } => {
                    self.values_stopped();
                    // A panic: its message, as the hook printed it.
                    let description = description
                        .or_else(|| (reason == "panic").then(|| self.panic_message()).flatten());
                    self.pause_description = description.clone();
                    let reason = match description {
                        Some(description) => format!("{reason}: {description}"),
                        None => reason,
                    };
                    let Some(frame) = frame else {
                        self.message = Some(format!("Paused on {reason}, with no source to show"));
                        continue;
                    };
                    if let Some(path) = &frame.path {
                        self.open_file(path.clone(), true);
                        if let Some(ed) = self.workspace.active_mut() {
                            ed.go_to(frame.line, frame.column);
                        }
                    }
                    self.focus = Focus::Editor;
                    let file = frame
                        .path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.message = Some(format!(
                        "Paused on {reason} in {} ({file}:{})",
                        frame.name,
                        frame.line + 1
                    ));
                }
                Update::Ended { label, exit_code } => {
                    self.pause_description = None;
                    self.message = Some(match exit_code {
                        Some(code) => format!("{label} exited with code {code}"),
                        None => format!("Debugging {label} ended"),
                    });
                }
            }
        }
        redraw
    }

    /// View: Toggle Debug Console.
    pub(super) fn toggle_debug_console(&mut self) {
        if self.panel.visible && self.panel.console && self.focus == Focus::Terminal {
            self.panel.visible = false;
            self.focus = Focus::Editor;
            return;
        }
        self.show_debug_console();
    }

    pub(super) fn show_debug_console(&mut self) {
        self.panel.visible = true;
        self.panel.problems = false;
        self.panel.console = true;
        self.focus = Focus::Terminal;
    }

    /// The Debug Console: typing goes to its input line, Enter evaluates
    /// it, `↑` `↓` go through what was typed, Tab completes; PageUp,
    /// PageDown and Ctrl+Home / Ctrl+End scroll, Ctrl+L clears.
    pub(super) fn on_console_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // The input line's row is not the output's.
        let page = (self.view.panel_screen.height.max(2) - 1) as usize;
        let console = &mut self.debug_console;
        let most = console.lines.len().saturating_sub(page);
        let scroll = match key.code {
            KeyCode::PageUp => Some(console.scroll + page),
            KeyCode::PageDown => Some(console.scroll.saturating_sub(page)),
            KeyCode::Home if ctrl => Some(most),
            KeyCode::End if ctrl => Some(0),
            _ => None,
        };
        if let Some(scroll) = scroll {
            console.scroll = scroll.min(most);
            return;
        }
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Char('l') if ctrl => self.debug_console.clear(),
            KeyCode::Up | KeyCode::Down => {
                let history = &console.history;
                if history.is_empty() {
                    return;
                }
                let at = match (key.code, console.history_at) {
                    (KeyCode::Up, None) => Some(history.len() - 1),
                    (KeyCode::Up, Some(i)) => Some(i.saturating_sub(1)),
                    (_, Some(i)) if i + 1 < history.len() => Some(i + 1),
                    _ => None,
                };
                console.history_at = at;
                console.input = crate::field::Field::new(match at {
                    Some(i) => history[i].clone(),
                    None => String::new(),
                });
            }
            KeyCode::Enter => self.evaluate_console_input(),
            KeyCode::Tab => {
                let input = &self.debug_console.input;
                let (text, cursor) = (input.text.clone(), input.cursor);
                if !self.dap.complete(&text, cursor) {
                    self.message = Some(match self.debugging() {
                        true => "The debugger does not complete".into(),
                        false => "Not debugging: F5 starts".into(),
                    });
                }
            }
            _ => {
                super::edit_field(&mut self.debug_console.input, key);
                self.debug_console.history_at = None;
            }
        }
    }

    /// Enter in the Debug Console: what is typed, evaluated.
    fn evaluate_console_input(&mut self) {
        let text = self.debug_console.input.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if !self.dap.evaluate_repl(&text) {
            self.message = Some("Not debugging: F5 starts".into());
            return;
        }
        let console = &mut self.debug_console;
        console.say("input", &format!("› {text}"));
        if console.history.last() != Some(&text) {
            console.history.push(text);
        }
        console.history_at = None;
        console.input = crate::field::Field::default();
    }

    /// The Debug Console's evaluation came: its value, or why not.
    fn console_evaluated(&mut self, value: Result<crate::dap::Variable, String>) {
        match value {
            Ok(v) if v.value.is_empty() => {}
            Ok(v) => {
                for line in v.value.lines() {
                    self.debug_console.say("result", line);
                }
            }
            Err(why) => self.debug_console.say("stderr", &why),
        }
    }

    /// Ways to complete the Debug Console's input came: one is put in, several
    /// put in what they share and are listed.
    fn console_completions(&mut self, text: String, items: Vec<crate::dap::Completion>) {
        let input = &mut self.debug_console.input;
        if input.text != text || items.is_empty() {
            return;
        }
        let chars: Vec<char> = text.chars().collect();
        let cursor = input.cursor.min(chars.len());
        // The word before the cursor, where the adapter does not say.
        let word = chars[..cursor]
            .iter()
            .rposition(|c| !(c.is_alphanumeric() || *c == '_'))
            .map_or(0, |i| i + 1);
        let first = &items[0];
        let start = first.start.unwrap_or(word).min(cursor);
        let end = (start + first.length.unwrap_or(cursor - start)).min(chars.len());
        let insert =
            |item: &crate::dap::Completion| item.text.clone().unwrap_or(item.label.clone());
        let fill = match items.len() {
            1 => insert(first),
            _ => {
                let all: Vec<String> = items.iter().map(insert).collect();
                let mut shared = all[0].clone();
                for other in &all[1..] {
                    let common = shared
                        .chars()
                        .zip(other.chars())
                        .take_while(|(a, b)| a == b)
                        .count();
                    shared = shared.chars().take(common).collect();
                }
                let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
                self.debug_console.say("console", &labels.join("  "));
                shared
            }
        };
        let typed: String = chars[start..end].iter().collect();
        if fill.chars().count() < typed.chars().count() {
            return;
        }
        let before: String = chars[..start].iter().collect();
        let after: String = chars[end..].iter().collect();
        let input = &mut self.debug_console.input;
        input.text = format!("{before}{fill}{after}");
        input.cursor = before.chars().count() + fill.chars().count();
        input.all_selected = false;
    }
}

/// A Quick Open row.
fn plain_item(label: String, description: String, target: Target) -> Item {
    Item {
        label,
        label_hits: Vec::new(),
        description,
        description_hits: Vec::new(),
        key: String::new(),
        target,
    }
}

/// `cargo args` in `root`: the executables built, or why not.
fn run_cargo(root: &Path, args: &[String]) -> Result<Vec<Artifact>, String> {
    let out = std::process::Command::new("cargo")
        .args(args)
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|err| format!("cannot run cargo: {err}"))?;
    let (artifacts, errors) = launch::parse_cargo_messages(&String::from_utf8_lossy(&out.stdout));
    if out.status.success() {
        return Ok(artifacts);
    }
    let first = errors.into_iter().next().unwrap_or_else(|| {
        let stderr = String::from_utf8_lossy(&out.stderr);
        stderr
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("cargo failed")
            .trim()
            .to_string()
    });
    Err(first)
}
