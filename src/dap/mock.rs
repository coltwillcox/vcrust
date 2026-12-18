//! A mock debug adapter for tests: the test binary itself, run as
//! `mock_debug_adapter` with `VCRUST_MOCK_DAP`. Prints a banner, answers
//! `initialize` with conditions, hit counts and logpoints, asks the client
//! to run something in a terminal (to be declined), and exits on
//! `disconnect`.

use std::io::{BufReader, Write};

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

#[test]
fn mock_debug_adapter() {
    if std::env::var_os("VCRUST_MOCK_DAP").is_none() {
        return;
    }
    let mut reader = BufReader::new(std::io::stdin());
    let mut seq = 0;
    let mut next = || {
        seq += 1;
        seq
    };
    let respond = |seq: i64, request: &Value, body: Value| {
        send(json!({
            "seq": seq,
            "type": "response",
            "request_seq": request["seq"],
            "success": true,
            "command": request["command"],
            "body": body,
        }))
    };
    // `initialize`, answered once runInTerminal is declined.
    let mut initialize = None;
    while let Some(message) = rpc::read_message(&mut reader) {
        if message["type"] == "response" {
            if message["command"] == "runInTerminal"
                && message["success"] == false
                && let Some(request) = initialize.take()
            {
                respond(
                    next(),
                    &request,
                    json!({
                        "supportsConditionalBreakpoints": true,
                        "supportsHitConditionalBreakpoints": true,
                        "supportsLogPoints": true,
                        "supportsConfigurationDoneRequest": true,
                    }),
                );
            }
            continue;
        }
        match message["command"].as_str().unwrap_or_default() {
            "initialize" => {
                send(json!({"seq": next(), "type": "event", "event": "output",
                    "body": {"category": "console", "output": "Mock Adapter 1.0\nmore\n"}}));
                send(
                    json!({"seq": next(), "type": "request", "command": "runInTerminal",
                    "arguments": {"args": ["true"]}}),
                );
                initialize = Some(message);
            }
            "disconnect" => {
                respond(next(), &message, Value::Null);
                return;
            }
            _ => respond(next(), &message, Value::Null),
        }
    }
}
