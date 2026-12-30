//! Launch configurations: `.vscode/launch.json`'s (comments and trailing
//! commas allowed, `${variables}` filled in, `linux` / `osx` / `windows`
//! objects over the rest), or a Cargo binary or test, built first. Each
//! becomes a [`super::LaunchPlan`]: the adapter's `launch` (or `attach`)
//! arguments.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

/// A configuration from launch.json.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub name: String,
    /// Its `type`, which picks the adapter.
    pub kind: String,
    /// `launch` or `attach`.
    pub request: String,
    /// The rest, filled in, to pass on.
    pub fields: Map<String, Value>,
    /// CodeLLDB's `cargo`: build first, debug what is built.
    pub cargo: Option<CargoBuild>,
    /// Why it can't be launched: a variable not supported, or with nothing
    /// to fill it from. The others still can.
    pub error: Option<String>,
}

/// A Cargo build whose executable is debugged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CargoBuild {
    /// After `cargo`, as `build --bin x` or `test --no-run --lib`.
    pub args: Vec<String>,
    pub filter: Filter,
}

/// Which built executable: by target name, kind (`bin`, `test`...), or a
/// test harness.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub name: Option<String>,
    pub kind: Option<String>,
    pub test: Option<bool>,
}

/// What variables are filled in from.
pub struct Context<'a> {
    pub root: &'a Path,
    /// The active file and its cursor's line (0-based).
    pub file: Option<&'a Path>,
    pub line: Option<usize>,
}

/// launch.json's configurations: none if there is no file.
pub fn read_launch_json(context: &Context) -> Result<Vec<Config>, String> {
    let path = context.root.join(".vscode").join("launch.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(Vec::new());
    };
    parse_launch_json(&text, context)
}

pub fn parse_launch_json(text: &str, context: &Context) -> Result<Vec<Config>, String> {
    let json: Value = serde_json::from_str(&crate::settings::strip_jsonc(text))
        .map_err(|err| format!("launch.json: {err}"))?;
    let Some(list) = json["configurations"].as_array() else {
        return Ok(Vec::new());
    };
    Ok(list
        .iter()
        .filter_map(Value::as_object)
        .map(|config| configuration(config, context))
        .collect())
}

/// One configuration: this platform's fields over the rest, filled in.
fn configuration(config: &Map<String, Value>, context: &Context) -> Config {
    let mut fields = config.clone();
    if let Some(own) = config.get(super::os_key()).and_then(Value::as_object) {
        for (key, value) in own {
            fields.insert(key.clone(), value.clone());
        }
    }
    for key in ["linux", "osx", "windows", "preLaunchTask", "postDebugTask"] {
        fields.remove(key);
    }
    let name = text_field(&mut fields, "name").unwrap_or_else(|| "Unnamed".into());
    let mut value = Value::Object(fields);
    let error = substitute(&mut value, context)
        .err()
        .map(|why| format!("{name}: {why}"));
    let Value::Object(mut fields) = value else {
        unreachable!("an object stays one");
    };
    let kind = text_field(&mut fields, "type").unwrap_or_default();
    let request = text_field(&mut fields, "request").unwrap_or_else(|| "launch".into());
    let cargo = fields.remove("cargo").map(|cargo| cargo_build(&cargo));
    Config {
        name,
        kind,
        request,
        fields,
        cargo,
        error,
    }
}

fn text_field(fields: &mut Map<String, Value>, key: &str) -> Option<String> {
    match fields.remove(key)? {
        Value::String(text) => Some(text),
        _ => None,
    }
}

/// CodeLLDB's `cargo`: `{"args": [...], "filter": {"name", "kind"}}`.
fn cargo_build(cargo: &Value) -> CargoBuild {
    let args = cargo["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(String::from))
        .collect();
    let filter = &cargo["filter"];
    CargoBuild {
        args,
        filter: Filter {
            name: filter["name"].as_str().map(String::from),
            kind: filter["kind"].as_str().map(String::from),
            test: None,
        },
    }
}

/// Fills `${variables}` in every string of `value`.
fn substitute(value: &mut Value, context: &Context) -> Result<(), String> {
    match value {
        Value::String(text) => *text = substitute_text(text, context)?,
        Value::Array(items) => {
            for item in items {
                substitute(item, context)?;
            }
        }
        Value::Object(fields) => {
            for item in fields.values_mut() {
                substitute(item, context)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// `${workspaceFolder}`, `${file}`, `${env:HOME}`... in `text`, as VS Code's.
pub fn substitute_text(text: &str, context: &Context) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let Some(len) = rest[start..].find('}') else {
            out.push_str(&rest[start..]);
            return Ok(out);
        };
        let name = &rest[start + 2..start + len];
        out.push_str(&variable(name, context)?);
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

fn variable(name: &str, context: &Context) -> Result<String, String> {
    let shown = |path: &Path| crate::dap::adapter_path(path);
    let root = context.root;
    let file = || {
        context
            .file
            .ok_or_else(|| format!("${{{name}}} needs an open file"))
    };
    let relative = |path: &Path| path.strip_prefix(root).unwrap_or(path).to_path_buf();
    Ok(match name {
        "workspaceFolder" | "workspaceRoot" => shown(root),
        "workspaceFolderBasename" => basename(root),
        "file" => shown(file()?),
        "fileBasename" => basename(file()?),
        "fileBasenameNoExtension" => file()?
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        "fileExtname" => file()?
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default(),
        "fileDirname" => shown(file()?.parent().unwrap_or(root)),
        "fileWorkspaceFolder" => shown(root),
        "relativeFile" => shown(&relative(file()?)),
        "relativeFileDirname" => shown(&relative(file()?.parent().unwrap_or(root))),
        "lineNumber" => (context.line.unwrap_or(0) + 1).to_string(),
        "cwd" => shown(root),
        "userHome" => crate::paths::home().map_or_else(String::new, |home| shown(&home)),
        "pathSeparator" | "/" => std::path::MAIN_SEPARATOR.to_string(),
        _ => match name.strip_prefix("env:") {
            Some(var) => std::env::var(var).unwrap_or_default(),
            None => return Err(format!("${{{name}}} is not supported")),
        },
    })
}

fn basename(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The adapter a configuration's `type` asks for, by its name here.
pub fn adapter_for(kind: &str) -> Option<&'static str> {
    match kind {
        "gdb" | "cppdbg" => Some("gdb"),
        "lldb" | "codelldb" => Some("CodeLLDB"),
        "lldb-dap" | "lldb-vscode" => Some("lldb-dap"),
        _ => None,
    }
}

/// An executable Cargo built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    /// Its target's name and kinds (`bin`, `lib`, `test`...).
    pub name: String,
    pub kinds: Vec<String>,
    /// A test harness.
    pub test: bool,
    pub executable: PathBuf,
}

impl Artifact {
    /// `name (bin)`, or `name (test)` for a harness.
    pub fn label(&self) -> String {
        let kind = match self.test {
            true => "test".to_string(),
            false => self.kinds.join(", "),
        };
        format!("{} ({kind})", self.name)
    }

    fn matches(&self, filter: &Filter) -> bool {
        filter.name.as_ref().is_none_or(|name| *name == self.name)
            && filter
                .kind
                .as_ref()
                .is_none_or(|kind| self.kinds.contains(kind))
            && filter.test.is_none_or(|test| test == self.test)
    }
}

/// `cargo --message-format=json` output: the executables built, and the
/// errors.
pub fn parse_cargo_messages(text: &str) -> (Vec<Artifact>, Vec<String>) {
    let mut artifacts = Vec::new();
    let mut errors = Vec::new();
    for line in text.lines() {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        match message["reason"].as_str() {
            Some("compiler-artifact") => {
                let Some(executable) = message["executable"].as_str() else {
                    continue;
                };
                let target = &message["target"];
                artifacts.push(Artifact {
                    name: target["name"].as_str().unwrap_or_default().to_string(),
                    kinds: target["kind"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|k| k.as_str().map(String::from))
                        .collect(),
                    test: message["profile"]["test"] == true,
                    executable: PathBuf::from(executable),
                });
            }
            Some("compiler-message") if message["message"]["level"] == "error" => {
                let text = message["message"]["message"].as_str().unwrap_or_default();
                errors.push(text.to_string());
            }
            _ => {}
        }
    }
    (artifacts, errors)
}

/// The executables `filter` takes.
pub fn filtered(artifacts: Vec<Artifact>, filter: &Filter) -> Vec<Artifact> {
    artifacts
        .into_iter()
        .filter(|a| a.matches(filter))
        .collect()
}

/// Cargo arguments that build what `args` would run, with JSON messages:
/// `run` builds, `test` and `bench` build without running.
pub fn build_args(args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut verb = None;
    for arg in args {
        if verb.is_none() && !arg.starts_with('-') && !arg.starts_with('+') {
            verb = Some(arg.as_str());
            out.push(match arg.as_str() {
                "run" => "build".into(),
                other => other.into(),
            });
            continue;
        }
        out.push(arg.clone());
    }
    if verb.is_none() {
        out.insert(0, "build".into());
    }
    if matches!(verb, Some("test" | "bench")) && !out.iter().any(|a| a == "--no-run") {
        let at = out.iter().position(|a| a == "--").unwrap_or(out.len());
        out.insert(at, "--no-run".into());
    }
    if !out.iter().any(|a| a.starts_with("--message-format")) {
        let at = out.iter().position(|a| a == "--").unwrap_or(out.len());
        out.insert(at, "--message-format=json".into());
    }
    out
}

/// What `cargo args` builds to debug, by the arguments: tests for `test`,
/// the binary for `--bin`, the example for `--example`.
pub fn filter_for(args: &[String]) -> Filter {
    let mut filter = Filter::default();
    // Past a toolchain (`+nightly`).
    let verb = args.iter().find(|a| !a.starts_with(['-', '+']));
    if matches!(verb.map(String::as_str), Some("test" | "bench")) {
        filter.test = Some(true);
    }
    let mut words = args.iter();
    while let Some(arg) = words.next() {
        // The rest is the program's.
        if arg == "--" {
            break;
        }
        let (flag, name) = match arg.split_once('=') {
            Some((flag, name)) => (flag, Some(name.to_string())),
            None => (arg.as_str(), None),
        };
        if let "--bin" | "--example" = flag {
            filter.name = name.or_else(|| words.next().cloned());
            filter.kind = Some(flag[2..].into());
        }
    }
    if filter.test.is_none() && filter.kind.is_none() {
        filter.kind = Some("bin".into());
    }
    filter
}

/// rust-analyzer's runnable (a lens's `rust-analyzer.debugSingle`): the
/// build, and the arguments and folder to run what it builds with.
pub fn runnable_build(runnable: &Value) -> Option<(CargoBuild, Vec<String>, PathBuf)> {
    let args = &runnable["args"];
    if runnable["kind"] != "cargo" {
        return None;
    }
    let texts = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    };
    let mut cargo_args = texts(&args["cargoArgs"]);
    cargo_args.extend(texts(&args["cargoExtraArgs"]));
    let cwd = args["cwd"]
        .as_str()
        .or(args["workspaceRoot"].as_str())
        .map(PathBuf::from)?;
    let filter = filter_for(&cargo_args);
    Some((
        CargoBuild {
            args: build_args(&cargo_args),
            filter,
        },
        texts(&args["executableArgs"]),
        cwd,
    ))
}

/// The launch arguments for `adapter` from launch.json-like `fields`
/// (`program`, `args`, `cwd`, `env`...): lldb-dap takes `env` as
/// `NAME=value` strings, and, debugging Rust, the toolchain's pretty
/// printers; CodeLLDB is told the language.
pub fn launch_arguments(adapter: &str, fields: &Map<String, Value>, rust: bool) -> Value {
    let mut fields = fields.clone();
    // VS Code's `console`: the program in a terminal unless `internalConsole`.
    let terminal = wants_terminal(&fields);
    match adapter {
        "lldb-dap" => {
            fields
                .entry("runInTerminal")
                .or_insert_with(|| terminal.into());
            if let Some(Value::Object(env)) = fields.get("env") {
                let list: Vec<Value> = env
                    .iter()
                    .filter_map(|(k, v)| match v {
                        Value::Null => None,
                        Value::String(text) => Some(format!("{k}={text}")),
                        // A number or a bool, as typed.
                        other => Some(format!("{k}={other}")),
                    })
                    .map(Value::from)
                    .collect();
                fields.insert("env".into(), Value::Array(list));
            }
            if rust
                && !fields.contains_key("initCommands")
                && let Some(commands) = rust_lldb_commands()
            {
                fields.insert("initCommands".into(), json!(commands));
            }
        }
        "CodeLLDB" => {
            fields.entry("terminal").or_insert_with(|| match terminal {
                true => "integrated".into(),
                false => "console".into(),
            });
            if rust {
                fields
                    .entry("sourceLanguages")
                    .or_insert_with(|| json!(["rust"]));
            }
        }
        _ => {}
    }
    Value::Object(fields)
}

/// Whether the program is to have a terminal (its input, and its output
/// there): unless launch.json's `console` is `internalConsole`.
pub fn wants_terminal(fields: &Map<String, Value>) -> bool {
    fields.get("console").and_then(Value::as_str) != Some("internalConsole")
}

/// What rust-lldb runs first: the toolchain's formatters for Rust types.
fn rust_lldb_commands() -> Option<Vec<String>> {
    let etc = rust_etc()?;
    let (lookup, commands) = (etc.join("lldb_lookup.py"), etc.join("lldb_commands"));
    if !lookup.is_file() {
        return None;
    }
    // The module adds the formatters itself; older toolchains' list them in
    // `lldb_commands`.
    let mut list = vec![format!("command script import \"{}\"", lookup.display())];
    if commands.is_file() {
        list.push(format!("command source -s 0 \"{}\"", commands.display()));
    }
    Some(list)
}

/// What rust-gdb gives gdb, as commands: the toolchain's folder of pretty
/// printers, which a Rust program's debug info names, trusted and searched.
pub fn rust_gdb_commands() -> Option<Vec<String>> {
    let etc = rust_etc()?;
    etc.join("gdb_load_rust_pretty_printers.py")
        .is_file()
        .then(|| {
            vec![
                format!("add-auto-load-safe-path {}", etc.display()),
                format!("directory {}", etc.display()),
            ]
        })
}

/// The toolchain's `lib/rustlib/etc`: its debugger scripts.
fn rust_etc() -> Option<PathBuf> {
    let out = std::process::Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .ok()?;
    let sysroot = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    Some(sysroot.join("lib").join("rustlib").join("etc"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(root: &Path) -> Context<'_> {
        Context {
            root,
            file: None,
            line: None,
        }
    }

    #[test]
    fn launch_json_configurations_are_filled_in() {
        let root = Path::new("/work/app");
        let file = root.join("src").join("main.rs");
        let text = format!(
            r#"// comments are fine
            {{
                "version": "0.2.0",
                "configurations": [
                    {{
                        "name": "Debug it",
                        "type": "lldb",
                        "request": "launch",
                        "program": "${{workspaceFolder}}/target/debug/app",
                        "args": ["${{relativeFile}}", "${{fileBasenameNoExtension}}", "${{lineNumber}}"],
                        "cwd": "${{fileDirname}}",
                        "{os}": {{"args": ["mine"]}},
                        "preLaunchTask": "build",
                    }},
                    {{"name": "Cargo", "type": "lldb", "cargo": {{"args": ["build", "--bin=app"], "filter": {{"kind": "bin"}}}}}},
                ],
            }}"#,
            os = crate::dap::os_key()
        );
        let configs = parse_launch_json(
            &text,
            &Context {
                root,
                file: Some(&file),
                line: Some(4),
            },
        )
        .unwrap();
        let first = &configs[0];
        assert_eq!(
            (first.name.as_str(), first.kind.as_str()),
            ("Debug it", "lldb")
        );
        assert_eq!(first.request, "launch");
        let program = first.fields["program"].as_str().unwrap();
        assert!(program.ends_with("target/debug/app") && program.starts_with("/work"));
        assert_eq!(first.fields["args"], json!(["mine"]), "this platform's");
        assert!(first.fields["cwd"].as_str().unwrap().ends_with("src"));
        assert!(!first.fields.contains_key("preLaunchTask"));
        let cargo = configs[1].cargo.clone().unwrap();
        assert_eq!(cargo.args, ["build", "--bin=app"]);
        assert_eq!(cargo.filter.kind.as_deref(), Some("bin"));

        let args = substitute_text(
            "${relativeFile} ${fileBasenameNoExtension} ${lineNumber}",
            &Context {
                root,
                file: Some(&file),
                line: Some(4),
            },
        )
        .unwrap();
        assert_eq!(
            args,
            format!("src{}main.rs main 5", std::path::MAIN_SEPARATOR)
        );
        let unknown = substitute_text("${command:pickProcess}", &context(root));
        assert_eq!(
            unknown,
            Err("${command:pickProcess} is not supported".into())
        );
        assert!(
            substitute_text("${file}", &context(root))
                .unwrap_err()
                .contains("open file")
        );
        assert_eq!(
            read_launch_json(&context(Path::new("/nowhere"))),
            Ok(Vec::new())
        );
    }

    #[test]
    fn a_configuration_that_cannot_be_filled_in_leaves_the_others() {
        let text = r#"{"configurations": [
            {"name": "Attach", "type": "gdb", "request": "attach",
             "processId": "${command:pickProcess}"},
            {"name": "Run", "type": "gdb", "program": "${workspaceFolder}/app"}]}"#;
        let configs = parse_launch_json(text, &context(Path::new("/work"))).unwrap();
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[0].name, "Attach");
        assert_eq!(configs[0].request, "attach");
        assert_eq!(
            configs[0].error.as_deref(),
            Some("Attach: ${command:pickProcess} is not supported")
        );
        assert_eq!(configs[1].error, None);
    }

    #[test]
    fn cargo_builds_what_would_run_and_says_what_it_built() {
        let words = |text: &str| text.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(
            build_args(&words("run --package app --bin app")),
            words("build --package app --bin app --message-format=json")
        );
        assert_eq!(
            build_args(&words("test --package app --lib -- tests::it --exact")),
            words("test --package app --lib --no-run --message-format=json -- tests::it --exact")
        );
        assert_eq!(build_args(&[]), words("build --message-format=json"));
        assert_eq!(
            filter_for(&words("run --bin=app")),
            Filter {
                name: Some("app".into()),
                kind: Some("bin".into()),
                test: None
            }
        );
        assert_eq!(filter_for(&words("test --lib")).test, Some(true));
        assert_eq!(
            filter_for(&words("+nightly test --lib")).test,
            Some(true),
            "past a toolchain"
        );
        let example = Filter {
            name: Some("demo".into()),
            kind: Some("example".into()),
            test: None,
        };
        assert_eq!(
            filter_for(&words("run --package app --example demo")),
            example
        );
        assert_eq!(filter_for(&words("run --example=demo -- --bin x")), example);

        let output = [
            r#"{"reason":"compiler-artifact","target":{"name":"dep","kind":["lib"]},"profile":{"test":false},"executable":null}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"app","kind":["bin"]},"profile":{"test":false},"executable":"/t/debug/app"}"#,
            r#"{"reason":"compiler-artifact","target":{"name":"app","kind":["lib"]},"profile":{"test":true},"executable":"/t/debug/deps/app-1"}"#,
            r#"{"reason":"compiler-message","message":{"level":"warning","message":"unused"}}"#,
            r#"{"reason":"compiler-message","message":{"level":"error","message":"mismatched types"}}"#,
            "not json",
        ]
        .join("\n");
        let (artifacts, errors) = parse_cargo_messages(&output);
        assert_eq!(errors, ["mismatched types"]);
        assert_eq!(artifacts.len(), 2);
        assert_eq!(artifacts[0].label(), "app (bin)");
        assert_eq!(artifacts[1].label(), "app (test)");
        let tests = filtered(artifacts.clone(), &filter_for(&words("test --lib")));
        assert_eq!(tests[0].executable, PathBuf::from("/t/debug/deps/app-1"));
        let bins = filtered(artifacts, &filter_for(&words("build")));
        assert_eq!(bins[0].executable, PathBuf::from("/t/debug/app"));
    }

    #[test]
    fn a_runnable_builds_its_test_and_runs_it_with_its_args() {
        let runnable = json!({
            "label": "test tests::it",
            "kind": "cargo",
            "args": {
                "workspaceRoot": "/work/app",
                "cargoArgs": ["test", "--package", "app", "--lib"],
                "executableArgs": ["tests::it", "--exact", "--nocapture"],
            },
        });
        let (build, args, cwd) = runnable_build(&runnable).unwrap();
        assert_eq!(build.args[..2], ["test".to_string(), "--package".into()]);
        assert!(build.args.contains(&"--no-run".into()));
        assert_eq!(build.filter.test, Some(true));
        assert_eq!(args, ["tests::it", "--exact", "--nocapture"]);
        assert_eq!(cwd, PathBuf::from("/work/app"));
    }

    #[test]
    fn each_adapter_gets_its_arguments_its_way() {
        let fields = json!({"program": "/p", "env": {"A": "1"}});
        let fields = fields.as_object().unwrap();
        let lldb = launch_arguments("lldb-dap", fields, false);
        assert_eq!(lldb["env"], json!(["A=1"]));
        let typed = json!({"env": {"DEBUG": true, "NONE": null, "PORT": 8080}});
        let lldb = launch_arguments("lldb-dap", typed.as_object().unwrap(), false);
        assert_eq!(lldb["env"], json!(["DEBUG=true", "PORT=8080"]));
        let gdb = launch_arguments("gdb", fields, true);
        assert_eq!(gdb["env"], json!({"A": "1"}));
        let codelldb = launch_arguments("CodeLLDB", fields, true);
        assert_eq!(codelldb["sourceLanguages"], json!(["rust"]));
        assert_eq!(adapter_for("cppdbg"), Some("gdb"));
        assert_eq!(adapter_for("lldb"), Some("CodeLLDB"));
        assert_eq!(adapter_for("node"), None);
    }
}
