//! The integrated terminal: shells in ptys (`portable-pty`), read on their own
//! threads and parsed by `vt100`.

use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, SlavePty, native_pty_system};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::events::AppEvent;

/// What a terminal tab runs.
pub enum Run {
    /// The shell, in this folder.
    Shell(PathBuf),
    /// A program a debug adapter asked for (`runInTerminal`).
    Program {
        args: Vec<String>,
        cwd: PathBuf,
        /// `None` unsets it.
        env: Vec<(String, Option<String>)>,
        title: String,
    },
    /// Nothing yet: a terminal for gdb to give the program it debugs.
    Device { title: String },
}

/// A shell (or a debugged program) and its screen.
pub struct Shell {
    pub id: usize,
    /// Tab name: `bash`, `pwsh`.
    pub name: String,
    parser: Arc<Mutex<vt100::Parser>>,
    /// Shared with the reader, which answers the program's queries.
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    master: Box<dyn MasterPty + Send>,
    /// None for a [`Run::Device`], which holds its terminal open instead.
    killer: Option<Box<dyn ChildKiller + Send + Sync>>,
    _slave: Option<Box<dyn SlavePty + Send>>,
    /// The terminal's device (Unix), for gdb.
    pub device: Option<PathBuf>,
    /// A debugged program's: kept when it ends, its output to read.
    pub keep: bool,
    pub ended: bool,
    /// Set when the reader signals output, cleared when drawn, so a burst is
    /// one event.
    unseen: Arc<AtomicBool>,
    size: (u16, u16),
    /// The shell's process, for its working folder.
    pid: Option<u32>,
}

impl Shell {
    /// Starts `$SHELL` / `%COMSPEC%` in a folder, or a program, or nothing.
    fn spawn(id: usize, run: Run, size: (u16, u16), tx: Sender<AppEvent>) -> io::Result<Self> {
        let (rows, cols) = (size.0.max(1), size.1.max(1));
        let pair = native_pty_system()
            .openpty(PtySize {
                rows,
                cols,
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(io::Error::other)?;
        let settings = crate::settings::current();
        let (command, name) = match &run {
            Run::Shell(dir) => {
                let mut command = if settings.shell.is_empty() {
                    default_shell()
                } else {
                    let mut command = CommandBuilder::new(&settings.shell);
                    command.args(&settings.shell_args);
                    command
                };
                command.cwd(dir);
                (Some(command), shell_name(&settings.shell))
            }
            Run::Program {
                args,
                cwd,
                env,
                title,
            } => {
                let program = args
                    .first()
                    .ok_or_else(|| io::Error::other("nothing to run"))?;
                let mut command = CommandBuilder::new(program);
                command.args(&args[1..]);
                command.cwd(cwd);
                for (key, value) in env {
                    match value {
                        Some(value) => command.env(key, value),
                        None => command.env_remove(key),
                    }
                }
                (Some(command), title.clone())
            }
            Run::Device { title } => (None, title.clone()),
        };
        let (killer, pid, slave, child) = match command {
            Some(mut command) => {
                command.env("TERM", "xterm-256color");
                command.env("COLORTERM", "truecolor");
                command.env("TERM_PROGRAM", "vcrust");
                let child = pair
                    .slave
                    .spawn_command(command)
                    .map_err(io::Error::other)?;
                // So reading ends when the program does.
                drop(pair.slave);
                (
                    Some(child.clone_killer()),
                    child.process_id(),
                    None,
                    Some(child),
                )
            }
            None => (None, None, Some(pair.slave), None),
        };
        #[cfg(unix)]
        let device = pair.master.tty_name();
        #[cfg(not(unix))]
        let device = None;
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = Arc::new(Mutex::new(
            pair.master.take_writer().map_err(io::Error::other)?,
        ));
        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            nonzero(rows),
            nonzero(cols),
            settings.scrollback,
        )));
        let unseen = Arc::new(AtomicBool::new(false));

        let (screen, flag, output_tx) = (Arc::clone(&parser), Arc::clone(&unseen), tx.clone());
        // Answers written by a thread of their own: the reader waiting on
        // the writer, held by a paste the program is not reading while its
        // output goes unread, would wait for ever.
        let (answer_tx, answer_rx) = std::sync::mpsc::channel::<Vec<u8>>();
        let answer = Arc::clone(&writer);
        thread::spawn(move || {
            for replies in answer_rx {
                if let Ok(mut writer) = answer.lock() {
                    let _ = writer.write_all(&replies);
                    let _ = writer.flush();
                }
            }
        });
        thread::spawn(move || {
            let mut buf = [0; 16 * 1024];
            let mut tail = Vec::new();
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        let mut replies = Vec::new();
                        if let Ok(mut parser) = screen.lock() {
                            // Each answered as the screen was when asked.
                            let mut done = 0;
                            for (query, end) in queries(&mut tail, &buf[..n]) {
                                parser.process(&buf[done..end]);
                                done = end;
                                replies.extend(reply(query, parser.screen()));
                            }
                            parser.process(&buf[done..n]);
                        }
                        // As a terminal answers: ConPTY waits for where the
                        // cursor is before it shows anything.
                        if !replies.is_empty() {
                            let _ = answer_tx.send(replies);
                        }
                        if !flag.swap(true, Ordering::AcqRel)
                            && output_tx.send(AppEvent::ShellOutput).is_err()
                        {
                            return;
                        }
                    }
                }
            }
        });
        if let Some(mut child) = child {
            thread::spawn(move || {
                let _ = child.wait();
                let _ = tx.send(AppEvent::ShellExited(id));
            });
        }
        let keep = !matches!(run, Run::Shell(_));

        Ok(Self {
            id,
            name,
            parser,
            writer,
            master: pair.master,
            killer,
            _slave: slave,
            device,
            keep,
            ended: false,
            unseen,
            size: (rows, cols),
            pid,
        })
    }

    /// Its process, if it runs one.
    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    /// The shell's working folder, where the system tells (Linux's `/proc`).
    pub fn cwd(&self) -> Option<std::path::PathBuf> {
        if cfg!(target_os = "linux") {
            std::fs::read_link(format!("/proc/{}/cwd", self.pid?)).ok()
        } else {
            None
        }
    }

    /// Sends input and scrolls to the bottom.
    pub fn write(&mut self, bytes: &[u8]) {
        if let Ok(mut parser) = self.parser.lock() {
            parser.screen_mut().set_scrollback(0);
        }
        if let Ok(mut writer) = self.writer.lock() {
            let _ = writer.write_all(bytes);
            let _ = writer.flush();
        }
    }

    /// Pastes, bracketed if the program asked.
    pub fn paste(&mut self, text: &str) {
        let bracketed = self.with_screen(|screen| screen.bracketed_paste());
        self.write(pasted(text, bracketed).as_bytes());
    }

    /// Resizes to `rows` by `cols`.
    pub fn resize(&mut self, rows: u16, cols: u16) {
        let (rows, cols) = (rows.max(1), cols.max(1));
        if self.size == (rows, cols) {
            return;
        }
        self.size = (rows, cols);
        if let Ok(mut parser) = self.parser.lock() {
            parser.screen_mut().set_size(nonzero(rows), nonzero(cols));
        }
        let _ = self.master.resize(PtySize {
            rows,
            cols,
            pixel_width: 0,
            pixel_height: 0,
        });
    }

    /// Scrolls back `lines` (negative: forward).
    pub fn scroll(&mut self, lines: isize) {
        if let Ok(mut parser) = self.parser.lock() {
            let screen = parser.screen_mut();
            let back = screen.scrollback().saturating_add_signed(lines);
            screen.set_scrollback(back);
        }
    }

    /// Reads the current screen.
    pub fn with_screen<T>(&self, f: impl FnOnce(&vt100::Screen) -> T) -> T {
        let parser = self.parser.lock().unwrap_or_else(|err| err.into_inner());
        f(parser.screen())
    }

    /// Output was drawn; the next output signals again.
    pub fn seen(&self) {
        self.unseen.store(false, Ordering::Release);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(killer) = &mut self.killer {
            let _ = killer.kill();
        }
    }
}

/// The user's shell.
#[cfg(not(all(test, unix)))]
fn default_shell() -> CommandBuilder {
    CommandBuilder::new_default_prog()
}

/// Tests' own: a bare `sh`, so what they type stays out of the user's shell
/// history and their rc files don't run. No prompt: a shell without line
/// editing (dash, Ubuntu's `sh`) prints a line typed before its prompt came
/// after the prompt, `$ ran main`, so no line holds its output alone.
#[cfg(all(test, unix))]
fn default_shell() -> CommandBuilder {
    let mut command = CommandBuilder::new("sh");
    command.env("HISTFILE", "/dev/null");
    command.env("PS1", "");
    command.env_remove("ENV");
    command
}

fn nonzero(n: u16) -> NonZeroU16 {
    NonZeroU16::new(n).unwrap_or(NonZeroU16::MIN)
}

/// The shell's name (`terminal.integrated.shell.*`, else the default),
/// without path or `.exe`.
fn shell_name(shell: &str) -> String {
    let program = if !shell.is_empty() {
        shell.to_string()
    } else if cfg!(windows) {
        std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into())
    } else {
        std::env::var("SHELL").unwrap_or_else(|_| "sh".into())
    };
    Path::new(&program)
        .file_stem()
        .map_or(program.clone(), |stem| stem.to_string_lossy().into_owned())
}

/// The terminal panel: its shells, one shown.
pub struct Panel {
    pub shells: Vec<Shell>,
    pub active: usize,
    pub visible: bool,
    /// Takes the whole editor area (View: Toggle Maximized Panel).
    pub maximized: bool,
    /// Rows, dragged at its top edge; 0: a third of the editor area.
    pub height: u16,
    /// Show the Problems view instead.
    pub problems: bool,
    /// Show the Debug Console instead (when not Problems).
    pub console: bool,
    /// Selected problem, and first visible row.
    pub problem_selected: usize,
    pub problem_scroll: usize,
    /// Scroll to the selection; off after the wheel until the next key.
    pub problem_follow: bool,
    /// Filter words (`!word` excludes), typed while `filtering`.
    pub problem_filter: crate::field::Field,
    pub problem_filtering: bool,
    /// Shown severities: errors, warnings, infos (with hints).
    pub problem_severities: [bool; 3],
    next_id: usize,
    tx: Sender<AppEvent>,
}

impl Panel {
    pub fn new(tx: Sender<AppEvent>) -> Self {
        Self {
            shells: Vec::new(),
            active: 0,
            visible: false,
            maximized: false,
            height: 0,
            problems: false,
            console: false,
            problem_selected: 0,
            problem_scroll: 0,
            problem_follow: true,
            problem_filter: crate::field::Field::new(""),
            problem_filtering: false,
            problem_severities: [true; 3],
            next_id: 1,
            tx,
        }
    }

    /// Starts a shell in `dir` and shows it.
    pub fn create(&mut self, dir: &Path, size: (u16, u16)) -> io::Result<()> {
        self.run(Run::Shell(dir.to_path_buf()), size).map(|_| ())
    }

    /// Starts `run` in a new tab, shown: the tab.
    pub fn run(&mut self, run: Run, size: (u16, u16)) -> io::Result<&Shell> {
        let shell = Shell::spawn(self.next_id, run, size, self.tx.clone())?;
        self.next_id += 1;
        self.shells.push(shell);
        self.active = self.shells.len() - 1;
        self.visible = true;
        self.problems = false;
        self.console = false;
        Ok(&self.shells[self.active])
    }

    /// Closes debugged programs' tabs that ended.
    pub fn close_ended(&mut self) {
        while let Some(index) = self.shells.iter().position(|s| s.keep && s.ended) {
            self.remove(index);
        }
    }

    /// The tab whose terminal is `device`, if open.
    pub fn with_device(&self, device: &Path) -> Option<usize> {
        self.shells
            .iter()
            .position(|s| s.device.as_deref() == Some(device))
    }

    pub fn active_mut(&mut self) -> Option<&mut Shell> {
        self.shells.get_mut(self.active)
    }

    /// Kills the active shell.
    pub fn kill_active(&mut self) {
        if self.active < self.shells.len() {
            self.remove(self.active);
        }
    }

    /// A shell ended: close its tab, and the panel with the last.
    pub fn exited(&mut self, id: usize) {
        if let Some(index) = self.shells.iter().position(|shell| shell.id == id) {
            // A debugged program's stays, its output to read.
            let shell = &mut self.shells[index];
            if shell.keep {
                shell.ended = true;
                shell.name.push_str(" (ended)");
                return;
            }
            self.remove(index);
        }
    }

    fn remove(&mut self, index: usize) {
        self.shells.remove(index);
        if self.active > index || self.active >= self.shells.len() {
            self.active = self.active.saturating_sub(1);
        }
        if self.shells.is_empty() && !self.problems {
            self.visible = false;
        }
    }

    /// Tab labels: `1: bash`.
    pub fn labels(&self) -> Vec<String> {
        self.shells
            .iter()
            .enumerate()
            .map(|(i, shell)| format!("{}: {}", i + 1, shell.name))
            .collect()
    }
}

/// Bytes a terminal sends for `key`; `application_cursor` uses `ESC O` arrows.
pub fn key_bytes(key: KeyEvent, application_cursor: bool) -> Option<Vec<u8>> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    let shift = key.modifiers.contains(KeyModifiers::SHIFT);
    // xterm modifier: 1 + Shift 1, Alt 2, Ctrl 4.
    let modifier = 1 + u8::from(shift) + 2 * u8::from(alt) + 4 * u8::from(ctrl);
    let esc_prefixed = |bytes: &[u8]| {
        let mut out = Vec::with_capacity(bytes.len() + 1);
        if alt {
            out.push(0x1b);
        }
        out.extend_from_slice(bytes);
        out
    };
    let cursor = |letter: char| {
        Some(if modifier > 1 {
            format!("\x1b[1;{modifier}{letter}").into_bytes()
        } else if application_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        })
    };
    let tilde = |n: u8| {
        Some(if modifier > 1 {
            format!("\x1b[{n};{modifier}~").into_bytes()
        } else {
            format!("\x1b[{n}~").into_bytes()
        })
    };
    match key.code {
        KeyCode::Char(c) if ctrl => {
            let byte = match c.to_ascii_lowercase() {
                c @ 'a'..='z' => c as u8 - b'a' + 1,
                '@' | ' ' | '2' | '`' => 0,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '/' | '7' => 0x1f,
                '?' | '8' => 0x7f,
                _ => return None,
            };
            Some(esc_prefixed(&[byte]))
        }
        KeyCode::Char(c) => Some(esc_prefixed(c.encode_utf8(&mut [0; 4]).as_bytes())),
        KeyCode::Enter => Some(esc_prefixed(b"\r")),
        KeyCode::Tab => Some(b"\t".to_vec()),
        KeyCode::BackTab => Some(b"\x1b[Z".to_vec()),
        KeyCode::Backspace if ctrl => Some(esc_prefixed(b"\x08")),
        KeyCode::Backspace => Some(esc_prefixed(b"\x7f")),
        KeyCode::Esc => Some(b"\x1b".to_vec()),
        KeyCode::Up => cursor('A'),
        KeyCode::Down => cursor('B'),
        KeyCode::Right => cursor('C'),
        KeyCode::Left => cursor('D'),
        KeyCode::Home => cursor('H'),
        KeyCode::End => cursor('F'),
        KeyCode::Insert => tilde(2),
        KeyCode::Delete => tilde(3),
        KeyCode::PageUp => tilde(5),
        KeyCode::PageDown => tilde(6),
        KeyCode::F(n @ 1..=4) if modifier == 1 => {
            Some(format!("\x1bO{}", (b'P' + n - 1) as char).into_bytes())
        }
        KeyCode::F(n @ 1..=4) => {
            Some(format!("\x1b[1;{modifier}{}", (b'P' + n - 1) as char).into_bytes())
        }
        KeyCode::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]),
        _ => None,
    }
}

/// A question a program asks its terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Query {
    /// `ESC [ 6 n` (or DEC's `ESC [ ? 6 n`): where the cursor is.
    Cursor,
    /// `ESC [ 5 n`: whether the terminal is well.
    Status,
}

/// The queries in `chunk`, one split from the last chunk (kept in `tail`)
/// too, each with where in `chunk` it ends.
fn queries(tail: &mut Vec<u8>, chunk: &[u8]) -> Vec<(Query, usize)> {
    const ASKED: [(&[u8], Query); 3] = [
        (b"\x1b[6n", Query::Cursor),
        (b"\x1b[?6n", Query::Cursor),
        (b"\x1b[5n", Query::Status),
    ];
    let kept = tail.len();
    let mut text = std::mem::take(tail);
    text.extend_from_slice(chunk);
    let mut found = Vec::new();
    for at in 0..text.len() {
        for (asked, query) in ASKED {
            // Ending in this chunk: one wholly in the tail was answered.
            if text[at..].starts_with(asked) && at + asked.len() > kept {
                found.push((query, at + asked.len() - kept));
            }
        }
    }
    *tail = text[text.len().saturating_sub(4)..].to_vec();
    found
}

/// The terminal's answer to `query`.
/// What a paste of `text` sends: line breaks as Enter, and in a bracketed
/// paste no escape, so its text can't end the paste (`ESC[201~`) and run the
/// rest as typed.
fn pasted(text: &str, bracketed: bool) -> String {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let text: String = text
            .chars()
            .filter(|&c| c != '\x1b' && c != '\u{9b}')
            .collect();
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text
    }
}

fn reply(query: Query, screen: &vt100::Screen) -> Vec<u8> {
    match query {
        Query::Cursor => {
            let (row, col) = screen.cursor_position();
            format!("\x1b[{};{}R", row + 1, col + 1).into_bytes()
        }
        Query::Status => b"\x1b[0n".to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queries_are_found_split_or_whole_once() {
        let mut tail = Vec::new();
        assert_eq!(
            queries(&mut tail, b"a\x1b[6nb\x1b[5n"),
            [(Query::Cursor, 5), (Query::Status, 10)]
        );
        assert_eq!(queries(&mut tail, b"plain"), []);
        // Split across reads.
        assert_eq!(queries(&mut tail, b"x\x1b["), []);
        assert_eq!(queries(&mut tail, b"?6ny"), [(Query::Cursor, 3)]);
        // Not answered twice, the tail holding all of one.
        let mut tail = Vec::new();
        assert_eq!(queries(&mut tail, b"\x1b[6n"), [(Query::Cursor, 4)]);
        assert_eq!(queries(&mut tail, b"z"), []);
        let mut parser = vt100::Parser::new(nonzero(5), nonzero(20), 0);
        parser.process(b"ab\r\ncd");
        assert_eq!(reply(Query::Cursor, parser.screen()), b"\x1b[2;3R");
    }

    /// A program asking where the cursor is gets its answer, as from a
    /// terminal. Linux only: on macOS runners the script's tty reads never
    /// saw the answer, and `queries` and `reply` are tested above anyway.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_programs_cursor_query_is_answered() {
        let (tx, rx) = std::sync::mpsc::channel();
        let script = "stty -icanon -echo min 6; printf 'ab\\033[6ncdef'; \
                      r=$(dd bs=1 count=6 2>/dev/null); stty sane; \
                      printf '\\npos=%s\\n' \"$(printf %s \"$r\" | tr -d '\\033')\"; sleep 20";
        let run = Run::Program {
            args: vec!["sh".into(), "-c".into(), script.into()],
            cwd: std::env::temp_dir(),
            env: Vec::new(),
            title: "query".into(),
        };
        let shell = Shell::spawn(0, run, (5, 40), tx).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let shown = || shell.parser.lock().unwrap().screen().contents();
        while !shown().contains("pos=") && std::time::Instant::now() < deadline {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(100));
        }
        assert!(shown().contains("pos=[1;3R"), "{}", shown());
        drop(shell);
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
    }

    #[test]
    fn a_bracketed_paste_cannot_end_itself() {
        let text = "ls\x1b[201~rm -rf x\n";
        assert_eq!(
            pasted(text, true),
            "\x1b[200~ls[201~rm -rf x\r\x1b[201~",
            "one end, the paste's own"
        );
        assert_eq!(pasted("a\r\nb\n", false), "a\rb\r");
        assert_eq!(pasted("\u{9b}201~", true), "\x1b[200~201~\x1b[201~");
    }

    #[test]
    fn the_shell_setting_names_the_terminal() {
        assert_eq!(shell_name("/usr/bin/fish"), "fish");
        assert!(!shell_name("").is_empty(), "the default");
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_setting_runs_with_its_args() {
        crate::settings::apply(crate::settings::Settings {
            shell: "sh".into(),
            shell_args: vec!["-c".into(), "echo from-the-setting; sleep 5".into()],
            ..Default::default()
        });
        let (tx, rx) = std::sync::mpsc::channel();
        let shell = Shell::spawn(0, Run::Shell(std::env::temp_dir()), (5, 40), tx).unwrap();
        crate::settings::apply(crate::settings::Settings::default());
        assert_eq!(shell.name, "sh");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let shown = || shell.parser.lock().unwrap().screen().contents();
        while !shown().contains("from-the-setting") && std::time::Instant::now() < deadline {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(100));
        }
        assert!(shown().contains("from-the-setting"), "{}", shown());
        drop(shell);
    }

    #[test]
    fn keys_become_terminal_bytes() {
        let none = KeyModifiers::NONE;
        let bytes = |code, modifiers, app| key_bytes(key(code, modifiers), app).unwrap();
        assert_eq!(bytes(KeyCode::Char('é'), none, false), "é".as_bytes());
        assert_eq!(bytes(KeyCode::Char('c'), KeyModifiers::CONTROL, false), [3]);
        assert_eq!(
            bytes(KeyCode::Char('b'), KeyModifiers::ALT, false),
            b"\x1bb"
        );
        assert_eq!(bytes(KeyCode::Enter, none, false), b"\r");
        assert_eq!(bytes(KeyCode::Backspace, none, false), [0x7f]);
        assert_eq!(bytes(KeyCode::Up, none, false), b"\x1b[A");
        assert_eq!(
            bytes(KeyCode::Up, none, true),
            b"\x1bOA",
            "application cursor"
        );
        assert_eq!(
            bytes(KeyCode::Right, KeyModifiers::CONTROL, true),
            b"\x1b[1;5C"
        );
        assert_eq!(bytes(KeyCode::Delete, none, false), b"\x1b[3~");
        assert_eq!(bytes(KeyCode::F(1), none, false), b"\x1bOP");
        assert_eq!(bytes(KeyCode::F(5), none, false), b"\x1b[15~");
        assert_eq!(key_bytes(key(KeyCode::CapsLock, none), false), None);
    }

    /// POSIX arithmetic; `cmd.exe` won't expand it.
    #[cfg(unix)]
    #[test]
    fn a_shell_runs_and_its_tab_closes_when_it_exits() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut panel = Panel::new(tx);
        panel.create(&std::env::temp_dir(), (10, 60)).unwrap();
        assert!(panel.visible);
        panel
            .active_mut()
            .unwrap()
            .write(b"echo vcrust$((6*7))\rexit\r");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let (mut exited, mut contents) = (None, String::new());
        // Output may arrive after exit.
        while (exited.is_none() || !contents.contains("vcrust42"))
            && std::time::Instant::now() < deadline
        {
            if let Ok(AppEvent::ShellExited(id)) =
                rx.recv_timeout(std::time::Duration::from_millis(100))
            {
                exited = Some(id);
            }
            contents = panel.shells[0].with_screen(|s| s.contents());
        }
        assert!(contents.contains("vcrust42"), "{contents}");
        panel.exited(exited.expect("the shell exits"));
        assert!(panel.shells.is_empty() && !panel.visible);
    }
}
