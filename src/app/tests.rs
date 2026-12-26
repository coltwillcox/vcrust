//! App tests: key and mouse events in, screen out via a test backend.

use std::{
    fs,
    path::Path,
    process::Command as Process,
    sync::mpsc,
    time::{Duration, Instant},
};

use ratatui::{
    Terminal,
    backend::TestBackend,
    crossterm::event::{KeyEventState, MouseButton, MouseEvent, MouseEventKind},
};

use super::*;
use crate::{
    find::Button,
    git::{ChangeKind, Repo},
    keybindings,
    scm_graph::Item,
};

/// An app on its own folder, isolated from user settings, keybindings and
/// clipboard.
struct Fixture {
    app: App,
    root: PathBuf,
    terminal: Terminal<TestBackend>,
    events: Receiver<AppEvent>,
}

/// `path` without the `\\?\` prefix Git for Windows rejects.
fn git_path(path: &Path) -> String {
    let path = path.to_str().unwrap();
    path.strip_prefix(r"\\?\").unwrap_or(path).to_owned()
}

/// A `/`-separated relative path in platform form.
fn native(path: &str) -> String {
    path.replace('/', std::path::MAIN_SEPARATOR_STR)
}

impl Fixture {
    /// A folder named after the test, with `files` (path, contents).
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        Self::build(name, files, false).unwrap()
    }

    /// The same as a git repo with `files` committed; `None` without git.
    fn with_git(name: &str, files: &[(&str, &str)]) -> Option<Self> {
        Self::build(name, files, true)
    }

    /// Runs git in the folder. Returns whether it succeeded.
    fn git(root: &Path, args: &[&str]) -> bool {
        Process::new("git")
            .args(args)
            .current_dir(root)
            .output()
            .is_ok_and(|out| out.status.success())
    }

    fn build(name: &str, files: &[(&str, &str)], git: bool) -> Option<Self> {
        let dir = std::env::temp_dir().join(format!("vcrust-app-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let root = fs::canonicalize(&dir).unwrap();
        for (path, contents) in files {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
        let repo = if git {
            if !Self::git(&root, &["init", "-q", "-b", "main"]) {
                return None;
            }
            // Exact line endings, even on CRLF-converting runners.
            for args in [
                ["config", "user.name", "Test"],
                ["config", "user.email", "test@example.com"],
                ["config", "commit.gpgsign", "false"],
                ["config", "core.autocrlf", "false"],
            ] {
                assert!(Self::git(&root, &args));
            }
            assert!(Self::git(&root, &["add", "-A"]));
            assert!(Self::git(&root, &["commit", "-q", "-m", "First"]));
            Repo::discover(&root)
        } else {
            None
        };
        let (tx, rx) = mpsc::channel();
        let mut app = App::new(
            Workspace::new(root.clone()),
            Explorer::new(root.clone(), None),
            Git::new(repo, tx.clone()),
            IconSet::Plain,
            None,
            AutoSave::Off,
            tx,
        );
        app.clipboard = Clipboard::detached();
        // No sessions saved but where a test says.
        app.state_dir = None;
        // Only servers a test starts.
        app.lsp = crate::lsp::Lsp::new(root.clone(), app.tx.clone(), Vec::new());
        // Its own settings file, already read.
        app.settings_path = Some(root.join(".settings.json"));
        app.settings_stamp = stamp_of(app.settings_path.clone());
        app.keybindings_stamp = stamp_of(keybindings::path());
        Some(Self {
            app,
            root,
            terminal: Terminal::new(TestBackend::new(100, 30)).unwrap(),
            events: rx,
        })
    }

    /// Handles background events until `done`; fails after a few seconds.
    fn wait_until(&mut self, what: &str, done: impl Fn(&App) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !done(&self.app) {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            if let Ok(event) = self.events.recv_timeout(Duration::from_millis(50)) {
                self.app.handle(event).unwrap();
            }
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    /// Hover lines at `at` (empty if none).
    fn hover_lines(&mut self, at: Position) -> Vec<String> {
        self.draw();
        self.mouse(MouseEventKind::Moved, at);
        self.app.show_hover();
        self.app
            .hover
            .as_ref()
            .map(|h| h.lines.clone())
            .unwrap_or_default()
    }

    fn open(&mut self, name: &str) {
        let path = self.path(name);
        self.app.open_file(path, true);
    }

    fn resize(&mut self, width: u16, height: u16) {
        self.terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    }

    /// Draws until highlighting finishes.
    fn draw(&mut self) {
        for _ in 0..100 {
            self.terminal
                .draw(|frame| ui::render(frame, &mut self.app))
                .unwrap();
            if !self.app.view.highlight_pending {
                return;
            }
        }
        panic!("highlighting never finished");
    }

    /// Screen text, one line per row, right-trimmed; a link's cells as the
    /// text they show.
    fn screen(&mut self) -> String {
        self.draw();
        let buffer = self.terminal.backend().buffer();
        let width = buffer.area.width as usize;
        let shown = |symbol: &str| -> String {
            match symbol.strip_prefix("\x1b]8;") {
                Some(rest) => rest
                    .split_once("\x1b\\")
                    .and_then(|(_, text)| text.strip_suffix("\x1b]8;;\x1b\\"))
                    .unwrap_or(symbol)
                    .to_owned(),
                None => symbol.to_owned(),
            }
        };
        let shown = |symbol: &str| shown(crate::ui::unwaved(symbol));
        buffer
            .content
            .chunks(width)
            .map(|row| {
                let line: String = row.iter().map(|cell| shown(cell.symbol())).collect();
                line.trim_end().to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn event(&mut self, event: Event) {
        self.app.handle(AppEvent::Input(event)).unwrap();
    }

    fn key(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        self.event(Event::Key(KeyEvent {
            code,
            modifiers,
            kind: KeyEventKind::Press,
            state: KeyEventState::NONE,
        }));
    }

    fn press(&mut self, code: KeyCode) {
        self.key(code, KeyModifiers::NONE);
    }

    fn ctrl(&mut self, c: char) {
        self.key(KeyCode::Char(c), KeyModifiers::CONTROL);
    }

    fn type_text(&mut self, text: &str) {
        for c in text.chars() {
            self.press(KeyCode::Char(c));
        }
    }

    fn mouse(&mut self, kind: MouseEventKind, at: Position) {
        self.event(Event::Mouse(MouseEvent {
            kind,
            column: at.x,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        }));
    }

    fn click(&mut self, at: Position) {
        self.mouse(MouseEventKind::Down(MouseButton::Left), at);
        self.mouse(MouseEventKind::Up(MouseButton::Left), at);
    }

    fn text(&self) -> String {
        self.app.workspace.active().unwrap().buffer.contents()
    }

    fn cursor(&self) -> (usize, usize) {
        let cursor = self.app.workspace.active().unwrap().cursor();
        (cursor.line, cursor.col)
    }

    /// Sets the index content, as a status run would.
    fn set_git_base(&mut self, name: &str, base: &str) {
        let path = self.path(name);
        let snapshot = &mut self.app.git.snapshot;
        snapshot.bases.insert(path.clone(), Some(base.into()));
        snapshot.heads.insert(path, Some(base.into()));
        self.app.apply_git_snapshot();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// First screen position of `needle`.
fn find_on(screen: &str, needle: &str) -> Option<Position> {
    screen.lines().enumerate().find_map(|(y, line)| {
        let byte = line.find(needle)?;
        let x = line[..byte].chars().count();
        Some(Position::new(x as u16, y as u16))
    })
}

const RUST: &str = "fn main() {\n    let a = 1;\n    let b = 2;\n    println!(\"{}\", a + b);\n}\n";

// Language servers.

impl Fixture {
    /// Mock server for Rust files.
    fn with_mock_lsp(mut self) -> Self {
        let tx = self.app.tx.clone();
        self.app.lsp =
            crate::lsp::Lsp::new(self.root.clone(), tx, vec![crate::lsp::mock::config()]);
        self
    }

    fn cell_at(&self, at: Position) -> ratatui::buffer::Cell {
        self.terminal.backend().buffer()[(at.x, at.y)].clone()
    }

    fn line(&self, line: usize) -> String {
        let ed = self.app.workspace.active().unwrap();
        ed.buffer.line_chars(line).collect()
    }
}

mod chrome;
mod debug;
mod editing;
mod fuzz;
mod hovers;
mod language;
mod perf;
mod preferences;
mod replacing;
mod scm;
mod tabs;
mod workbench;
