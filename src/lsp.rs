//! Language servers: one process each, started when a file of its language
//! opens, kept in sync with open files. Answers arrive as app events. Known
//! servers run from `PATH` (`rust-analyzer` first); missing ones are skipped.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use serde_json::{Value, json};

use crate::{editor::Editor, events::AppEvent, language};

mod config;
mod convert;
mod hints;
mod messages;
#[cfg(test)]
pub mod mock;
mod semantic;
mod server;
#[cfg(test)]
mod tests;

pub use config::*;
pub use convert::*;
pub use hints::*;
pub use semantic::*;

use crate::rpc;
pub use crate::rpc::Incoming;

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
    /// The function at `line`, for a call hierarchy peek.
    PrepareCallHierarchy {
        path: PathBuf,
        line: usize,
    },
    /// The callers (or `outgoing`, calls) of the call hierarchy node at
    /// `node` (the root's: empty), for the tree of `generation`.
    Calls {
        node: Vec<usize>,
        outgoing: bool,
        generation: u64,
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
    /// `path`'s semantic tokens at `revision`.
    SemanticTokens {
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
    /// Symbols across the workspace matching `query`, for `#` in Ctrl+P.
    WorkspaceSymbols {
        query: String,
    },
    /// `path`'s code lenses at `revision`.
    CodeLens {
        path: PathBuf,
        revision: u64,
    },
    /// Lens `index` of `path`'s set `generation`, to resolve.
    CodeLensResolve {
        path: PathBuf,
        generation: u64,
        index: usize,
    },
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
    /// `workspace/semanticTokens/refresh`: re-request all semantic tokens.
    SemanticTokensRefresh,
    /// `workspace/codeLens/refresh`: re-request all lenses.
    CodeLensRefresh,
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
    /// Files it sent diagnostics for, open or not.
    published: HashSet<PathBuf>,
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
        let closed: Vec<(PathBuf, _)> = self
            .docs
            .extract_if(|path, _| !open.contains(path))
            .collect();
        for (path, doc) in closed {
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

    /// Sends `method` to every running server offering `capability`, each
    /// answer arriving as its own [`Update::Response`]. Returns how many were
    /// asked.
    pub fn request_all(
        &mut self,
        capability: &str,
        method: &str,
        params: Value,
        request: impl Fn() -> Request,
    ) -> usize {
        let mut asked = 0;
        for server in &mut self.servers {
            let offers = match server.state {
                State::Exited => false,
                // Its capabilities are not known yet: asked, queued.
                State::Starting(..) => true,
                State::Ready => !matches!(
                    server.capabilities[capability],
                    Value::Null | Value::Bool(false)
                ),
            };
            if !offers {
                continue;
            }
            let id = server.next_id;
            server.next_id += 1;
            server.pending.insert(id, request());
            server.send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
            asked += 1;
        }
        asked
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

    /// `path`'s diagnostics.
    pub fn diagnostics(&self, path: &Path) -> &[Diagnostic] {
        self.diagnostics.get(path).map_or(&[], Vec::as_slice)
    }

    /// Moves `path`'s diagnostics with `edits` (each with whether it began
    /// at its line's start), as bookmarks move: lines added or removed above
    /// shift them, one on a deleted line goes. Kept until the server sends
    /// new ones, which a check may only do on save.
    pub fn follow_edits(&mut self, path: &Path, edits: &[(crate::buffer::Edit, bool)]) {
        let Some(list) = self.diagnostics.get_mut(path) else {
            return;
        };
        for (edit, at_start) in edits {
            list.retain_mut(|d| {
                let Some(start) = crate::editor::moved_line(d.start.0, edit, *at_start) else {
                    return false;
                };
                let end = crate::editor::moved_line(d.end.0, edit, *at_start).unwrap_or(start);
                d.start.0 = start;
                d.end = if end < start { d.start } else { (end, d.end.1) };
                true
            });
        }
        if list.is_empty() {
            self.diagnostics.remove(path);
        }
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
