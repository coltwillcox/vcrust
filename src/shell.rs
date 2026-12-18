//! The integrated terminal: shells in ptys (`portable-pty`), read on their own
//! threads and parsed by `vt100`.

use std::{
    io::{self, Read, Write},
    num::NonZeroU16,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
};

use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::events::AppEvent;

/// A shell and its screen.
pub struct Shell {
    pub id: usize,
    /// Tab name: `bash`, `pwsh`.
    pub name: String,
    parser: Arc<Mutex<vt100::Parser>>,
    writer: Box<dyn Write + Send>,
    master: Box<dyn MasterPty + Send>,
    killer: Box<dyn ChildKiller + Send + Sync>,
    /// Set when the reader signals output, cleared when drawn, so a burst is
    /// one event.
    unseen: Arc<AtomicBool>,
    size: (u16, u16),
    /// The shell's process, for its working folder.
    pid: Option<u32>,
}

impl Shell {
    /// Starts `$SHELL` / `%COMSPEC%` in `dir`.
    fn spawn(id: usize, dir: &Path, size: (u16, u16), tx: Sender<AppEvent>) -> io::Result<Self> {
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
        let mut command = if settings.shell.is_empty() {
            CommandBuilder::new_default_prog()
        } else {
            let mut command = CommandBuilder::new(&settings.shell);
            command.args(&settings.shell_args);
            command
        };
        command.cwd(dir);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "vcrust");
        let mut child = pair
            .slave
            .spawn_command(command)
            .map_err(io::Error::other)?;
        // So reading ends when the shell does.
        drop(pair.slave);
        let name = shell_name(&settings.shell);
        let killer = child.clone_killer();
        let pid = child.process_id();
        let mut reader = pair.master.try_clone_reader().map_err(io::Error::other)?;
        let writer = pair.master.take_writer().map_err(io::Error::other)?;
        let parser = Arc::new(Mutex::new(vt100::Parser::new(
            nonzero(rows),
            nonzero(cols),
            settings.scrollback,
        )));
        let unseen = Arc::new(AtomicBool::new(false));

        let (screen, flag, output_tx) = (Arc::clone(&parser), Arc::clone(&unseen), tx.clone());
        thread::spawn(move || {
            let mut buf = [0; 16 * 1024];
            loop {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => return,
                    Ok(n) => {
                        if let Ok(mut parser) = screen.lock() {
                            parser.process(&buf[..n]);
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
        thread::spawn(move || {
            let _ = child.wait();
            let _ = tx.send(AppEvent::ShellExited(id));
        });

        Ok(Self {
            id,
            name,
            parser,
            writer,
            master: pair.master,
            killer,
            unseen,
            size: (rows, cols),
            pid,
        })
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
        let _ = self.writer.write_all(bytes);
        let _ = self.writer.flush();
    }

    /// Pastes, bracketed if the program asked.
    pub fn paste(&mut self, text: &str) {
        let bracketed = self.with_screen(|screen| screen.bracketed_paste());
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        if bracketed {
            self.write(format!("\x1b[200~{text}\x1b[201~").as_bytes());
        } else {
            self.write(text.as_bytes());
        }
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
        let _ = self.killer.kill();
    }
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
        let shell = Shell::spawn(self.next_id, dir, size, self.tx.clone())?;
        self.next_id += 1;
        self.shells.push(shell);
        self.active = self.shells.len() - 1;
        self.visible = true;
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
        KeyEvent::new(code, modifiers)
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
        let shell = Shell::spawn(0, &std::env::temp_dir(), (5, 40), tx).unwrap();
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
