//! Debug adapters: the built-in ones, `vcrust.debugAdapters`, and where
//! each is installed.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use serde_json::{Map, Value};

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
    pub(super) fn over_tcp(&self) -> bool {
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
pub(super) fn os_key() -> &'static str {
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
pub(super) fn locate(
    command: &str,
    search: Option<&OsString>,
    extra: &[PathBuf],
) -> Option<PathBuf> {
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
pub(super) fn newest_first(parent: impl AsRef<Path>, prefix: &str, child: &str) -> Vec<PathBuf> {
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
