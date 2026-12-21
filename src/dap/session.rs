//! A running adapter: its process, the requests waiting for answers, and
//! what it has said of the program.

use super::*;

/// What a request was for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Pending {
    Initialize,
    Launch,
    SetBreakpoints(PathBuf),
    ConfigurationDone,
    StackTrace,
    Threads,
    /// A frame's scopes, by frame id, at stop `n`.
    Scopes(i64, u64),
    /// A reference's variables, at stop `n`.
    Variables(i64, Children, u64),
    /// A watch expression in a frame, at stop `n`.
    Evaluate(String, i64, u64),
    /// An expression under the mouse, at stop `n`.
    Hover(String, u64),
    /// Typed in the Debug Console.
    Repl(String),
    /// The panic function breakpoint, set.
    FunctionBreakpoints,
    /// Another thread's frames, at stop `n`.
    ThreadStack(i64, u64),
    /// A value set, by its name.
    SetValue(String),
    /// What the exception stopped on is, at stop `n`.
    ExceptionInfo(u64),
    /// The Debug Console's text, to complete.
    Completions(String),
    /// Continue, a step or pause: answered by events.
    Control,
    Disconnect,
}

/// What the session is for.
pub(super) enum Purpose {
    /// Ask what the adapter supports, and let it go.
    Check,
    /// Debug this, with these launch arguments.
    Debug(LaunchPlan, Value),
}

/// A running adapter.
pub(super) struct Session {
    pub(super) generation: u64,
    pub(super) found: Found,
    pub(super) process: rpc::Process,
    pub(super) next_seq: i64,
    pub(super) pending: HashMap<i64, Pending>,
    /// Its first line of output, as gdb's `GNU gdb (GDB) 18.1`.
    pub(super) banner: Option<String>,
    pub(super) answered: bool,
    pub(super) purpose: Purpose,
    pub(super) capabilities: Capabilities,
    pub(super) state: State,
    /// The `initialized` event came: breakpoints go as they change.
    pub(super) configured: bool,
    /// Enabled breakpoints by file, as last sent (or to send).
    pub(super) sent: BTreeMap<PathBuf, Vec<Breakpoint>>,
    pub(super) placed: BTreeMap<PathBuf, Vec<Placed>>,
    /// The thread last stopped (or started), its stack and why.
    pub(super) thread: Option<i64>,
    pub(super) frames: Vec<Frame>,
    /// Other threads' frames, fetched this stop as they are opened: or why
    /// not.
    pub(super) stacks: BTreeMap<i64, Result<Vec<Frame>, String>>,
    /// Other threads opened in the Call Stack, kept from stop to stop.
    pub(super) opened: std::collections::BTreeSet<i64>,
    /// The thread the stop was on (`thread` is the one chosen since).
    pub(super) hit: Option<i64>,
    /// The frame chosen in the Call Stack, by index.
    pub(super) selected: usize,
    pub(super) threads: Vec<Thread>,
    pub(super) reason: Option<String>,
    /// Why it is stopped, while it is, and what the exception is.
    pub(super) paused_on: Option<String>,
    pub(super) description: Option<String>,
    /// Counts stops and runs: answers from before are dropped.
    pub(super) stops: u64,
    /// The chosen frame's scopes, once they come.
    pub(super) scopes: Option<Vec<Scope>>,
    /// Variables by reference, and those asked for.
    pub(super) variables: HashMap<(i64, Children), Vec<Variable>>,
    pub(super) asked: HashSet<(i64, Children)>,
    /// Watch expressions' values (or why not) in the chosen frame.
    pub(super) evaluated: HashMap<String, Result<Variable, String>>,
    pub(super) evaluating: HashSet<String>,
    pub(super) exit_code: Option<i64>,
    /// Ended was said.
    pub(super) ended: bool,
    /// The launch (or attach) request was sent.
    pub(super) launched: bool,
    /// Exception entries turned on or off, by id.
    pub(super) choices: BTreeMap<String, bool>,
    /// The panic function breakpoint's ids, to tell its stops.
    pub(super) panic_ids: Vec<i64>,
}

impl Session {
    pub(super) fn request(&mut self, command: &str, arguments: Value, pending: Pending) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.pending.insert(seq, pending);
        self.process.send(json!({
            "seq": seq,
            "type": "request",
            "command": command,
            "arguments": arguments,
        }));
    }

    /// Requests from the adapter (`runInTerminal`...) are not taken yet.
    pub(super) fn decline(&mut self, request: &Value) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.process.send(json!({
            "seq": seq,
            "type": "response",
            "request_seq": request["seq"],
            "success": false,
            "command": request["command"],
            "message": "not supported",
        }));
    }

    pub(super) fn label(&self) -> String {
        match &self.purpose {
            Purpose::Debug(plan, _) => plan.label.clone(),
            Purpose::Check => self.found.config.name.clone(),
        }
    }

    /// `path`'s enabled breakpoints, sent.
    pub(super) fn send_breakpoints(&mut self, path: &Path) {
        let list = self.sent.get(path).cloned().unwrap_or_default();
        let breakpoints: Vec<Value> = list
            .iter()
            .map(|b| {
                let mut entry = json!({"line": b.line + 1});
                for (key, text) in [
                    ("condition", &b.condition),
                    ("hitCondition", &b.hit_condition),
                    ("logMessage", &b.log_message),
                ] {
                    if !text.is_empty() {
                        entry[key] = Value::from(text.as_str());
                    }
                }
                entry
            })
            .collect();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.request(
            "setBreakpoints",
            json!({
                "source": {"name": name, "path": adapter_path(path)},
                "breakpoints": breakpoints,
                "lines": list.iter().map(|b| b.line + 1).collect::<Vec<_>>(),
                "sourceModified": false,
            }),
            Pending::SetBreakpoints(path.to_path_buf()),
        );
    }

    /// Says the session ended, once.
    pub(super) fn end(&mut self) -> Option<Update> {
        if self.ended || matches!(self.purpose, Purpose::Check) {
            return None;
        }
        self.ended = true;
        Some(Update::Ended {
            label: self.label(),
            exit_code: self.exit_code,
        })
    }

    /// The exceptions turned on, sent: the adapter's filters, and std's
    /// `rust_panic` as a function breakpoint where it has no panic filter.
    pub(super) fn send_exceptions(&mut self) {
        let Purpose::Debug(plan, _) = &self.purpose else {
            return;
        };
        let rust = plan.rust;
        let filters = &self.capabilities.exception_filters;
        let on: Vec<String> = filters
            .iter()
            .filter(|f| self.choices.get(&f.filter).copied().unwrap_or(f.default))
            .map(|f| f.filter.clone())
            .collect();
        let by_function =
            rust && self.capabilities.function_breakpoints && panic_filter(filters).is_none();
        let panic = self.choices.get(PANIC).copied().unwrap_or(true);
        if !filters.is_empty() {
            self.request(
                "setExceptionBreakpoints",
                json!({"filters": on}),
                Pending::Control,
            );
        }
        if by_function {
            let breakpoints = match panic {
                // Today's name (`__rustc::`, which gdb needs) and older
                // toolchains': the one not there stays pending.
                true => json!([{"name": format!("__rustc::{PANIC}")}, {"name": PANIC}]),
                false => json!([]),
            };
            self.request(
                "setFunctionBreakpoints",
                json!({"breakpoints": breakpoints}),
                Pending::FunctionBreakpoints,
            );
        }
    }

    /// Values fetched go stale: the program ran, or another frame was chosen.
    pub(super) fn forget_values(&mut self) {
        self.stops += 1;
        self.scopes = None;
        self.variables.clear();
        self.asked.clear();
        self.evaluated.clear();
        self.evaluating.clear();
    }

    /// The chosen frame's scopes, asked for.
    pub(super) fn ask_scopes(&mut self) {
        if let Some(frame) = self.frames.get(self.selected) {
            let id = frame.id;
            let stop = self.stops;
            self.request("scopes", json!({"frameId": id}), Pending::Scopes(id, stop));
        }
    }

    pub(super) fn thread(&self) -> i64 {
        self.thread.unwrap_or(1)
    }

    /// Thread `id`'s frames, asked for.
    pub(super) fn ask_stack(&mut self, id: i64) {
        let stop = self.stops;
        self.request(
            "stackTrace",
            json!({"threadId": id, "startFrame": 0, "levels": 20}),
            Pending::ThreadStack(id, stop),
        );
    }
}

/// The enabled breakpoints of each file.
pub(super) fn enabled(
    breakpoints: &BTreeMap<PathBuf, Vec<Breakpoint>>,
) -> BTreeMap<PathBuf, Vec<Breakpoint>> {
    breakpoints
        .iter()
        .map(|(path, list)| {
            let on: Vec<Breakpoint> = list.iter().filter(|b| b.enabled).cloned().collect();
            (path.clone(), on)
        })
        .filter(|(_, list)| !list.is_empty())
        .collect()
}
