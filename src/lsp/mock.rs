//! A mock server for tests: the test binary itself, run as
//! `mock_language_server` with `VCRUST_MOCK_LSP`. Reports `bad` as an error and
//! `meh` as a warning, and gives fixed answers.

use std::io::{BufReader, Write};

use serde_json::{Value, json};

use super::{ServerConfig, path_to_uri, uri_to_path};
use crate::rpc;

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

/// Top-level `fn`s: name, line, the name's column, and the line of the next
/// column-0 `}` (or its own).
fn functions(text: &str) -> Vec<(String, usize, usize, usize)> {
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .enumerate()
        .filter_map(|(line, content)| {
            let rest = content.strip_prefix("fn ")?;
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let end = (line..lines.len())
                .find(|&l| lines[l].starts_with('}') || lines[l].ends_with('}'))
                .unwrap_or(line);
            Some((name, line, 3, end))
        })
        .collect()
}

/// A `CallHierarchyItem` for a function of `functions`, with `data` to be
/// sent back.
fn call_item(uri: &str, (name, line, col, end): &(String, usize, usize, usize)) -> Value {
    json!({
        "name": name, "kind": 12, "detail": format!("fn {name}()"), "uri": uri,
        "range": range(*line, 0, *end, 1),
        "selectionRange": range(*line, *col, *line, col + name.len()),
        "data": {"mock": name},
    })
}

/// Tokens, relative, columns in UTF-16 units: `let mut` names (mutable, at
/// each use as a word), `name!(` macros, `trait` names, `'a` lifetimes,
/// `unsafe_call(` (unsafe) and `fn` (a keyword).
fn semantic_tokens(text: &str) -> Vec<u64> {
    let units = |s: &str| s.encode_utf16().count();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mutable: Vec<String> = text
        .match_indices("let mut ")
        .map(|(at, _)| text[at + 8..].chars().take_while(|&c| word(c)).collect())
        .collect();
    let mut found: Vec<(usize, usize, usize, u64, u64)> = Vec::new();
    for (line, content) in text.lines().enumerate() {
        let mut at = 0;
        while at < content.len() {
            let rest = &content[at..];
            let c = rest.chars().next().unwrap();
            let before = content[..at].chars().next_back();
            if word(c) && !before.is_some_and(word) {
                let name: String = rest.chars().take_while(|&c| word(c)).collect();
                let after = &rest[name.len()..];
                let previous = content[..at].trim_end();
                let kind = if mutable.contains(&name) {
                    Some((0, 0b010))
                } else if after.starts_with("!(") {
                    Some((1, 0))
                } else if previous.ends_with("trait") {
                    Some((2, 0))
                } else if name == "unsafe_call" {
                    Some((4, 0b100))
                } else if name == "fn" {
                    Some((5, 0))
                } else {
                    None
                };
                if let Some((kind, modifiers)) = kind {
                    found.push((line, units(&content[..at]), units(&name), kind, modifiers));
                }
                at += name.len();
                continue;
            }
            if c == '\'' && rest[1..].starts_with(|c: char| c.is_ascii_lowercase()) {
                let name: String = rest[1..].chars().take_while(|&c| word(c)).collect();
                if !rest[1 + name.len()..].starts_with('\'') {
                    found.push((line, units(&content[..at]), 1 + units(&name), 3, 0));
                    at += 1 + name.len();
                    continue;
                }
            }
            at += c.len_utf8();
        }
    }
    let (mut last_line, mut last_start) = (0, 0);
    let mut data = Vec::new();
    for (line, start, length, kind, modifiers) in found {
        let delta_start = if line == last_line {
            start - last_start
        } else {
            start
        };
        data.extend([
            (line - last_line) as u64,
            delta_start as u64,
            length as u64,
            kind,
            modifiers,
        ]);
        (last_line, last_start) = (line, start);
    }
    data
}

/// Where `name(` is called in lines `from..=to` of `text`, as a word.
fn calls_of(text: &str, name: &str, from: usize, to: usize) -> Vec<Value> {
    let call = format!("{name}(");
    let mut found = Vec::new();
    for (line, content) in text.lines().enumerate().take(to + 1).skip(from) {
        for (at, _) in content.match_indices(&call) {
            let before = content[..at].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let col = content[..at].chars().count();
            found.push(range(line, col, line, col + name.len()));
        }
    }
    found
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
    // As `loaded`, for semantic tokens.
    let mut tokens_loaded = false;
    let mut tokens_refresh = false;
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
                tokens_refresh =
                    params["capabilities"]["workspace"]["semanticTokens"]["refreshSupport"] == true;
                json!({"capabilities": {
                    "positionEncoding": "utf-16",
                    "textDocumentSync": 1,
                    "hoverProvider": true,
                    "definitionProvider": true,
                    "referencesProvider": true,
                    "callHierarchyProvider": true,
                    "semanticTokensProvider": {
                        "legend": {
                            "tokenTypes": ["variable", "macro", "interface", "lifetime",
                                           "function", "keyword"],
                            "tokenModifiers": ["declaration", "mutable", "unsafe"],
                        },
                        "full": true,
                    },
                    "renameProvider": true,
                    "completionProvider": {"triggerCharacters": ["."]},
                    "signatureHelpProvider": {"triggerCharacters": ["(", ","]},
                    "documentFormattingProvider": true,
                    "documentSymbolProvider": true,
                    "workspaceSymbolProvider": true,
                    "codeLensProvider": {"resolveProvider": true},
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
                // As a server that crashes.
                if text.contains("crash the server") {
                    return;
                }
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
                        && let Some(end) = (line..lines.len()).find(|&l| lines[l].starts_with('}'))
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
            // Top-level symbols of the workspace's .rs files (open ones as
            // edited) whose names contain the query, any case.
            "workspace/symbol" => {
                let query = params["query"].as_str().unwrap_or_default().to_lowercase();
                let mut found = Vec::new();
                let mut paths: Vec<std::path::PathBuf> = std::fs::read_dir(&root)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|e| e == "rs"))
                    .collect();
                paths.sort();
                for path in paths {
                    let uri = path_to_uri(&path);
                    let text = match texts.get(&uri) {
                        Some(text) => text.clone(),
                        None => std::fs::read_to_string(&path).unwrap_or_default(),
                    };
                    for symbol in symbols(&text).as_array().unwrap() {
                        let name = symbol["name"].as_str().unwrap_or_default();
                        if !name.to_lowercase().contains(&query) {
                            continue;
                        }
                        found.push(json!({
                            "name": name,
                            "kind": symbol["kind"],
                            "containerName": "mock",
                            "location": {"uri": uri, "range": symbol["selectionRange"]},
                        }));
                    }
                }
                Value::Array(found)
            }
            // As rust-analyzer's: `▶ Run` over each `fn`, resolved, its cargo
            // line in the folder; over each `struct`, one to resolve to its
            // implementations (the `impl` lines naming it).
            "textDocument/codeLens" => {
                let text = texts.get(&uri).cloned().unwrap_or_default();
                let mut lenses = Vec::new();
                for (line, content) in text.lines().enumerate() {
                    let range = range(line, 0, line, 2);
                    if let Some(rest) = content.strip_prefix("fn ") {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        lenses.push(json!({"range": range, "command": {
                            "title": "\u{25b6}\u{fe0e} Run ",
                            "command": "rust-analyzer.runSingle",
                            "arguments": [{"label": format!("run {name}"), "kind": "shell", "args": {
                                "cwd": root, "program": "echo", "args": ["ran", name],
                            }}],
                        }}));
                    } else if content.starts_with("struct ") {
                        lenses.push(json!({"range": range, "data": {"uri": uri, "line": line}}));
                    }
                }
                Value::Array(lenses)
            }
            "codeLens/resolve" => {
                let uri = params["data"]["uri"].as_str().unwrap_or_default();
                let line = params["data"]["line"].as_u64().unwrap_or(0) as usize;
                let text = texts.get(uri).cloned().unwrap_or_default();
                let name: String = text.lines().nth(line).unwrap_or_default()["struct ".len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric())
                    .collect();
                let places: Vec<Value> = text
                    .lines()
                    .enumerate()
                    .filter(|(_, l)| l.starts_with("impl ") && l.contains(&format!(" {name} ")))
                    .map(|(l, content)| json!({"uri": uri, "range": range(l, 0, l, content.len())}))
                    .collect();
                let title = match places.len() {
                    1 => "1 implementation".to_string(),
                    n => format!("{n} implementations"),
                };
                json!({"range": params["range"], "command": {
                    "title": title,
                    "command": "rust-analyzer.showReferences",
                    "arguments": [uri, params["range"]["start"], places],
                }})
            }
            "textDocument/documentSymbol" => {
                symbols(texts.get(&uri).map(String::as_str).unwrap_or_default())
            }
            // A file with `loading` gets none at first, then a refresh.
            "textDocument/semanticTokens/full" => {
                let text = texts.get(&uri).cloned().unwrap_or_default();
                if text.contains("loading") && !std::mem::replace(&mut tokens_loaded, true) {
                    send(json!({"jsonrpc": "2.0", "id": message["id"],
                                "result": {"data": []}}));
                    if tokens_refresh {
                        send(json!({"jsonrpc": "2.0", "id": 902,
                                    "method": "workspace/semanticTokens/refresh"}));
                    }
                    continue;
                }
                json!({"data": semantic_tokens(&text)})
            }
            // The function named at the cursor, at its definition or a call.
            "textDocument/prepareCallHierarchy" => {
                let text = texts.get(&uri).cloned().unwrap_or_default();
                let line = position["line"].as_u64().unwrap_or(0) as usize;
                let col = position["character"].as_u64().unwrap_or(0) as usize;
                let chars: Vec<char> = text.lines().nth(line).unwrap_or_default().chars().collect();
                let word = |c: &char| c.is_alphanumeric() || *c == '_';
                let start = (0..col.min(chars.len()))
                    .rev()
                    .take_while(|&i| word(&chars[i]))
                    .last()
                    .unwrap_or(col);
                let name: String = chars[start.min(chars.len())..]
                    .iter()
                    .take_while(|c| word(c))
                    .collect();
                match functions(&text).iter().find(|f| f.0 == name) {
                    Some(function) => json!([call_item(&uri, function)]),
                    None => Value::Null,
                }
            }
            // Items without the `data` they were given have no calls.
            "callHierarchy/incomingCalls" | "callHierarchy/outgoingCalls" => {
                let item = &params["item"];
                let uri = item["uri"].as_str().unwrap_or_default().to_string();
                let text = texts.get(&uri).cloned().unwrap_or_default();
                let all = functions(&text);
                let name = item["data"]["mock"].as_str().unwrap_or_default();
                let mut calls = Vec::new();
                if let Some(target) = all.iter().find(|f| f.0 == name) {
                    for other in &all {
                        let (ranges, key, who) = if method.ends_with("incomingCalls") {
                            (calls_of(&text, name, other.1 + 1, other.3), "from", other)
                        } else {
                            (
                                calls_of(&text, &other.0, target.1 + 1, target.3),
                                "to",
                                other,
                            )
                        };
                        if !ranges.is_empty() {
                            calls.push(json!({key: call_item(&uri, who), "fromRanges": ranges}));
                        }
                    }
                }
                Value::Array(calls)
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
