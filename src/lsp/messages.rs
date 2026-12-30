//! What servers send: answers, diagnostics, progress and their requests.

use super::*;

impl Lsp {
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
                // Nothing would clear them once fixed.
                for path in server.published.drain() {
                    self.diagnostics.remove(&path);
                }
                let name = server.name.clone();
                self.docs.retain(|_, doc| doc.server != index);
                return vec![
                    Update::Message(format!("{name} stopped")),
                    Update::Progress,
                    Update::Diagnostics,
                ];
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
                    | "workspace/diagnostic/refresh" => Value::Null,
                    "workspace/semanticTokens/refresh" => {
                        server.process.send(json!({
                            "jsonrpc": "2.0", "id": id, "result": null,
                        }));
                        return vec![Update::SemanticTokensRefresh];
                    }
                    "workspace/codeLens/refresh" => {
                        server.process.send(json!({
                            "jsonrpc": "2.0", "id": id, "result": null,
                        }));
                        return vec![Update::CodeLensRefresh];
                    }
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
                            server.published.remove(&path);
                            self.diagnostics.remove(&path);
                        } else {
                            server.published.insert(path.clone());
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
