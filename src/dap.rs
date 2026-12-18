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
    ffi::OsString,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use serde_json::{Map, Value, json};

use crate::{
    editor::Breakpoint,
    events::AppEvent,
    rpc::{self, Incoming, Transport},
};

pub mod launch;
#[cfg(test)]
pub mod mock;

/// An adapter and how to start it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterConfig {
    pub name: String,
    pub command: String,
    /// `{port}` in one asks for TCP on a free port put there.
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

impl AdapterConfig {
    fn new(name: &str, command: &str, args: &[&str]) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: Vec::new(),
        }
    }

    /// Whether it listens on a port rather than its stdio.
    fn over_tcp(&self) -> bool {
        self.args.iter().any(|a| a.contains("{port}"))
    }
}

/// The built-in adapters, most wanted first, for this platform. gdb reads
/// neither Mach-O on Apple silicon nor the PDBs of Rust's default Windows
/// target, so it is last there (and, on macOS, out).
fn builtin() -> Vec<AdapterConfig> {
    let gdb = AdapterConfig::new("gdb", "gdb", &["-i", "dap"]);
    let lldb = AdapterConfig::new("lldb-dap", "lldb-dap", &[]);
    let codelldb = AdapterConfig::new("CodeLLDB", "codelldb", &["--port", "{port}"]);
    if cfg!(target_os = "macos") {
        vec![lldb, codelldb]
    } else if cfg!(windows) {
        vec![lldb, codelldb, gdb]
    } else {
        vec![gdb, lldb, codelldb]
    }
}

/// This platform's key for overrides, as launch.json's.
fn os_key() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

/// The adapters, with `vcrust.debugAdapters` applied: by name, `false`
/// turns one off; an object sets its `command`, `args` and `env`, and
/// `linux` / `osx` / `windows` objects set them on that platform alone; a
/// new name adds one, after the built-in ones.
pub fn configs(settings: &Map<String, Value>) -> Vec<AdapterConfig> {
    let mut known = builtin();
    let mut added = Vec::new();
    for (name, value) in settings {
        let at = known.iter().position(|c| c.name.eq_ignore_ascii_case(name));
        let Some(fields) = value.as_object() else {
            if value == &Value::Bool(false)
                && let Some(at) = at
            {
                known.remove(at);
            }
            continue;
        };
        let (mut config, at) = match at {
            Some(at) => (known[at].clone(), Some(at)),
            None => (AdapterConfig::new(name, "", &[]), None),
        };
        apply_fields(&mut config, fields);
        if let Some(own) = fields.get(os_key()).and_then(Value::as_object) {
            apply_fields(&mut config, own);
        }
        match at {
            Some(at) => known[at] = config,
            None if !config.command.is_empty() => added.push(config),
            None => {}
        }
    }
    known.extend(added);
    known
}

fn apply_fields(config: &mut AdapterConfig, fields: &Map<String, Value>) {
    if let Some(command) = fields.get("command").and_then(Value::as_str) {
        config.command = command.to_string();
    }
    if let Some(args) = fields.get("args").and_then(Value::as_array) {
        config.args = args
            .iter()
            .filter_map(|a| a.as_str().map(String::from))
            .collect();
    }
    if let Some(env) = fields.get("env").and_then(Value::as_object) {
        config.env = env
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
            .collect();
    }
}

/// An adapter found on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub config: AdapterConfig,
    pub path: PathBuf,
}

/// The adapters found, in order.
pub fn found(configs: &[AdapterConfig]) -> Vec<Found> {
    let path = std::env::var_os("PATH");
    configs
        .iter()
        .filter_map(|config| {
            let path = locate(
                &config.command,
                path.as_ref(),
                &install_dirs(&config.command),
            )?;
            Some(Found {
                config: config.clone(),
                path,
            })
        })
        .collect()
}

/// Where `command` is: as given if it names a folder; else in a `search`
/// (`PATH`) folder, else in one of `extra`. On Windows with an extension
/// from `PATHEXT` (`.exe`, `.cmd`...).
fn locate(command: &str, search: Option<&OsString>, extra: &[PathBuf]) -> Option<PathBuf> {
    if command.is_empty() {
        return None;
    }
    let names = executable_names(command);
    if Path::new(command).components().count() > 1 {
        return names.iter().map(PathBuf::from).find(|p| p.is_file());
    }
    let dirs: Vec<PathBuf> = search
        .map(|path| std::env::split_paths(path).collect())
        .unwrap_or_default();
    dirs.iter()
        .chain(extra)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|candidate| candidate.is_file())
}

/// `command` and, on Windows, it with each executable extension.
fn executable_names(command: &str) -> Vec<String> {
    let mut names = vec![command.to_string()];
    if cfg!(windows) && Path::new(command).extension().is_none() {
        let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT;.COM".into());
        names.extend(
            exts.split(';')
                .filter(|e| !e.is_empty())
                .map(|e| format!("{command}{}", e.to_lowercase())),
        );
    }
    names
}

/// Folders an adapter is installed in without being on the `PATH`.
fn install_dirs(command: &str) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    match command {
        "lldb-dap" => {
            if cfg!(target_os = "macos") {
                // Xcode 16+'s, then Homebrew's LLVM (keg-only).
                if let Ok(out) = std::process::Command::new("xcrun")
                    .args(["-f", "lldb-dap"])
                    .output()
                    && out.status.success()
                {
                    let found = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
                    dirs.extend(found.parent().map(Path::to_path_buf));
                }
                dirs.push("/opt/homebrew/opt/llvm/bin".into());
                dirs.push("/usr/local/opt/llvm/bin".into());
            } else if cfg!(windows) {
                dirs.push(r"C:\Program Files\LLVM\bin".into());
            } else {
                // Debian and Ubuntu: /usr/lib/llvm-18/bin, newest first.
                dirs.extend(newest_first("/usr/lib", "llvm-", "bin"));
            }
        }
        "codelldb" => {
            // The VS Code extension's (VS Code, VSCodium).
            for editor in [".vscode", ".vscode-oss"] {
                if let Some(home) = crate::paths::home() {
                    let extensions = home.join(editor).join("extensions");
                    dirs.extend(newest_first(&extensions, "vadimcn.vscode-lldb-", "adapter"));
                }
            }
        }
        _ => {}
    }
    dirs
}

/// `parent`'s folders named `prefix…`, by name, last first, each with
/// `child` joined.
fn newest_first(parent: impl AsRef<Path>, prefix: &str, child: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path().join(child))
        .collect();
    dirs.sort_by_key(|dir| std::cmp::Reverse(natural(dir)));
    dirs
}

/// A path's numbers as numbers, so `llvm-18` sorts after `llvm-9`.
fn natural(path: &Path) -> Vec<(String, u64)> {
    let text = path.to_string_lossy();
    let mut parts = Vec::new();
    let mut word = String::new();
    let mut number = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            number.push(c);
        } else {
            if !number.is_empty() {
                parts.push((std::mem::take(&mut word), number.parse().unwrap_or(0)));
                number.clear();
            }
            word.push(c);
        }
    }
    parts.push((word, number.parse().unwrap_or(0)));
    parts
}

/// How to get an adapter, on this platform.
pub fn install_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "install Xcode 16+ (its lldb-dap) or Homebrew's llvm, or add one in vcrust.debugAdapters"
    } else if cfg!(windows) {
        "install LLVM (its lldb-dap) or the CodeLLDB extension, or add one in vcrust.debugAdapters"
    } else {
        "install gdb 14+ or lldb-dap, or add one in vcrust.debugAdapters"
    }
}

/// What an adapter supports, from its `initialize` answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub conditions: bool,
    pub hit_counts: bool,
    pub logpoints: bool,
    pub function_breakpoints: bool,
    pub configuration_done: bool,
    pub terminate: bool,
    /// Completes what is typed in the Debug Console.
    pub completions: bool,
    /// Says what an exception it stopped on is (`exceptionInfo`).
    pub exception_info: bool,
    /// Sets a variable's value (`setVariable`), or a watch's (`setExpression`).
    pub set_variable: bool,
    pub set_expression: bool,
    /// The exceptions it can stop on, as it names them.
    pub exception_filters: Vec<ExceptionFilter>,
}

/// The "Rust: on panic" entry's id: a function breakpoint on std's
/// `rust_panic`, where an adapter has no panic filter of its own.
pub const PANIC: &str = "rust_panic";

/// An adapter's filter for panics, if it has one.
fn panic_filter(filters: &[ExceptionFilter]) -> Option<&ExceptionFilter> {
    filters.iter().find(|f| {
        f.filter.to_lowercase().contains("panic") || f.label.to_lowercase().contains("panic")
    })
}

/// An exception entry of the Breakpoints section: its id (a filter's, or
/// [`PANIC`]), label and whether it is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExceptionEntry {
    pub id: String,
    pub label: String,
    pub on: bool,
}

/// A `stackTrace` answer's frames.
fn parse_frames(body: &Value) -> Vec<Frame> {
    body["stackFrames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| Frame {
            id: f["id"].as_i64().unwrap_or(0),
            name: f["name"].as_str().unwrap_or_default().to_string(),
            faint: matches!(f["presentationHint"].as_str(), Some("subtle" | "label"))
                || f["source"]["path"].as_str().is_none(),
            path: f["source"]["path"].as_str().map(local_path),
            line: (f["line"].as_u64().unwrap_or(1) as usize).saturating_sub(1),
            column: (f["column"].as_u64().unwrap_or(1) as usize).saturating_sub(1),
        })
        .collect()
}

/// The frame shown when stopped: the first in the folder's files (a panic
/// stops in std), else the first whose file is here, else the first with
/// one.
fn top_frame(frames: &[Frame], root: &Path) -> Option<usize> {
    let here = |f: &Frame| f.path.as_ref().is_some_and(|p| p.is_file());
    frames
        .iter()
        .position(|f| here(f) && f.path.as_ref().is_some_and(|p| p.starts_with(root)))
        .or_else(|| frames.iter().position(here))
        .or_else(|| frames.iter().position(|f| f.path.is_some()))
}

/// An exception the adapter can stop on: Rust panics, C++ throws...
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExceptionFilter {
    pub filter: String,
    pub label: String,
    /// On unless turned off.
    pub default: bool,
}

impl Capabilities {
    pub fn of(body: &Value) -> Self {
        let flag = |name: &str| body[name] == true;
        Self {
            conditions: flag("supportsConditionalBreakpoints"),
            hit_counts: flag("supportsHitConditionalBreakpoints"),
            logpoints: flag("supportsLogPoints"),
            function_breakpoints: flag("supportsFunctionBreakpoints"),
            configuration_done: flag("supportsConfigurationDoneRequest"),
            terminate: flag("supportsTerminateRequest"),
            completions: flag("supportsCompletionsRequest"),
            exception_info: flag("supportsExceptionInfoRequest"),
            set_variable: flag("supportsSetVariable"),
            set_expression: flag("supportsSetExpression"),
            exception_filters: body["exceptionBreakpointFilters"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|f| {
                    Some(ExceptionFilter {
                        filter: f["filter"].as_str()?.to_string(),
                        label: f["label"].as_str().unwrap_or_default().to_string(),
                        default: f["default"] == true,
                    })
                })
                .collect(),
        }
    }

    /// The breakpoint kinds it takes: `conditions, hit counts, logpoints`.
    pub fn breakpoints(&self) -> String {
        let kinds: Vec<&str> = [
            (self.conditions, "conditions"),
            (self.hit_counts, "hit counts"),
            (self.logpoints, "logpoints"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|&(_, kind)| kind)
        .collect();
        match kinds.is_empty() {
            true => "plain breakpoints only".into(),
            false => kinds.join(", "),
        }
    }
}

/// What a request was for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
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

/// What to debug and how: the adapter's `launch` (or `attach`) request.
#[derive(Clone, Debug, PartialEq)]
pub struct LaunchPlan {
    /// Its name, as launch.json's or `app (bin)`.
    pub label: String,
    /// The adapter it asks for (by `type`), else the first found.
    pub adapter: Option<String>,
    /// `launch` or `attach`.
    pub request: String,
    /// `program`, `args`, `cwd`, `env`... as launch.json has them.
    pub fields: Map<String, Value>,
    /// Rust: the adapter is told, or given its formatters.
    pub rust: bool,
    /// gdb: the terminal to give the program (`set inferior-tty`).
    pub device: Option<PathBuf>,
}

/// A frame of the stopped thread's stack.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// The adapter's, for its scopes.
    pub id: i64,
    pub name: String,
    /// The adapter marks it `subtle` or `label` (or it has no source): shown
    /// dim.
    pub faint: bool,
    pub path: Option<PathBuf>,
    /// 0-based.
    pub line: usize,
    pub column: usize,
}

/// A frame's scope: Locals, Registers...
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    pub reference: i64,
    /// Slow to fetch: left folded.
    pub expensive: bool,
}

/// A variable, or a watch expression's value: `reference` non-zero when it
/// has children to fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    pub kind: Option<String>,
    pub reference: i64,
    /// Its children by index (an array's elements), as the adapter counts
    /// them: fetched a page at a time when many.
    pub indexed: usize,
    /// Its children by name.
    pub named: usize,
}

impl Variable {
    fn of(v: &Value, name: &str, value: &str) -> Self {
        Self {
            name: v[name].as_str().unwrap_or_default().to_string(),
            value: v[value].as_str().unwrap_or_default().to_string(),
            kind: v["type"]
                .as_str()
                .filter(|t| !t.is_empty())
                .map(String::from),
            reference: v["variablesReference"].as_i64().unwrap_or(0),
            indexed: v["indexedVariables"].as_u64().unwrap_or(0) as usize,
            named: v["namedVariables"].as_u64().unwrap_or(0) as usize,
        }
    }
}

/// What Debug: Set Value sets: a variable in its container, or a watch
/// expression.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetTarget {
    Variable { parent: i64, name: String },
    Watch(String),
}

/// Which of a variable's children: all, those by name, or `count` by
/// index from `start` (a page of an array's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Children {
    All,
    Named,
    Indexed(usize, usize),
}

/// A way to complete the Debug Console's text: `text` (or `label`) put in
/// place of `length` chars from `start` (0-based), or of the word before the
/// cursor if the adapter does not say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    pub label: String,
    pub text: Option<String>,
    pub start: Option<usize>,
    pub length: Option<usize>,
}

/// A thread of the debugged program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

/// Where a session is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Started, not yet configured.
    Starting,
    Running,
    Stopped,
    /// Told to end.
    Ending,
}

/// A breakpoint as sent: its line, and what the adapter made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    pub line: usize,
    pub id: Option<i64>,
    pub verified: bool,
}

/// A step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Over,
    Into,
    Out,
}

/// What the session is for.
enum Purpose {
    /// Ask what the adapter supports, and let it go.
    Check,
    /// Debug this, with these launch arguments.
    Debug(LaunchPlan, Value),
}

/// A running adapter.
struct Session {
    generation: u64,
    found: Found,
    process: rpc::Process,
    next_seq: i64,
    pending: HashMap<i64, Pending>,
    /// Its first line of output, as gdb's `GNU gdb (GDB) 18.1`.
    banner: Option<String>,
    answered: bool,
    purpose: Purpose,
    capabilities: Capabilities,
    state: State,
    /// The `initialized` event came: breakpoints go as they change.
    configured: bool,
    /// Enabled breakpoints by file, as last sent (or to send).
    sent: BTreeMap<PathBuf, Vec<Breakpoint>>,
    placed: BTreeMap<PathBuf, Vec<Placed>>,
    /// The thread last stopped (or started), its stack and why.
    thread: Option<i64>,
    frames: Vec<Frame>,
    /// Other threads' frames, fetched this stop as they are opened: or why
    /// not.
    stacks: BTreeMap<i64, Result<Vec<Frame>, String>>,
    /// Other threads opened in the Call Stack, kept from stop to stop.
    opened: std::collections::BTreeSet<i64>,
    /// The thread the stop was on (`thread` is the one chosen since).
    hit: Option<i64>,
    /// The frame chosen in the Call Stack, by index.
    selected: usize,
    threads: Vec<Thread>,
    reason: Option<String>,
    /// Why it is stopped, while it is, and what the exception is.
    paused_on: Option<String>,
    description: Option<String>,
    /// Counts stops and runs: answers from before are dropped.
    stops: u64,
    /// The chosen frame's scopes, once they come.
    scopes: Option<Vec<Scope>>,
    /// Variables by reference, and those asked for.
    variables: HashMap<(i64, Children), Vec<Variable>>,
    asked: HashSet<(i64, Children)>,
    /// Watch expressions' values (or why not) in the chosen frame.
    evaluated: HashMap<String, Result<Variable, String>>,
    evaluating: HashSet<String>,
    exit_code: Option<i64>,
    /// Ended was said.
    ended: bool,
    /// The launch (or attach) request was sent.
    launched: bool,
    /// Exception entries turned on or off, by id.
    choices: BTreeMap<String, bool>,
    /// The panic function breakpoint's ids, to tell its stops.
    panic_ids: Vec<i64>,
}

impl Session {
    fn request(&mut self, command: &str, arguments: Value, pending: Pending) {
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
    fn decline(&mut self, request: &Value) {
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

    fn label(&self) -> String {
        match &self.purpose {
            Purpose::Debug(plan, _) => plan.label.clone(),
            Purpose::Check => self.found.config.name.clone(),
        }
    }

    /// `path`'s enabled breakpoints, sent.
    fn send_breakpoints(&mut self, path: &Path) {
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
    fn end(&mut self) -> Option<Update> {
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
    fn send_exceptions(&mut self) {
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
    fn forget_values(&mut self) {
        self.stops += 1;
        self.scopes = None;
        self.variables.clear();
        self.asked.clear();
        self.evaluated.clear();
        self.evaluating.clear();
    }

    /// The chosen frame's scopes, asked for.
    fn ask_scopes(&mut self) {
        if let Some(frame) = self.frames.get(self.selected) {
            let id = frame.id;
            let stop = self.stops;
            self.request("scopes", json!({"frameId": id}), Pending::Scopes(id, stop));
        }
    }

    fn thread(&self) -> i64 {
        self.thread.unwrap_or(1)
    }

    /// Thread `id`'s frames, asked for.
    fn ask_stack(&mut self, id: i64) {
        let stop = self.stops;
        self.request(
            "stackTrace",
            json!({"threadId": id, "startFrame": 0, "levels": 20}),
            Pending::ThreadStack(id, stop),
        );
    }
}

/// The enabled breakpoints of each file.
fn enabled(breakpoints: &BTreeMap<PathBuf, Vec<Breakpoint>>) -> BTreeMap<PathBuf, Vec<Breakpoint>> {
    breakpoints
        .iter()
        .map(|(path, list)| {
            let on: Vec<Breakpoint> = list.iter().filter(|b| b.enabled).cloned().collect();
            (path.clone(), on)
        })
        .filter(|(_, list)| !list.is_empty())
        .collect()
}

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

    /// A message from session `generation`'s adapter; stale ones are dropped.
    pub fn on_message(&mut self, generation: u64, incoming: Incoming) -> Vec<Update> {
        let Some(session) = self.session.as_mut().filter(|s| s.generation == generation) else {
            return Vec::new();
        };
        let message = match incoming {
            Incoming::Message(message) => message,
            Incoming::Exited => {
                let answered = session.answered;
                let name = session.found.config.name.clone();
                let ended = session.end();
                self.session = None;
                if answered {
                    return ended.into_iter().collect();
                }
                let needs = match name.as_str() {
                    "gdb" => " (debugging needs gdb 14 or newer)",
                    _ => "",
                };
                return vec![Update::Failed {
                    why: format!("{name} exited before it answered{needs}"),
                    name,
                }];
            }
        };
        let mut updates = Vec::new();
        let mut drop_session = false;
        match message["type"].as_str() {
            Some("event") => {
                let body = &message["body"];
                match message["event"].as_str().unwrap_or_default() {
                    "output" => {
                        let text = body["output"].as_str().unwrap_or_default();
                        let category = body["category"].as_str().unwrap_or("console");
                        if session.banner.is_none() && category != "stderr" {
                            session.banner = text
                                .lines()
                                .map(str::trim)
                                .find(|l| !l.is_empty())
                                .map(String::from);
                        }
                        if matches!(session.purpose, Purpose::Debug(..)) && category != "telemetry"
                        {
                            updates.push(Update::Output {
                                category: category.to_string(),
                                text: text.to_string(),
                            });
                        }
                    }
                    // New filters (CodeLLDB's, once it knows the language).
                    "capabilities" => {
                        let changed = &body["capabilities"];
                        if changed.get("exceptionBreakpointFilters").is_some() {
                            session.capabilities.exception_filters =
                                Capabilities::of(changed).exception_filters;
                            self.known_filters = session.capabilities.exception_filters.clone();
                            if session.configured {
                                session.send_exceptions();
                            }
                            updates.push(Update::Breakpoints);
                        }
                    }
                    "initialized" if matches!(session.purpose, Purpose::Debug(..)) => {
                        session.configured = true;
                        let paths: Vec<PathBuf> = session.sent.keys().cloned().collect();
                        for path in paths {
                            session.send_breakpoints(&path);
                        }
                        session.send_exceptions();
                        if session.capabilities.configuration_done {
                            session.request(
                                "configurationDone",
                                json!({}),
                                Pending::ConfigurationDone,
                            );
                        }
                        if session.state == State::Starting {
                            session.state = State::Running;
                        }
                    }
                    "breakpoint" => {
                        let changed = &body["breakpoint"];
                        let id = changed["id"].as_i64();
                        for placed in session.placed.values_mut().flatten() {
                            if id.is_some() && placed.id == id {
                                placed.verified = changed["verified"] == true;
                                updates.push(Update::Breakpoints);
                            }
                        }
                    }
                    "thread" => {
                        if body["reason"] == "started" && session.thread.is_none() {
                            session.thread = body["threadId"].as_i64();
                        }
                        // Started or ended while stopped: asked again.
                        if session.state == State::Stopped {
                            session.request("threads", Value::Null, Pending::Threads);
                        }
                    }
                    "stopped" => {
                        session.state = State::Stopped;
                        if let Some(thread) = body["threadId"].as_i64() {
                            session.thread = Some(thread);
                        }
                        let mut reason = body["reason"].as_str().unwrap_or("pause").to_string();
                        let hit = body["hitBreakpointIds"]
                            .as_array()
                            .cloned()
                            .unwrap_or_default();
                        if hit.iter().any(|id| {
                            id.as_i64()
                                .is_some_and(|id| session.panic_ids.contains(&id))
                        }) {
                            reason = "panic".into();
                        }
                        session.description = ["description", "text"]
                            .iter()
                            .find_map(|k| body[k].as_str())
                            .filter(|d| !d.is_empty() && !d.eq_ignore_ascii_case(&reason))
                            .map(String::from);
                        let thread = session.thread();
                        session.frames.clear();
                        session.stacks.clear();
                        session.forget_values();
                        session.request(
                            "stackTrace",
                            json!({"threadId": thread, "startFrame": 0, "levels": 20}),
                            Pending::StackTrace,
                        );
                        session.request("threads", Value::Null, Pending::Threads);
                        session.hit = Some(thread);
                        let opened: Vec<i64> = session.opened.iter().copied().collect();
                        for other in opened.into_iter().filter(|&t| t != thread) {
                            session.ask_stack(other);
                        }
                        if reason == "exception" && session.capabilities.exception_info {
                            let stop = session.stops;
                            session.request(
                                "exceptionInfo",
                                json!({"threadId": thread}),
                                Pending::ExceptionInfo(stop),
                            );
                        }
                        // Said with the frames, when they come.
                        session.paused_on = Some(reason.clone());
                        session.reason = Some(reason);
                    }
                    "continued" => {
                        session.state = State::Running;
                        session.frames.clear();
                        session.stacks.clear();
                        session.paused_on = None;
                        session.description = None;
                        session.forget_values();
                        updates.push(Update::Continued);
                    }
                    "exited" => session.exit_code = body["exitCode"].as_i64(),
                    "terminated" => {
                        updates.extend(session.end());
                        if session.state != State::Ending {
                            session.state = State::Ending;
                            session.request(
                                "disconnect",
                                json!({"terminateDebuggee": true}),
                                Pending::Disconnect,
                            );
                        }
                    }
                    _ => {}
                }
            }
            // A program to run in a terminal, once launching: the app's to do.
            Some("request")
                if message["command"] == "runInTerminal"
                    && session.launched
                    && matches!(session.purpose, Purpose::Debug(..)) =>
            {
                let arguments = &message["arguments"];
                let env = arguments["env"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(k, v)| (k.clone(), v.as_str().map(String::from)))
                    .collect();
                updates.push(Update::RunInTerminal {
                    seq: message["seq"].as_i64().unwrap_or(0),
                    args: arguments["args"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.as_str().map(String::from))
                        .collect(),
                    cwd: arguments["cwd"].as_str().map(PathBuf::from),
                    env,
                    title: arguments["title"].as_str().map(String::from),
                });
            }
            Some("request") => session.decline(&message),
            Some("response") => {
                let pending = message["request_seq"]
                    .as_i64()
                    .and_then(|seq| session.pending.remove(&seq));
                let ok = message["success"] == true;
                let why = message["message"]
                    .as_str()
                    .unwrap_or("no reason given")
                    .to_string();
                match pending {
                    Some(Pending::Initialize) => {
                        session.answered = true;
                        let name = session.found.config.name.clone();
                        session.capabilities = Capabilities::of(&message["body"]);
                        self.known_filters = session.capabilities.exception_filters.clone();
                        match (&session.purpose, ok) {
                            (_, false) => {
                                updates.push(Update::Failed {
                                    why: format!("{name} refused to start: {why}"),
                                    name,
                                });
                                drop_session = true;
                            }
                            (Purpose::Check, true) => {
                                updates.push(Update::Checked {
                                    name,
                                    path: session.found.path.clone(),
                                    banner: session.banner.clone(),
                                    capabilities: session.capabilities.clone(),
                                });
                                // A check: let it go.
                                session.state = State::Ending;
                                session.request(
                                    "disconnect",
                                    json!({"terminateDebuggee": true}),
                                    Pending::Disconnect,
                                );
                            }
                            (Purpose::Debug(plan, arguments), true) => {
                                let (request, arguments) =
                                    (plan.request.clone(), arguments.clone());
                                let (device, rust) = (plan.device.clone(), plan.rust);
                                updates.push(Update::Started {
                                    label: plan.label.clone(),
                                    adapter: name.clone(),
                                });
                                // gdb, before the program loads: Rust's pretty
                                // printers, as rust-gdb has them, and the
                                // program's terminal.
                                let mut commands = Vec::new();
                                if name == "gdb" && rust {
                                    commands
                                        .extend(launch::rust_gdb_commands().unwrap_or_default());
                                }
                                if let Some(device) = device {
                                    commands.push(format!("set inferior-tty {}", device.display()));
                                }
                                for command in commands {
                                    session.request(
                                        "evaluate",
                                        json!({"expression": command, "context": "repl"}),
                                        Pending::Control,
                                    );
                                }
                                session.request(&request, arguments, Pending::Launch);
                                session.launched = true;
                            }
                        }
                    }
                    Some(Pending::Launch) if !ok => {
                        updates.push(Update::Failed {
                            name: session.found.config.name.clone(),
                            why: format!("Cannot debug {}: {why}", session.label()),
                        });
                        session.ended = true;
                        drop_session = true;
                    }
                    Some(Pending::SetBreakpoints(path)) => {
                        let sent = session.sent.get(&path).cloned().unwrap_or_default();
                        let answers = message["body"]["breakpoints"].as_array().cloned();
                        let answers = answers.unwrap_or_default();
                        let placed = sent
                            .iter()
                            .enumerate()
                            .map(|(i, b)| Placed {
                                line: b.line,
                                id: answers.get(i).and_then(|a| a["id"].as_i64()),
                                verified: ok
                                    && answers.get(i).is_some_and(|a| a["verified"] == true),
                            })
                            .collect();
                        session.placed.insert(path, placed);
                        updates.push(Update::Breakpoints);
                    }
                    Some(Pending::StackTrace) => {
                        session.frames = parse_frames(&message["body"]);
                        // Asked again: lldb-dap's first list after a stop
                        // lacks the threads started since the last.
                        session.request("threads", Value::Null, Pending::Threads);
                        let mut reason = session.reason.take().unwrap_or_else(|| "pause".into());
                        // A panic hook's stop, where the adapter did not say
                        // which breakpoint.
                        if reason.contains("breakpoint")
                            && session
                                .frames
                                .first()
                                .is_some_and(|f| f.name.contains(PANIC))
                        {
                            reason = "panic".into();
                        }
                        // What the adapter said names its breakpoint; the
                        // panic's message is in the output.
                        let names_breakpoint = |d: &str| d.to_lowercase().contains("breakpoint");
                        if reason == "panic"
                            && session.description.as_deref().is_some_and(names_breakpoint)
                        {
                            session.description = None;
                        }
                        session.paused_on = Some(reason.clone());
                        let top = top_frame(&session.frames, &self.root);
                        session.selected = top.unwrap_or(0);
                        session.ask_scopes();
                        if session.state == State::Stopped {
                            updates.push(Update::Stopped {
                                reason,
                                description: session.description.clone(),
                                frame: top.map(|i| session.frames[i].clone()),
                            });
                        }
                    }
                    Some(Pending::Scopes(frame, stop)) if stop == session.stops => {
                        let chosen = session.frames.get(session.selected).map(|f| f.id);
                        if chosen == Some(frame) {
                            let scopes = message["body"]["scopes"].as_array().cloned();
                            session.scopes = Some(
                                scopes
                                    .unwrap_or_default()
                                    .iter()
                                    .map(|s| Scope {
                                        name: s["name"].as_str().unwrap_or_default().to_string(),
                                        reference: s["variablesReference"].as_i64().unwrap_or(0),
                                        expensive: s["expensive"] == true,
                                    })
                                    .collect(),
                            );
                            updates.push(Update::Values);
                        }
                    }
                    Some(Pending::Variables(reference, which, stop)) if stop == session.stops => {
                        let list = message["body"]["variables"].as_array().cloned();
                        let list = list
                            .unwrap_or_default()
                            .iter()
                            .map(|v| Variable::of(v, "name", "value"))
                            .collect();
                        // gdb counts an array's elements but sends them all
                        // for a page: kept whole, its pages taken from it.
                        let list: Vec<Variable> = list;
                        match which {
                            Children::Indexed(_, count) if list.len() > count => {
                                session.variables.insert((reference, Children::All), list);
                            }
                            _ => {
                                session.variables.insert((reference, which), list);
                            }
                        }
                        updates.push(Update::Values);
                    }
                    Some(Pending::Evaluate(expression, _, stop)) if stop == session.stops => {
                        let value = match ok {
                            true => {
                                let mut v = Variable::of(&message["body"], "", "result");
                                v.name = expression.clone();
                                Ok(v)
                            }
                            false => Err(why.clone()),
                        };
                        session.evaluated.insert(expression, value);
                        updates.push(Update::Values);
                    }
                    Some(Pending::Hover(expression, stop)) if stop == session.stops => {
                        let value = match ok {
                            true => {
                                let mut v = Variable::of(&message["body"], "", "result");
                                v.name = expression.clone();
                                Ok(v)
                            }
                            false => Err(why.clone()),
                        };
                        updates.push(Update::Hovered { expression, value });
                    }
                    Some(Pending::Repl(expression)) => {
                        let value = match ok {
                            true => {
                                let mut v = Variable::of(&message["body"], "", "result");
                                v.name = expression.clone();
                                Ok(v)
                            }
                            false => Err(why.clone()),
                        };
                        updates.push(Update::Evaluated { expression, value });
                    }
                    Some(Pending::Completions(text)) if ok => {
                        let targets = message["body"]["targets"].as_array().cloned();
                        // Its columns start at 1, as ours.
                        let utf16_to_chars = |units: usize| {
                            let mut seen = 0;
                            text.chars()
                                .take_while(|c| {
                                    seen += c.len_utf16();
                                    seen <= units
                                })
                                .count()
                        };
                        let items = targets
                            .unwrap_or_default()
                            .iter()
                            .map(|t| Completion {
                                label: t["label"].as_str().unwrap_or_default().to_string(),
                                text: t["text"].as_str().map(String::from),
                                start: t["start"]
                                    .as_u64()
                                    .map(|s| utf16_to_chars((s as usize).saturating_sub(1))),
                                length: t["length"].as_u64().map(|l| l as usize),
                            })
                            .collect();
                        updates.push(Update::Completions { text, items });
                    }
                    Some(Pending::FunctionBreakpoints) => {
                        session.panic_ids = message["body"]["breakpoints"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|b| b["id"].as_i64())
                            .collect();
                    }
                    Some(Pending::ExceptionInfo(stop)) if ok && stop == session.stops => {
                        let body = &message["body"];
                        let description = ["description", "exceptionId"]
                            .iter()
                            .find_map(|k| body[k].as_str())
                            .filter(|d| !d.is_empty())
                            .map(String::from);
                        if description.is_some() {
                            session.description = description.clone();
                            updates.push(Update::Exception { description });
                        }
                    }
                    Some(Pending::ThreadStack(thread, stop)) if stop == session.stops => {
                        let frames = match ok {
                            true => Ok(parse_frames(&message["body"])),
                            false => Err(message["message"]
                                .as_str()
                                .unwrap_or("Its frames could not be read")
                                .to_string()),
                        };
                        session.stacks.insert(thread, frames);
                        updates.push(Update::Threads);
                    }
                    // Set: every value fetched again, as others may follow.
                    Some(Pending::SetValue(name)) => {
                        let result = match ok {
                            true => Ok(message["body"]["value"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string()),
                            false => Err(why.clone()),
                        };
                        if ok && session.state == State::Stopped {
                            session.forget_values();
                            session.ask_scopes();
                            updates.push(Update::Values);
                        }
                        updates.push(Update::ValueSet { name, result });
                    }
                    Some(Pending::Threads) if ok => {
                        let threads = message["body"]["threads"].as_array().cloned();
                        session.threads = threads
                            .unwrap_or_default()
                            .iter()
                            .filter_map(|t| {
                                Some(Thread {
                                    id: t["id"].as_i64()?,
                                    name: t["name"].as_str().unwrap_or_default().to_string(),
                                })
                            })
                            .collect();
                        updates.push(Update::Threads);
                    }
                    Some(Pending::Disconnect) => {
                        updates.extend(session.end());
                        drop_session = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if drop_session {
            self.session = None;
        }
        updates
    }
}

/// A port on localhost nothing listens on.
fn free_port() -> std::io::Result<u16> {
    Ok(std::net::TcpListener::bind(("127.0.0.1", 0))?
        .local_addr()?
        .port())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_setting_turns_off_changes_and_adds_adapters() {
        let names = |configs: &[AdapterConfig]| -> Vec<String> {
            configs.iter().map(|c| c.name.clone()).collect()
        };
        let builtin = names(&configs(&Map::new()));
        assert!(builtin.contains(&"lldb-dap".to_string()));
        assert_eq!(
            builtin.contains(&"gdb".to_string()),
            !cfg!(target_os = "macos")
        );
        let settings = json!({
            "lldb-dap": false,
            "CodeLLDB": {"command": "/opt/codelldb", os_key(): {"args": ["--port", "{port}", "-v"]}},
            "mine": {"command": "my-dap", "args": ["--dap"], "env": {"A": "1"}},
            "empty": {"args": []},
        });
        let configs = configs(settings.as_object().unwrap());
        assert!(!names(&configs).contains(&"lldb-dap".to_string()));
        let codelldb = configs.iter().find(|c| c.name == "CodeLLDB").unwrap();
        assert_eq!(codelldb.command, "/opt/codelldb");
        assert_eq!(codelldb.args, ["--port", "{port}", "-v"], "this platform's");
        assert!(codelldb.over_tcp());
        let mine = configs.last().unwrap();
        assert_eq!(
            (
                mine.name.as_str(),
                mine.args.as_slice(),
                mine.env.as_slice()
            ),
            (
                "mine",
                &["--dap".to_string()][..],
                &[("A".into(), "1".into())][..]
            )
        );
        assert!(!mine.over_tcp());
        assert!(
            !names(&configs).contains(&"empty".to_string()),
            "no command"
        );
    }

    #[test]
    fn adapters_are_found_on_the_path_then_where_they_install() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-locate-{}", std::process::id()));
        let (on_path, installed) = (dir.join("bin"), dir.join("llvm-18").join("bin"));
        std::fs::create_dir_all(&on_path).unwrap();
        std::fs::create_dir_all(&installed).unwrap();
        let name = if cfg!(windows) {
            "fake-dap.exe"
        } else {
            "fake-dap"
        };
        std::fs::write(installed.join(name), "").unwrap();
        let search = std::env::join_paths([&on_path]).unwrap();
        let extra = newest_first(&dir, "llvm-", "bin");
        assert_eq!(
            locate("fake-dap", Some(&search), &extra),
            Some(installed.join(name))
        );
        std::fs::write(on_path.join(name), "").unwrap();
        assert_eq!(
            locate("fake-dap", Some(&search), &extra),
            Some(on_path.join(name)),
            "the PATH first"
        );
        assert_eq!(locate("missing-dap", Some(&search), &extra), None);
        let full = on_path.join(name);
        assert_eq!(
            locate(&full.to_string_lossy(), None, &[]),
            Some(full.clone()),
            "a path as it is"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_folders_sort_newest_first() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-newest-{}", std::process::id()));
        for version in ["llvm-9", "llvm-18", "llvm-17", "other"] {
            std::fs::create_dir_all(dir.join(version)).unwrap();
        }
        let found: Vec<String> = newest_first(&dir, "llvm-", "bin")
            .iter()
            .map(|p| {
                p.parent()
                    .unwrap()
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(found, ["llvm-18", "llvm-17", "llvm-9"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The first adapter installed here answers: `cargo test -- --ignored
    /// installed_adapter`, on each platform.
    #[test]
    #[ignore = "needs a debug adapter installed"]
    fn installed_adapter_answers() {
        let all = found(&configs(&Map::new()));
        assert!(!all.is_empty(), "an adapter installed");
        for adapter in all {
            let (tx, rx) = std::sync::mpsc::channel();
            let mut config = configs(&Map::new());
            config.retain(|c| c.name == adapter.config.name);
            let mut dap = Dap::new(std::env::temp_dir(), tx, config);
            let name = dap.check().expect("an adapter installed");
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let event = rx.recv_timeout(left).expect("an answer in time");
                let AppEvent::Dap(generation, incoming) = event else {
                    continue;
                };
                if let Some(update) = dap.on_message(generation, incoming).pop() {
                    eprintln!("{name}: {update:?}");
                    assert!(matches!(update, Update::Checked { .. }), "{update:?}");
                    break;
                }
            }
        }
    }

    /// Each installed adapter debugs a Rust program: stops at a breakpoint,
    /// shows its locals (a String and a Vec as Rust has them: the
    /// formatters loaded), passes on its output, and runs it to its end.
    /// `cargo test -- --ignored installed_adapter --nocapture`, on each
    /// platform.
    #[test]
    #[ignore = "needs a debug adapter and rustc installed"]
    fn installed_adapter_debugs_a_rust_program() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-debug-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            "fn main() {\n    let x = 41;\n    let name = String::from(\"vcrust\");\n    \
             let list = vec![1, 2, 3];\n    println!(\"hello {} {} {:?}\", x + 1, name, list);\n}\n",
        )
        .unwrap();
        let program = dir.join(if cfg!(windows) { "hello.exe" } else { "hello" });
        let built = std::process::Command::new("rustc")
            .args(["-g", "-o"])
            .arg(&program)
            .arg(&source)
            .status()
            .unwrap();
        assert!(built.success());
        let source = std::fs::canonicalize(&source).unwrap();
        let adapters: Vec<String> = found(&configs(&Map::new()))
            .into_iter()
            .map(|f| f.config.name)
            .collect();
        assert!(!adapters.is_empty(), "an adapter installed");
        for adapter in adapters {
            debug_rust_program(&dir, &program, &source, &adapter);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn debug_rust_program(dir: &Path, program: &Path, source: &Path, adapter: &str) {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(dir.to_path_buf(), tx, configs(&Map::new()));
        let mut fields = Map::new();
        fields.insert("program".into(), Value::from(adapter_path(program)));
        fields.insert("cwd".into(), Value::from(adapter_path(dir)));
        // Its output here, to be read.
        fields.insert("console".into(), Value::from("internalConsole"));
        let plan = LaunchPlan {
            label: "hello".into(),
            adapter: Some(adapter.into()),
            request: "launch".into(),
            fields,
            rust: true,
            device: None,
        };
        let breakpoints = BTreeMap::from([(source.to_path_buf(), vec![Breakpoint::at(4)])]);
        let name = dap.start(plan, &breakpoints).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let mut output = String::new();
        let mut stopped = None;
        let mut locals: Option<Vec<(String, String)>> = None;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let event = rx.recv_timeout(left).expect("the end in time");
            let AppEvent::Dap(generation, incoming) = event else {
                continue;
            };
            for update in dap.on_message(generation, incoming) {
                if std::env::var_os("DAP_TRACE").is_some() {
                    eprintln!("{name}: {update:?}");
                }
                match update {
                    Update::Output { text, .. } => output.push_str(&text),
                    // `println!` may be more than one place on its line.
                    Update::Stopped { .. } if locals.is_some() => {
                        assert!(dap.resume());
                    }
                    Update::Stopped { frame, .. } => stopped = frame.map(|f| (f.path, f.line)),
                    Update::Failed { why, .. } => panic!("{name}: {why}"),
                    Update::Ended { exit_code, .. } => {
                        eprintln!("{name}: stopped at {stopped:?}, exited with {exit_code:?}");
                        eprintln!("{name}: locals {locals:?}");
                        assert_eq!(stopped, Some((Some(source.to_path_buf()), 4)), "{name}");
                        assert!(
                            output.contains("hello 42 vcrust [1, 2, 3]"),
                            "{name}: {output}"
                        );
                        let locals = locals.expect("the locals");
                        let value =
                            |n: &str| locals.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
                        assert_eq!(value("x").as_deref(), Some("41"), "{name}");
                        assert!(
                            value("name").is_some_and(|v| v.contains("vcrust")),
                            "{name}: a String as Rust has it: {locals:?}"
                        );
                        return;
                    }
                    _ => {}
                }
            }
            // Stopped: the first scope's variables, then on.
            if locals.is_none()
                && let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive))
            {
                let reference = scope.reference;
                match dap.variables(reference) {
                    Some(vars) => {
                        locals = Some(
                            vars.iter()
                                .map(|v| (v.name.clone(), v.value.clone()))
                                .collect(),
                        );
                        assert!(dap.resume());
                    }
                    None => dap.want_variables(reference),
                }
            }
        }
    }

    /// Each installed adapter stops a Rust program on its panic, at the
    /// line that panicked: by its own panic filter, or `rust_panic`.
    /// `cargo test -- --ignored installed_adapter --nocapture`.
    #[test]
    #[ignore = "needs a debug adapter and rustc installed"]
    fn installed_adapter_stops_on_a_panic() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-panic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            "fn main() {\n    let x = 41;\n    if x > 40 {\n        panic!(\"boom {x}\");\n    }\n}\n",
        )
        .unwrap();
        let program = dir.join(if cfg!(windows) { "boom.exe" } else { "boom" });
        let built = std::process::Command::new("rustc")
            .args(["-g", "-o"])
            .arg(&program)
            .arg(&source)
            .status()
            .unwrap();
        assert!(built.success());
        let source = std::fs::canonicalize(&source).unwrap();
        for adapter in found(&configs(&Map::new())) {
            let adapter = adapter.config.name;
            let (tx, rx) = std::sync::mpsc::channel();
            let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
            let mut fields = Map::new();
            fields.insert("program".into(), Value::from(adapter_path(&program)));
            fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
            fields.insert("console".into(), Value::from("internalConsole"));
            let plan = LaunchPlan {
                label: "boom".into(),
                adapter: Some(adapter.clone()),
                request: "launch".into(),
                fields,
                rust: true,
                device: None,
            };
            let name = dap.start(plan, &BTreeMap::new()).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let mut stop = None;
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let event = rx.recv_timeout(left).expect("the end in time");
                let AppEvent::Dap(generation, incoming) = event else {
                    continue;
                };
                let mut done = false;
                for update in dap.on_message(generation, incoming) {
                    if std::env::var_os("DAP_TRACE").is_some() {
                        eprintln!("{name}: {update:?}");
                    }
                    match update {
                        Update::Stopped {
                            reason,
                            description,
                            frame,
                        } => {
                            eprintln!(
                                "{name}: {reason} {description:?} {:?} entries {:?}",
                                frame.as_ref().map(|f| (&f.name, f.line)),
                                dap.exception_entries()
                            );
                            if stop.is_none() {
                                stop = Some((reason, frame.and_then(|f| f.path.zip(Some(f.line)))));
                            }
                            dap.stop();
                        }
                        Update::Failed { why, .. } => panic!("{name}: {why}"),
                        Update::Ended { .. } => done = true,
                        _ => {}
                    }
                }
                if done {
                    break;
                }
            }
            let (reason, place) = stop.unwrap_or_else(|| panic!("{name}: no stop"));
            assert!(
                matches!(reason.as_str(), "panic" | "exception"),
                "{name}: {reason}"
            );
            assert_eq!(place, Some((source.clone(), 3)), "{name}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each installed adapter lists another thread's frames, opened, and
    /// chosen, that thread's are the ones shown.
    /// `cargo test -- --ignored installed_adapter --nocapture`.
    #[test]
    #[ignore = "needs a debug adapter and rustc installed"]
    fn installed_adapter_lists_another_threads_frames() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-threads-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            "fn main() {\n    let worker = std::thread::Builder::new().name(\"worker\".into())\n        \
             .spawn(|| std::thread::sleep(std::time::Duration::from_secs(30))).unwrap();\n    \
             std::thread::sleep(std::time::Duration::from_millis(300));\n    let x = 1;\n    \
             drop(worker);\n    println!(\"{x}\");\n}\n",
        )
        .unwrap();
        let program = dir.join(if cfg!(windows) {
            "threads.exe"
        } else {
            "threads"
        });
        let built = std::process::Command::new("rustc")
            .args(["-g", "-o"])
            .arg(&program)
            .arg(&source)
            .status()
            .unwrap();
        assert!(built.success());
        let source = std::fs::canonicalize(&source).unwrap();
        for adapter in found(&configs(&Map::new())) {
            let adapter = adapter.config.name;
            let (tx, rx) = std::sync::mpsc::channel();
            let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
            let mut fields = Map::new();
            fields.insert("program".into(), Value::from(adapter_path(&program)));
            fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
            fields.insert("console".into(), Value::from("internalConsole"));
            let plan = LaunchPlan {
                label: "threads".into(),
                adapter: Some(adapter.clone()),
                request: "launch".into(),
                fields,
                rust: true,
                device: None,
            };
            let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(5)])]);
            let name = dap.start(plan, &breakpoints).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let mut other = None;
            let mut chosen = false;
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let event = rx.recv_timeout(left).expect("an answer in time");
                let AppEvent::Dap(generation, incoming) = event else {
                    continue;
                };
                for update in dap.on_message(generation, incoming) {
                    if std::env::var_os("DAP_TRACE").is_some() {
                        eprintln!("{name}: {update:?} {:?}", dap.threads());
                    }
                    if let Update::Failed { why, .. } = update {
                        panic!("{name}: {why}");
                    }
                }
                let (threads, focused, _) = dap.threads();
                if other.is_none()
                    && dap.state() == Some(State::Stopped)
                    && let Some(t) = threads.iter().find(|t| Some(t.id) != focused)
                {
                    other = Some(t.id);
                    dap.toggle_thread(t.id, true);
                }
                let Some(id) = other else { continue };
                match dap.thread_frames(id) {
                    Some(Ok(frames)) if !chosen => {
                        let names: Vec<&str> = frames.iter().map(|f| f.name.as_str()).collect();
                        eprintln!("{name}: thread {id}: {names:?}");
                        assert!(!frames.is_empty(), "{name}");
                        assert!(dap.choose_thread_frame(id, 0), "{name}");
                        chosen = true;
                    }
                    Some(Err(why)) => panic!("{name}: {why}"),
                    _ => {}
                }
                if chosen {
                    match dap.scopes() {
                        Some(scopes) => {
                            let (_, focused, _) = dap.threads();
                            eprintln!("{name}: chosen {focused:?}, {} scopes", scopes.len());
                            assert_eq!(focused, Some(id), "{name}");
                            dap.stop();
                            break;
                        }
                        None => continue,
                    }
                }
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each installed adapter pages a long Vec: elements 100 to 199 asked
    /// for, those come; one that does not count them sends them all.
    /// `cargo test -- --ignored installed_adapter --nocapture`.
    #[test]
    #[ignore = "needs a debug adapter and rustc installed"]
    fn installed_adapter_pages_a_long_vec() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            "fn main() {\n    let list: Vec<u32> = (0..2500).map(|i| i * 2).collect();\n    \
             println!(\"{}\", list.len());\n}\n",
        )
        .unwrap();
        let program = dir.join(if cfg!(windows) { "pages.exe" } else { "pages" });
        let built = std::process::Command::new("rustc")
            .args(["-g", "-o"])
            .arg(&program)
            .arg(&source)
            .status()
            .unwrap();
        assert!(built.success());
        let source = std::fs::canonicalize(&source).unwrap();
        for adapter in found(&configs(&Map::new())) {
            let adapter = adapter.config.name;
            let (tx, rx) = std::sync::mpsc::channel();
            let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
            let mut fields = Map::new();
            fields.insert("program".into(), Value::from(adapter_path(&program)));
            fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
            fields.insert("console".into(), Value::from("internalConsole"));
            let plan = LaunchPlan {
                label: "pages".into(),
                adapter: Some(adapter.clone()),
                request: "launch".into(),
                fields,
                rust: true,
                device: None,
            };
            let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(2)])]);
            let name = dap.start(plan, &breakpoints).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let AppEvent::Dap(generation, incoming) =
                    rx.recv_timeout(left).expect("an answer in time")
                else {
                    continue;
                };
                for update in dap.on_message(generation, incoming) {
                    if let Update::Failed { why, .. } = update {
                        panic!("{name}: {why}");
                    }
                }
                let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive)) else {
                    continue;
                };
                let reference = scope.reference;
                let Some(vars) = dap.variables(reference) else {
                    dap.want_variables(reference);
                    continue;
                };
                let list = vars
                    .iter()
                    .find(|v| v.name == "list")
                    .expect("list")
                    .clone();
                let which = match list.indexed {
                    0 => Children::All,
                    _ => Children::Indexed(100, 100),
                };
                let Some(children) = dap.children(list.reference, which) else {
                    dap.want_children(list.reference, which);
                    continue;
                };
                let names: Vec<(&str, &str)> = children
                    .iter()
                    .map(|v| (v.name.as_str(), v.value.as_str()))
                    .collect();
                eprintln!(
                    "{name}: indexed {} -> {} children, from {:?} to {:?}",
                    list.indexed,
                    names.len(),
                    names.first(),
                    names.last()
                );
                match which {
                    Children::Indexed(..) => {
                        assert_eq!(names.len(), 100, "{name}");
                        assert_eq!(names[0], ("[100]", "200"), "{name}");
                        assert_eq!(names[99], ("[199]", "398"), "{name}");
                    }
                    _ => assert!(names.len() >= 2500, "{name}"),
                }
                dap.stop();
                break;
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each installed adapter sets a local's value, read back after; gdb
    /// a watch expression's too.
    /// `cargo test -- --ignored installed_adapter --nocapture`.
    #[test]
    #[ignore = "needs a debug adapter and rustc installed"]
    fn installed_adapter_sets_a_value() {
        let dir = std::env::temp_dir().join(format!("vcrust-dap-set-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("main.rs");
        std::fs::write(
            &source,
            "fn main() {\n    let mut x = 41;\n    x += 0;\n    println!(\"x is {x}\");\n}\n",
        )
        .unwrap();
        let program = dir.join(if cfg!(windows) { "set.exe" } else { "set" });
        let built = std::process::Command::new("rustc")
            .args(["-g", "--edition", "2021", "-o"])
            .arg(&program)
            .arg(&source)
            .status()
            .unwrap();
        assert!(built.success());
        let source = std::fs::canonicalize(&source).unwrap();
        for adapter in found(&configs(&Map::new())) {
            let adapter = adapter.config.name;
            let (tx, rx) = std::sync::mpsc::channel();
            let mut dap = Dap::new(dir.clone(), tx, configs(&Map::new()));
            let mut fields = Map::new();
            fields.insert("program".into(), Value::from(adapter_path(&program)));
            fields.insert("cwd".into(), Value::from(adapter_path(&dir)));
            fields.insert("console".into(), Value::from("internalConsole"));
            let plan = LaunchPlan {
                label: "set".into(),
                adapter: Some(adapter.clone()),
                request: "launch".into(),
                fields,
                rust: true,
                device: None,
            };
            let breakpoints = BTreeMap::from([(source.clone(), vec![Breakpoint::at(2)])]);
            let name = dap.start(plan, &breakpoints).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            let (mut sent, mut output, mut set) = (false, String::new(), None);
            loop {
                let left = deadline.saturating_duration_since(std::time::Instant::now());
                let AppEvent::Dap(generation, incoming) =
                    rx.recv_timeout(left).expect("an answer in time")
                else {
                    continue;
                };
                let mut ended = false;
                for update in dap.on_message(generation, incoming) {
                    match update {
                        Update::Failed { why, .. } => panic!("{name}: {why}"),
                        Update::ValueSet { result, .. } => {
                            set = Some(result.clone());
                            result.unwrap_or_else(|why| panic!("{name}: {why}"));
                        }
                        Update::Output { text, .. } => output.push_str(&text),
                        Update::Ended { .. } => ended = true,
                        _ => {}
                    }
                }
                if ended {
                    break;
                }
                let Some(scope) = dap.scopes().and_then(|s| s.iter().find(|s| !s.expensive)) else {
                    continue;
                };
                let reference = scope.reference;
                let Some(vars) = dap.variables(reference) else {
                    dap.want_variables(reference);
                    continue;
                };
                let x = vars.iter().find(|v| v.name == "x").map(|v| v.value.clone());
                if !sent {
                    let target = SetTarget::Variable {
                        parent: reference,
                        name: "x".into(),
                    };
                    dap.set_value(target, "99").unwrap();
                    sent = true;
                } else if set.is_some() && x.is_some() {
                    eprintln!("{name}: x read back as {x:?}");
                    assert_eq!(x.as_deref(), Some("99"), "{name}");
                    let watch = SetTarget::Watch("x".into());
                    match dap.can_set(&watch) {
                        Ok(()) if set != Some(Ok("7".into())) => {
                            dap.set_value(watch, "7").unwrap();
                            set = None;
                            continue;
                        }
                        Ok(()) => {}
                        Err(why) => eprintln!("{name}: {why}"),
                    }
                    assert!(dap.resume());
                }
            }
            eprintln!("{name}: {}", output.trim());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn capabilities_name_the_breakpoints_taken() {
        let all = Capabilities::of(&json!({
            "supportsConditionalBreakpoints": true,
            "supportsHitConditionalBreakpoints": true,
            "supportsLogPoints": true,
        }));
        assert_eq!(all.breakpoints(), "conditions, hit counts, logpoints");
        assert_eq!(
            Capabilities::of(&json!({})).breakpoints(),
            "plain breakpoints only"
        );
    }
}
