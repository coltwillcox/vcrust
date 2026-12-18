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
