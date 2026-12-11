//! A language server process speaking JSON-RPC over stdio. One thread writes,
//! another reads and sends each message as an app event.

use std::{
    io::{self, BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Sender},
    thread,
};

use serde_json::Value;

use crate::events::AppEvent;

/// What a reader thread reports.
#[derive(Debug)]
pub enum Incoming {
    /// A response, notification or server request.
    Message(Value),
    /// The server exited or its output closed.
    Exited,
}

/// A running server.
pub struct Process {
    child: Child,
    out: Sender<Value>,
}

impl Process {
    /// Starts `command` in `root`; messages arrive as [`AppEvent::Lsp`].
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
                // Server logs are unused.
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = match start(command) {
            // On Windows npm installs servers as `.cmd`, found only by full
            // name.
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

    /// Sends `exit`, then kills, ahead of the drop.
    pub fn stop(&mut self) {
        self.send(serde_json::json!({"jsonrpc": "2.0", "method": "exit"}));
        let _ = self.child.kill();
    }
}

impl Drop for Process {
    /// Sends `exit`, then kills.
    fn drop(&mut self) {
        self.send(serde_json::json!({"jsonrpc": "2.0", "method": "exit"}));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Reads one message. Non-header lines (stray stdout) are skipped. `None` at
/// end of stream.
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
        // Skip non-JSON bodies.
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
