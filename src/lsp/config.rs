//! Which servers there are: the known ones, and `vcrust.languageServers`
//! turning them off, changing them or adding others.

use super::*;

/// A server command and its languages (VCRust name, or `.ext`, and server
/// id).
#[derive(Clone, Debug, PartialEq)]
pub struct ServerConfig {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub languages: Vec<(String, String)>,
    /// `initialize`'s `initializationOptions`.
    pub initialization_options: Value,
}

impl ServerConfig {
    fn new(name: &str, command: &str, args: &[&str], languages: &[(&str, &str)]) -> Self {
        Self {
            name: name.into(),
            command: command.into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            env: Vec::new(),
            initialization_options: Value::Null,
            languages: languages
                .iter()
                .map(|(l, id)| (l.to_string(), id.to_string()))
                .collect(),
        }
    }
}

/// Known servers.
pub fn builtin() -> Vec<ServerConfig> {
    let mut rust = ServerConfig::new("rust-analyzer", "rust-analyzer", &[], &[("Rust", "rust")]);
    // Workspace symbols of every kind, not types alone: functions too, as
    // VS Code's Ctrl+T lists them for other languages.
    rust.initialization_options =
        json!({"workspace": {"symbol": {"search": {"kind": "all_symbols"}}}});
    vec![
        rust,
        ServerConfig::new("gopls", "gopls", &[], &[("Go", "go")]),
        ServerConfig::new("Blood", "blood", &["lsp"], &[("Blood", "blood")]),
        ServerConfig::new("clangd", "clangd", &[], &[("C", "c"), ("C++", "cpp")]),
        ServerConfig::new(
            "Pyright",
            "pyright-langserver",
            &["--stdio"],
            &[("Python", "python")],
        ),
        ServerConfig::new(
            "TypeScript",
            "typescript-language-server",
            &["--stdio"],
            &[
                ("TypeScript", "typescript"),
                ("TypeScript JSX", "typescriptreact"),
                ("JavaScript", "javascript"),
                ("JavaScript JSX", "javascriptreact"),
            ],
        ),
    ]
}

/// The servers `vcrust.languageServers` makes of the known ones: by name,
/// `false` turns one off and an object changes its `command`, `args`, `env`,
/// `languages` and `initializationOptions`; new names add servers, tried
/// before the known ones.
pub fn configs(settings: &serde_json::Map<String, Value>) -> Vec<ServerConfig> {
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
        let mut config = match at {
            Some(at) => known.remove(at),
            None => ServerConfig::new(name, "", &[], &[]),
        };
        let texts = |value: &Value| -> Vec<(String, String)> {
            value
                .as_object()
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        };
        if let Some(command) = fields.get("command").and_then(Value::as_str) {
            config.command = command.to_string();
        }
        if let Some(args) = fields.get("args").and_then(Value::as_array) {
            config.args = args
                .iter()
                .filter_map(|a| a.as_str().map(String::from))
                .collect();
        }
        if let Some(env) = fields.get("env") {
            config.env = texts(env);
        }
        if let Some(languages) = fields.get("languages") {
            config.languages = texts(languages);
        }
        if let Some(options) = fields.get("initializationOptions") {
            config.initialization_options = options.clone();
        }
        if config.command.is_empty() || config.languages.is_empty() {
            continue;
        }
        match at {
            Some(at) => known.insert(at, config),
            None => added.push(config),
        }
    }
    added.extend(known);
    added
}
