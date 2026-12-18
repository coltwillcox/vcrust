//! A process speaking JSON messages framed by `Content-Length` headers, as
//! language servers and debug adapters do: over its stdio, or over a TCP
//! port it listens on. One thread writes, another reads and sends each
//! message as an app event.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

use crate::events::AppEvent;

/// What a reader thread reports.
#[derive(Debug)]
pub enum Incoming {
    /// A response, notification or request from the other side.
    Message(Value),
    /// The process exited or its output closed.
    Exited,
}

/// What to run.
pub struct Program<'a> {
    pub command: &'a str,
    pub args: &'a [String],
    pub env: &'a [(String, String)],
    /// Its working folder.
    pub root: &'a Path,
}

/// How messages travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transport {
    Stdio,
    /// A port on localhost the process listens on once started.
    Tcp(u16),
}

/// How long a TCP process has to start listening.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A running process.
pub struct Process {
    child: Child,
    out: Sender<Value>,
    /// Sent before it is killed, as LSP's `exit`.
    farewell: Option<Value>,
}

impl Process {
    /// Starts `program`; each message arrives as the app event `wrap` makes
    /// of it. `name` names the threads.
    pub fn spawn(
        program: Program,
        transport: Transport,
        name: &str,
        tx: Sender<AppEvent>,
        wrap: impl Fn(Incoming) -> AppEvent + Send + 'static,
    ) -> io::Result<Self> {
        let start = |command: &str| {
            let piped = transport == Transport::Stdio;
            Command::new(command)
                .args(program.args)
                .envs(program.env.iter().map(|(k, v)| (k, v)))
                .current_dir(program.root)
                .stdin(if piped { Stdio::piped() } else { Stdio::null() })
                .stdout(if piped { Stdio::piped() } else { Stdio::null() })
                // Logs are unused.
                .stderr(Stdio::null())
                .spawn()
        };
        let mut child = match start(program.command) {
            // On Windows npm installs servers as `.cmd`, found only by full
            // name.
            Err(err) if err.kind() == io::ErrorKind::NotFound && cfg!(windows) => {
                start(&format!("{}.cmd", program.command))?
            }
            result => result?,
        };
        let (out, queue) = mpsc::channel::<Value>();
        match transport {
            Transport::Stdio => {
                let stdin = child.stdin.take().expect("piped stdin");
                let stdout = child.stdout.take().expect("piped stdout");
                write_thread(name, stdin, queue)?;
                read_thread(name, stdout, tx, wrap)?;
            }
            Transport::Tcp(port) => {
                let name = name.to_string();
                thread::Builder::new()
                    .name(format!("{name}-connect"))
                    .spawn(move || {
                        let Some(stream) = connect(port) else {
                            let _ = tx.send(wrap(Incoming::Exited));
                            return;
                        };
                        let Ok(writer) = stream.try_clone() else {
                            let _ = tx.send(wrap(Incoming::Exited));
                            return;
                        };
                        if write_thread(&name, writer, queue).is_ok() {
                            pump(stream, &tx, &wrap);
                        }
                        let _ = tx.send(wrap(Incoming::Exited));
                    })?;
            }
        }
        Ok(Self {
            child,
            out,
            farewell: None,
        })
    }

    /// A message sent before it is killed.
    pub fn with_farewell(mut self, message: Value) -> Self {
        self.farewell = Some(message);
        self
    }

    pub fn send(&self, message: Value) {
        let _ = self.out.send(message);
    }

    /// Says farewell, then kills, ahead of the drop.
    pub fn stop(&mut self) {
        if let Some(message) = self.farewell.clone() {
            self.send(message);
        }
        let _ = self.child.kill();
    }
}

impl Drop for Process {
    /// Says farewell, then kills.
    fn drop(&mut self) {
        self.stop();
        let _ = self.child.wait();
    }
}

/// Connects to `port` on localhost, retrying while the process starts.
fn connect(port: u16) -> Option<TcpStream> {
    let deadline = Instant::now() + CONNECT_TIMEOUT;
    loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(stream) => return Some(stream),
            Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
            Err(_) => return None,
        }
    }
}

/// Writes each queued message, framed, until the queue or the pipe closes.
fn write_thread(
    name: &str,
    mut writer: impl Write + Send + 'static,
    queue: Receiver<Value>,
) -> io::Result<()> {
    thread::Builder::new()
        .name(format!("{name}-out"))
        .spawn(move || {
            for message in queue {
                let body = message.to_string();
                let frame = format!("Content-Length: {}\r\n\r\n{body}", body.len());
                if writer.write_all(frame.as_bytes()).is_err() || writer.flush().is_err() {
                    return;
                }
            }
        })?;
    Ok(())
}

/// Reads messages until the output closes, then reports the exit.
fn read_thread(
    name: &str,
    reader: impl Read + Send + 'static,
    tx: Sender<AppEvent>,
    wrap: impl Fn(Incoming) -> AppEvent + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name(format!("{name}-in"))
        .spawn(move || {
            pump(reader, &tx, &wrap);
            let _ = tx.send(wrap(Incoming::Exited));
        })?;
    Ok(())
}

/// Sends each message read as an event, until the end or the app is gone.
fn pump(reader: impl Read, tx: &Sender<AppEvent>, wrap: &impl Fn(Incoming) -> AppEvent) {
    let mut reader = BufReader::new(reader);
    while let Some(message) = read_message(&mut reader) {
        if tx.send(wrap(Incoming::Message(message))).is_err() {
            return;
        }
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
