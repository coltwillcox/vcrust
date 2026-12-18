//! Debug adapters, spoken to in the Debug Adapter Protocol as VS Code does:
//! JSON messages over the adapter's stdio (gdb, lldb-dap) or a TCP port it
//! listens on (CodeLLDB). Found by platform: gdb first on Linux, lldb-dap on
//! macOS (Xcode's or Homebrew's) and Windows (the LLVM installer's), with
//! CodeLLDB from a VS Code extensions folder after; `vcrust.debugAdapters`
//! turns them off, changes them, or adds others. For now a session checks an
//! adapter: it starts, answers `initialize` with what it supports, and is let
//! go.

use std::{
    collections::HashMap,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use serde_json::{Map, Value, json};

use crate::{
    events::AppEvent,
    rpc::{self, Incoming, Transport},
};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pending {
    Initialize,
    Disconnect,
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
}

/// What came of a message, for the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The adapter answered `initialize`.
    Checked {
        name: String,
        path: PathBuf,
        banner: Option<String>,
        capabilities: Capabilities,
    },
    /// It failed or exited first.
    Failed { name: String, why: String },
}

/// The debug adapters and the session, if any.
pub struct Dap {
    root: PathBuf,
    tx: Sender<AppEvent>,
    configs: Vec<AdapterConfig>,
    generation: u64,
    session: Option<Session>,
}

impl Dap {
    pub fn new(root: PathBuf, tx: Sender<AppEvent>, configs: Vec<AdapterConfig>) -> Self {
        Self {
            root,
            tx,
            configs,
            generation: 0,
            session: None,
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
        let Some(found) = self.found().into_iter().next() else {
            return Err(format!("No debug adapter found: {}", install_hint()));
        };
        self.stop();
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
                "supportsRunInTerminalRequest": false,
            }),
            Pending::Initialize,
        );
        self.session = Some(session);
        Ok(name)
    }

    /// Ends the session, if any.
    pub fn stop(&mut self) {
        self.session = None;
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
                self.session = None;
                if answered {
                    return Vec::new();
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
        match message["type"].as_str() {
            Some("event") if message["event"] == "output" && session.banner.is_none() => {
                let body = &message["body"];
                if body["category"] != "stderr" {
                    session.banner = body["output"]
                        .as_str()
                        .and_then(|text| text.lines().map(str::trim).find(|l| !l.is_empty()))
                        .map(String::from);
                }
            }
            Some("request") => session.decline(&message),
            Some("response") => {
                let pending = message["request_seq"]
                    .as_i64()
                    .and_then(|seq| session.pending.remove(&seq));
                let ok = message["success"] == true;
                match pending {
                    Some(Pending::Initialize) => {
                        session.answered = true;
                        let name = session.found.config.name.clone();
                        updates.push(match ok {
                            true => Update::Checked {
                                name,
                                path: session.found.path.clone(),
                                banner: session.banner.clone(),
                                capabilities: Capabilities::of(&message["body"]),
                            },
                            false => Update::Failed {
                                why: format!(
                                    "{name} refused to start: {}",
                                    message["message"].as_str().unwrap_or("no reason given")
                                ),
                                name,
                            },
                        });
                        // A check: let it go.
                        session.request(
                            "disconnect",
                            json!({"terminateDebuggee": true}),
                            Pending::Disconnect,
                        );
                    }
                    Some(Pending::Disconnect) => self.session = None,
                    None => {}
                }
            }
            _ => {}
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
        let (tx, rx) = std::sync::mpsc::channel();
        let mut dap = Dap::new(std::env::temp_dir(), tx, configs(&Map::new()));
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
                return;
            }
        }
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
