//! Debug adapters, spoken to in the Debug Adapter Protocol as VS Code does:
//! JSON messages over the adapter's stdio (gdb, lldb-dap) or a TCP port it
//! listens on (CodeLLDB). Found by platform: gdb first on Linux, lldb-dap on
//! macOS (Xcode's or Homebrew's) and Windows (the LLVM installer's), with
//! CodeLLDB from a VS Code extensions folder after; `vcrust.debugAdapters`
//! turns them off, changes them, or adds others. A session checks an
//! adapter (it starts, answers `initialize` with what it supports, and is let
//! go) or debugs: launches the program, sends the breakpoints, and reports
//! where it stops, its frames and its output, continuing and stepping when
//! told.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use serde_json::{Value, json};

use crate::{
    editor::Breakpoint,
    events::AppEvent,
    rpc::{self, Incoming, Transport},
};

mod adapters;
pub mod launch;
mod messages;
#[cfg(test)]
pub mod mock;
mod model;
mod session;
#[cfg(test)]
mod tests;

pub use adapters::*;
pub use model::*;
use session::*;

/// A path as adapters take it: on Windows without the `\\?\` that
/// canonicalizing adds.
pub fn adapter_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    text.strip_prefix(r"\\?\").unwrap_or(&text).to_string()
}

/// A path an adapter gave, as the app keeps its files' (canonical).
fn local_path(text: &str) -> PathBuf {
    let path = PathBuf::from(text);
    match std::fs::canonicalize(&path) {
        Ok(full) => full,
        Err(_) => path,
    }
}

/// What came of a message, for the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The adapter answered `initialize` (a check).
    Checked {
        name: String,
        path: PathBuf,
        banner: Option<String>,
        capabilities: Capabilities,
    },
    /// It failed, or exited first.
    Failed {
        name: String,
        why: String,
    },
    /// Debugging began.
    Started {
        label: String,
        adapter: String,
    },
    /// The program's (or the adapter's) output.
    Output {
        category: String,
        text: String,
    },
    /// Breakpoints were verified or not.
    Breakpoints,
    /// Stopped, at this frame if it has a source; what the exception (or
    /// panic) is, if the adapter said.
    Stopped {
        reason: String,
        description: Option<String>,
        frame: Option<Frame>,
    },
    /// What the exception stopped on is, said after the stop.
    Exception {
        description: Option<String>,
    },
    /// A value set (its new value), or why not.
    ValueSet {
        name: String,
        result: Result<String, String>,
    },
    Continued,
    /// The threads' names came.
    Threads,
    /// Scopes, variables or a watch's value came.
    Values,
    /// The adapter asks for its program (`args`) to be run in a terminal:
    /// [`Dap::ran_in_terminal`] answers request `seq`.
    RunInTerminal {
        seq: i64,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        env: Vec<(String, Option<String>)>,
        title: Option<String>,
    },
    /// What was typed in the Debug Console gave this, or failed.
    Evaluated {
        expression: String,
        value: Result<Variable, String>,
    },
    /// Ways to complete the Debug Console's `text`.
    Completions {
        text: String,
        items: Vec<Completion>,
    },
    /// The value of an expression under the mouse, or why there is none.
    Hovered {
        expression: String,
        value: Result<Variable, String>,
    },
    /// The session ended.
    Ended {
        label: String,
        exit_code: Option<i64>,
    },
}

/// The debug adapters and the session, if any.
pub struct Dap {
    root: PathBuf,
    tx: Sender<AppEvent>,
    configs: Vec<AdapterConfig>,
    generation: u64,
    session: Option<Session>,
    /// The last plan started, for Restart.
    last_plan: Option<LaunchPlan>,
    /// Exception entries turned on or off, by id.
    exceptions: BTreeMap<String, bool>,
    /// The last adapter's exception filters, listed while not debugging.
    known_filters: Vec<ExceptionFilter>,
}

impl Dap {
    pub fn new(root: PathBuf, tx: Sender<AppEvent>, configs: Vec<AdapterConfig>) -> Self {
        Self {
            root,
            tx,
            configs,
            generation: 0,
            session: None,
            last_plan: None,
            exceptions: BTreeMap::new(),
            known_filters: Vec::new(),
        }
    }

    /// The exception entries: the adapter's filters (the last one's, while
    /// not debugging), and "Rust: on panic" where it has no panic filter.
    pub fn exception_entries(&self) -> Vec<ExceptionEntry> {
        let live = self.session.as_ref().filter(|_| self.state().is_some());
        let (filters, rust) = match live {
            Some(session) => (
                &session.capabilities.exception_filters,
                matches!(&session.purpose, Purpose::Debug(plan, _) if plan.rust)
                    && session.capabilities.function_breakpoints,
            ),
            None => (&self.known_filters, self.root.join("Cargo.toml").is_file()),
        };
        let mut entries = Vec::new();
        if rust && panic_filter(filters).is_none() {
            entries.push(ExceptionEntry {
                id: PANIC.into(),
                label: "Rust: on panic".into(),
                on: self.exceptions.get(PANIC).copied().unwrap_or(true),
            });
        }
        entries.extend(filters.iter().map(|f| ExceptionEntry {
            id: f.filter.clone(),
            label: f.label.clone(),
            on: self.exceptions.get(&f.filter).copied().unwrap_or(f.default),
        }));
        entries
    }

    /// Exception entries turned on or off: sent if debugging.
    pub fn set_exceptions(&mut self, choices: &BTreeMap<String, bool>) {
        self.exceptions = choices.clone();
        if let Some(session) = self.session.as_mut() {
            session.choices = choices.clone();
            if session.configured && session.state != State::Ending {
                session.send_exceptions();
            }
        }
    }

    pub fn set_configs(&mut self, configs: Vec<AdapterConfig>) {
        self.configs = configs;
    }

    /// The adapters found, in order.
    pub fn found(&self) -> Vec<Found> {
        found(&self.configs)
    }

    /// Starts the first adapter found and asks what it supports; the answer
    /// comes as an [`Update`]. Returns its name, or why not.
    pub fn check(&mut self) -> Result<String, String> {
        let found = self
            .found()
            .into_iter()
            .next()
            .ok_or_else(|| format!("No debug adapter found: {}", install_hint()))?;
        let name = found.config.name.clone();
        self.spawn(found, Purpose::Check, BTreeMap::new())?;
        Ok(name)
    }

    /// Starts debugging `plan` with `breakpoints`. Returns the adapter's
    /// name, or why not.
    pub fn start(
        &mut self,
        plan: LaunchPlan,
        breakpoints: &BTreeMap<PathBuf, Vec<Breakpoint>>,
    ) -> Result<String, String> {
        let found = self.pick(&plan)?;
        let name = found.config.name.clone();
        let arguments = launch::launch_arguments(&name, &plan.fields, plan.rust);
        self.last_plan = Some(plan.clone());
        self.spawn(found, Purpose::Debug(plan, arguments), enabled(breakpoints))?;
        Ok(name)
    }

    fn spawn(
        &mut self,
        found: Found,
        purpose: Purpose,
        sent: BTreeMap<PathBuf, Vec<Breakpoint>>,
    ) -> Result<(), String> {
        self.session = None;
        self.generation += 1;
        let generation = self.generation;
        let mut args = found.config.args.clone();
        let transport = match found.config.over_tcp() {
            true => {
                let port = free_port().map_err(|err| format!("No free port: {err}"))?;
                for arg in &mut args {
                    *arg = arg.replace("{port}", &port.to_string());
                }
                Transport::Tcp(port)
            }
            false => Transport::Stdio,
        };
        let program = rpc::Program {
            command: &found.path.to_string_lossy(),
            args: &args,
            env: &found.config.env,
            root: &self.root,
        };
        let process = rpc::Process::spawn(
            program,
            transport,
            "dap",
            self.tx.clone(),
            move |incoming| AppEvent::Dap(generation, incoming),
        )
        .map_err(|err| format!("Cannot start {}: {err}", found.config.name))?;
        let name = found.config.name.clone();
        let mut session = Session {
            generation,
            found,
            process,
            next_seq: 1,
            pending: HashMap::new(),
            banner: None,
            answered: false,
            purpose,
            capabilities: Capabilities::default(),
            state: State::Starting,
            configured: false,
            sent,
            placed: BTreeMap::new(),
            thread: None,
            frames: Vec::new(),
            stacks: BTreeMap::new(),
            opened: Default::default(),
            hit: None,
            selected: 0,
            threads: Vec::new(),
            paused_on: None,
            description: None,
            launched: false,
            choices: self.exceptions.clone(),
            panic_ids: Vec::new(),
            stops: 0,
            scopes: None,
            variables: HashMap::new(),
            asked: HashSet::new(),
            evaluated: HashMap::new(),
            evaluating: HashSet::new(),
            reason: None,
            exit_code: None,
            ended: false,
        };
        session.request(
            "initialize",
            json!({
                "clientID": "vcrust",
                "clientName": "VCRust",
                "adapterID": name,
                "locale": "en",
                "pathFormat": "path",
                "linesStartAt1": true,
                "columnsStartAt1": true,
                "supportsVariableType": true,
                "supportsRunInTerminalRequest": true,
            }),
            Pending::Initialize,
        );
        self.session = Some(session);
        Ok(())
    }

    /// A debugging session's state.
    pub fn state(&self) -> Option<State> {
        self.session
            .as_ref()
            .filter(|s| matches!(s.purpose, Purpose::Debug(..)))
            .map(|s| s.state)
    }

    /// The stopped thread's top frame with a source.
    pub fn frame(&self) -> Option<&Frame> {
        let session = self.session.as_ref()?;
        (session.state == State::Stopped)
            .then(|| top_frame(&session.frames, &self.root).map(|i| &session.frames[i]))
            .flatten()
    }

    /// Answers the adapter's `runInTerminal` request `seq`: the program's
    /// process, or why it did not start.
    pub fn ran_in_terminal(&mut self, seq: i64, result: Result<Option<u32>, String>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let next = session.next_seq;
        session.next_seq += 1;
        let mut response = json!({
            "seq": next,
            "type": "response",
            "request_seq": seq,
            "command": "runInTerminal",
            "success": result.is_ok(),
        });
        match result {
            Ok(pid) => response["body"] = json!({"processId": pid}),
            Err(why) => response["message"] = why.into(),
        }
        session.process.send(response);
    }

    /// The adapter `plan` would use, or why none.
    pub fn adapter_for(&self, plan: &LaunchPlan) -> Result<String, String> {
        self.pick(plan).map(|f| f.config.name)
    }

    fn pick(&self, plan: &LaunchPlan) -> Result<Found, String> {
        let all = self.found();
        match &plan.adapter {
            Some(wanted) => all
                .into_iter()
                .find(|f| f.config.name.eq_ignore_ascii_case(wanted))
                .ok_or_else(|| {
                    format!(
                        "{} needs {wanted}, not found: {}",
                        plan.label,
                        install_hint()
                    )
                }),
            None => all
                .into_iter()
                .next()
                .ok_or_else(|| format!("No debug adapter found: {}", install_hint())),
        }
    }

    /// The plan last started, to start again.
    pub fn last_plan(&self) -> Option<&LaunchPlan> {
        self.last_plan.as_ref()
    }

    /// The debugging session's adapter: `gdb`, `lldb-dap`...
    pub fn adapter(&self) -> Option<&str> {
        self.state()?;
        Some(&self.session.as_ref()?.found.config.name)
    }

    /// The stopped thread's frames, while stopped.
    pub fn frames(&self) -> &[Frame] {
        match self.session.as_ref() {
            Some(s) if s.state == State::Stopped && matches!(s.purpose, Purpose::Debug(..)) => {
                &s.frames
            }
            _ => &[],
        }
    }

    /// The frame chosen in the Call Stack, by index into [`Self::frames`].
    pub fn selected_frame(&self) -> Option<usize> {
        let session = self.session.as_ref()?;
        (session.selected < self.frames().len()).then_some(session.selected)
    }

    /// Chooses frame `index`; false if there is none.
    pub fn select_frame(&mut self, index: usize) -> bool {
        if index >= self.frames().len() {
            return false;
        }
        if let Some(session) = self.session.as_mut()
            && session.selected != index
        {
            session.selected = index;
            session.forget_values();
            session.ask_scopes();
        }
        true
    }

    /// The chosen frame's scopes, once they come.
    pub fn scopes(&self) -> Option<&[Scope]> {
        self.frames().first()?;
        self.session.as_ref()?.scopes.as_deref()
    }

    /// `reference`'s variables, once they come.
    pub fn variables(&self, reference: i64) -> Option<&[Variable]> {
        self.children(reference, Children::All)
    }

    /// Whether `target` can be set: paused, the adapter able to.
    pub fn can_set(&self, target: &SetTarget) -> Result<(), String> {
        let session = self
            .session
            .as_ref()
            .filter(|s| s.state == State::Stopped && matches!(s.purpose, Purpose::Debug(..)))
            .ok_or("Values are set while paused")?;
        let (able, what) = match target {
            SetTarget::Variable { .. } => (session.capabilities.set_variable, "variables"),
            SetTarget::Watch(_) => (session.capabilities.set_expression, "watch expressions"),
        };
        match able {
            true => Ok(()),
            false => Err(format!(
                "{} cannot set {what}' values",
                session.found.config.name
            )),
        }
    }

    /// Sets `target` to `value`, as typed: `setVariable` in its container,
    /// or `setExpression` in the chosen frame.
    pub fn set_value(&mut self, target: SetTarget, value: &str) -> Result<(), String> {
        self.can_set(&target)?;
        let frame = self.selected_frame().map(|i| self.frames()[i].id);
        let session = self.session.as_mut().ok_or("Not debugging")?;
        match target {
            SetTarget::Variable { parent, name } => session.request(
                "setVariable",
                json!({"variablesReference": parent, "name": name, "value": value}),
                Pending::SetValue(name),
            ),
            SetTarget::Watch(expression) => session.request(
                "setExpression",
                json!({"expression": expression, "value": value, "frameId": frame}),
                Pending::SetValue(expression),
            ),
        }
        Ok(())
    }

    /// Asks for `reference`'s variables, if not yet.
    #[cfg(test)]
    pub fn want_variables(&mut self, reference: i64) {
        self.want_children(reference, Children::All);
    }

    /// Those of `reference`'s variables, once they come.
    pub fn children(&self, reference: i64, which: Children) -> Option<&[Variable]> {
        self.frames().first()?;
        let variables = &self.session.as_ref()?.variables;
        if let Some(list) = variables.get(&(reference, which)) {
            return Some(list);
        }
        // A page of those sent whole.
        let Children::Indexed(start, count) = which else {
            return None;
        };
        let all = variables.get(&(reference, Children::All))?;
        let end = (start + count).min(all.len());
        Some(&all[start.min(end)..end])
    }

    /// Asks for those of `reference`'s variables, if not yet.
    pub fn want_children(&mut self, reference: i64, which: Children) {
        if reference == 0 || self.frames().is_empty() {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if matches!(which, Children::Indexed(..))
            && session.variables.contains_key(&(reference, Children::All))
        {
            return;
        }
        if session.asked.insert((reference, which)) {
            let stop = session.stops;
            let arguments = match which {
                Children::All => json!({"variablesReference": reference}),
                Children::Named => json!({"variablesReference": reference, "filter": "named"}),
                Children::Indexed(start, count) => json!({"variablesReference": reference,
                    "filter": "indexed", "start": start, "count": count}),
            };
            session.request(
                "variables",
                arguments,
                Pending::Variables(reference, which, stop),
            );
        }
    }

    /// A watch expression's value in the chosen frame, or why there is none.
    pub fn evaluated(&self, expression: &str) -> Option<&Result<Variable, String>> {
        self.frames().first()?;
        self.session.as_ref()?.evaluated.get(expression)
    }

    /// Asks for the value of `expression`, under the mouse, in the chosen
    /// frame: [`Update::Hovered`] says it. False if not stopped.
    pub fn evaluate_hover(&mut self, expression: &str) -> bool {
        let Some(frame) = self.selected_frame().map(|i| self.frames()[i].id) else {
            return false;
        };
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let stop = session.stops;
        session.request(
            "evaluate",
            json!({"expression": expression, "frameId": frame, "context": "hover"}),
            Pending::Hover(expression.to_string(), stop),
        );
        true
    }

    /// Evaluates what was typed in the Debug Console, in the chosen frame
    /// if stopped (else as the adapter takes it: gdb runs its own commands);
    /// [`Update::Evaluated`] says it. False if not debugging.
    pub fn evaluate_repl(&mut self, expression: &str) -> bool {
        if !self.state().is_some_and(|s| s != State::Ending) {
            return false;
        }
        let frame = self.selected_frame().map(|i| self.frames()[i].id);
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let mut arguments = json!({"expression": expression, "context": "repl"});
        if let Some(frame) = frame {
            arguments["frameId"] = frame.into();
        }
        session.request("evaluate", arguments, Pending::Repl(expression.to_string()));
        true
    }

    /// Asks how to complete `text` with the cursor at `cursor` (in chars);
    /// [`Update::Completions`] says. False if the adapter cannot.
    pub fn complete(&mut self, text: &str, cursor: usize) -> bool {
        if self.state().is_none() {
            return false;
        }
        let frame = self.selected_frame().map(|i| self.frames()[i].id);
        let Some(session) = self.session.as_mut().filter(|s| s.capabilities.completions) else {
            return false;
        };
        // 1-based, in UTF-16 units.
        let column = text
            .chars()
            .take(cursor)
            .map(char::len_utf16)
            .sum::<usize>()
            + 1;
        let mut arguments = json!({"text": text, "column": column});
        if let Some(frame) = frame {
            arguments["frameId"] = frame.into();
        }
        session.request(
            "completions",
            arguments,
            Pending::Completions(text.to_string()),
        );
        true
    }

    /// Asks for `expression`'s value in the chosen frame, if not yet.
    pub fn want_evaluation(&mut self, expression: &str) {
        let Some(frame) = self.selected_frame().map(|i| self.frames()[i].id) else {
            return;
        };
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.evaluating.insert(expression.to_string()) {
            let stop = session.stops;
            session.request(
                "evaluate",
                json!({"expression": expression, "frameId": frame, "context": "watch"}),
                Pending::Evaluate(expression.to_string(), frame, stop),
            );
        }
    }

    /// The chosen frame, when it is not the one stopped on.
    pub fn chosen_frame(&self) -> Option<&Frame> {
        let frames = self.frames();
        let top = top_frame(frames, &self.root);
        let index = self.selected_frame()?;
        (Some(index) != top).then(|| &frames[index])
    }

    /// The program's threads (as the adapter last named them), the stopped
    /// one, and why it stopped.
    /// The thread the program stopped on, while stopped: its reason is
    /// its, whichever thread is chosen since.
    pub fn stopped_thread(&self) -> Option<i64> {
        let session = self
            .session
            .as_ref()
            .filter(|s| s.state == State::Stopped)?;
        session.hit.or(session.thread)
    }

    /// Whether another thread's frames are shown in the Call Stack.
    pub fn thread_open(&self, id: i64) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.opened.contains(&id))
    }

    /// Thread `id`'s frames, while stopped: `None` while they are asked for.
    pub fn thread_frames(&self, id: i64) -> Option<Result<&[Frame], &str>> {
        let session = self
            .session
            .as_ref()
            .filter(|s| s.state == State::Stopped)?;
        session.stacks.get(&id).map(|r| match r {
            Ok(frames) => Ok(frames.as_slice()),
            Err(why) => Err(why.as_str()),
        })
    }

    /// Shows or hides another thread's frames, asking for them.
    pub fn toggle_thread(&mut self, id: i64, open: bool) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if session.thread == Some(id) {
            return;
        }
        match open {
            true => {
                session.opened.insert(id);
                if session.state == State::Stopped && !session.stacks.contains_key(&id) {
                    session.ask_stack(id);
                }
            }
            false => {
                session.opened.remove(&id);
            }
        }
    }

    /// Chooses frame `index` of thread `id`: that thread is the one stepped,
    /// its frame's values shown. False if it has no such frame.
    pub fn choose_thread_frame(&mut self, id: i64, index: usize) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        if session.state != State::Stopped || session.thread == Some(id) {
            return false;
        }
        let Some(Ok(frames)) = session.stacks.remove(&id) else {
            return false;
        };
        if index >= frames.len() {
            session.stacks.insert(id, Ok(frames));
            return false;
        }
        if let Some(old) = session.thread {
            let before = std::mem::replace(&mut session.frames, frames);
            session.stacks.insert(old, Ok(before));
            session.opened.insert(old);
        } else {
            session.frames = frames;
        }
        session.opened.remove(&id);
        session.thread = Some(id);
        session.selected = index;
        session.forget_values();
        session.ask_scopes();
        true
    }

    pub fn threads(&self) -> (Vec<Thread>, Option<i64>, Option<&str>) {
        let Some(session) = self.session.as_ref().filter(|_| self.state().is_some()) else {
            return (Vec::new(), None, None);
        };
        let mut threads = session.threads.clone();
        if let Some(id) = session.thread
            && !threads.iter().any(|t| t.id == id)
        {
            threads.insert(
                0,
                Thread {
                    id,
                    name: format!("Thread {id}"),
                },
            );
        }
        let stopped = (session.state == State::Stopped)
            .then_some(session.thread)
            .flatten();
        (threads, stopped, session.paused_on.as_deref())
    }

    /// What the adapter made of `path`'s breakpoints, while debugging.
    pub fn placed(&self, path: &Path) -> Option<&[Placed]> {
        self.state()?;
        let session = self.session.as_ref()?;
        Some(session.placed.get(path).map_or(&[], Vec::as_slice))
    }

    /// Sends the files' breakpoints that changed since last sent.
    pub fn set_breakpoints(&mut self, breakpoints: &BTreeMap<PathBuf, Vec<Breakpoint>>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !matches!(session.purpose, Purpose::Debug(..)) || session.state == State::Ending {
            return;
        }
        let want = enabled(breakpoints);
        let mut changed: Vec<PathBuf> = want
            .iter()
            .filter(|(path, list)| session.sent.get(*path) != Some(list))
            .map(|(path, _)| path.clone())
            .collect();
        changed.extend(
            session
                .sent
                .keys()
                .filter(|p| !want.contains_key(*p))
                .cloned(),
        );
        if changed.is_empty() {
            return;
        }
        for path in &changed {
            match want.get(path) {
                Some(list) => session.sent.insert(path.clone(), list.clone()),
                None => session.sent.remove(path),
            };
            if session.configured {
                session.send_breakpoints(path);
                if !want.contains_key(path) {
                    session.placed.remove(path);
                }
            }
        }
    }

    /// Continues the stopped program.
    pub fn resume(&mut self) -> bool {
        self.control("continue", State::Stopped)
    }

    /// Steps the stopped thread.
    pub fn step(&mut self, step: Step) -> bool {
        let command = match step {
            Step::Over => "next",
            Step::Into => "stepIn",
            Step::Out => "stepOut",
        };
        self.control(command, State::Stopped)
    }

    /// Pauses the running program.
    pub fn pause(&mut self) -> bool {
        self.control("pause", State::Running)
    }

    /// Sends `command` for the thread if in `from`; it runs (or stops) then.
    fn control(&mut self, command: &str, from: State) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        if session.state != from {
            return false;
        }
        let thread = session.thread();
        session.request(command, json!({"threadId": thread}), Pending::Control);
        if command != "pause" {
            session.state = State::Running;
            session.frames.clear();
            session.stacks.clear();
            session.paused_on = None;
            session.description = None;
            session.forget_values();
        }
        true
    }

    /// Ends the session: the adapter is asked to (ending the program), and
    /// if already asked, killed. Returns an update if it ended here.
    pub fn stop(&mut self) -> Option<Update> {
        let session = self.session.as_mut()?;
        if session.state == State::Ending || !session.answered {
            let update = session.end();
            self.session = None;
            return update;
        }
        session.state = State::Ending;
        session.frames.clear();
        session.stacks.clear();
        session.request(
            "disconnect",
            json!({"terminateDebuggee": true}),
            Pending::Disconnect,
        );
        None
    }
}

/// A port on localhost nothing listens on.
fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port())
}
