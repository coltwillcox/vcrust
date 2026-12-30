//! Starting a server for a language, and what the client tells it it can do.

use super::*;

impl Lsp {
    /// Config for `path`'s language (or `.extension`), and the server id for
    /// it.
    pub(super) fn config_for(&self, path: &Path) -> Option<(usize, String)> {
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
                for path in server.published.drain() {
                    self.diagnostics.remove(&path);
                }
            }
        }
        self.docs.clear();
    }

    /// Config `index`'s server, started if needed.
    pub(super) fn server_for(&mut self, index: usize) -> Option<usize> {
        if let Some(&server) = self.started.get(&index) {
            return server;
        }
        let config = &self.configs[index];
        let id = self.servers.len();
        let program = rpc::Program {
            command: &config.command,
            args: &config.args,
            env: &config.env,
            root: &self.root,
        };
        let spawned = rpc::Process::spawn(
            program,
            rpc::Transport::Stdio,
            &format!("lsp-{id}"),
            self.tx.clone(),
            move |incoming| AppEvent::Lsp(id, incoming),
        );
        let server = match spawned {
            Ok(process) => {
                let process = process.with_farewell(json!({"jsonrpc": "2.0", "method": "exit"}));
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
                    published: HashSet::new(),
                });
                Some(id)
            }
            Err(_) => None,
        };
        self.started.insert(index, server);
        server
    }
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
            "symbol": {},
            // Servers report hint and lens changes only if asked.
            "inlayHint": {"refreshSupport": true},
            "semanticTokens": {"refreshSupport": true},
            "codeLens": {"refreshSupport": true},
        },
        "textDocument": {
            "synchronization": {"didSave": true, "dynamicRegistration": false},
            "publishDiagnostics": {"relatedInformation": false, "versionSupport": false},
            "hover": {"contentFormat": ["plaintext", "markdown"]},
            "definition": {"linkSupport": true},
            "references": {},
            "callHierarchy": {"dynamicRegistration": false},
            // Over our own highlighting, which keeps strings and comments.
            "semanticTokens": {
                "dynamicRegistration": false,
                "requests": {"full": true, "range": false},
                "tokenTypes": [
                    "namespace", "type", "class", "enum", "interface", "struct",
                    "typeParameter", "parameter", "variable", "property", "enumMember",
                    "event", "function", "method", "macro", "keyword", "modifier",
                    "comment", "string", "number", "regexp", "operator", "decorator",
                    "label",
                ],
                "tokenModifiers": [
                    "declaration", "definition", "readonly", "static", "deprecated",
                    "abstract", "async", "modification", "documentation",
                    "defaultLibrary",
                ],
                "formats": ["relative"],
                "overlappingTokenSupport": false,
                "multilineTokenSupport": false,
                "augmentsSyntaxTokens": true,
            },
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
            "codeLens": {},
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
        // rust-analyzer's lenses run commands the client carries out: a
        // runnable (▶ Run, Run Tests) and a list of places (implementations).
        "experimental": {"commands": {"commands": [
            "rust-analyzer.runSingle",
            "rust-analyzer.debugSingle",
            "rust-analyzer.showReferences",
        ]}},
    })
}
