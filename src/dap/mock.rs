//! A mock debug adapter for tests: the test binary itself, run as
//! `mock_debug_adapter` with `VCRUST_MOCK_DAP`. Prints a banner and asks the
//! client to run something in a terminal (to be declined) before answering
//! `initialize` with conditions, hit counts and logpoints. Debugging, it
//! "runs" the source files it was given breakpoints in: a breakpoint holds
//! on a line with text, the program stops at each in turn, `next` and the
//! steps go a line down (into `inner`, out to `main`), and past the last one
//! it exits with code 0. A program with `fail` in its path will not launch.

use std::{
    collections::BTreeMap,
    io::{BufReader, Write},
};

use serde_json::{Value, json};

use super::AdapterConfig;
use crate::rpc;

/// Runs the mock.
pub fn config() -> AdapterConfig {
    AdapterConfig {
        name: "mock".into(),
        command: std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        args: [
            "--exact",
            "dap::mock::mock_debug_adapter",
            "--nocapture",
            "-q",
        ]
        .map(String::from)
        .to_vec(),
        env: vec![("VCRUST_MOCK_DAP".into(), "1".into())],
    }
}

fn send(message: Value) {
    let body = message.to_string();
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{body}", body.len());
    let _ = out.flush();
}

/// The mock's program: breakpoints by file (1-based lines that hold), and
/// where it is.
#[derive(Default)]
struct Program {
    breakpoints: BTreeMap<String, Vec<u64>>,
    at: Option<(String, u64)>,
    function: &'static str,
    seq: i64,
    /// gdb's `set inferior-tty`: the program's terminal.
    device: Option<String>,
}

impl Program {
    fn next(&mut self) -> i64 {
        self.seq += 1;
        self.seq
    }

    fn event(&mut self, event: &str, body: Value) {
        let seq = self.next();
        send(json!({"seq": seq, "type": "event", "event": event, "body": body}));
    }

    fn respond(&mut self, request: &Value, success: bool, body: Value) {
        let seq = self.next();
        send(json!({
            "seq": seq,
            "type": "response",
            "request_seq": request["seq"],
            "success": success,
            "command": request["command"],
            "message": if success { Value::Null } else { Value::from("no such program") },
            "body": body,
        }));
    }

    fn stop(&mut self, reason: &str) {
        self.event(
            "stopped",
            json!({"reason": reason, "threadId": 1, "allThreadsStopped": true}),
        );
    }

    /// A frame's line: 0 the current, 1 its caller's a line up.
    fn line_of(&self, frame: i64) -> u64 {
        self.at.as_ref().map_or(0, |(_, line)| line - frame as u64)
    }

    fn variables(&self, reference: i64) -> Vec<Value> {
        match reference {
            2000 => vec![json!({"name": "rip", "value": "0x1000", "variablesReference": 0})],
            1000.. if reference % 100 == 0 => {
                let line = self.line_of((reference - 1000) / 100);
                vec![
                    json!({"name": "line", "value": line.to_string(), "type": "u64", "variablesReference": 0}),
                    json!({"name": "point", "value": "Point", "type": "Point", "variablesReference": reference + 1}),
                    json!({"name": "name", "value": format!("\"{}\"", self.function), "type": "&str", "variablesReference": 0}),
                ]
            }
            1000.. => {
                let line = self.line_of((reference - 1001) / 100);
                vec![
                    json!({"name": "x", "value": "1", "type": "i32", "variablesReference": 0}),
                    json!({"name": "y", "value": (line * 2).to_string(), "type": "i32", "variablesReference": 0}),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// On to the next breakpoint after where it is, or the end.
    fn run(&mut self) {
        let after = self.at.clone();
        let next = self
            .breakpoints
            .iter()
            .flat_map(|(path, lines)| lines.iter().map(move |&l| (path.clone(), l)))
            .find(|place| after.as_ref().is_none_or(|at| place > at));
        match next {
            Some(place) => {
                self.at = Some(place);
                self.function = "main";
                self.stop("breakpoint");
            }
            None => {
                self.event("output", json!({"category": "stdout", "output": "bye\n"}));
                self.event("exited", json!({"exitCode": 0}));
                self.event("terminated", json!({}));
            }
        }
    }
}

#[test]
fn mock_debug_adapter() {
    if std::env::var_os("VCRUST_MOCK_DAP").is_none() {
        return;
    }
    let mut reader = BufReader::new(std::io::stdin());
    let mut program = Program::default();
    // `initialize`, answered once runInTerminal is declined.
    let mut initialize = None;
    while let Some(message) = rpc::read_message(&mut reader) {
        if message["type"] == "response" {
            // Its program, run in a terminal (or not): said.
            if message["command"] == "runInTerminal" && initialize.is_none() {
                let said = match message["success"] == true {
                    true => format!("ran in terminal: {}\n", message["body"]["processId"]),
                    false => format!("terminal refused: {}\n", message["message"]),
                };
                program.event("output", json!({"category": "console", "output": said}));
                continue;
            }
            if message["command"] == "runInTerminal"
                && message["success"] == false
                && let Some(request) = initialize.take()
            {
                program.respond(
                    &request,
                    true,
                    json!({
                        "supportsConditionalBreakpoints": true,
                        "supportsHitConditionalBreakpoints": true,
                        "supportsLogPoints": true,
                        "supportsConfigurationDoneRequest": true,
                        "supportsCompletionsRequest": true,
                    }),
                );
                program.event("initialized", json!({}));
            }
            continue;
        }
        let arguments = &message["arguments"];
        match message["command"].as_str().unwrap_or_default() {
            "initialize" => {
                program.event(
                    "output",
                    json!({"category": "console", "output": "Mock Adapter 1.0\nmore\n"}),
                );
                let seq = program.next();
                send(
                    json!({"seq": seq, "type": "request", "command": "runInTerminal",
                    "arguments": {"args": ["true"]}}),
                );
                initialize = Some(message);
            }
            "launch" => {
                let path = arguments["program"].as_str().unwrap_or_default();
                let ok = !path.contains("fail");
                let args = arguments["args"].to_string();
                program.event(
                    "output",
                    json!({"category": "console", "output": format!("launch {path} {args}\n")}),
                );
                program.respond(&message, ok, Value::Null);
                // Asked for a terminal: a program reading a line there.
                if arguments["runInTerminal"] == true {
                    let seq = program.next();
                    let script = "echo hello from the terminal; read x; echo got $x";
                    send(
                        json!({"seq": seq, "type": "request", "command": "runInTerminal",
                        "arguments": {"kind": "integrated", "title": "mock program",
                            "cwd": arguments["cwd"], "args": ["sh", "-c", script],
                            "env": {"MOCK_ENV": "set"}}}),
                    );
                }
            }
            "setBreakpoints" => {
                let path = arguments["source"]["path"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                let text = std::fs::read_to_string(&path).unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                let mut holding = Vec::new();
                let answers: Vec<Value> = arguments["breakpoints"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, b)| {
                        let line = b["line"].as_u64().unwrap_or(0);
                        let holds = lines
                            .get((line as usize).saturating_sub(1))
                            .is_some_and(|l| !l.trim().is_empty());
                        if holds {
                            holding.push(line);
                        }
                        json!({"id": 100 + i, "verified": holds, "line": line})
                    })
                    .collect();
                program.breakpoints.insert(path, holding);
                program.respond(&message, true, json!({"breakpoints": answers}));
            }
            "configurationDone" => {
                program.respond(&message, true, Value::Null);
                // Given a terminal: the program's output goes there.
                if let Some(device) = &program.device {
                    let _ = std::fs::OpenOptions::new()
                        .write(true)
                        .open(device)
                        .and_then(|mut tty| tty.write_all(b"output on the tty\r\n"));
                }
                program.event(
                    "output",
                    json!({"category": "stdout", "output": "hello from "}),
                );
                program.event("output", json!({"category": "stdout", "output": "mock\n"}));
                program.event(
                    "output",
                    json!({"category": "stderr", "output": "warned\n"}),
                );
                program.run();
            }
            "stackTrace" => {
                let (path, line) = program.at.clone().unwrap_or_default();
                // In `inner`, called from `main` a line up; under them all
                // `start`, with no source.
                let mut frames = vec![json!(
                    {"id": 0, "name": program.function, "source": {"path": path}, "line": line, "column": 1}
                )];
                if program.function == "inner" {
                    frames.push(json!(
                        {"id": 1, "name": "main", "source": {"path": path}, "line": line - 1, "column": 1}
                    ));
                }
                frames.push(json!({"id": 9, "name": "start", "line": 0, "column": 0,
                    "presentationHint": "subtle"}));
                program.respond(&message, true, json!({"stackFrames": frames}));
            }
            step @ ("next" | "stepIn" | "stepOut") => {
                program.respond(&message, true, Value::Null);
                if let Some((_, line)) = &mut program.at {
                    *line += 1;
                }
                program.function = match step {
                    "stepIn" => "inner",
                    _ => "main",
                };
                program.stop("step");
            }
            // Frame `f`'s Locals are reference 1000 + 100f: `line` (its
            // line), `point` (+1: x 1, y twice the line) and `name`; its
            // Registers, expensive, 2000.
            "scopes" => {
                let frame = arguments["frameId"].as_i64().unwrap_or(0);
                let scopes = json!([
                    {"name": "Locals", "variablesReference": 1000 + 100 * frame},
                    {"name": "Registers", "variablesReference": 2000, "expensive": true},
                ]);
                program.respond(&message, true, json!({"scopes": scopes}));
            }
            "variables" => {
                let reference = arguments["variablesReference"].as_i64().unwrap_or(0);
                let variables = program.variables(reference);
                program.respond(&message, true, json!({"variables": variables}));
            }
            "evaluate"
                if let Some(device) = arguments["expression"]
                    .as_str()
                    .and_then(|e| e.strip_prefix("set inferior-tty "))
                    && arguments["context"] == "repl" =>
            {
                program.device = Some(device.to_string());
                program.respond(&message, true, json!({"result": ""}));
            }
            "evaluate" => {
                let frame = arguments["frameId"].as_i64().unwrap_or(0);
                let expression = arguments["expression"].as_str().unwrap_or_default();
                // `a.b`: a local's field.
                let mut parts = expression.split('.');
                let mut found = None;
                let mut list = program.variables(1000 + 100 * frame);
                for part in parts.by_ref() {
                    found = list.iter().find(|v| v["name"] == part).cloned();
                    let Some(v) = &found else { break };
                    list = program.variables(v["variablesReference"].as_i64().unwrap_or(0));
                }
                match found.as_ref() {
                    Some(v) => program.respond(
                        &message,
                        true,
                        json!({"result": v["value"], "type": v["type"],
                            "variablesReference": v["variablesReference"]}),
                    ),
                    None => {
                        let seq = program.next();
                        send(
                            json!({"seq": seq, "type": "response", "request_seq": message["seq"],
                            "success": false, "command": "evaluate",
                            "message": format!("no symbol \"{expression}\" in current context")}),
                        );
                    }
                }
            }
            // The locals starting with the word before the cursor.
            "completions" => {
                let text = arguments["text"].as_str().unwrap_or_default();
                let column = arguments["column"].as_u64().unwrap_or(1) as usize;
                let before: String = text.chars().take(column - 1).collect();
                let word = before
                    .rsplit(|c: char| !(c.is_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or_default();
                let targets: Vec<Value> = program
                    .variables(1000)
                    .iter()
                    .filter_map(|v| v["name"].as_str())
                    .filter(|name| name.starts_with(word))
                    .map(|name| json!({"label": name}))
                    .collect();
                program.respond(&message, true, json!({"targets": targets}));
            }
            "threads" => {
                let threads = json!([{"id": 1, "name": "main"}, {"id": 2, "name": "worker"}]);
                program.respond(&message, true, json!({"threads": threads}));
            }
            "continue" => {
                program.respond(&message, true, json!({"allThreadsContinued": true}));
                program.run();
            }
            "pause" => {
                program.respond(&message, true, Value::Null);
                program.stop("pause");
            }
            "disconnect" => {
                program.respond(&message, true, Value::Null);
                return;
            }
            _ => program.respond(&message, true, Value::Null),
        }
    }
}
