//! Language servers: one process each, started when a file of its language
//! opens, kept in sync with open files. Answers arrive as app events. Known
//! servers run from `PATH` (`rust-analyzer` first); missing ones are skipped.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    ops::Range,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use serde_json::{Value, json};

use crate::{editor::Editor, events::AppEvent, language};

pub mod rpc;

pub use rpc::Incoming;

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
    vec![
        ServerConfig::new("rust-analyzer", "rust-analyzer", &[], &[("Rust", "rust")]),
        ServerConfig::new("gopls", "gopls", &[], &[("Go", "go")]),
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

/// Column units: UTF-16 unless negotiated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PosEncoding {
    Utf8,
    #[default]
    Utf16,
    Utf32,
}

impl PosEncoding {
    fn width(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }
}

/// Server column of char `col` in `line`.
pub fn to_lsp_col(line: impl Iterator<Item = char>, col: usize, encoding: PosEncoding) -> usize {
    line.take(col).map(|c| encoding.width(c)).sum()
}

/// Char column of server `character` in `line`, clamped to the end.
pub fn from_lsp_col(
    line: impl Iterator<Item = char>,
    character: usize,
    encoding: PosEncoding,
) -> usize {
    let mut units = 0;
    let mut col = 0;
    for c in line {
        if units >= character {
            break;
        }
        units += encoding.width(c);
        col += 1;
    }
    col
}

/// Server position of `line`, char `col`.
pub fn lsp_position(ed: &Editor, line: usize, col: usize, encoding: PosEncoding) -> Value {
    let character = to_lsp_col(ed.buffer.line_chars(line), col, encoding);
    json!({"line": line, "character": character})
}

/// Line and char column of a server position, clamped to the text.
pub fn char_position(ed: &Editor, position: &Value, encoding: PosEncoding) -> (usize, usize) {
    let line = position["line"].as_u64().unwrap_or(0) as usize;
    let character = position["character"].as_u64().unwrap_or(0) as usize;
    let lines = ed.buffer.len_lines();
    if line >= lines {
        let last = lines.saturating_sub(1);
        return (last, ed.buffer.line_len(last));
    }
    let col = from_lsp_col(ed.buffer.line_chars(line), character, encoding);
    (line, col.min(ed.buffer.line_len(line)))
}

/// A server range as char indexes.
pub fn char_range(ed: &Editor, range: &Value, encoding: PosEncoding) -> Range<usize> {
    let (sl, sc) = char_position(ed, &range["start"], encoding);
    let (el, ec) = char_position(ed, &range["end"], encoding);
    let start = ed.buffer.char_idx(sl, sc);
    let end = ed.buffer.char_idx(el, ec).max(start);
    start..end
}

/// Server text edits as char ranges and new text.
pub fn text_edits(
    ed: &Editor,
    edits: &Value,
    encoding: PosEncoding,
) -> Vec<(Range<usize>, String)> {
    edits
        .as_array()
        .into_iter()
        .flatten()
        .map(|edit| {
            let range = char_range(ed, &edit["range"], encoding);
            let text = edit["newText"].as_str().unwrap_or_default().to_string();
            (range, text)
        })
        .collect()
}

/// `/home/me/a b.rs` to `file:///home/me/a%20b.rs`.
pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text
        .strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// Path of a `file://` URI.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(rest.get(i + 1..i + 3)?, 16)
        {
            decoded.push(byte);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(decoded).ok()?;
    // `/C:/x` on Windows.
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => &text[1..],
        _ => &text,
    };
    // Canonical like workspace paths (verbatim `\\?\C:\x` on Windows).
    let path = PathBuf::from(text);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}

/// Severity, most serious first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

/// A diagnostic, in char positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub start: (usize, usize),
    pub end: (usize, usize),
    pub severity: Severity,
    pub message: String,
    /// `rustc`, `clippy`...
    pub source: String,
    pub code: String,
}

/// An in-flight request and its purpose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Mouse resting at `line`, char `col`.
    Hover {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    /// From `line`; `peek`: in a peek rather than going there.
    Definition {
        path: PathBuf,
        line: usize,
        peek: bool,
    },
    /// From `line`, for a peek.
    References {
        path: PathBuf,
        line: usize,
    },
    /// `revision`: the document's when asked.
    Rename {
        path: PathBuf,
        name: String,
        revision: u64,
    },
    /// Suggestions for the word at `line`, char `col`.
    Completion {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    SignatureHelp {
        path: PathBuf,
    },
    /// Format `path` at `revision`; `save` saves afterwards.
    Format {
        path: PathBuf,
        revision: u64,
        save: bool,
    },
    /// `path`'s symbols at `revision`.
    Symbols {
        path: PathBuf,
        revision: u64,
    },
    /// `path`'s folding ranges at `revision`.
    Folding {
        path: PathBuf,
        revision: u64,
    },
    /// Code actions at `spot`, for the lightbulb or (`pick`) for Ctrl+.
    CodeActions {
        spot: CodeActionSpot,
        pick: bool,
    },
    /// A code action's command.
    ExecuteCommand {
        title: String,
    },
    /// `path`'s inlay hints at `revision`.
    InlayHints {
        path: PathBuf,
        revision: u64,
    },
    /// `path`'s colors at `revision`, for swatches.
    DocumentColor {
        path: PathBuf,
        revision: u64,
    },
    /// Selection ranges at `origin`, for Expand Selection, at `revision`.
    SelectionRange {
        path: PathBuf,
        revision: u64,
        origin: crate::editor::Position,
    },
}

/// An inlay hint: a type or parameter name, or a color's swatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    /// Before this char.
    pub line: usize,
    pub col: usize,
    /// Text, with requested padding.
    pub label: String,
    /// A color swatch rather than text.
    pub swatch: Option<crate::colors::Rgba>,
}

impl InlayHint {
    /// A swatch of `color` before `line`, `col`.
    pub fn swatch(line: usize, col: usize, color: crate::colors::Rgba) -> Self {
        Self {
            line,
            col,
            label: "  ".into(),
            swatch: Some(color),
        }
    }
}

/// Swatches from `textDocument/documentColor`, in text order.
pub fn document_colors_of(ed: &Editor, result: &Value, encoding: PosEncoding) -> Vec<InlayHint> {
    let mut swatches: Vec<InlayHint> = result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|info| {
            let (line, col) = char_position(ed, &info["range"]["start"], encoding);
            let c = &info["color"];
            let unit = |key: &str| c[key].as_f64();
            let color = crate::colors::Rgba::from_unit(
                unit("red")?,
                unit("green")?,
                unit("blue")?,
                unit("alpha").unwrap_or(1.0),
            );
            Some(InlayHint::swatch(line, col, color))
        })
        .collect();
    swatches.sort_by_key(|h| (h.line, h.col));
    swatches
}

/// Hints from `textDocument/inlayHint`, in text order.
pub fn inlay_hints_of(ed: &Editor, result: &Value, encoding: PosEncoding) -> Vec<InlayHint> {
    let mut hints: Vec<InlayHint> = result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|hint| {
            let (line, col) = char_position(ed, &hint["position"], encoding);
            let text: String = match &hint["label"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts.iter().filter_map(|p| p["value"].as_str()).collect(),
                _ => return None,
            };
            // First line only.
            let text = text.lines().next().unwrap_or_default().trim().to_owned();
            if text.is_empty() {
                return None;
            }
            let pad = |key: &str| {
                if hint[key].as_bool() == Some(true) {
                    " "
                } else {
                    ""
                }
            };
            let label = format!("{}{text}{}", pad("paddingLeft"), pad("paddingRight"));
            Some(InlayHint {
                line,
                col,
                label,
                swatch: None,
            })
        })
        .collect();
    hints.sort_by_key(|h| (h.line, h.col));
    hints
}

/// Cursor state when code actions were requested: file, revision, cursor,
/// selection anchor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeActionSpot {
    pub path: PathBuf,
    pub revision: u64,
    pub line: usize,
    pub col: usize,
    pub anchor: Option<(usize, usize)>,
}

/// What a message changed.
#[derive(Debug)]
pub enum Update {
    /// A file's diagnostics changed.
    Diagnostics,
    /// A request's result or error.
    Response {
        request: Request,
        result: Result<Value, String>,
        encoding: PosEncoding,
    },
    /// A user-facing message.
    Message(String),
    /// Status bar progress changed.
    Progress,
    /// `workspace/inlayHint/refresh` (e.g. after loading): re-request all
    /// hints.
    InlayHintsRefresh,
    /// The server requests a workspace edit (e.g. from a code action command).
    ApplyEdit {
        edit: Value,
        label: String,
        encoding: PosEncoding,
    },
}

/// An open document servers know.
struct Doc {
    server: usize,
    version: i64,
    revision: u64,
}

enum State {
    /// Awaiting `initialize` (its id); messages queue until then.
    Starting(i64, Vec<Value>),
    Ready,
    Exited,
}

struct Server {
    name: String,
    process: rpc::Process,
    state: State,
    next_id: i64,
    pending: HashMap<i64, Request>,
    capabilities: Value,
    encoding: PosEncoding,
    /// Progress by token: title and text.
    progress: BTreeMap<String, (String, String)>,
}

impl Server {
    fn send(&mut self, message: Value) {
        match &mut self.state {
            State::Starting(_, queue) => queue.push(message),
            State::Ready => self.process.send(message),
            State::Exited => {}
        }
    }

    fn notify(&mut self, method: &str, params: Value) {
        self.send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }
}

/// Servers, known documents, diagnostics.
pub struct Lsp {
    root: PathBuf,
    tx: Sender<AppEvent>,
    configs: Vec<ServerConfig>,
    servers: Vec<Server>,
    /// Server per config; `None` if it failed to start.
    started: HashMap<usize, Option<usize>>,
    docs: HashMap<PathBuf, Doc>,
    diagnostics: BTreeMap<PathBuf, Vec<Diagnostic>>,
}

impl Lsp {
    pub fn new(root: PathBuf, tx: Sender<AppEvent>, configs: Vec<ServerConfig>) -> Self {
        Self {
            root,
            tx,
            configs,
            servers: Vec::new(),
            started: HashMap::new(),
            docs: HashMap::new(),
            diagnostics: BTreeMap::new(),
        }
    }

    /// Config for `path`'s language (or `.extension`), and the server id for
    /// it.
    fn config_for(&self, path: &Path) -> Option<(usize, String)> {
        let language = language::language_name(path);
        let extension = path
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()));
        self.configs.iter().enumerate().find_map(|(i, config)| {
            let (_, id) = config.languages.iter().find(|(l, _)| {
                l == language
                    || extension
                        .as_ref()
                        .is_some_and(|e| e.eq_ignore_ascii_case(l))
            })?;
            Some((i, id.clone()))
        })
    }

    /// New server configs: if changed, their servers stop, and files open
    /// again with the new ones at the next sync.
    pub fn set_configs(&mut self, configs: Vec<ServerConfig>) {
        if configs == self.configs {
            return;
        }
        self.configs = configs;
        self.started.clear();
        for server in &mut self.servers {
            if !matches!(server.state, State::Exited) {
                server.state = State::Exited;
                server.pending.clear();
                server.progress.clear();
                server.process.stop();
            }
        }
        for path in self.docs.drain().map(|(path, _)| path) {
            self.diagnostics.remove(&path);
        }
    }

    /// Config `index`'s server, started if needed.
    fn server_for(&mut self, index: usize) -> Option<usize> {
        if let Some(&server) = self.started.get(&index) {
            return server;
        }
        let config = &self.configs[index];
        let id = self.servers.len();
        let server = match rpc::Process::spawn(
            &config.command,
            &config.args,
            &config.env,
            &self.root,
            id,
            self.tx.clone(),
        ) {
            Ok(process) => {
                let uri = path_to_uri(&self.root);
                let name = self
                    .root
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let initialize = json!({
                    "jsonrpc": "2.0",
                    "id": 0,
                    "method": "initialize",
                    "params": {
                        "processId": std::process::id(),
                        "clientInfo": {"name": "vcrust", "version": env!("CARGO_PKG_VERSION")},
                        "rootUri": uri,
                        "workspaceFolders": [{"uri": uri, "name": name}],
                        "capabilities": client_capabilities(),
                        "initializationOptions": config.initialization_options,
                    },
                });
                process.send(initialize);
                self.servers.push(Server {
                    name: config.name.clone(),
                    process,
                    state: State::Starting(0, Vec::new()),
                    next_id: 1,
                    pending: HashMap::new(),
                    capabilities: Value::Null,
                    encoding: PosEncoding::Utf16,
                    progress: BTreeMap::new(),
                });
                Some(id)
            }
            Err(_) => None,
        };
        self.started.insert(index, server);
        server
    }

    /// Sends opens, closes, and full text of changes since the last call.
    pub fn sync(&mut self, docs: &[Editor]) {
        let mut open = HashSet::new();
        for ed in docs {
            let Some(path) = ed.buffer.path() else {
                continue;
            };
            if ed.buffer.is_large() || open.contains(path) {
                continue;
            }
            let revision = ed.buffer.revision();
            if let Some(doc) = self.docs.get_mut(path) {
                open.insert(path.to_path_buf());
                if doc.revision != revision {
                    doc.revision = revision;
                    doc.version += 1;
                    let params = json!({
                        "textDocument": {"uri": path_to_uri(path), "version": doc.version},
                        "contentChanges": [{"text": ed.buffer.contents()}],
                    });
                    let server = doc.server;
                    self.servers[server].notify("textDocument/didChange", params);
                }
                continue;
            }
            let Some((config, language_id)) = self.config_for(path) else {
                continue;
            };
            let Some(server) = self.server_for(config) else {
                continue;
            };
            if matches!(self.servers[server].state, State::Exited) {
                continue;
            }
            open.insert(path.to_path_buf());
            let params = json!({
                "textDocument": {
                    "uri": path_to_uri(path),
                    "languageId": language_id,
                    "version": 1,
                    "text": ed.buffer.contents(),
                },
            });
            self.servers[server].notify("textDocument/didOpen", params);
            self.docs.insert(
                path.to_path_buf(),
                Doc {
                    server,
                    version: 1,
                    revision,
                },
            );
        }
        let closed: Vec<PathBuf> = self
            .docs
            .keys()
            .filter(|path| !open.contains(*path))
            .cloned()
            .collect();
        for path in closed {
            let doc = self.docs.remove(&path).expect("listed");
            let params = json!({"textDocument": {"uri": path_to_uri(&path)}});
            self.servers[doc.server].notify("textDocument/didClose", params);
        }
    }

    /// Notifies `path`'s server of a save.
    pub fn saved(&mut self, path: &Path) {
        if let Some(doc) = self.docs.get(path) {
            let params = json!({"textDocument": {"uri": path_to_uri(path)}});
            self.servers[doc.server].notify("textDocument/didSave", params);
        }
    }

    fn server_of(&self, path: &Path) -> Option<&Server> {
        let doc = self.docs.get(path)?;
        let server = &self.servers[doc.server];
        (!matches!(server.state, State::Exited)).then_some(server)
    }

    /// `path` has a server (starting counts).
    pub fn has_server(&self, path: &Path) -> bool {
        self.server_of(path).is_some()
    }

    /// `path`'s server name.
    pub fn server_name(&self, path: &Path) -> Option<&str> {
        self.server_of(path).map(|server| server.name.as_str())
    }

    /// `path`'s server column units.
    pub fn encoding(&self, path: &Path) -> PosEncoding {
        self.server_of(path)
            .map_or(PosEncoding::Utf16, |server| server.encoding)
    }

    /// `path`'s server capability `key` (assumed while starting: requests
    /// wait).
    pub fn capability(&self, path: &Path, key: &str) -> Option<&Value> {
        let server = self.server_of(path)?;
        match &server.state {
            State::Starting(..) => Some(&Value::Bool(true)),
            _ => match &server.capabilities[key] {
                Value::Null | Value::Bool(false) => None,
                value => Some(value),
            },
        }
    }

    /// Completion or signature trigger characters for `path`.
    pub fn trigger_characters(&self, path: &Path, key: &str) -> Vec<String> {
        let Some(server) = self.server_of(path) else {
            return Vec::new();
        };
        server.capabilities[key]["triggerCharacters"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c.as_str().map(str::to_owned))
            .collect()
    }

    /// Sends `method` to `path`'s server; the answer arrives as
    /// [`Update::Response`]. Returns whether a server exists.
    pub fn request(&mut self, path: &Path, method: &str, params: Value, request: Request) -> bool {
        let Some(doc) = self.docs.get(path) else {
            return false;
        };
        let server = &mut self.servers[doc.server];
        if matches!(server.state, State::Exited) {
            return false;
        }
        let id = server.next_id;
        server.next_id += 1;
        server.pending.insert(id, request);
        server.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        true
    }

    /// Cancels pending requests `stale` matches.
    pub fn cancel(&mut self, stale: impl Fn(&Request) -> bool) {
        for server in &mut self.servers {
            let ids: Vec<i64> = server
                .pending
                .iter()
                .filter(|(_, request)| stale(request))
                .map(|(&id, _)| id)
                .collect();
            for id in ids {
                server.pending.remove(&id);
                server.notify("$/cancelRequest", json!({"id": id}));
            }
        }
    }

    /// A pending request matches `like`.
    pub fn waiting(&self, like: impl Fn(&Request) -> bool) -> bool {
        self.servers
            .iter()
            .any(|server| server.pending.values().any(&like))
    }

    /// A server runs or starts, or diagnostics exist.
    pub fn active(&self) -> bool {
        !self.diagnostics.is_empty()
            || self
                .servers
                .iter()
                .any(|server| !matches!(server.state, State::Exited))
    }

    /// Handles server `index`'s message; `docs` place diagnostics.
    pub fn on_message(&mut self, index: usize, incoming: Incoming, docs: &[Editor]) -> Vec<Update> {
        let Some(server) = self.servers.get_mut(index) else {
            return Vec::new();
        };
        let message = match incoming {
            Incoming::Exited => {
                if matches!(server.state, State::Exited) {
                    return Vec::new();
                }
                server.state = State::Exited;
                server.pending.clear();
                server.progress.clear();
                let name = server.name.clone();
                self.docs.retain(|_, doc| doc.server != index);
                return vec![Update::Message(format!("{name} stopped")), Update::Progress];
            }
            // From a server stopped for new settings.
            Incoming::Message(_) if matches!(server.state, State::Exited) => return Vec::new(),
            Incoming::Message(message) => message,
        };
        let method = message["method"].as_str().map(str::to_owned);
        match (method, message.get("id")) {
            // Response.
            (None, Some(id)) => {
                let id = id.as_i64().unwrap_or(-1);
                if let State::Starting(init, queue) = &mut server.state
                    && *init == id
                {
                    let queue = std::mem::take(queue);
                    server.capabilities = message["result"]["capabilities"].clone();
                    server.encoding = match server.capabilities["positionEncoding"].as_str() {
                        Some("utf-8") => PosEncoding::Utf8,
                        Some("utf-32") => PosEncoding::Utf32,
                        _ => PosEncoding::Utf16,
                    };
                    if let Some(error) = message.get("error") {
                        let text = error["message"].as_str().unwrap_or("failed").to_owned();
                        server.state = State::Exited;
                        let name = server.name.clone();
                        self.docs.retain(|_, doc| doc.server != index);
                        return vec![Update::Message(format!("{name}: {text}"))];
                    }
                    server.state = State::Ready;
                    server.notify("initialized", json!({}));
                    for queued in queue {
                        server.process.send(queued);
                    }
                    return Vec::new();
                }
                let Some(request) = server.pending.remove(&id) else {
                    return Vec::new();
                };
                let result = match message.get("error") {
                    Some(error) => Err(error["message"]
                        .as_str()
                        .unwrap_or("the request failed")
                        .to_owned()),
                    None => Ok(message["result"].clone()),
                };
                vec![Update::Response {
                    request,
                    result,
                    encoding: server.encoding,
                }]
            }
            // Server request.
            (Some(method), Some(id)) => {
                let result = match method.as_str() {
                    "workspace/configuration" => {
                        let items = message["params"]["items"].as_array().map_or(0, Vec::len);
                        Value::Array(vec![Value::Null; items])
                    }
                    "workspace/workspaceFolders" => {
                        json!([{"uri": path_to_uri(&self.root), "name": ""}])
                    }
                    "window/workDoneProgress/create"
                    | "client/registerCapability"
                    | "client/unregisterCapability"
                    | "window/showMessageRequest"
                    | "workspace/diagnostic/refresh"
                    | "workspace/semanticTokens/refresh"
                    | "workspace/codeLens/refresh" => Value::Null,
                    "workspace/inlayHint/refresh" => {
                        server.process.send(json!({
                            "jsonrpc": "2.0", "id": id, "result": null,
                        }));
                        return vec![Update::InlayHintsRefresh];
                    }
                    // Applied by the app, one undo step per open file.
                    "workspace/applyEdit" => {
                        let params = &message["params"];
                        let update = Update::ApplyEdit {
                            edit: params["edit"].clone(),
                            label: params["label"].as_str().unwrap_or_default().to_owned(),
                            encoding: server.encoding,
                        };
                        server.process.send(json!({
                            "jsonrpc": "2.0", "id": id, "result": {"applied": true},
                        }));
                        return vec![update];
                    }
                    _ => {
                        server.process.send(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": {"code": -32601, "message": "not supported"},
                        }));
                        return Vec::new();
                    }
                };
                server
                    .process
                    .send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
                Vec::new()
            }
            (Some(method), None) => {
                let params = &message["params"];
                match method.as_str() {
                    "textDocument/publishDiagnostics" => {
                        let Some(path) = params["uri"].as_str().and_then(uri_to_path) else {
                            return Vec::new();
                        };
                        let encoding = server.encoding;
                        let ed = docs.iter().find(|ed| ed.buffer.path() == Some(&path));
                        let list = diagnostics_of(&params["diagnostics"], ed, encoding);
                        if list.is_empty() {
                            self.diagnostics.remove(&path);
                        } else {
                            self.diagnostics.insert(path, list);
                        }
                        vec![Update::Diagnostics]
                    }
                    "window/showMessage" => {
                        // Errors and warnings only.
                        let kind = params["type"].as_u64().unwrap_or(4);
                        let text = params["message"].as_str().unwrap_or_default();
                        if kind <= 2 && !text.is_empty() {
                            vec![Update::Message(format!("{}: {text}", server.name))]
                        } else {
                            Vec::new()
                        }
                    }
                    "$/progress" => {
                        let token = match &params["token"] {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        };
                        let value = &params["value"];
                        match value["kind"].as_str() {
                            Some("begin") => {
                                let title = value["title"].as_str().unwrap_or_default();
                                let text = progress_text(title, value);
                                server.progress.insert(token, (title.to_owned(), text));
                            }
                            Some("report") => {
                                if let Some((title, text)) = server.progress.get_mut(&token) {
                                    *text = progress_text(title, value);
                                }
                            }
                            Some("end") => {
                                server.progress.remove(&token);
                            }
                            _ => return Vec::new(),
                        }
                        vec![Update::Progress]
                    }
                    _ => Vec::new(),
                }
            }
            (None, None) => Vec::new(),
        }
    }

    /// `path`'s diagnostics.
    pub fn diagnostics(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// All diagnostics, by path.
    pub fn all_diagnostics(&self) -> &BTreeMap<PathBuf, Vec<Diagnostic>> {
        &self.diagnostics
    }

    /// Total errors and warnings.
    pub fn counts(&self) -> (usize, usize) {
        let all = self.diagnostics.values().flatten();
        all.fold((0, 0), |(errors, warnings), d| match d.severity {
            Severity::Error => (errors + 1, warnings),
            Severity::Warning => (errors, warnings + 1),
            _ => (errors, warnings),
        })
    }

    /// Server activity for the status bar.
    pub fn progress(&self) -> Option<String> {
        self.servers.iter().find_map(|server| {
            let (_, (_, text)) = server.progress.iter().next()?;
            Some(format!("{}: {text}", server.name))
        })
    }
}

/// `Indexing: 12/40 (30%)`.
fn progress_text(title: &str, value: &Value) -> String {
    let mut text = title.to_string();
    if let Some(message) = value["message"].as_str().filter(|m| !m.is_empty()) {
        text.push_str(": ");
        text.push_str(message);
    }
    if let Some(percent) = value["percentage"].as_u64() {
        text.push_str(&format!(" ({percent}%)"));
    }
    text
}

/// Diagnostics placed in `ed`'s text if open; else columns are chars.
fn diagnostics_of(list: &Value, ed: Option<&Editor>, encoding: PosEncoding) -> Vec<Diagnostic> {
    let place = |position: &Value| match ed {
        Some(ed) => char_position(ed, position, encoding),
        None => (
            position["line"].as_u64().unwrap_or(0) as usize,
            position["character"].as_u64().unwrap_or(0) as usize,
        ),
    };
    let mut diagnostics: Vec<Diagnostic> = list
        .as_array()
        .into_iter()
        .flatten()
        .map(|d| Diagnostic {
            start: place(&d["range"]["start"]),
            end: place(&d["range"]["end"]),
            severity: match d["severity"].as_u64() {
                Some(2) => Severity::Warning,
                Some(3) => Severity::Information,
                Some(4) => Severity::Hint,
                _ => Severity::Error,
            },
            message: d["message"].as_str().unwrap_or_default().to_string(),
            source: d["source"].as_str().unwrap_or_default().to_string(),
            code: match &d["code"] {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                _ => String::new(),
            },
        })
        .collect();
    diagnostics.sort_by_key(|d| (d.start, d.severity));
    diagnostics
}

/// Client capabilities.
fn client_capabilities() -> Value {
    json!({
        "general": {"positionEncodings": ["utf-32", "utf-16"]},
        "window": {"workDoneProgress": true},
        "workspace": {
            "workspaceFolders": true,
            "configuration": true,
            "workspaceEdit": {"documentChanges": true},
            "applyEdit": true,
            "executeCommand": {},
            // Servers report hint changes only if asked.
            "inlayHint": {"refreshSupport": true},
        },
        "textDocument": {
            "synchronization": {"didSave": true, "dynamicRegistration": false},
            "publishDiagnostics": {"relatedInformation": false, "versionSupport": false},
            "hover": {"contentFormat": ["plaintext", "markdown"]},
            "definition": {"linkSupport": true},
            "references": {},
            "rename": {"prepareSupport": false},
            "completion": {
                "completionItem": {
                    "snippetSupport": true,
                    "insertReplaceSupport": false,
                    "documentationFormat": ["plaintext", "markdown"],
                },
                "contextSupport": true,
            },
            "signatureHelp": {
                "signatureInformation": {
                    "documentationFormat": ["plaintext", "markdown"],
                    "parameterInformation": {"labelOffsetSupport": true},
                    "activeParameterSupport": true,
                },
                "contextSupport": true,
            },
            "formatting": {},
            "documentSymbol": {"hierarchicalDocumentSymbolSupport": true},
            "foldingRange": {"lineFoldingOnly": true},
            "selectionRange": {},
            "colorProvider": {},
            "inlayHint": {},
            // No resolveSupport: actions arrive with full edits.
            "codeAction": {
                "codeActionLiteralSupport": {"codeActionKind": {"valueSet": [
                    "", "quickfix", "refactor", "refactor.extract", "refactor.inline",
                    "refactor.rewrite", "source", "source.organizeImports",
                ]}},
                "isPreferredSupport": true,
                "disabledSupport": true,
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_servers_settings_change_add_and_drop_servers() {
        let settings = json!({
            "gopls": false,
            "Pyright": {"command": "basedpyright-langserver", "initializationOptions": {"x": 1}},
            "zls": {"command": "zls", "languages": {".zig": "zig"}},
            "half": {"command": "no-languages"},
        });
        let configs = configs(settings.as_object().unwrap());
        let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["zls", "rust-analyzer", "clangd", "Pyright", "TypeScript"],
            "added first; gopls off; half has no languages"
        );
        let pyright = &configs[3];
        assert_eq!(pyright.command, "basedpyright-langserver");
        assert_eq!(pyright.args, ["--stdio"], "kept");
        assert_eq!(pyright.initialization_options, json!({"x": 1}));
        assert_eq!(super::configs(&serde_json::Map::new()), builtin());

        let (tx, _rx) = std::sync::mpsc::channel();
        let lsp = Lsp::new(PathBuf::from("/"), tx, configs);
        assert_eq!(
            lsp.config_for(Path::new("/a/b.ZIG")),
            Some((0, "zig".into()))
        );
        assert_eq!(lsp.config_for(Path::new("/a/b.go")), None);
    }

    #[test]
    fn columns_convert_between_chars_and_the_servers_units() {
        let line = "a😀é b";
        for (encoding, units) in [
            (PosEncoding::Utf32, 4),
            (PosEncoding::Utf16, 5),
            (PosEncoding::Utf8, 8),
        ] {
            assert_eq!(to_lsp_col(line.chars(), 4, encoding), units, "{encoding:?}");
            assert_eq!(
                from_lsp_col(line.chars(), units, encoding),
                4,
                "{encoding:?}"
            );
        }
        assert_eq!(from_lsp_col("ab".chars(), 9, PosEncoding::Utf16), 2);
    }

    #[test]
    fn paths_and_uris_go_both_ways() {
        let path = if cfg!(windows) {
            PathBuf::from(r"C:\code\a b#.rs")
        } else {
            PathBuf::from("/code/a b#.rs")
        };
        let uri = path_to_uri(&path);
        if cfg!(windows) {
            assert_eq!(uri, "file:///C:/code/a%20b%23.rs");
        } else {
            assert_eq!(uri, "file:///code/a%20b%23.rs");
        }
        let back = uri_to_path(&uri).unwrap();
        assert_eq!(
            back.to_string_lossy().replace('\\', "/"),
            path.to_string_lossy().replace('\\', "/")
        );
    }
}

/// A mock server for tests: the test binary itself, run as
/// `mock_language_server` with `VCRUST_MOCK_LSP`. Reports `bad` as an error and
/// `meh` as a warning, and gives fixed answers.
#[cfg(test)]
pub mod mock {
    use std::io::{BufReader, Write};

    use serde_json::{Value, json};

    use super::{ServerConfig, path_to_uri, rpc, uri_to_path};

    /// Runs the mock for Rust files.
    pub fn config() -> ServerConfig {
        ServerConfig {
            name: "mock".into(),
            command: std::env::current_exe()
                .unwrap()
                .to_string_lossy()
                .into_owned(),
            args: [
                "--exact",
                "lsp::mock::mock_language_server",
                "--nocapture",
                "-q",
            ]
            .map(String::from)
            .to_vec(),
            env: vec![("VCRUST_MOCK_LSP".into(), "1".into())],
            languages: vec![("Rust".into(), "rust".into())],
            initialization_options: Value::Null,
        }
    }

    fn send(message: Value) {
        let body = message.to_string();
        let mut out = std::io::stdout().lock();
        let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
        let _ = out.flush();
    }

    fn range(sl: usize, sc: usize, el: usize, ec: usize) -> Value {
        json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}})
    }

    fn diagnostics(uri: &str, text: &str) {
        let mut list = Vec::new();
        for (line, content) in text.lines().enumerate() {
            for (word, severity, message) in [("bad", 1, "bad call"), ("meh", 2, "meh value")] {
                if let Some(at) = content.find(word) {
                    let col = content[..at].chars().count();
                    list.push(json!({
                        "range": range(line, col, line, col + 3),
                        "severity": severity,
                        "message": message,
                        "source": "mock",
                        "code": "M1",
                    }));
                }
            }
        }
        send(json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {"uri": uri, "diagnostics": list},
        }));
    }

    /// Top-level `fn`s and `struct`s (to the next column-0 `}`); a struct's
    /// `name:` lines are fields.
    fn symbols(text: &str) -> Value {
        let lines: Vec<&str> = text.lines().collect();
        let mut list = Vec::new();
        for (line, content) in lines.iter().enumerate() {
            let (kind, rest) = if let Some(rest) = content.strip_prefix("fn ") {
                (12, rest)
            } else if let Some(rest) = content.strip_prefix("struct ") {
                (23, rest)
            } else {
                continue;
            };
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let end = (line..lines.len())
                .find(|&l| lines[l].starts_with('}'))
                .unwrap_or(line);
            let at = content.len() - rest.len();
            let mut children = Vec::new();
            for (l, field) in lines.iter().enumerate().take(end).skip(line + 1) {
                if kind == 23
                    && let Some((field_name, _)) = field.trim().split_once(':')
                {
                    let col = field.len() - field.trim_start().len();
                    children.push(json!({
                        "name": field_name, "kind": 8, "detail": "i32",
                        "range": range(l, col, l, field.trim_end().len()),
                        "selectionRange": range(l, col, l, col + field_name.len()),
                    }));
                }
            }
            list.push(json!({
                "name": name, "kind": kind,
                "detail": if kind == 12 { format!("fn {name}()") } else { String::new() },
                "range": range(line, 0, end, 1),
                "selectionRange": range(line, at, line, at + name.len()),
                "children": children,
            }));
        }
        Value::Array(list)
    }

    #[test]
    fn mock_language_server() {
        if std::env::var_os("VCRUST_MOCK_LSP").is_none() {
            return;
        }
        let mut reader = BufReader::new(std::io::stdin());
        let mut texts = std::collections::HashMap::<String, String>::new();
        let mut root = std::path::PathBuf::new();
        // Like rust-analyzer while loading: a file with `loading` gets no hints
        // at first, then a refresh (if supported).
        let mut loaded = false;
        let mut refresh = false;
        while let Some(message) = rpc::read_message(&mut reader) {
            let method = message["method"].as_str().unwrap_or_default().to_string();
            let params = &message["params"];
            let uri = params["textDocument"]["uri"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let position = &params["position"];
            let result = match method.as_str() {
                "initialize" => {
                    root = uri_to_path(params["rootUri"].as_str().unwrap()).unwrap();
                    refresh =
                        params["capabilities"]["workspace"]["inlayHint"]["refreshSupport"] == true;
                    json!({"capabilities": {
                        "positionEncoding": "utf-16",
                        "textDocumentSync": 1,
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "referencesProvider": true,
                        "renameProvider": true,
                        "completionProvider": {"triggerCharacters": ["."]},
                        "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
                        "documentFormattingProvider": true,
                        "documentSymbolProvider": true,
                        "foldingRangeProvider": true,
                        "selectionRangeProvider": true,
                        "colorProvider": true,
                        "codeActionProvider": true,
                        "inlayHintProvider": true,
                        "executeCommandProvider": {"commands": ["mock.mark"]},
                    }})
                }
                "textDocument/didOpen" => {
                    let text = params["textDocument"]["text"].as_str().unwrap().to_string();
                    diagnostics(&uri, &text);
                    texts.insert(uri, text);
                    continue;
                }
                "textDocument/didChange" => {
                    let text = params["contentChanges"][0]["text"]
                        .as_str()
                        .unwrap()
                        .to_string();
                    diagnostics(&uri, &text);
                    texts.insert(uri, text);
                    continue;
                }
                "exit" => return,
                // The client's answer to our request.
                "" => continue,
                // On a `bad` line: a quick fix edit and a refactor command that
                // requests its edit.
                "textDocument/codeAction" => {
                    let line = params["range"]["start"]["line"].as_u64().unwrap() as usize;
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let content = text.lines().nth(line).unwrap_or_default();
                    match content.find("bad") {
                        Some(at) => {
                            let col = content[..at].chars().count();
                            json!([
                                {"title": "Mark the line", "kind": "refactor.rewrite",
                                 "command": {"title": "Mark the line", "command": "mock.mark",
                                             "arguments": [uri, line]}},
                                {"title": "Replace with good", "kind": "quickfix",
                                 "isPreferred": true,
                                 "edit": {"changes": {uri.clone(): [
                                     {"range": range(line, col, line, col + 3), "newText": "good"},
                                 ]}}},
                                {"title": "Not here", "kind": "refactor",
                                 "disabled": {"reason": "no"}},
                            ])
                        }
                        None => json!([]),
                    }
                }
                // A type after each `let` name, a parameter name in `add(`.
                "textDocument/inlayHint" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    if text.contains("loading") && !std::mem::replace(&mut loaded, true) {
                        send(json!({"jsonrpc": "2.0", "id": message["id"], "result": []}));
                        if refresh {
                            send(json!({"jsonrpc": "2.0", "id": 901,
                                        "method": "workspace/inlayHint/refresh"}));
                        }
                        continue;
                    }
                    let mut hints = Vec::new();
                    for (line, content) in text.lines().enumerate() {
                        if let Some(at) = content.find("let ") {
                            let name = content[at + 4..]
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '_')
                                .count();
                            hints.push(json!({
                                "position": {"line": line, "character": at + 4 + name},
                                "label": ": i32", "kind": 1,
                            }));
                        }
                        if let Some(at) = content.find("add(") {
                            hints.push(json!({
                                "position": {"line": line, "character": at + 4},
                                "label": [{"value": "a"}, {"value": ":"}], "kind": 2,
                                "paddingRight": true,
                            }));
                        }
                    }
                    Value::Array(hints)
                }
                "workspace/executeCommand" => {
                    let args = &params["arguments"];
                    let target = args[0].as_str().unwrap_or_default();
                    let line = args[1].as_u64().unwrap_or_default() as usize;
                    send(
                        json!({"jsonrpc": "2.0", "id": 900, "method": "workspace/applyEdit",
                        "params": {"label": "Mark", "edit": {"changes": {target: [
                            {"range": range(line, 0, line, 0), "newText": "// marked\n"},
                        ]}}}}),
                    );
                    Value::Null
                }
                "textDocument/hover" => json!({"contents": {
                    "kind": "markdown",
                    "value": "```rust\nfn main()\n```\n\nThe entry point.",
                }}),
                "textDocument/definition" => {
                    json!({"uri": uri, "range": range(0, 3, 0, 7)})
                }
                "textDocument/references" => json!([
                    {"uri": uri, "range": range(0, 3, 0, 7)},
                    {"uri": uri, "range": range(2, 4, 2, 7)},
                ]),
                "textDocument/rename" => {
                    let name = params["newName"].as_str().unwrap();
                    let other = path_to_uri(&root.join("b.rs"));
                    json!({"documentChanges": [
                        {"textDocument": {"uri": uri, "version": null},
                         "edits": [{"range": range(0, 3, 0, 7), "newText": name}]},
                        {"textDocument": {"uri": other, "version": null},
                         "edits": [{"range": range(0, 0, 0, 4), "newText": name}]},
                    ]})
                }
                "textDocument/completion" => json!({"isIncomplete": false, "items": [
                    {"label": "println!", "kind": 3, "detail": "macro",
                     "insertText": "println!(\"$1\")$0", "insertTextFormat": 2},
                    {"label": "print", "kind": 3, "detail": "fn print()"},
                    {"label": "main", "kind": 3},
                ]}),
                "textDocument/signatureHelp" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let line = position["line"].as_u64().unwrap() as usize;
                    let col = position["character"].as_u64().unwrap() as usize;
                    let before: String = text
                        .lines()
                        .nth(line)
                        .unwrap_or_default()
                        .chars()
                        .take(col)
                        .collect();
                    match before.rfind('(') {
                        Some(open) if !before[open..].contains(')') => {
                            let commas = before[open..].matches(',').count();
                            json!({
                                "signatures": [{
                                    "label": "fn add(a: i32, b: i32)",
                                    "parameters": [{"label": [7, 13]}, {"label": [15, 21]}],
                                }],
                                "activeSignature": 0,
                                "activeParameter": commas,
                            })
                        }
                        _ => Value::Null,
                    }
                }
                // Each `fn` to before its `}`, and a comment block above it.
                "textDocument/foldingRange" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let lines: Vec<&str> = text.lines().collect();
                    let mut ranges = Vec::new();
                    for (line, content) in lines.iter().enumerate() {
                        if content.starts_with("fn ")
                            && let Some(end) =
                                (line..lines.len()).find(|&l| lines[l].starts_with('}'))
                            && end > line + 1
                        {
                            ranges.push(json!({"startLine": line, "endLine": end - 1}));
                        }
                    }
                    if lines.len() > 1 && lines[0].starts_with("//") && lines[1].starts_with("//") {
                        ranges.push(json!({"startLine": 0, "endLine": 1, "kind": "comment"}));
                    }
                    Value::Array(ranges)
                }
                // The word at the position, then its line from the first
                // non-blank char: one the local steps don't make on their own
                // is the whole line, with its indentation.
                // Each `RED` is red, `GREY` half grey.
                "textDocument/documentColor" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let mut colors = Vec::new();
                    for (line, content) in text.lines().enumerate() {
                        for (name, value) in [
                            ("RED", [1.0, 0.0, 0.0, 1.0]),
                            ("GREY", [0.5, 0.5, 0.5, 0.5]),
                        ] {
                            for (at, _) in content.match_indices(name) {
                                let at = content[..at].chars().count();
                                colors.push(json!({
                                    "range": {
                                        "start": {"line": line, "character": at},
                                        "end": {"line": line, "character": at + name.len()},
                                    },
                                    "color": {"red": value[0], "green": value[1], "blue": value[2], "alpha": value[3]},
                                }));
                            }
                        }
                    }
                    Value::Array(colors)
                }
                "textDocument/selectionRange" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let at = &params["positions"][0];
                    let (line, col) = (
                        at["line"].as_u64().unwrap_or(0) as usize,
                        at["character"].as_u64().unwrap_or(0) as usize,
                    );
                    let content = text.lines().nth(line).unwrap_or_default();
                    let word = |c: char| c.is_alphanumeric() || c == '_';
                    let chars: Vec<char> = content.chars().collect();
                    let start = (0..col.min(chars.len()))
                        .rev()
                        .take_while(|&i| word(chars[i]))
                        .last()
                        .unwrap_or(col);
                    let end = (col..chars.len())
                        .find(|&i| !word(chars[i]))
                        .unwrap_or(chars.len());
                    let range = |l: usize, a: usize, b: usize| json!({"start": {"line": l, "character": a}, "end": {"line": l, "character": b}});
                    json!([{
                        "range": range(line, start, end),
                        "parent": {"range": range(line, 0, chars.len())},
                    }])
                }
                "textDocument/documentSymbol" => {
                    symbols(texts.get(&uri).map(String::as_str).unwrap_or_default())
                }
                "textDocument/formatting" => {
                    let text = texts.get(&uri).cloned().unwrap_or_default();
                    let lines = text.lines().count();
                    json!([{"range": range(0, 0, lines, 0), "newText": text.replace("( ", "(")}])
                }
                _ if message.get("id").is_none() => continue,
                _ => Value::Null,
            };
            send(json!({"jsonrpc": "2.0", "id": message["id"], "result": result}));
        }
    }
}
