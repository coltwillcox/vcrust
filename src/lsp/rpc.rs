//! A language server's process and the JSON-RPC it speaks over stdio: each
//! message a `Content-Length` header and a JSON body. A thread writes what
//! is sent, in order; another reads what comes, each message an app event.

use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
};

use serde_json::Value;

use crate::events::AppEvent;

/// What a server's reader thread reports.
#[derive(Debug)]
pub enum Incoming {
    /// A message: a response, a notification, or a request of the server's.
    Message(Value),
    /// The server ended (or its output could not be read any more).
    Exited,
}

/// A running server: its process, and where messages to it go.
pub struct Process {
    child: Child,
    out: Sender<Value>,
}

impl Process {
    /// Starts `command` in `root`; its messages come as [`AppEvent::Lsp`]
    /// with `server`.
    pub fn spawn(
        command: &str,
        args: &[String],
        env: &[(String, String)],
        root: &Path,
        server: usize,
        tx: Sender<AppEvent>,
    ) -> io::Result<Self> {
        let start = |command: &str| {
            Command::new(command)
                .args(args)
                .envs(env.iter().map(|(k, v)| (k, v)))
                .current_dir(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                // Servers log there; nobody would read it.
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = match start(command) {
            // npm installs its servers on Windows as `.cmd` scripts, which
            // are only found by their full name.
            Err(err) if err.kind() == io::ErrorKind::NotFound && cfg!(windows) => {
                start(&format!("{command}.cmd"))?
            }
            result => result?,
        };
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");

        let (out, queue) = mpsc::channel::<Value>();
        thread::Builder::new()
            .name(format!("lsp-{server}-out"))
            .spawn(move || {
                for message in queue {
                    let body = message.to_string();
                    let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
                    if stdin.write_all(frame.as_bytes()).is_err() || stdin.flush().is_err() {
                        return;
                    }
                }
            })?;
        thread::Builder::new()
            .name(format!("lsp-{server}-in"))
            .spawn(move || {
                let mut reader = BufReader::new(stdout);
                while let Some(message) = read_message(&mut reader) {
                    if tx
                        .send(AppEvent::Lsp(server, Incoming::Message(message)))
                        .is_err()
                    {
                        return;
                    }
                }
                let _ = tx.send(AppEvent::Lsp(server, Incoming::Exited));
            })?;
        Ok(Self { child, out })
    }

    pub fn send(&self, message: Value) {
        let _ = self.out.send(message);
    }
}

impl Drop for Process {
    /// Asks the server to exit, then makes sure it does.
    fn drop(&mut self) {
        self.send(serde_json::json!({"jsonrpc": "2.0", "method": "exit"}));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads one message: headers up to a blank line, then the body their
/// `Content-Length` gives. Lines before a header that are not one (a server
/// printing to stdout) are skipped. `None` at the end of the stream.
pub fn read_message(reader: &mut impl BufRead) -> Option<Value> {
    loop {
        let mut length = None;
        let mut line = String::new();
        loop {
            line.clear();
            if reader.read_line(&mut line).ok()? == 0 {
                return None;
            }
            let header = line.trim_end();
            if header.is_empty() {
                if length.is_some() {
                    break;
                }
                continue;
            }
            if let Some((name, value)) = header.split_once(':')
                && name.eq_ignore_ascii_case("content-length")
            {
                length = value.trim().parse::<usize>().ok();
            }
        }
        let mut body = vec![0; length?];
        reader.read_exact(&mut body).ok()?;
        // A body that is not JSON is skipped, as a stray line would be.
        if let Ok(message) = serde_json::from_slice(&body) {
            return Some(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_past_noise() {
        let body = r#"{"id":1,"result":null}"#;
        let stream = format!(
            "running 1 test\nContent-Length: {}\r\nContent-Type: x\r\n\r\n{body}\
             Content-Length: 2\r\n\r\n{{}}",
            body.len()
        );
        let mut reader = io::Cursor::new(stream.into_bytes());
        assert_eq!(
            read_message(&mut reader),
            Some(serde_json::json!({"id": 1, "result": null}))
        );
        assert_eq!(read_message(&mut reader), Some(serde_json::json!({})));
        assert_eq!(read_message(&mut reader), None);
    }
}
