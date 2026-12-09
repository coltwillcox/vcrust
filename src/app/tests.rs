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
use crate::{git::Repo, scm_graph::Item};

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

    /// Screen text, one line per row, right-trimmed.
    fn screen(&mut self) -> String {
        self.draw();
        let buffer = self.terminal.backend().buffer();
        let width = buffer.area.width as usize;
        buffer
            .content
            .chunks(width)
            .map(|row| {
                let line: String = row.iter().map(|cell| cell.symbol()).collect();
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

// Keys.

#[test]
fn typing_edits_the_text_and_ctrl_z_takes_it_back() {
    let mut fx = Fixture::new("typing", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.type_text("// ");
    assert!(fx.text().starts_with("// fn main()"));
    assert_eq!(fx.cursor(), (0, 3));
    assert!(
        fx.screen().contains("● REC"),
        "the badge shows unsaved changes"
    );
    fx.ctrl('z');
    assert_eq!(fx.text(), RUST);
    assert!(
        fx.screen().contains("▶ PLAY"),
        "undone back to the saved text"
    );
}

#[test]
fn ctrl_s_saves_and_ctrl_k_s_saves_all() {
    let mut fx = Fixture::new("save", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.type_text("1");
    fx.ctrl('s');
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "1a\n");
    assert!(!fx.app.workspace.any_dirty());

    fx.type_text("2");
    fx.open("b.txt");
    fx.type_text("3");
    fx.ctrl('k');
    fx.press(KeyCode::Char('s'));
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "12a\n");
    assert_eq!(fs::read_to_string(fx.path("b.txt")).unwrap(), "3b\n");
    assert!(!fx.app.workspace.any_dirty());
}

#[test]
fn unsaved_changes_ask_before_a_tab_closes_or_the_app_quits() {
    let mut fx = Fixture::new("unsaved", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.type_text("x");
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 1);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .contains("unsaved changes")
    );
    fx.ctrl('q');
    assert!(
        !fx.app.should_quit,
        "the tab's warning does not arm quitting"
    );
    fx.ctrl('q');
    assert!(fx.app.should_quit);

    fx.app.should_quit = false;
    fx.ctrl('w');
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 0, "closed the second time");
    fx.ctrl('q');
    assert!(fx.app.should_quit, "nothing unsaved: quits at once");
}

#[test]
fn the_explorer_takes_keys_and_opens_files() {
    let mut fx = Fixture::new("explorer", &[("main.rs", RUST), ("src/lib.rs", "")]);
    fx.key(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.focus, Focus::Sidebar);
    fx.press(KeyCode::Home);
    let main = fx.path("main.rs");
    for _ in 0..10 {
        if fx.app.explorer.selected_entry().map(|e| &e.path) == Some(&main) {
            break;
        }
        fx.press(KeyCode::Down);
    }
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.path(),
        Some(main.as_path())
    );

    // Typing goes to the editor; Esc in the explorer returns.
    fx.type_text("x");
    assert!(fx.text().starts_with("xfn"));
    fx.key(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    fx.press(KeyCode::Esc);
    assert_eq!(fx.app.focus, Focus::Editor);
}

#[test]
fn the_gear_opens_the_manage_menu() {
    let mut fx = Fixture::new("gear", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    let gear = Position::new(bar.x + 1, crate::ui::manage_row(bar).unwrap());
    assert_eq!(gear.y, bar.bottom() - 1, "at the bottom");

    // Hovering shows a tooltip.
    fx.mouse(MouseEventKind::Moved, gear);
    fx.app.show_hover();
    assert_eq!(fx.app.hover.as_ref().unwrap().lines, ["Manage"]);

    fx.click(gear);
    let screen = fx.screen();
    for item in [
        "Command Palette...",
        "Settings",
        "Keyboard Shortcuts",
        "Snippets",
        "Themes",
        "About",
    ] {
        assert!(screen.contains(item), "{item} in\n{screen}");
    }
    assert!(screen.contains("Ctrl+Shift+P"), "keys at the right");
    // Its bottom is on the gear row.
    let menu = fx.app.view.menu;
    assert_eq!((menu.x, menu.bottom()), (bar.right(), gear.y + 1));

    // Other keys do nothing; Esc closes.
    fx.type_text("x");
    assert!(fx.app.menu.is_some());
    assert_eq!(fx.text(), "a\n", "the file was not typed into");
    fx.press(KeyCode::Esc);
    assert!(fx.app.menu.is_none());

    // Down, Down, Enter: the second item, past the separator.
    fx.click(gear);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.menu.is_none());
    let quick = fx.app.quick.as_ref().expect("Keyboard Shortcuts");
    assert_eq!(quick.mode(), crate::quick::Mode::Keys);
    fx.press(KeyCode::Esc);

    // Hovering selects, clicking runs.
    fx.click(gear);
    fx.screen();
    let palette = find_on(&fx.screen(), "Command Palette...").unwrap();
    fx.mouse(MouseEventKind::Moved, palette);
    assert_eq!(fx.app.menu.as_ref().unwrap().selected, Some(0));
    fx.click(palette);
    assert_eq!(
        fx.app.quick.as_ref().unwrap().mode(),
        crate::quick::Mode::Commands
    );
    fx.press(KeyCode::Esc);

    // Clicking elsewhere, even the gear, only closes.
    fx.click(gear);
    fx.screen();
    fx.click(gear);
    assert!(fx.app.menu.is_none());
    fx.click(gear);
    fx.screen();
    fx.click(Position::new(bar.x + 1, bar.y));
    assert!(fx.app.menu.is_none());
    assert!(
        fx.app.layout.sidebar_visible,
        "the Explorer's icon was not clicked"
    );
}

#[test]
fn the_theme_picker_shows_each_theme_and_keeps_the_one_taken() {
    use crate::theme;
    let mut fx = Fixture::new("themes", &[("a.rs", "// a\nfn main() {}\n")]);
    fx.open("a.rs");
    let file = fx.app.settings_path.clone().unwrap();
    let background = |fx: &mut Fixture| {
        fx.draw();
        let area = fx.app.view.areas.editor;
        fx.terminal.backend().buffer()[(area.x + 20, area.y + 1)].bg
    };
    assert_eq!(background(&mut fx), theme::SYNTHWAVE.bg);

    fx.ctrl('k');
    fx.ctrl('t');
    let screen = fx.screen();
    for name in ["Synthwave", "Dracula", "Nord"] {
        assert!(screen.contains(name), "{name} in\n{screen}");
    }
    // Down previews the next theme; Esc reverts.
    fx.press(KeyCode::Down);
    assert_eq!(theme::palette().name, "Outrun");
    fx.press(KeyCode::Esc);
    assert_eq!(theme::index(), 0);
    assert!(!file.exists(), "nothing written");

    // Typed, then taken: it stays, in settings.json.
    fx.ctrl('k');
    fx.ctrl('t');
    fx.type_text("nord");
    assert_eq!(theme::palette().name, "Nord", "shown as it is chosen");
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.is_none());
    assert_eq!(theme::palette().name, "Nord");
    assert_eq!(background(&mut fx), theme::NORD.bg);
    assert_eq!(crate::settings::current().color_theme, "Nord");
    let written = fs::read_to_string(&file).unwrap();
    assert!(
        written.contains(r#""workbench.colorTheme": "Nord""#),
        "{written}"
    );

    // Reopened on it; another picker (Ctrl+P) reverts.
    fx.ctrl('k');
    fx.ctrl('t');
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.selected_item().unwrap().label, "Nord");
    fx.press(KeyCode::Up);
    assert_eq!(theme::palette().name, "Monokai");
    fx.ctrl('p');
    fx.press(KeyCode::Esc);
    fx.ctrl('k');
    fx.ctrl('t');
    fx.press(KeyCode::Up);
    fx.ctrl('p');
    assert_eq!(theme::palette().name, "Nord");
}

#[test]
fn help_about_says_what_this_is_and_copies_it() {
    use crate::commands::Command;
    let mut fx = Fixture::new("about", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::ShowAbout);
    let screen = fx.screen();
    println!("{screen}");
    for text in [
        " About ",
        "Version",
        crate::about::VERSION,
        "Synthwave",
        "MIT · github.com/coltwillcox/vcrust",
        "[ Copy ]",
        "[ OK ]",
    ] {
        assert!(screen.contains(text), "{text} in\n{screen}");
    }
    // Keys go to it, not the file.
    fx.type_text("x");
    assert_eq!(fx.text(), "a\n");
    assert!(fx.app.about.is_some());

    // Tab to Copy, Enter: copied and closed.
    fx.press(KeyCode::Tab);
    fx.press(KeyCode::Enter);
    assert!(fx.app.about.is_none());
    let copied = fx.app.clipboard.paste().unwrap().text;
    assert!(
        copied.starts_with(&format!("Version: {}\n", crate::about::VERSION)),
        "{copied}"
    );

    // Esc or a click outside closes; a click inside doesn't.
    fx.app.run_command(Command::ShowAbout);
    fx.press(KeyCode::Esc);
    assert!(fx.app.about.is_none());
    fx.app.run_command(Command::ShowAbout);
    fx.screen();
    let about = fx.app.view.about;
    fx.click(Position::new(about.x + 2, about.y + 1));
    assert!(fx.app.about.is_some(), "inside");
    fx.click(Position::new(0, 0));
    assert!(fx.app.about.is_none(), "outside");

    // OK closes.
    fx.app.run_command(Command::ShowAbout);
    let ok = find_on(&fx.screen(), "[ OK ]").unwrap();
    fx.click(ok);
    assert!(fx.app.about.is_none());

    // Last in the gear menu.
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    fx.click(Position::new(
        bar.x + 1,
        crate::ui::manage_row(bar).unwrap(),
    ));
    fx.screen();
    let menu = fx.app.view.menu;
    fx.click(Position::new(menu.x + 2, menu.bottom() - 2));
    assert!(fx.app.menu.is_none());
    assert!(fx.app.about.is_some());
}

#[test]
fn the_wheel_scrolls_sideways() {
    let long = format!("start{}finish", "-".repeat(150));
    let mut fx = Fixture::new("sideways", &[("a.txt", &format!("{long}\n"))]);
    fx.open("a.txt");
    assert!(fx.screen().contains("start"));
    let text = fx.app.view.groups[0].text;
    let at = Position::new(text.x + 5, text.y + 1);
    // Shift+wheel scrolls sideways.
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::SHIFT,
    }));
    let screen = fx.screen();
    assert!(!screen.contains("start"), "{screen}");
    assert_eq!(fx.cursor(), (0, 0), "the cursor stays");
    for _ in 0..40 {
        fx.mouse(MouseEventKind::ScrollRight, at);
    }
    let screen = fx.screen();
    assert!(screen.contains("finish"), "the end shows:\n{screen}");
    for _ in 0..40 {
        fx.mouse(MouseEventKind::ScrollLeft, at);
    }
    assert!(fx.screen().contains("start"));
}

#[test]
fn alt_z_wraps_long_lines() {
    let long = format!("    {}end", "word ".repeat(40));
    let mut fx = Fixture::new("wrap", &[("a.txt", &format!("{long}\nnext\n"))]);
    fx.open("a.txt");
    let screen = fx.screen();
    assert!(!screen.contains("end"), "cut at the edge:\n{screen}");

    fx.key(KeyCode::Char('z'), KeyModifiers::ALT);
    assert!(crate::settings::current().word_wrap);
    let file = fx.app.settings_path.clone().unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains(r#""editor.wordWrap": "on""#)
    );
    let screen = fx.screen();
    assert!(screen.contains("end"), "all of it shows:\n{screen}");
    // One number per line; continuation rows indent.
    let text = fx.app.view.groups[0].text;
    let row = |screen: &str, y: u16| screen.lines().nth(y as usize).unwrap().to_string();
    let first = row(&screen, text.y);
    let second = row(&screen, text.y + 1);
    assert!(first.contains(" 1 "), "{first}");
    assert!(
        !second.contains(" 1 ") && !second.contains(" 2 "),
        "{second}"
    );
    let x = text.x as usize;
    assert_eq!(second.chars().skip(x).take(5).collect::<String>(), "    w");

    // Down moves a row, not a line.
    fx.press(KeyCode::Down);
    assert_eq!(fx.cursor().0, 0, "still the long line");
    fx.key(KeyCode::Char('z'), KeyModifiers::ALT);
    assert!(!crate::settings::current().word_wrap);
    let screen = fx.screen();
    assert!(!screen.contains("end"), "cut again:\n{screen}");
}

#[test]
fn the_terminal_background_shows_through() {
    use crate::theme;
    use ratatui::style::Color;
    let mut fx = Fixture::new("terminal-bg", &[("a.txt", "a\nb\n")]);
    fx.open("a.txt");
    let cell = |fx: &mut Fixture, dy: u16| {
        fx.draw();
        let area = fx.app.view.areas.editor;
        let at = (area.x + 20, area.y + dy);
        fx.terminal.backend().buffer()[at].bg
    };
    fx.draw();
    let bottom = fx.app.view.areas.editor.height - 1;
    assert_eq!(cell(&mut fx, 1), theme::palette().bg);
    assert_ne!(cell(&mut fx, bottom), theme::palette().bg, "the glow");

    fx.app
        .set_setting("vcrust.terminalBackground", Some(true.into()));
    assert_eq!(cell(&mut fx, 1), Color::Reset);
    assert_eq!(cell(&mut fx, bottom), Color::Reset, "no glow over it");
    // The selection keeps its color.
    fx.ctrl('a');
    fx.draw();
    let p = theme::palette();
    let selected = theme::lerp(p.bg, p.selection, theme::SELECTION_ALPHA);
    let buffer = fx.terminal.backend().buffer();
    assert!(buffer.content.iter().any(|cell| cell.bg == selected));
}

#[test]
fn the_gear_leaves_a_terminal_too_short_for_it() {
    let mut fx = Fixture::new("gear-short", &[]);
    fx.resize(100, 10);
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(crate::ui::manage_row(bar), None, "{bar:?}");
    fx.app.menu = Some(crate::menu::Menu::manage());
    fx.screen();
    assert!(fx.app.menu.is_none(), "its menu goes with it");
}

#[test]
fn a_terminal_a_row_high_or_a_column_wide_draws_a_file() {
    let mut fx = Fixture::new("tiny", &[("a.rs", "fn main() {\n    let x = 1;\n}\n")]);
    fx.open("a.rs");
    // Word highlight, selection and find each paint over the text.
    fx.key(KeyCode::Right, KeyModifiers::SHIFT);
    fx.ctrl('f');
    let sizes = (1..=12).flat_map(|w| (1..=6).map(move |h| (w, h)));
    let rows = (1..=80).map(|w| (w, 1));
    let columns = (1..=30).map(|h| (1, h));
    for (w, h) in sizes.chain(rows).chain(columns) {
        fx.resize(w, h);
        fx.draw();
    }
}

#[test]
fn the_settings_editor_changes_settings_json() {
    let mut fx = Fixture::new("settings-editor", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let file = fx.app.settings_path.clone().unwrap();
    let written = || fs::read_to_string(&file).unwrap_or_default();

    // Ctrl+, opens a tab with search focused.
    fx.ctrl(',');
    let screen = fx.screen();
    assert!(screen.contains("Settings ×"), "{screen}");
    assert!(screen.contains("Search settings") && screen.contains("30 Settings Found"));
    assert!(screen.contains("Tab Size  editor.tabSize"));
    fx.type_text("minimap");
    assert!(fx.screen().contains("1 Setting Found"));
    let a = &fx.app.workspace.docs()[0];
    assert_eq!(a.buffer.contents(), "a\n", "no file was typed into");

    // Flag: Space toggles, applied and saved.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(!settings::current().minimap);
    assert!(
        written().contains("\"editor.minimap.enabled\": false,"),
        "{}",
        written()
    );
    assert!(fx.screen().contains("• Modified"));
    // Delete resets, removing it from the file.
    fx.press(KeyCode::Delete);
    assert!(settings::current().minimap);
    assert!(!written().contains("\"editor.minimap.enabled\": "));

    // Switch: a flag written as words.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("word wrap");
    let screen = fx.screen();
    assert!(screen.contains("[ ] Off"), "{screen}");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(settings::current().word_wrap);
    assert!(
        written().contains("\"editor.wordWrap\": \"on\","),
        "{}",
        written()
    );
    assert!(fx.screen().contains("[x] On"));
    fx.press(KeyCode::Char(' '));
    assert!(
        written().contains("\"editor.wordWrap\": \"off\","),
        "{}",
        written()
    );

    // Number: Enter, value, Enter. Out of range is refused.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("tab size");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    fx.type_text("0");
    fx.press(KeyCode::Enter);
    assert!(fx.screen().contains("It takes a number from 1 to 16"));
    assert_eq!(settings::current().tab_size, 4);
    fx.press(KeyCode::Backspace);
    fx.type_text("2");
    fx.press(KeyCode::Enter);
    assert_eq!(settings::current().tab_size, 2);
    assert!(written().contains("\"editor.tabSize\": 2,"));

    // Choice: arrows cycle.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("auto save");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Right);
    assert_eq!(settings::current().auto_save, "onFocusChange");
    fx.press(KeyCode::Left);
    fx.press(KeyCode::Left);
    assert_eq!(settings::current().auto_save, "onWindowChange");

    // Mouse: a flag's control, the search box.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("insert spaces");
    // Control two lines under the title.
    let title = find_on(&fx.screen(), "Insert Spaces").unwrap();
    fx.click(Position::new(title.x, title.y + 2));
    assert!(settings::current().insert_spaces);
    assert!(!fx.app.settings_editor.in_search);
    fx.screen();
    fx.click(fx.app.view.settings.search.as_position());
    assert!(fx.app.settings_editor.in_search);

    // The link opens the file; Ctrl+, returns to the one tab.
    let link = find_on(&fx.screen(), "Edit in settings.json").unwrap();
    fx.click(link);
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.path(),
        Some(file.as_path())
    );
    fx.ctrl(',');
    assert!(fx.app.workspace.settings_active());
    assert_eq!(
        fx.app.workspace.tab_count(),
        3,
        "a.txt, Settings, .settings.json"
    );
    // Closes like any tab.
    fx.ctrl('w');
    assert!(!fx.app.workspace.settings_active());
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn a_settings_file_in_error_is_not_written_over() {
    let mut fx = Fixture::new("settings-broken", &[]);
    let file = fx.app.settings_path.clone().unwrap();
    fs::write(&file, "{ \"editor.tabSize\": }").unwrap();
    fx.ctrl(',');
    fx.type_text("minimap");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(fx.app.message.as_deref().unwrap().contains("mend it"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{ \"editor.tabSize\": }"
    );
    assert!(settings::current().minimap);
}

#[test]
fn ctrl_b_hides_the_sidebar_and_tabs_cycle() {
    let mut fx = Fixture::new("sidebar", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    assert!(fx.screen().contains("EXPLORER"));
    fx.ctrl('b');
    assert!(!fx.screen().contains("EXPLORER"));

    let name = |fx: &Fixture| fx.app.workspace.active().unwrap().buffer.name();
    assert_eq!(name(&fx), "b.txt");
    fx.key(KeyCode::PageDown, KeyModifiers::CONTROL);
    assert_eq!(name(&fx), "a.txt", "wraps around");
    fx.key(KeyCode::Char('9'), KeyModifiers::ALT);
    assert_eq!(name(&fx), "b.txt", "Alt+9: the last tab");
}

#[test]
fn alt_f5_goes_to_the_next_change() {
    let mut fx = Fixture::new("changes", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let b = 2;\n}\n",
    );
    fx.draw();
    fx.key(KeyCode::F(5), KeyModifiers::ALT);
    assert_eq!(fx.cursor().0, 1, "a changed");
    fx.key(KeyCode::F(5), KeyModifiers::ALT);
    assert_eq!(fx.cursor().0, 3, "println added");
}

// Mouse.

#[test]
fn clicks_in_the_text_place_the_cursor_and_select() {
    let mut fx = Fixture::new("click", &[("main.rs", RUST)]);
    fx.open("main.rs");
    let screen = fx.screen();
    let at = find_on(&screen, "let b").unwrap();
    fx.click(at);
    assert_eq!(fx.cursor(), (2, 4));
    assert_eq!(fx.app.workspace.active().unwrap().selection(), None);

    // Second press on the same cell selects the word.
    fx.click(at);
    let selection = fx.app.workspace.active().unwrap().selection().unwrap();
    assert_eq!(
        (
            (selection.0.line, selection.0.col),
            (selection.1.line, selection.1.col)
        ),
        ((2, 4), (2, 7))
    );

    // Dragging selects.
    let end = find_on(&screen, "println").unwrap();
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(at.x + 1, at.y),
    );
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), end);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), end);
    let selection = fx.app.workspace.active().unwrap().selection().unwrap();
    assert_eq!((selection.0.line, selection.1.line), (2, 3));
    assert_eq!(fx.cursor(), (3, 4));
}

#[test]
fn tabs_activate_on_a_click_and_close_on_a_middle_click() {
    let mut fx = Fixture::new("tabs", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    fx.draw();
    let tab = |fx: &Fixture, index: usize| {
        let hit = fx.app.view.tabs.iter().find(|t| t.index == index).unwrap();
        hit.area.as_position()
    };
    let first = tab(&fx, 0);
    fx.click(first);
    assert_eq!(fx.app.workspace.active_index(), Some(0));
    fx.mouse(MouseEventKind::Down(MouseButton::Middle), first);
    assert_eq!(fx.app.workspace.tab_count(), 1);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "b.txt");
}

#[test]
fn the_wheel_scrolls_and_the_sidebar_edge_drags() {
    let lines: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut fx = Fixture::new("wheel", &[("long.txt", &lines)]);
    fx.open("long.txt");
    let screen = fx.screen();
    let text = find_on(&screen, "line 5").unwrap();
    fx.mouse(MouseEventKind::ScrollDown, text);
    fx.mouse(MouseEventKind::ScrollDown, text);
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 6);
    fx.mouse(MouseEventKind::ScrollUp, text);
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 3);

    let width = fx.app.layout.sidebar_width();
    let edge = fx.app.view.areas.sidebar_border().unwrap().as_position();
    fx.mouse(MouseEventKind::Down(MouseButton::Left), edge);
    let to = Position::new(edge.x + 5, edge.y);
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), to);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), to);
    assert_eq!(fx.app.layout.sidebar_width(), width + 5);
    // After release, moving doesn't resize.
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(to.x + 5, to.y),
    );
    assert_eq!(fx.app.layout.sidebar_width(), width + 5);
}

// Screen.

#[test]
fn the_screen_shows_the_file_its_tab_and_the_status() {
    let mut fx = Fixture::new("screen", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.press(KeyCode::Down);
    let screen = fx.screen();
    assert!(find_on(&screen, "main.rs ×").is_some(), "the tab");
    // Number, then the line's region chevron.
    assert!(find_on(&screen, "1 ▾ fn main() {").is_some(), "{screen}");
    // Above the frame's bottom edge.
    let status = screen.lines().rev().nth(1).unwrap();
    assert!(status.contains("Ln 2, Col 1"), "{status}");
    assert!(status.contains("Rust"), "{status}");
}

#[test]
fn the_outer_frame_goes_around_the_screen_joined_to_its_lines() {
    let mut fx = Fixture::new("outer-frame", &[("main.rs", RUST)]);
    // Wide enough to see the sidebar joint.
    fx.resize(200, 30);
    fx.open("main.rs");
    let screen = fx.screen();
    let lines: Vec<&str> = screen.lines().collect();
    let areas = fx.app.view.areas;
    let (activity, sidebar) = (
        areas.activity_bar.right() as usize - 1,
        areas.sidebar.unwrap().right() as usize - 1,
    );
    let at = |row: usize, col: usize| lines[row].chars().nth(col).unwrap();
    // Title on the top edge.
    let top = lines[0];
    assert!(top.starts_with("┌ ▶ VCRUST ─"), "{top}");
    assert!(top.contains(" main.rs - "), "{top}");
    assert!(top.ends_with('┐'), "{top}");
    assert_eq!(at(0, sidebar), '┬', "the sidebar's border joins it");
    // Sides, joined by the status border.
    let border = areas.status_border.y as usize;
    assert_eq!((at(1, 0), at(1, 199)), ('│', '│'));
    assert_eq!((at(border, 0), at(border, 199)), ('├', '┤'));
    assert_eq!((at(border, activity), at(border, sidebar)), ('┴', '┴'));
    let bottom = lines.last().unwrap();
    assert_eq!(*bottom, format!("└{}┘", "─".repeat(198)));

    // Off: edge to edge.
    fx.app.set_setting("vcrust.outerFrame", Some(false.into()));
    let screen = fx.screen();
    assert!(screen.starts_with(" ▶ VCRUST "), "{screen}");
    assert!(screen.lines().last().unwrap().contains("Ln 1, Col 1"));
    assert_eq!(fx.app.view.areas.frame, None);
}

#[test]
fn a_diff_shows_the_old_text_beside_the_new() {
    let mut fx = Fixture::new("diff", &[("main.rs", RUST)]);
    fx.resize(140, 30);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let c = 3;\n}\n",
    );
    let path = fx.path("main.rs");
    fx.app.open_diff(path, DiffKind::WorkingTree, true);
    let screen = fx.screen();
    assert!(screen.contains("main.rs (Working Tree)"));
    // Changed lines face their replacements; println has filler.
    let row = |text: &str| screen.lines().find(|line| line.contains(text)).unwrap();
    assert!(row("let a = 0;").contains("let a = 1;"));
    assert!(row("let c = 3;").contains("let b = 2;"));
    assert!(row("println!").contains("╱╱╱"));

    // Inline: removals then additions, marked.
    fx.app.diff_inline = true;
    let screen = fx.screen();
    let removed = find_on(&screen, "-     let a = 0;").unwrap();
    let added = find_on(&screen, "+     let a = 1;").unwrap();
    assert!(removed.y < added.y);
}

#[test]
fn clicks_in_a_diff_place_the_cursor_on_the_new_side() {
    let mut fx = Fixture::new("diff-click", &[("main.rs", RUST)]);
    fx.resize(140, 30);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let c = 3;\n}\n",
    );
    let path = fx.path("main.rs");
    fx.app.open_diff(path.clone(), DiffKind::WorkingTree, true);
    let screen = fx.screen();
    let at = find_on(&screen, "let b").unwrap();
    fx.click(at);
    assert_eq!(fx.cursor(), (2, 4));

    // Dragging selects past filler to the target line.
    let end = find_on(&screen, "println").unwrap();
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(at.x + 1, at.y),
    );
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), end);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), end);
    let selection = fx.app.workspace.active().unwrap().selection().unwrap();
    assert_eq!((selection.0.line, selection.1.line), (2, 3));
    assert_eq!(fx.cursor(), (3, 4));

    // Inline: the added row takes the click.
    fx.app.diff_inline = true;
    let screen = fx.screen();
    let at = find_on(&screen, "+     let a = 1;").unwrap();
    fx.click(Position::new(at.x + 6, at.y));
    assert_eq!(fx.cursor(), (1, 4));

    // Clicks on the old side go to the facing new line's start.
    fx.app.diff_inline = false;
    let screen = fx.screen();
    fx.click(find_on(&screen, "let c").unwrap());
    assert_eq!(fx.cursor(), (2, 0));

    // Staged diffs are read-only and cursorless: clicks do nothing.
    fx.app.open_diff(path, DiffKind::Staged, true);
    let screen = fx.screen();
    fx.click(find_on(&screen, "let a = 0;").unwrap());
    assert_eq!(fx.cursor(), (2, 0));
}

// Multiple cursors.

#[test]
fn multiple_cursors_from_keys_and_alt_click() {
    let mut fx = Fixture::new("carets", &[("a.txt", "let x = x + 1;\nfoo\nbar\n")]);
    fx.open("a.txt");

    // Ctrl+D: the word, then its next match; typing goes to both.
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.ctrl('d');
    fx.ctrl('d');
    fx.ctrl('d');
    let screen = fx.screen();
    assert!(screen.contains("2 selections (2 selected)"), "{screen}");
    fx.type_text("y");
    assert_eq!(fx.line(0), "let y = y + 1;");
    fx.ctrl('z');
    assert_eq!(fx.line(0), "let x = x + 1;");
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    assert!(fx.app.workspace.active().unwrap().carets().is_empty());

    // Ctrl+Alt+Down and Alt+click add carets, drawn as reversed cells.
    fx.key(KeyCode::Home, KeyModifiers::CONTROL);
    fx.press(KeyCode::Down);
    fx.key(KeyCode::Down, KeyModifiers::CONTROL | KeyModifiers::ALT);
    fx.draw();
    let text = fx.app.view.editor_text;
    let cell = fx.cell_at(Position::new(text.x, text.y + 1));
    assert!(
        cell.modifier.contains(ratatui::style::Modifier::REVERSED),
        "{cell:?}"
    );
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: text.x + 4,
        row: text.y,
        modifiers: KeyModifiers::ALT,
    }));
    fx.type_text("-");
    assert_eq!(fx.text(), "let -x = x + 1;\n-foo\n-bar\n");

    // Ctrl+X takes a line from each; Ctrl+V gives each its line back.
    fx.key(KeyCode::Left, KeyModifiers::SHIFT);
    fx.ctrl('x');
    assert_eq!(fx.text(), "let x = x + 1;\nfoo\nbar\n");
    fx.press(KeyCode::End);
    fx.ctrl('v');
    assert_eq!(fx.text(), "let x = x + 1;-\nfoo-\nbar-\n");
}

// Markdown preview.

#[test]
fn the_markdown_preview_renders_follows_edits_and_scrolls() {
    let mut text = String::from("# Notes\n\nSome **bold** text.\n\n");
    for i in 0..60 {
        text.push_str(&format!("- item {i}\n"));
    }
    let mut fx = Fixture::new("markdown", &[("a.md", &text), ("b.txt", "b\n")]);
    fx.resize(120, 30);

    // Not Markdown: a word why.
    fx.open("b.txt");
    fx.app.run_command(Command::MarkdownPreview);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Open a Markdown file to preview it")
    );

    // Ctrl+K V: beside the file, rendered.
    fx.open("a.md");
    fx.ctrl('k');
    fx.press(KeyCode::Char('v'));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert!(fx.app.workspace.markdown_active());
    let screen = fx.screen();
    assert!(screen.contains("Preview a.md"), "{screen}");
    assert!(screen.contains("━━━━━━"), "the heading's rule: {screen}");
    assert!(screen.contains("• item 0"), "{screen}");

    // Edits in the file show at once.
    fx.app.workspace.focus_group(0);
    fx.app.workspace.active_mut().unwrap().go_to(0, 7);
    fx.type_text(" and more");
    let screen = fx.screen();
    assert!(screen.contains("Notes and more"), "{screen}");

    // Keys and the wheel scroll it, no further than the end.
    fx.app.workspace.focus_group(1);
    fx.draw();
    fx.press(KeyCode::End);
    let screen = fx.screen();
    assert!(screen.contains("• item 59"), "{screen}");
    assert!(!screen.contains("• item 0 "), "{screen}");
    let text_before = fx.app.workspace.docs()[0].buffer.contents();
    fx.type_text("x");
    assert_eq!(
        fx.app.workspace.docs()[0].buffer.contents(),
        text_before,
        "read-only"
    );
    fx.press(KeyCode::Home);
    assert!(fx.screen().contains("• item 0"));
    let area = fx.app.view.groups[1].area;
    fx.mouse(
        MouseEventKind::ScrollDown,
        Position::new(area.x + 5, area.y + 5),
    );
    assert_eq!(fx.app.workspace.group_markdown(1).unwrap().1, 3);

    // Ctrl+Alt+V in the preview: back to the file; again, the preview.
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fx.key(KeyCode::Char('v'), ctrl_alt);
    assert!(!fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.md");
    fx.key(KeyCode::Char('v'), ctrl_alt);
    assert!(fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.focused_group(), 0, "in its own group");

    // The buttons: the file's opens the preview beside it, the preview's goes
    // back to the file.
    let button = |fx: &mut Fixture, kind: DiffButton| {
        fx.draw();
        let found = fx.app.view.diff_buttons.iter().find(|(_, _, b)| *b == kind);
        found.map(|&(rect, group, _)| (Position::new(rect.x, rect.y), group))
    };
    let (at, group) = button(&mut fx, DiffButton::PreviewSource).expect("the preview's button");
    assert_eq!(group, 0);
    fx.click(at);
    assert!(!fx.app.workspace.markdown_active());
    assert!(
        button(&mut fx, DiffButton::PreviewSource).is_some(),
        "group 1 still previews"
    );
    fx.app.workspace.focus_group(1);
    fx.app
        .workspace
        .close(fx.app.workspace.active_index().unwrap());
    let (at, _) = button(&mut fx, DiffButton::Preview).expect("the file's button");
    fx.click(at);
    assert!(fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.focused_group(), 1, "beside the file");
}

// Minimap.

#[test]
fn the_minimap_marks_git_changes_and_rulers() {
    let mut fx = Fixture::new("minimap-marks", &[("a.txt", "a\nnew\nb\n")]);
    fx.open("a.txt");
    fx.set_git_base("a.txt", "a\nb\n");
    settings::apply(settings::Settings {
        rulers: vec![16],
        ..Default::default()
    });
    fx.draw();
    let map = fx.app.view.minimap;
    assert!(!map.is_empty());
    let palette = crate::theme::palette();
    // Line 2 (added) is the first row's lower half, in the first column.
    let first = fx.cell_at(Position::new(map.x, map.y));
    assert_eq!(first.bg, palette.gutter_added, "{first:?}");
    assert_ne!(first.fg, palette.gutter_added, "line 1 is unchanged");
    // Column 16 is the third cell: the ruler, the lines being short.
    let ruler = fx.cell_at(Position::new(map.x + 2, map.y + 1));
    let past = fx.cell_at(Position::new(map.x + 3, map.y + 1));
    let faint = crate::theme::lerp(past.fg, palette.ruler, 0.35);
    assert_eq!((ruler.fg, ruler.bg), (faint, faint), "{ruler:?}");
}

// Session.

#[test]
fn a_session_brings_back_tabs_cursors_and_the_sidebar() {
    let mut fx = Fixture::new("session", &[("a.txt", "a\nb\nc\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Right);
    fx.open("b.txt");
    fx.ctrl('b');
    fx.key(KeyCode::Char('2'), KeyModifiers::ALT);
    fx.key(KeyCode::Char('1'), KeyModifiers::ALT);
    fx.app.graph.collapsed = true;
    fx.app.panel.problem_severities = [true, false, true];
    fx.app.run_command(Command::ToggleInlineDiff);
    fx.app.find.options.case = true;
    fx.app.search.options.regex = true;
    let session = fx.app.session();
    assert_eq!(session.groups[0].tabs.len(), 2);
    assert!(session.graph_collapsed);

    fx.ctrl('w');
    fx.ctrl('w');
    fx.ctrl('b');
    fx.app.graph.collapsed = false;
    fx.app.panel.problem_severities = [true; 3];
    fx.app.diff_inline = false;
    fx.app.find.options = Default::default();
    fx.app.search.options = Default::default();
    assert_eq!(fx.app.workspace.tab_count(), 0);
    fx.app.apply_session(session);
    assert_eq!(fx.app.workspace.tab_count(), 2);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.txt");
    assert_eq!(fx.cursor(), (1, 1));
    assert!(!fx.app.layout.sidebar_visible);
    assert!(fx.app.graph.collapsed);
    assert_eq!(fx.app.panel.problem_severities, [true, false, true]);
    assert!(fx.app.diff_inline);
    assert!(fx.app.find.options.case && !fx.app.find.options.regex);
    assert!(fx.app.search.options.regex && !fx.app.search.options.case);
}

// Source Control.

fn names(changes: &[git::Change]) -> Vec<String> {
    changes
        .iter()
        .map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn source_control_stages_commits_and_discards() {
    let Some(mut fx) = Fixture::with_git("scm", &[("a.txt", "a\nb\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nB\n").unwrap();
    fs::write(fx.path("c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);

    // `+` stages the first file, a.txt.
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.scm.selected_file().unwrap().0.path, fx.path("a.txt"));
    fx.press(KeyCode::Char('+'));
    fx.wait_until("a.txt staged", |app| app.git.snapshot.staged.len() == 1);
    assert_eq!(names(&fx.app.git.snapshot.staged), ["a.txt"]);
    let screen = fx.screen();
    assert!(screen.contains("Staged Changes"), "{screen}");
    assert!(screen.contains("Message (Enter to commit on"), "{screen}");

    // Typing in the list goes to the message; Enter commits.
    fx.type_text("Fix b");
    assert!(fx.app.scm.in_input);
    fx.press(KeyCode::Enter);
    fx.wait_until("the commit", |app| app.git.snapshot.staged.is_empty());
    assert!(fx.app.message.as_deref().unwrap().ends_with(" Fix b"));
    assert_eq!(fx.app.scm.message.text, "", "the message is used up");
    assert_eq!(names(&fx.app.git.snapshot.unstaged), ["c.txt"]);

    // Nothing staged: Enter offers to commit all.
    fs::write(fx.path("a.txt"), "a\nB\nmore\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("a.txt changed", |app| app.git.snapshot.unstaged.len() == 2);
    fx.type_text("Everything");
    fx.press(KeyCode::Enter);
    assert!(fx.app.prompt.is_some());
    fx.press(KeyCode::Enter);
    fx.wait_until("everything committed", |app| {
        app.git.snapshot.unstaged.is_empty() && app.message.as_deref() != Some("")
    });

    // Delete discards after confirming.
    fs::write(fx.path("a.txt"), "changed\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("a.txt changed", |app| app.git.snapshot.unstaged.len() == 1);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Delete);
    assert!(fx.screen().contains("Discard the changes in 'a.txt'?"));
    fx.press(KeyCode::Enter);
    fx.wait_until("a.txt discarded", |app| {
        app.git.snapshot.unstaged.is_empty()
    });
    assert_eq!(
        fs::read_to_string(fx.path("a.txt")).unwrap(),
        "a\nB\nmore\n"
    );
}

#[test]
fn the_graph_lists_the_commits_under_the_changes() {
    let Some(mut fx) = Fixture::with_git("graph", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    assert!(Fixture::git(
        &root,
        &["commit", "-qam", "Second\n\nWhy it was."]
    ));
    assert!(Fixture::git(&root, &["tag", "v1"]));
    fs::write(fx.path("c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the history", |app| {
        app.graph.commits.len() == 2 && names(&app.git.snapshot.unstaged) == ["c.txt"]
    });

    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = fx.screen();
    assert!(screen.contains("Graph"), "{screen}");
    let second = find_on(&screen, "Second").expect(&screen);
    let first = find_on(&screen, "First").expect(&screen);
    assert!(second.y < first.y, "newest first");
    assert!(screen.contains("● ⎇ main # v1 Second"), "{screen}");
    let changes = find_on(&screen, "c.txt").unwrap();
    assert!(changes.y < second.y, "under the changes");

    // Down from the last file enters the graph; Up from its first commit
    // returns.
    fx.press(KeyCode::Down);
    assert!(fx.app.graph.active);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "Second");
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "First");
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Up);
    assert!(!fx.app.graph.active);
    assert_eq!(fx.app.scm.selected_file().unwrap().0.path, fx.path("c.txt"));
    fx.press(KeyCode::Tab);
    assert!(fx.app.graph.active);
    fx.press(KeyCode::Tab);
    assert!(!fx.app.graph.active);

    // Clicking selects a commit; its hover shows details.
    fx.click(first);
    assert!(fx.app.graph.active);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "First");
    let target = fx.app.hover_target(second).expect("a commit's hover");
    fx.app.hover = Some(Hover {
        target,
        at: second,
        since: Instant::now(),
        shown: false,
        lines: Vec::new(),
    });
    fx.app.show_hover();
    let lines = fx.app.hover.as_ref().unwrap().lines.clone();
    assert_eq!(lines[0], "Second");
    assert!(
        lines[1].starts_with("Test <test@example.com>, "),
        "{lines:?}"
    );
    assert_eq!(lines[3], "main, v1");
    assert_eq!(lines[5], "Why it was.");

    // New commits load; the heading folds.
    assert!(Fixture::git(&root, &["add", "c.txt"]));
    assert!(Fixture::git(&root, &["commit", "-qm", "Third"]));
    fx.app.refresh_git();
    fx.wait_until("the new commit", |app| app.graph.commits.len() == 3);
    assert_eq!(
        fx.app.graph.selected_commit().unwrap().summary,
        "First",
        "still selected"
    );
    let heading = find_on(&fx.screen(), "Graph").unwrap();
    fx.click(heading);
    let screen = fx.screen();
    assert!(!screen.contains("Third"), "{screen}");
    assert!(!fx.app.graph.active);
    // Folded at the bottom.
    let folded = find_on(&screen, "Graph").unwrap();
    assert!(folded.y > heading.y, "{screen}");
    fx.click(folded);
    let screen = fx.screen();
    assert!(screen.contains("Third"), "{screen}");

    // Palette: focus graph, copy ID or message.
    fx.app.focus = Focus::Editor;
    fx.app.run_command(Command::FocusGraph);
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert!(fx.app.graph.active);
    fx.press(KeyCode::Home);
    fx.press(KeyCode::Down);
    let second = fx.app.graph.commits[1].id;
    fx.app.run_command(Command::GitCopyCommitId);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, second.to_string());
    let short = second.to_hex_with_len(7).to_string();
    assert_eq!(fx.app.message, Some(format!("Copied the ID of {short}")));
    fx.app.run_command(Command::GitCopyCommitMessage);
    assert_eq!(
        fx.app.clipboard.paste().unwrap().text,
        "Second\n\nWhy it was."
    );

    // Off: no graph; on: reloaded.
    fx.app
        .set_setting("scm.showHistoryGraph", Some(false.into()));
    let screen = fx.screen();
    assert!(
        !screen.contains("Graph") && !screen.contains("Third"),
        "{screen}"
    );
    assert!(!fx.app.graph.active);
    fx.app.run_command(Command::FocusGraph);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The graph is off (scm.showHistoryGraph)")
    );
    fx.app.set_setting("scm.showHistoryGraph", None);
    assert!(fx.app.graph.loading);
    fx.wait_until("the history again", |app| !app.graph.loading);
    assert!(fx.screen().contains("Third"));
}

#[test]
fn a_commits_files_open_in_read_only_diffs() {
    let Some(mut fx) = Fixture::with_git("graph-files", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Change two"]));
    assert!(Fixture::git(&root, &["rm", "-q", "a.txt"]));
    assert!(Fixture::git(&root, &["commit", "-qm", "Remove a"]));
    fx.app.refresh_git();
    fx.wait_until("the history", |app| {
        app.graph.commits.len() == 3 && app.git.snapshot.unstaged.is_empty()
    });
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );

    // Enter lists files; Left folds.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected(), Some(Item::Commit(1)));
    fx.press(KeyCode::Enter);
    let screen = fx.screen();
    let commit = find_on(&screen, "Change two").expect(&screen);
    let file = find_on(&screen, "a.txt").expect(&screen);
    assert_eq!(file.y, commit.y + 1, "{screen}");
    fx.press(KeyCode::Left);
    assert!(!fx.app.graph.is_expanded(1));
    fx.press(KeyCode::Right);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected(), Some(Item::File(1, 0)));

    // Enter on a file: its change (a.txt deleted).
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    let id = fx.app.graph.commits[1].id.to_hex_with_len(7).to_string();
    let screen = fx.screen();
    assert!(screen.contains(&format!("a.txt ({id})")), "{screen}");
    assert!(screen.contains("TWO"), "{screen}");
    assert!(fx.app.workspace.docs().is_empty(), "the file is not opened");
    // Read-only.
    fx.type_text("x");
    assert_eq!(
        fx.app.message.as_deref(),
        Some("This diff is read-only: open the file to edit it")
    );

    // Deleted in that commit.
    fx.app.focus = Focus::Sidebar;
    let screen = fx.screen();
    let removed = find_on(&screen, "Remove a").expect(&screen);
    fx.click(removed);
    assert!(fx.app.graph.is_expanded(0), "a click lists them too");
    fx.screen();
    let gone = Position::new(removed.x + 2, removed.y + 1);
    fx.click(gone);
    assert_eq!(fx.app.focus, Focus::Sidebar, "a click keeps the focus");
    let screen = fx.screen();
    assert_eq!(fx.app.workspace.tab_count(), 2, "{screen}");
    // Closes like any tab.
    fx.app.focus = Focus::Editor;
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 1);
}

#[test]
fn changes_stage_and_revert_from_the_gutter() {
    let base = "one\ntwo\nthree\nfour\nfive\n";
    let Some(mut fx) = Fixture::with_git("hunks", &[("a.txt", base)]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "ONE\ntwo\nthree\nfour\nFIVE\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the markers", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // Ctrl+K Ctrl+Alt+S stages only the change at the cursor.
    fx.ctrl('k');
    fx.key(
        KeyCode::Char('s'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    let path = fx.path("a.txt");
    fx.wait_until("the first change staged", |app| {
        app.git
            .snapshot
            .bases
            .get(&path)
            .cloned()
            .flatten()
            .as_deref()
            == Some("ONE\ntwo\nthree\nfour\nfive\n")
    });

    // The peek's Revert restores the index line.
    let screen = fx.screen();
    let marker = find_on(&screen, "▎  FIVE").expect(&screen);
    fx.click(marker);
    assert!(fx.app.peek.is_some(), "{screen}");
    fx.draw();
    let revert = fx
        .app
        .view
        .peek_buttons
        .iter()
        .find(|(_, b)| *b == PeekButton::Revert)
        .unwrap()
        .0;
    fx.click(revert.as_position());
    assert_eq!(fx.text(), "ONE\ntwo\nthree\nfour\nfive\n");
}

#[test]
fn the_branch_picker_creates_and_switches_branches() {
    let Some(mut fx) = Fixture::with_git("branches", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.refresh_git();
    fx.wait_until("the branch", |app| app.git.snapshot.branch.is_some());

    // Branch click lists branches; typing a name creates one.
    let screen = fx.screen();
    let branch = find_on(&screen, "⎇ main").expect(&screen);
    fx.click(branch);
    let screen = fx.screen();
    assert!(screen.contains("+ Create new branch..."), "{screen}");
    assert!(screen.contains("main"));
    fx.type_text("feature");
    assert!(fx.screen().contains("+ Create new branch 'feature'"));
    fx.press(KeyCode::Enter);
    fx.wait_until("the new branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("feature")
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Switched to a new branch 'feature'")
    );

    // Picking checks out.
    fx.app.run_command(Command::GitCheckout);
    fx.type_text("main");
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(
        quick.items[0].label, "main",
        "an existing name offers no new branch"
    );
    fx.press(KeyCode::Enter);
    fx.wait_until("main again", |app| {
        app.git.snapshot.branch.as_deref() == Some("main")
    });

    // Create Branch only asks a name, and waits for one.
    fx.app.run_command(Command::GitCreateBranch);
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.is_some());
    fx.type_text("fix");
    fx.press(KeyCode::Enter);
    fx.wait_until("the fix branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("fix")
    });
}

#[test]
fn the_current_line_shows_its_blame() {
    let Some(mut fx) = Fixture::with_git("blame", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // Committed line: author, age, summary.
    fx.app.track_blame();
    assert_eq!(fx.app.blame_text(), None, "not before the cursor rests");
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());
    assert_eq!(fx.app.blame_text(), Some("Test, just now • First"));
    let screen = fx.screen();
    let row = screen.lines().find(|l| l.contains("1   one")).unwrap();
    assert!(row.contains("one   Test, just now • First"), "{screen}");

    // Changed line: uncommitted.
    fx.press(KeyCode::Down);
    fx.app.track_blame();
    assert_eq!(fx.app.blame_text(), None);
    fx.app.look_up_blame();
    assert_eq!(fx.app.blame_text(), Some("You, Uncommitted changes"));
}

#[test]
fn the_sync_item_counts_commits_and_syncs_them() {
    let mut fx = Fixture::new("sync", &[]);
    fx.app.git.snapshot.branch = Some("main".into());
    fx.app.git.snapshot.upstream = Some(git::Upstream {
        name: "origin/main".into(),
        ahead: 1,
        behind: 2,
    });
    let screen = fx.screen();
    let item = find_on(&screen, "⟳ 2↓ 1↑").expect(&screen);
    assert!(screen.contains("⎇ main ⟳ 2↓ 1↑"), "{screen}");
    // Sync click confirms, then syncs.
    fx.click(item);
    let prompt = fx.app.prompt.as_ref().expect("the confirmation");
    assert_eq!(
        prompt.title,
        "Pull 2 commits and push 1, from and to 'origin/main'?"
    );
    fx.press(KeyCode::Esc);
    assert!(fx.app.prompt.is_none());
    fx.click(item);
    fx.press(KeyCode::Enter);
    // (Not a repository: nowhere to sync.)
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The folder currently open doesn't have a git repository")
    );

    // Clicking a choice takes it; clicking elsewhere in the prompt doesn't
    // close it.
    fx.app.message = None;
    fx.click(item);
    let title = find_on(&fx.screen(), "Pull 2 commits").unwrap();
    fx.click(Position::new(fx.app.view.prompt.right() - 2, title.y));
    assert!(fx.app.prompt.is_some(), "the border keeps it open");
    let cancel = find_on(&fx.screen(), " Cancel").unwrap();
    fx.click(cancel);
    assert!(fx.app.prompt.is_none());
    assert_eq!(fx.app.message, None, "no sync");
    fx.click(item);
    let sync = find_on(&fx.screen(), " Sync").unwrap();
    fx.click(sync);
    assert!(fx.app.prompt.is_none());
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The folder currently open doesn't have a git repository")
    );

    // Up to date: icon only.
    fx.app.git.snapshot.upstream = Some(git::Upstream {
        name: "origin/main".into(),
        ahead: 0,
        behind: 0,
    });
    fx.app.message = None;
    let screen = fx.screen();
    assert!(screen.contains("⎇ main ⟳  Ctrl+S"), "{screen}");

    // No upstream with a remote: Publish.
    fx.app.git.snapshot.upstream = None;
    fx.app.git.snapshot.publishable = true;
    let screen = fx.screen();
    assert!(screen.contains("⎇ main ☁ Publish"), "{screen}");
}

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

#[test]
fn diagnostics_hover_and_navigation_come_from_the_server() {
    let text = "fn main() {\n    bad();\n    meh(1, 2);\n}\n";
    let mut fx = Fixture::new("lsp-nav", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 2
    });

    // Colored squiggles; counts in the status bar.
    let screen = fx.screen();
    let bad = find_on(&screen, "bad();").expect(&screen);
    let cell = fx.cell_at(bad);
    assert!(cell.modifier.contains(ratatui::style::Modifier::UNDERLINED));
    assert_eq!(
        cell.underline_color,
        crate::theme::palette().diagnostic_error
    );
    let meh = find_on(&screen, "meh(").unwrap();
    assert_eq!(
        fx.cell_at(meh).underline_color,
        crate::theme::palette().diagnostic_warning
    );
    assert!(screen.contains("⊗ 1 ⚠ 1"), "{screen}");

    // Hover: diagnostic, then server text.
    fx.app.hover = Some(Hover {
        target: HoverTarget::Text {
            path: path.clone(),
            line: 1,
            col: 5,
        },
        at: bad,
        since: Instant::now(),
        shown: false,
        lines: Vec::new(),
    });
    fx.app.show_hover();
    fx.wait_until("the hover", |app| {
        app.hover
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .any(|l| l == "The entry point.")
    });
    assert_eq!(
        fx.app.hover.as_ref().unwrap().lines,
        [
            "error[M1]: bad call (mock)",
            "",
            "fn main()",
            "",
            "The entry point."
        ]
    );

    // F8 next problem, F12 definition, Shift+F12 references.
    fx.press(KeyCode::F(8));
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .starts_with("Error 1 of 2: bad call")
    );
    fx.press(KeyCode::F(12));
    fx.wait_until("the definition", |app| {
        app.workspace.active().unwrap().cursor() == crate::editor::Position { line: 0, col: 3 }
    });
    fx.key(KeyCode::F(12), KeyModifiers::SHIFT);
    fx.wait_until("the references", |app| app.quick.is_some());
    let labels: Vec<String> = fx
        .app
        .quick
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(labels, ["fn main() {", "meh(1, 2);"]);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 2, col: 4 }
    );

    // Problems lists and opens them.
    fx.key(
        KeyCode::Char('M'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = fx.screen();
    assert!(
        screen.contains("bad call  mock(M1) [Ln 2, Col 5]"),
        "{screen}"
    );
    assert!(screen.contains("meh value"));
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
}

#[test]
fn completion_signature_help_rename_and_format() {
    let text = "fn main() {\n    add( 1\n}\n";
    let mut fx = Fixture::new("lsp-edit", &[("a.rs", text), ("b.rs", "main\n")]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| {
        app.lsp.diagnostics(&path).is_empty() && app.lsp.active()
    });

    // Typing requests suggestions, filtered as you type.
    fx.app.workspace.active_mut().unwrap().go_to(2, 0);
    fx.type_text("p");
    fx.wait_until("the suggestions", |app| app.completion.is_some());
    fx.type_text("r");
    let completion = fx.app.completion.as_ref().unwrap();
    let shown: Vec<&str> = (0..completion.shown.len())
        .map(|i| completion.item(i).unwrap().label.as_str())
        .collect();
    assert_eq!(shown, ["print", "println!"]);
    assert!(fx.screen().contains("fn print()"));
    // Enter inserts a snippet, cursor at its first stop.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.completion.is_none());
    assert_eq!(fx.line(2), "println!(\"\")}");
    assert_eq!(fx.app.workspace.active().unwrap().cursor().col, 10);

    // `,` shows the signature, second parameter active.
    fx.app.workspace.active_mut().unwrap().go_to(1, 10);
    fx.type_text(",");
    fx.wait_until("the signature", |app| app.signature.is_some());
    let signature = fx.app.signature.clone().unwrap();
    assert_eq!(signature.label, "fn add(a: i32, b: i32)");
    assert_eq!(signature.active, Some(15..21));
    fx.press(KeyCode::Esc);
    assert!(fx.app.signature.is_none());

    // Shift+Alt+F formats.
    fx.key(KeyCode::Char('F'), KeyModifiers::SHIFT | KeyModifiers::ALT);
    fx.wait_until("the formatting", |app| {
        let ed = app.workspace.active().unwrap();
        ed.buffer.line_chars(1).collect::<String>() == "    add(1,"
    });

    // A rename answered after more typing is dropped.
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.press(KeyCode::F(2));
    fx.app.prompt.as_mut().unwrap().field = crate::field::Field::new("start");
    fx.press(KeyCode::Enter);
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.type_text("x");
    fx.wait_until("the stale rename", |app| {
        app.message.as_deref() == Some("Rename: the file changed meanwhile, nothing was renamed")
    });
    assert_eq!(fx.line(0), "xfn main() {");
    assert_eq!(fs::read_to_string(fx.path("b.rs")).unwrap(), "main\n");
    fx.ctrl('z');

    // F2 renames in open and unopened files.
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.press(KeyCode::F(2));
    assert_eq!(fx.app.prompt.as_ref().unwrap().field.text, "main");
    fx.app.prompt.as_mut().unwrap().field = crate::field::Field::new("start");
    fx.press(KeyCode::Enter);
    fx.wait_until("the rename", |app| {
        app.message.as_deref() == Some("Renamed to 'start' in 2 files")
    });
    assert_eq!(fx.line(0), "fn start() {");
    assert_eq!(fs::read_to_string(fx.path("b.rs")).unwrap(), "start\n");
}

#[test]
fn a_signature_with_its_parameter_backwards_still_shows() {
    let mut fx = Fixture::new("signature-backwards", &[("a.rs", "add(1, 2)\n")]);
    fx.open("a.rs");
    fx.app.signature = Some(super::lsp::SignatureHelp {
        path: fx.path("a.rs"),
        label: "fn add(a: i32, b: i32)".into(),
        active: Some(std::ops::Range { start: 15, end: 7 }),
        documentation: String::new(),
    });
    assert!(fx.screen().contains("fn add(a: i32, b: i32)"));
}

#[test]
fn code_actions_show_a_lightbulb_and_apply_as_one_step() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("code-actions", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 1
    });

    // A lightbulb where fixes exist, with a hover naming its key.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.app.track_code_actions();
    fx.wait_until("the lightbulb", |app| app.lightbulb_shown());
    fx.draw();
    let bulb = fx.app.view.lightbulb.expect("drawn");
    assert_eq!(
        fx.cell_at(bulb.as_position()).symbol(),
        fx.app.icons.lightbulb()
    );
    let tip = fx.hover_lines(bulb.as_position());
    assert_eq!(tip, ["Show Code Actions (Ctrl+.)"]);
    fx.app.hover = None;

    // Ctrl+. lists them: preferred fix first, disabled ones hidden.
    fx.key(KeyCode::Char('.'), KeyModifiers::CONTROL);
    fx.wait_until("the actions", |app| app.menu.is_some());
    let titles: Vec<&str> = fx
        .app
        .code_action_choices
        .iter()
        .map(|c| c.title.as_str())
        .collect();
    assert_eq!(titles, ["Replace with good", "Mark the line"]);
    let screen = fx.screen();
    assert!(screen.contains("Replace with good"), "{screen}");
    assert!(!screen.contains("Not here"));

    // Enter applies; one undo reverts.
    fx.press(KeyCode::Enter);
    assert!(fx.app.menu.is_none());
    assert_eq!(fx.line(1), "    good();");
    assert!(!fx.app.lightbulb_shown(), "the text changed");
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(fx.line(1), "    bad();");

    // Lightbulb click lists them too; a command's edit comes back from the
    // server.
    fx.app.sync_lsp();
    fx.app.track_code_actions();
    fx.wait_until("the lightbulb again", |app| app.lightbulb_shown());
    fx.draw();
    let bulb = fx.app.view.lightbulb.expect("drawn");
    fx.click(bulb.as_position());
    fx.wait_until("the actions", |app| app.menu.is_some());
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    fx.wait_until("the server's edit", |app| {
        let ed = app.workspace.active().unwrap();
        ed.buffer.line_chars(1).collect::<String>() == "// marked"
    });
    assert_eq!(fx.line(2), "    bad();");
    assert_eq!(fx.app.message.as_deref(), Some("Mark"));

    // None: no lightbulb, and Ctrl+. says so.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.app.sync_lsp();
    fx.app.track_code_actions();
    fx.draw();
    assert!(fx.app.view.lightbulb.is_none());
    fx.key(KeyCode::Char('.'), KeyModifiers::CONTROL);
    fx.wait_until("the answer", |app| {
        app.message.as_deref() == Some("No code actions available")
    });
    assert!(fx.app.menu.is_none());
}

#[test]
fn inlay_hints_go_between_the_text_out_of_the_cursors_way() {
    let text = "fn main() {\n    let x = add(1, 2);\n    let y = 3;\n}\n";
    let mut fx = Fixture::new("inlay-hints", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the hints", |app| app.inlay_hints.contains_key(&path));

    // Faded hints: a type, a padded parameter name.
    let screen = fx.screen();
    assert!(screen.contains("   let x: i32 = add(a: 1, 2);"), "{screen}");
    assert!(screen.contains("   let y: i32 = 3;"));
    let text_area = fx.app.view.editor_text;
    let y = text_area.y + 1;
    let hint = Position::new(text_area.x + 9, y);
    assert_eq!(fx.cell_at(hint).symbol(), ":");
    assert_ne!(
        fx.cell_at(hint).bg,
        fx.cell_at(Position::new(text_area.x + 8, y)).bg
    );

    // The cursor at a hint's char is before it; past it, after.
    fx.app.workspace.active_mut().unwrap().go_to(1, 9);
    fx.draw();
    assert_eq!(fx.terminal.get_cursor_position().unwrap(), hint);
    fx.app.workspace.active_mut().unwrap().go_to(1, 10);
    fx.draw();
    let after = Position::new(text_area.x + 15, y);
    assert_eq!(fx.terminal.get_cursor_position().unwrap(), after);

    // Clicking a hint goes to its char; after it, to the text.
    fx.click(Position::new(text_area.x + 12, y));
    assert_eq!(fx.cursor(), (1, 9));
    fx.click(Position::new(text_area.x + 17, y));
    assert_eq!(fx.cursor(), (1, 12), "the `a` of `add`");

    // Editing hides the line's hints until new ones arrive; others stay.
    fx.app.workspace.active_mut().unwrap().go_to(1, 9);
    fx.type_text("z");
    let screen = fx.screen();
    assert!(screen.contains("   let xz = add(1, 2);"), "{screen}");
    assert!(screen.contains("   let y: i32 = 3;"));
    fx.app.sync_lsp();
    fx.wait_until("the new hints", |app| {
        let ed = app.workspace.active().unwrap();
        crate::app::hints_for(&app.inlay_hints, ed).is_some_and(|(_, skip)| skip.is_none())
    });
    assert!(fx.screen().contains("   let xz: i32 = add(a: 1, 2);"));

    // Off: none.
    fx.app
        .set_setting("editor.inlayHints.enabled", Some("off".into()));
    let screen = fx.screen();
    assert!(screen.contains("   let xz = add(1, 2);"), "{screen}");
    assert!(screen.contains("   let y = 3;"));
}

#[test]
fn inlay_hints_come_again_when_the_server_says_they_changed() {
    // Mock still loading: no hints, then a refresh.
    let text = "fn main() {\n    let x = 1; // loading\n}\n";
    let mut fx = Fixture::new("inlay-refresh", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the hints after the refresh", |app| {
        let ed = app.workspace.active().unwrap();
        app.inlay_hints.contains_key(&path)
            && crate::app::hints_for(&app.inlay_hints, ed).is_some_and(|(h, _)| !h.is_empty())
    });
    assert!(fx.screen().contains("   let x: i32 = 1; // loading"));
}

#[test]
fn symbols_make_the_breadcrumbs_the_outline_and_go_to_symbol() {
    let text = "struct Point {\n    x: i32,\n    y: i32,\n}\n\nfn main() {\n    let p = 1;\n}\n";
    let mut fx = Fixture::new("lsp-symbols", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols", |app| app.doc_symbols(&path).is_some());

    // Breadcrumbs include symbols at the cursor.
    fx.app.workspace.active_mut().unwrap().go_to(2, 6);
    let screen = fx.screen();
    assert!(screen.contains("a.rs › S Point › · y"), "{screen}");

    // Outline: tree with the cursor's symbol selected; Enter goes.
    fx.app.run_command(Command::ShowOutline);
    let screen = fx.screen();
    assert!(screen.contains(" OUTLINE"), "{screen}");
    assert!(screen.contains("S Point"));
    assert!(screen.contains("  · x i32"));
    assert!(screen.contains("f main fn main()"));
    assert_eq!(fx.app.outline.selected, 2);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 5, col: 3 }
    );

    // Ctrl+Shift+O: filtered symbols.
    fx.key(
        KeyCode::Char('O'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let labels = |fx: &Fixture| -> Vec<String> {
        fx.app
            .quick
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|i| i.label.clone())
            .collect()
    };
    assert_eq!(labels(&fx), ["Point", "x", "y", "main"]);
    fx.type_text("y");
    assert_eq!(labels(&fx), ["y"]);
    assert!(fx.screen().contains("field  i32"));
    fx.press(KeyCode::Enter);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 2, col: 4 }
    );

    // Edits refresh; clicking a symbol crumb goes there.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.type_text("w");
    fx.app.sync_lsp();
    fx.wait_until("the new symbols", |app| {
        let list = app.doc_symbols(&path).unwrap();
        list[0].children[0].name == "wx"
    });
    let screen = fx.screen();
    let crumb = find_on(&screen, "S Point").expect(&screen);
    fx.click(crumb);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 0, col: 7 }
    );
}

#[test]
fn folding_by_the_servers_ranges_chevrons_and_keys() {
    let text = "// one\n// two\nfn main() {\n    a();\n    b();\n}\nfn rest() {\n    c();\n}\n";
    let mut fx = Fixture::new("lsp-folding", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the folding ranges", |app| {
        let ed = app.workspace.active().unwrap();
        ed.fold_ranges_revision() == Some(ed.buffer.revision())
    });
    let _ = &path;
    // The comment folds by the server's range only.
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.fold_range(0), Some(1));
    assert_eq!(ed.fold_range(2), Some(4));

    // Chevrons per region; clicking folds with `⋯`.
    let screen = fx.screen();
    let row = find_on(&screen, "fn main() {").expect(&screen);
    let chevron = Position::new(row.x - 2, row.y);
    assert_eq!(fx.cell_at(chevron).symbol(), "▾", "{screen}");
    fx.click(chevron);
    let screen = fx.screen();
    assert!(screen.contains("fn main() { ⋯ "), "{screen}");
    assert!(!screen.contains("a();"));
    assert!(screen.contains("  6 "), "{screen}");
    assert_eq!(fx.cell_at(chevron).symbol(), "▸");
    // Down skips hidden lines.
    fx.app.workspace.active_mut().unwrap().go_to(2, 0);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 5);
    fx.click(chevron);
    assert!(fx.screen().contains("a();"));

    // Ctrl+K Ctrl+0 / Ctrl+J fold and unfold all; Ctrl+Shift+[ / ] at the
    // cursor.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('0'));
    let screen = fx.screen();
    assert!(
        screen.contains("// one ⋯") && screen.contains("fn rest() { ⋯"),
        "{screen}"
    );
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('j'), KeyModifiers::CONTROL);
    assert!(!fx.screen().contains('⋯'));
    fx.app.workspace.active_mut().unwrap().go_to(7, 2);
    fx.key(
        KeyCode::Char('['),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 6);
    assert!(fx.screen().contains("fn rest() { ⋯"));
    fx.key(
        KeyCode::Char(']'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(!fx.screen().contains('⋯'));
}

// Snippets.

#[test]
fn user_snippets_suggest_expand_and_take_tab_between_stops() {
    let mut fx = Fixture::new("snippets", &[("a.rs", "fn main() {\n    \n}\n")]);
    let dir = fx.root.join("config-snippets");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("rust.json"),
        r#"{
            // Comments are fine.
            "For loop": {
                "prefix": "forr",
                "body": ["for ${1:item} in ${2:list} {", "\t$1$0", "}"],
                "description": "A for loop"
            },
            "Pick": {"prefix": "pick", "body": "${1|one,two,three|} = $TM_FILENAME_BASE"}
        }"#,
    )
    .unwrap();
    crate::snippet::TEST_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    fx.open("a.rs");

    // No server: the prefix suggests the snippet.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.type_text("fo");
    let screen = fx.screen();
    assert!(
        screen.contains("forr") && screen.contains("A for loop"),
        "{screen}"
    );
    fx.press(KeyCode::Enter);
    // Indented like the line with the file's four spaces; first placeholder
    // selected, mirror filled.
    assert_eq!(fx.line(1), "    for item in list {");
    assert_eq!(fx.line(2), "        item");
    assert_eq!(fx.line(3), "    }");
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.selected_text().as_deref(), Some("item"));
    fx.type_text("x");
    assert_eq!(fx.line(2), "        x");
    fx.press(KeyCode::Tab);
    assert_eq!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .selected_text()
            .as_deref(),
        Some("list")
    );
    fx.key(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .selected_text()
            .as_deref(),
        Some("x")
    );
    fx.press(KeyCode::Tab);
    fx.press(KeyCode::Tab);
    // At the end, Tab indents again.
    let cursor = fx.app.workspace.active().unwrap().cursor();
    assert_eq!((cursor.line, cursor.col), (2, 9));
    assert!(!fx.app.workspace.active().unwrap().in_snippet());

    // Insert Snippet: choices shown, variables filled.
    fx.app.workspace.active_mut().unwrap().go_to(5, 0);
    fx.app.run_command(Command::InsertSnippet);
    let labels: Vec<String> = fx
        .app
        .quick
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(labels, ["For loop", "Pick"]);
    fx.type_text("pick");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.line(5), "one = a");
    assert!(fx.app.completion.is_some(), "the choices");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.line(5), "two = a");

    // Configure Snippets opens the language file.
    fx.app.run_command(Command::ConfigureSnippets);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.path(), Some(dir.join("rust.json").as_path()));
    crate::snippet::TEST_DIR.with(|d| *d.borrow_mut() = None);
}

// Sticky scroll.

/// An `impl` with a `fn` of `body` lines, then closers.
fn nested_rust(body: usize) -> String {
    let mut text = String::from("impl A {\n    fn b() {\n");
    for i in 0..body {
        text.push_str(&format!("        let x{i} = {i};\n"));
    }
    text.push_str("    }\n}\n");
    text
}

#[test]
fn the_blocks_scrolled_past_stick_at_the_top() {
    let mut fx = Fixture::new("sticky", &[("a.rs", &nested_rust(60))]);
    fx.open("a.rs");
    // Shown once at the cursor, then scrolled.
    fx.draw();
    fx.app.workspace.active_mut().unwrap().scroll_to(20);
    let screen = fx.screen();
    let text = fx.app.view.editor_text;
    let row = |y: u16| screen.lines().nth(y as usize).unwrap().to_string();
    assert!(
        row(text.y).contains("1 ") && row(text.y).contains("impl A {"),
        "{screen}"
    );
    assert!(row(text.y + 1).contains("fn b() {"), "{screen}");
    assert!(
        row(text.y + 2).contains("let x20 = 20;"),
        "under them, the view goes on\n{screen}"
    );
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0, 1]);

    // Clicking one goes there, line at top.
    fx.click(Position::new(text.x + 6, text.y + 1));
    assert_eq!(fx.cursor(), (1, 4));
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 1);

    // A block's closing line scrolling up removes it.
    fx.draw();
    fx.app.workspace.active_mut().unwrap().scroll_to(61);
    fx.draw();
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0], "the fn's `}}` is on the second row");

    // Off.
    fx.app
        .set_setting("editor.stickyScroll.enabled", Some(false.into()));
    fx.app.workspace.active_mut().unwrap().scroll_to(20);
    let screen = fx.screen();
    assert!(fx.app.view.sticky.is_empty());
    assert!(!screen.contains("impl A {"), "{screen}");
}

#[test]
fn the_cursor_is_never_under_a_sticky_line() {
    let mut fx = Fixture::new("sticky-cursor", &[("a.rs", &nested_rust(60))]);
    fx.open("a.rs");
    fx.draw();
    let ed = fx.app.workspace.active_mut().unwrap();
    ed.go_to(30, 0);
    ed.scroll_to(30);
    fx.draw();
    assert!(fx.app.view.sticky.is_empty(), "the cursor on the top row");
    fx.app.workspace.active_mut().unwrap().go_to(31, 0);
    fx.draw();
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0], "only the row above the cursor's");
}

#[test]
fn line_numbers_can_be_relative_or_off() {
    let mut fx = Fixture::new("line-numbers", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    let screen = fx.screen();
    assert!(find_on(&screen, "4   │   println!").is_some(), "{screen}");

    fx.app
        .set_setting("editor.lineNumbers", Some("relative".into()));
    let screen = fx.screen();
    // Relative numbers; the cursor line keeps its own.
    assert!(find_on(&screen, "2 ▾ fn main() {").is_some(), "{screen}");
    assert!(find_on(&screen, "3   │   let b = 2;").is_some(), "{screen}");
    assert!(find_on(&screen, "1   │   println!").is_some(), "{screen}");

    fx.app.set_setting("editor.lineNumbers", Some("off".into()));
    let screen = fx.screen();
    let row = find_on(&screen, "fn main() {").unwrap();
    let text = fx.app.view.editor_text;
    assert_eq!(row.x, text.x, "{screen}");
    assert_eq!(
        text.x - fx.app.view.editor_body.x,
        4,
        "no numbers, but the markers and chevrons"
    );
}

#[test]
fn whitespace_shows_as_set() {
    let mut fx = Fixture::new("whitespace", &[("a.txt", "a  b c \n\tx\n")]);
    fx.open("a.txt");
    let row = |fx: &mut Fixture, line: usize| {
        let screen = fx.screen();
        let text = fx.app.view.editor_text;
        let row: String = screen
            .lines()
            .nth(text.y as usize + line)
            .unwrap()
            .chars()
            .skip(text.x as usize)
            .take(8)
            .collect();
        row.trim_end().to_string()
    };
    // None by default, even selected.
    fx.ctrl('a');
    assert_eq!(row(&mut fx, 0), "a  b c");
    fx.app
        .set_setting("editor.renderWhitespace", Some("selection".into()));
    assert_eq!(row(&mut fx, 0), "a··b·c·");
    assert_eq!(row(&mut fx, 1), "→   x");
    fx.press(KeyCode::Right);
    assert_eq!(row(&mut fx, 0), "a  b c", "none without a selection");

    // Where no `→`, the indent guide shows.
    for (mode, first, second) in [
        ("all", "a··b·c·", "→   x"),
        ("boundary", "a··b c·", "→   x"),
        ("trailing", "a  b c·", "│   x"),
        ("none", "a  b c", "│   x"),
    ] {
        fx.app
            .set_setting("editor.renderWhitespace", Some(mode.into()));
        assert_eq!(row(&mut fx, 0), first, "{mode}");
        assert_eq!(row(&mut fx, 1), second, "{mode}");
    }
}

#[test]
fn files_exclude_leaves_files_out_of_the_explorer_and_quick_open() {
    let mut fx = Fixture::new(
        "files-exclude",
        &[
            ("a.txt", "a\n"),
            ("node_modules/x.js", "x\n"),
            (".git/HEAD", "h\n"),
        ],
    );
    let names = |fx: &Fixture| -> Vec<String> {
        fx.app
            .explorer
            .rows()
            .iter()
            .map(|row| row.entry.name.clone())
            .collect()
    };
    let quick_finds = |fx: &mut Fixture, name: &str| {
        fx.ctrl('p');
        fx.type_text(name);
        let found = fx
            .app
            .quick
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|i| i.label == name);
        fx.press(KeyCode::Esc);
        found
    };
    assert!(names(&fx).contains(&"node_modules".to_string()));
    assert!(
        !names(&fx).contains(&".git".to_string()),
        "VS Code's default"
    );
    assert!(quick_finds(&mut fx, "x.js"));

    // `false` re-shows a default.
    fx.app.set_setting(
        "files.exclude",
        Some(serde_json::json!({"**/node_modules": true, "**/.git": false})),
    );
    assert!(
        !names(&fx).contains(&"node_modules".to_string()),
        "{:?}",
        names(&fx)
    );
    assert!(names(&fx).contains(&".git".to_string()));
    assert!(!quick_finds(&mut fx, "x.js"));
    assert!(quick_finds(&mut fx, "a.txt"));
}

#[test]
fn the_explorer_opens_previews_that_the_next_one_takes() {
    let files = [("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")];
    let mut fx = Fixture::new("preview", &files);
    // Off by default: enable previews.
    fx.app
        .set_setting("workbench.editor.enablePreview", Some(true.into()));
    let click = |fx: &mut Fixture, name: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, name).unwrap();
        fx.click(at);
    };
    let tabs = |fx: &mut Fixture| -> Vec<(String, bool)> {
        let group = fx.app.workspace.focused_group();
        (0..fx.app.workspace.tab_count())
            .map(|i| {
                let name = fx.app.workspace.tab_doc(i).unwrap().buffer.name();
                (name, fx.app.workspace.tab_preview(group, i))
            })
            .collect()
    };
    click(&mut fx, "a.txt");
    assert_eq!(tabs(&mut fx), [("a.txt".into(), true)]);
    // Italic.
    let screen = fx.screen();
    let at = find_on(&screen, "a.txt ×").unwrap();
    let cell = fx.terminal.backend().buffer()[(at.x, at.y)].clone();
    assert!(cell.modifier.contains(ratatui::style::Modifier::ITALIC));

    // The next replaces it and its document closes.
    click(&mut fx, "b.txt");
    assert_eq!(tabs(&mut fx), [("b.txt".into(), true)]);
    assert_eq!(fx.app.workspace.docs().len(), 1);

    // Edited: kept; the next opens beside.
    fx.app.focus = Focus::Editor;
    fx.type_text("x");
    click(&mut fx, "c.txt");
    assert_eq!(
        tabs(&mut fx),
        [("b.txt".into(), false), ("c.txt".into(), true)]
    );

    // Kept by Ctrl+K Enter or an explorer double click.
    fx.ctrl('k');
    fx.press(KeyCode::Enter);
    assert_eq!(tabs(&mut fx)[1], ("c.txt".into(), false));
    let screen = fx.screen();
    let row = find_on(&screen, "a.txt").unwrap();
    fx.click(row);
    fx.click(row);
    assert_eq!(tabs(&mut fx)[2], ("a.txt".into(), false), "double-clicked");

    // Off: one tab per file.
    fx.app.set_setting("workbench.editor.enablePreview", None);
    assert!(!crate::settings::current().enable_preview);
    fx.app.workspace.close(2);
    click(&mut fx, "a.txt");
    fx.app.workspace.close(1);
    click(&mut fx, "c.txt");
    assert!(
        tabs(&mut fx).iter().all(|(_, preview)| !preview),
        "{:?}",
        tabs(&mut fx)
    );
    assert_eq!(fx.app.workspace.tab_count(), 3);
}

#[test]
fn the_wheel_scrolls_the_tab_bar() {
    let names: Vec<String> = (0..12).map(|i| format!("file-{i:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut fx = Fixture::new("tab-wheel", &files);
    for name in &names {
        fx.open(name);
    }
    let bar = |fx: &mut Fixture| {
        fx.draw();
        fx.app.view.tab_bars[0]
    };
    let shown = |fx: &mut Fixture, name: &str| {
        fx.draw();
        fx.app
            .view
            .tabs
            .iter()
            .any(|t| fx.app.workspace.tab_doc(t.index).unwrap().buffer.name() == name)
    };
    let start = bar(&mut fx);
    assert!(start.first > 0, "the last, active, is shown");
    assert!(!shown(&mut fx, "file-00.txt"));
    let at = Position::new(start.area.x + 2, start.area.y);

    // Up scrolls toward the first tab; the active one stays.
    for _ in 0..start.first {
        fx.mouse(MouseEventKind::ScrollUp, at);
    }
    assert_eq!(bar(&mut fx).first, 0);
    assert!(shown(&mut fx, "file-00.txt"));
    assert_eq!(fx.app.workspace.active_index(), Some(11));
    fx.mouse(MouseEventKind::ScrollUp, at);
    assert_eq!(bar(&mut fx).first, 0, "no further");

    // Down stops when the last tab is whole.
    for _ in 0..20 {
        fx.mouse(MouseEventKind::ScrollRight, at);
    }
    assert_eq!(bar(&mut fx).first, start.max_first);
    assert!(shown(&mut fx, "file-11.txt"));

    // Activating a tab scrolls to it.
    for _ in 0..start.first {
        fx.mouse(MouseEventKind::ScrollUp, at);
    }
    fx.key(KeyCode::PageUp, KeyModifiers::CONTROL);
    assert!(shown(&mut fx, "file-10.txt"));
    assert!(bar(&mut fx).first > 0);
}

#[test]
fn the_problems_view_filters_by_typing_and_by_severity() {
    let text = "fn main() {\n    bad();\n    meh(1);\n    meh(2);\n}\n";
    let mut fx = Fixture::new("problems-filter", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 3
    });
    fx.app.run_command(Command::ToggleProblems);
    let shown = |fx: &mut Fixture| -> Vec<String> {
        fx.draw();
        fx.app
            .problem_rows()
            .iter()
            .filter_map(|row| match row {
                crate::app::ProblemRow::Problem { diagnostic, .. } => {
                    Some(diagnostic.message.clone())
                }
                crate::app::ProblemRow::File { .. } => None,
            })
            .collect()
    };
    assert_eq!(shown(&mut fx), ["bad call", "meh value", "meh value"]);
    assert!(fx.screen().contains("Filter (Ctrl+F)"));

    // Typing filters, with counts.
    fx.type_text("meh");
    assert_eq!(shown(&mut fx), ["meh value", "meh value"]);
    let screen = fx.screen();
    assert!(screen.contains(" 2 "), "{screen}");
    // `!word` excludes; source and file match too.
    fx.press(KeyCode::Esc);
    assert!(fx.app.panel.problem_filter.text.is_empty(), "Esc clears it");
    fx.type_text("!meh");
    assert_eq!(shown(&mut fx), ["bad call"]);
    fx.press(KeyCode::Esc);
    fx.key(KeyCode::Char('f'), KeyModifiers::CONTROL);
    fx.type_text("a.rs mock");
    assert_eq!(shown(&mut fx).len(), 3, "the file and the source");
    fx.type_text(" none");
    assert!(shown(&mut fx).is_empty());
    assert!(
        fx.screen()
            .contains("No results found with provided filter criteria.")
    );
    fx.press(KeyCode::Esc);
    assert_eq!(fx.app.focus, Focus::Terminal, "Esc in the filter stays");

    // Alt+W hides warnings; the errors toggle hides errors.
    fx.key(KeyCode::Char('w'), KeyModifiers::ALT);
    assert_eq!(shown(&mut fx), ["bad call"]);
    let toggle = fx
        .app
        .view
        .panel_buttons
        .iter()
        .find(|(_, b)| *b == crate::app::PanelButton::Severity(0))
        .unwrap()
        .0;
    fx.click(Position::new(toggle.x + 1, toggle.y));
    assert!(shown(&mut fx).is_empty());
    fx.key(KeyCode::Char('e'), KeyModifiers::ALT);
    fx.key(KeyCode::Char('w'), KeyModifiers::ALT);
    assert_eq!(shown(&mut fx).len(), 3);
}

#[test]
fn the_outline_sorts_and_follows_the_cursor_or_not() {
    let text = "struct Point {\n    x: i32,\n    y: i32,\n}\n\nfn main() {\n    let p = 1;\n}\n";
    let mut fx = Fixture::new("outline-sort", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols", |app| app.doc_symbols(&path).is_some());
    fx.app.run_command(Command::ShowOutline);
    let names = |fx: &mut Fixture| -> Vec<String> {
        fx.draw();
        fx.app
            .outline_rows()
            .iter()
            .map(|(_, s)| s.name.clone())
            .collect()
    };
    assert_eq!(names(&mut fx), ["Point", "x", "y", "main"]);
    assert!(fx.screen().contains("⇅ Position"));

    // By name (case-insensitive); by kind (function before struct).
    fx.app.run_command(Command::OutlineSortByName);
    assert_eq!(names(&mut fx), ["main", "Point", "x", "y"]);
    fx.app.run_command(Command::OutlineSortByCategory);
    assert_eq!(names(&mut fx), ["main", "Point", "x", "y"]);
    // The header button cycles.
    let screen = fx.screen();
    let button = find_on(&screen, "⇅ Category").expect(&screen);
    fx.click(button);
    assert_eq!(fx.app.outline.sort, crate::app::OutlineSort::Position);
    assert_eq!(names(&mut fx), ["Point", "x", "y", "main"]);

    // Follow cursor on and off.
    fx.app.focus = Focus::Editor;
    fx.app.workspace.active_mut().unwrap().go_to(6, 4);
    fx.draw();
    assert_eq!(fx.app.outline.selected, 3, "main");
    fx.app.run_command(Command::OutlineFollowCursor);
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.draw();
    assert_eq!(fx.app.outline.selected, 3, "left where it was");

    // Saved in the session.
    fx.app.run_command(Command::OutlineSortByName);
    let session = fx.app.session();
    assert_eq!(session.outline_follow_cursor, Some(false));
    assert_eq!(session.outline_sort, "name");
}

#[test]
fn merge_conflicts_resolve_from_their_actions_and_staging_marks_them() {
    let Some(mut fx) = Fixture::with_git("merge", &[("a.txt", "a\nx\nb\n")]) else {
        return;
    };
    fx.resize(200, 30);
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    git(&["checkout", "-q", "-b", "feature"]);
    fs::write(fx.path("a.txt"), "a\ntheirs\nb\n").unwrap();
    git(&["commit", "-q", "-am", "Theirs"]);
    git(&["checkout", "-q", "main"]);
    fs::write(fx.path("a.txt"), "a\nours\nb\n").unwrap();
    git(&["commit", "-q", "-am", "Ours"]);
    assert!(
        !Fixture::git(&fx.root, &["merge", "-q", "feature"]),
        "a conflict"
    );
    fx.app.refresh_git();
    fx.wait_until("the conflict", |app| {
        app.git
            .snapshot
            .unstaged
            .iter()
            .any(|c| c.kind == ChangeKind::Conflict)
    });

    // Own section; Enter opens the file.
    fx.app.run_command(Command::ShowSourceControl);
    let screen = fx.screen();
    assert!(screen.contains("Merge Changes"), "{screen}");
    assert!(!screen.contains("Staged Changes"), "{screen}");
    fx.app.scm.in_input = false;
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.workspace.active_diff(), None);
    let ed = fx.app.workspace.active().unwrap();
    assert!(ed.buffer.path().unwrap().ends_with("a.txt"));

    // Actions above the conflict; sides colored.
    let screen = fx.screen();
    assert!(
        screen.contains("(Current Change)   Accept Current Change | Accept Incoming Change"),
        "{screen}"
    );
    assert!(screen.contains("(Incoming Change)"), "{screen}");
    let ours = find_on(&screen, "ours").unwrap();
    let theirs = find_on(&screen, "theirs").unwrap();
    assert_ne!(fx.cell_at(ours).bg, fx.cell_at(theirs).bg);

    // Clicking accepts a side; undo restores.
    let accept = find_on(&screen, "Accept Incoming Change").unwrap();
    fx.click(accept);
    assert_eq!(fx.line(1), "theirs");
    assert!(fx.app.workspace.active().unwrap().conflicts().is_empty());
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.active().unwrap().conflicts().len(), 1);

    // Compare Changes, then Accept Both from inside.
    fx.app.run_command(Command::MergeCompare);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::Conflicts));
    let screen = fx.screen();
    assert!(screen.contains("Current ↔ Incoming"), "{screen}");
    fx.app.run_command(Command::CloseEditor);
    fx.app.run_command(Command::MergeAcceptBoth);
    assert!(fx.app.message.as_deref().unwrap().contains("not within"));
    fx.app.run_command(Command::MergeNext);
    fx.app.run_command(Command::MergeAcceptBoth);
    assert_eq!(fx.line(1), "ours");
    assert_eq!(fx.line(2), "theirs");

    // Staging resolves.
    fx.app.run_command(Command::Save);
    fx.app.run_command(Command::GitStage);
    fx.wait_until("resolved", |app| {
        app.git.snapshot.unstaged.is_empty() && app.git.snapshot.staged.len() == 1
    });
    assert!(!fx.screen().contains("Merge Changes"));
}

#[test]
fn a_files_history_follows_its_renames_and_opens_each_change() {
    let Some(mut fx) = Fixture::with_git("file-history", &[("a.txt", "one\n"), ("o.txt", "o\n")])
    else {
        return;
    };
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    fs::write(fx.path("a.txt"), "one\ntwo\n").unwrap();
    git(&["commit", "-q", "-am", "Add two"]);
    fs::write(fx.path("o.txt"), "other\n").unwrap();
    git(&["commit", "-q", "-am", "Not this file"]);
    git(&["mv", "a.txt", "b.txt"]);
    git(&["commit", "-q", "-m", "Rename it"]);
    fx.open("b.txt");

    fx.app.run_command(Command::GitViewFileHistory);
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.list_title(), Some("File History: b.txt"));
    let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["Rename it", "Add two", "First"]);
    assert!(quick.items[0].description.contains("renamed from a.txt"));
    assert!(quick.items[1].description.starts_with("Test, "));
    let screen = fx.screen();
    assert!(screen.contains("Add two"), "{screen}");

    // Before the rename: old name.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("a commit's diff");
    };
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), id)];
    assert_eq!(texts, &("one\n".to_string(), "one\ntwo\n".to_string()));
    let screen = fx.screen();
    assert!(screen.contains("a.txt ("), "{screen}");

    // First commit: all added.
    fx.open("b.txt");
    fx.app.run_command(Command::GitViewFileHistory);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("a commit's diff");
    };
    assert_eq!(fx.app.commit_texts[&(fx.path("a.txt"), id)].0, "");

    // Uncommitted: no history.
    fs::write(fx.path("new.txt"), "n\n").unwrap();
    fx.open("new.txt");
    fx.app.run_command(Command::GitViewFileHistory);
    assert!(fx.app.quick.is_none());
    assert!(fx.app.message.as_deref().unwrap().contains("no history"));
}

#[test]
fn a_graph_commits_menu_asks_then_reverts_branches_and_checks_out() {
    let Some(mut fx) = Fixture::with_git("commit-menu", &[("a.txt", "a\n")]) else {
        return;
    };
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    fs::write(fx.path("b.txt"), "b\n").unwrap();
    git(&["add", "b.txt"]);
    git(&["commit", "-q", "-m", "Add b"]);
    fs::write(fx.path("a.txt"), "a\nmore\n").unwrap();
    git(&["commit", "-q", "-am", "More a"]);
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 3);
    fx.app.run_command(Command::FocusGraph);

    // Right click: the commit's menu.
    let screen = fx.screen();
    let add_b = find_on(&screen, "Add b").expect(&screen);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), add_b);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "Add b");
    let screen = fx.screen();
    for item in [
        "Checkout (Detached)",
        "Create Branch...",
        "Cherry Pick",
        "Revert",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    let revert = find_on(&screen, " Revert ").expect(&screen);
    assert_eq!(revert.y, add_b.y + 1 + 5, "under the click");

    // Each confirms: Esc cancels, the first choice runs.
    fx.click(Position::new(revert.x + 1, revert.y));
    assert!(fx.app.menu.is_none());
    let screen = fx.screen();
    assert!(
        screen.contains("\"Add b\" with a new commit on main?"),
        "{screen}"
    );
    fx.press(KeyCode::Esc);
    assert!(fx.app.prompt.is_none());
    fx.app.run_command(Command::GitRevertCommit);
    fx.press(KeyCode::Enter);
    fx.wait_until("the revert", |app| app.graph.commits.len() == 4);
    assert!(fx.app.message.as_deref().unwrap().starts_with("Reverted "));
    assert_eq!(fx.app.graph.commits[0].summary, "Revert \"Add b\"");
    assert!(!fx.path("b.txt").exists());

    // Shift+F10 on the first commit; Create Branch asks a name.
    fx.app.graph.active = true;
    while fx.app.graph.selected_commit().unwrap().summary != "First" {
        fx.press(KeyCode::Down);
    }
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.is_some());
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.as_ref().unwrap().create_only());
    fx.type_text("old");
    fx.press(KeyCode::Enter);
    fx.wait_until("the new branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("old")
    });
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "a\n");

    // Detached checkout from the palette.
    fx.wait_until("the branch's history", |app| app.graph.commits.len() == 1);
    fx.app.run_command(Command::FocusGraph);
    fx.app.run_command(Command::GitCheckoutDetached);
    assert!(fx.screen().contains("HEAD will be on no branch"));
    fx.press(KeyCode::Enter);
    fx.wait_until("detached", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.contains("on no branch"))
    });
    assert!(!Fixture::git(&fx.root, &["symbolic-ref", "-q", "HEAD"]));
}

#[test]
fn changes_are_stashed_listed_opened_applied_popped_and_dropped() {
    let Some(mut fx) = Fixture::with_git("stash", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fs::write(fx.path("new.txt"), "new\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);

    // Git: Stash asks a message; changes go, untracked too.
    fx.app.run_command(Command::GitStash);
    assert!(fx.screen().contains("Stash message"));
    fx.type_text("Half done");
    fx.press(KeyCode::Enter);
    fx.wait_until("the stash", |app| {
        app.git.snapshot.stashes.len() == 1 && app.git.snapshot.unstaged.is_empty()
    });
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "a\n");
    assert!(!fx.path("new.txt").exists());

    // Listed under Stashes; → shows files, one opens.
    fx.app.run_command(Command::ShowSourceControl);
    fx.app.scm.in_input = false;
    let screen = fx.screen();
    assert!(screen.contains("Stashes"), "{screen}");
    assert!(screen.contains("▸ On main: Half"), "{screen}");
    fx.press(KeyCode::Right);
    let screen = fx.screen();
    let a = find_on(&screen, "a.txt").expect(&screen);
    assert!(find_on(&screen, "new.txt").unwrap().y > a.y, "{screen}");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let stash = fx.app.git.snapshot.stashes[0].id;
    assert_eq!(
        fx.app.workspace.active_diff(),
        Some(DiffKind::Commit(stash))
    );
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), stash)];
    assert_eq!(texts, &("a\n".to_string(), "a\nb\n".to_string()));

    // Apply keeps it; Pop takes the newest.
    fx.app.run_command(Command::GitStashApply);
    assert_eq!(fx.app.quick.as_ref().unwrap().items.len(), 1);
    fx.press(KeyCode::Enter);
    fx.wait_until("applied", |app| app.git.snapshot.unstaged.len() == 2);
    assert_eq!(fx.app.git.snapshot.stashes.len(), 1);
    fx.app.run_command(Command::GitStash);
    fx.press(KeyCode::Enter);
    fx.wait_until("the second stash", |app| {
        app.git.snapshot.stashes.len() == 2
    });
    assert!(
        fx.app.git.snapshot.stashes[0]
            .message
            .starts_with("WIP on main")
    );
    fx.app.run_command(Command::GitStashPop);
    fx.press(KeyCode::Enter);
    fx.wait_until("popped", |app| {
        app.git.snapshot.stashes.len() == 1 && app.git.snapshot.unstaged.len() == 2
    });

    // Drop confirms.
    fx.app.run_command(Command::ShowSourceControl);
    fx.app.scm.in_input = false;
    fx.press(KeyCode::End);
    // ← from its last file folds it.
    fx.press(KeyCode::Left);
    assert!(matches!(
        fx.app.scm.selected_row(),
        Some(crate::scm::ScmRow::Stash {
            expanded: false,
            ..
        })
    ));
    fx.draw();
    let drop = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, super::source_control::ScmButton::StashDrop(_)))
        .expect("the stash's buttons")
        .0;
    fx.click(Position::new(drop.x + 1, drop.y));
    assert!(fx.screen().contains("It cannot be undone"));
    fx.press(KeyCode::Enter);
    fx.wait_until("dropped", |app| app.git.snapshot.stashes.is_empty());
    assert!(!fx.screen().contains("Stashes"));

    // Nothing to stash or pick.
    fx.app.run_command(Command::GitStashDrop);
    assert!(fx.app.message.as_deref().unwrap().contains("no stashes"));
}

#[test]
fn conflicts_have_keys_a_status_item_and_marks() {
    let one = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> b\n";
    let text = format!("top\n{one}mid\n{one}end\n");
    let mut fx = Fixture::new("conflict-keys", &[("a.txt", &text)]);
    fx.open("a.txt");

    // Status count; click goes to the next.
    let screen = fx.screen();
    let item = find_on(&screen, "⇄ 2 conflicts").expect(&screen);
    fx.click(item);
    assert_eq!(fx.cursor(), (1, 0));
    // Alt+F8 / Shift+Alt+F8, wrapping.
    fx.key(KeyCode::F(8), KeyModifiers::ALT);
    assert_eq!(fx.cursor(), (7, 0));
    fx.key(KeyCode::F(8), KeyModifiers::ALT);
    assert_eq!(fx.cursor(), (1, 0));
    fx.key(KeyCode::F(8), KeyModifiers::ALT | KeyModifiers::SHIFT);
    assert_eq!(fx.cursor(), (7, 0));

    // Sides in scrollbar and minimap.
    fx.draw();
    let buf = fx.terminal.backend().buffer().clone();
    use ratatui::style::Color;
    let colors: Vec<Color> = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].fg)
        .collect();
    assert!(colors.contains(&Color::Rgb(0x40, 0xc8, 0xae)), "teal marks");
    assert!(colors.contains(&Color::Rgb(0x40, 0xa6, 0xff)), "blue marks");

    // Ctrl+K I incoming; C current, B both.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('i'));
    assert_eq!(fx.line(7), "theirs");
    assert!(fx.screen().contains("⇄ 1 conflict "));
    fx.app.workspace.active_mut().unwrap().go_to(1, 0);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('b'));
    assert_eq!(fx.text(), "top\nours\ntheirs\nmid\ntheirs\nend\n");
    assert!(!fx.screen().contains("⇄"));
    let shortcut = Command::MergeAcceptCurrent.key_label();
    assert_eq!(shortcut, "Ctrl+K C");
}

#[test]
fn the_history_has_a_button_a_key_and_the_blame_opens_its_commit() {
    let Some(mut fx) = Fixture::with_git("history-ways", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // History button for tracked files.
    fx.draw();
    let button = fx
        .app
        .view
        .diff_buttons
        .iter()
        .find(|(_, _, b)| *b == DiffButton::History)
        .expect("the history button")
        .0;
    fx.click(Position::new(button.x + 1, button.y));
    assert_eq!(
        fx.app.quick.as_ref().unwrap().list_title(),
        Some("File History: a.txt")
    );
    fx.press(KeyCode::Esc);
    // Ctrl+K Ctrl+H too.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('h'), KeyModifiers::CONTROL);
    assert!(fx.app.quick.is_some());
    fx.press(KeyCode::Esc);

    // Blame click: the commit's change.
    fx.app.track_blame();
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());
    let screen = fx.screen();
    let blame = find_on(&screen, "Test, just now").expect(&screen);
    fx.click(blame);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("the commit's diff");
    };
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), id)];
    assert_eq!(texts, &(String::new(), "one\ntwo\n".to_string()));

    // Changed line: working changes.
    fx.app.run_command(Command::CloseEditor);
    fx.press(KeyCode::Down);
    fx.app.track_blame();
    fx.app.look_up_blame();
    let screen = fx.screen();
    let blame = find_on(&screen, "You, Uncommitted").expect(&screen);
    fx.click(blame);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));
}

#[test]
fn the_selected_commit_has_a_menu_button_and_says_so() {
    let Some(mut fx) = Fixture::with_git("commit-button", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 1);
    fx.app.run_command(Command::FocusGraph);
    let screen = fx.screen();
    let first = find_on(&screen, "First").unwrap();
    // The commit's, not the title's.
    let row: String = screen.lines().nth(first.y as usize).unwrap().into();
    let x = row.chars().position(|c| c == '⋯').expect(&row) as u16;
    let button = Position::new(x, first.y);
    assert_eq!(button.y, first.y, "on the selected commit's row");
    fx.click(button);
    let menu = fx.app.menu.as_ref().expect("the commit's menu");
    assert_eq!(menu.anchor, Some((button.x - 1, button.y + 1)));
    assert!(fx.screen().contains("Cherry Pick"));
    fx.press(KeyCode::Esc);

    let lines = commit_lines(&fx.app.graph.commits[0]);
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("Right click, ⋯ or Shift+F10")
    );
}

#[test]
fn the_sections_buttons_and_keys_stash_and_pop() {
    let Some(mut fx) = Fixture::with_git("stash-buttons", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let button = |fx: &mut Fixture, which: super::source_control::ScmButton| {
        fx.draw();
        let rect = fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == which)
            .expect("the button")
            .0;
        Position::new(rect.x + 1, rect.y)
    };

    // Changes header stash asks a message.
    let stash = button(&mut fx, super::source_control::ScmButton::Stash);
    fx.click(stash);
    assert!(fx.screen().contains("Stash message"));
    fx.press(KeyCode::Enter);
    fx.wait_until("the stash", |app| app.git.snapshot.stashes.len() == 1);

    // Stashes header pop pops the newest.
    let pop = button(&mut fx, super::source_control::ScmButton::PopLatestStash);
    fx.click(pop);
    fx.wait_until("popped", |app| {
        app.git.snapshot.stashes.is_empty() && app.git.snapshot.unstaged.len() == 1
    });

    // Ctrl+K Ctrl+Z stashes; with Shift picks one to pop.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert!(fx.screen().contains("Stash message"));
    fx.press(KeyCode::Enter);
    fx.wait_until("stashed again", |app| app.git.snapshot.stashes.len() == 1);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(
        KeyCode::Char('Z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(
        fx.app.quick.as_ref().unwrap().list_title(),
        Some("Pick a stash to pop")
    );
}

#[test]
fn arrows_show_and_scroll_the_tabs_out_of_sight() {
    let names: Vec<String> = (0..12).map(|i| format!("file-{i:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut fx = Fixture::new("tab-arrows", &files);
    fx.open(&names[0]);
    fx.draw();
    assert!(fx.app.view.tab_bars[0].arrows.is_none(), "one tab: none");
    for name in &names[1..] {
        fx.open(name);
    }
    let bar = |fx: &mut Fixture| {
        fx.draw();
        fx.app.view.tab_bars[0]
    };
    let start = bar(&mut fx);
    let (left, right) = start.arrows.expect("arrows past the tabs");
    let cell = |fx: &Fixture, at: Rect| fx.terminal.backend().buffer()[(at.x, at.y)].clone();
    assert_eq!(cell(&fx, left).symbol(), "‹");
    assert_eq!(cell(&fx, right).symbol(), "›");
    // At the end: tabs hidden on the left only.
    assert_eq!(cell(&fx, left).fg, crate::theme::palette().info);
    assert_eq!(cell(&fx, right).fg, crate::theme::palette().border);

    // ‹ and › scroll a tab.
    fx.click(Position::new(left.x, left.y));
    assert_eq!(bar(&mut fx).first, start.first - 1);
    assert_eq!(cell(&fx, right).fg, crate::theme::palette().info);
    fx.click(Position::new(right.x, right.y));
    assert_eq!(bar(&mut fx).first, start.first);
    // Off a tab: active stays.
    assert_eq!(fx.app.workspace.active_index(), Some(11));
}

#[test]
fn a_right_click_in_the_text_opens_the_editors_menu() {
    let mut fx = Fixture::new("editor-menu", &[("a.txt", "one two\nthree\n")]);
    fx.open("a.txt");
    let screen = fx.screen();
    let three = find_on(&screen, "three").unwrap();

    // Cursor moves to the click; the menu opens there.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), three);
    assert_eq!(fx.cursor(), (1, 0));
    let menu = fx.app.menu.as_ref().expect("the editor's menu");
    assert_eq!(menu.anchor, Some((three.x, three.y + 1)));
    let screen = fx.screen();
    for item in [
        "Go to Definition",
        "Rename Symbol",
        "Cut",
        "Paste",
        "Command Palette...",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    // Items run commands: Copy, then Paste.
    fx.press(KeyCode::Esc);
    fx.key(KeyCode::Char('a'), KeyModifiers::CONTROL);
    let one = find_on(&fx.screen(), "one").unwrap();
    fx.mouse(MouseEventKind::Down(MouseButton::Right), one);
    assert_eq!(
        fx.app.workspace.active().unwrap().selected_chars(),
        14,
        "kept"
    );
    let screen = fx.screen();
    let copy = find_on(&screen, " Copy ").unwrap();
    fx.click(Position::new(copy.x + 1, copy.y));
    assert!(fx.app.menu.is_none());
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "one two\nthree\n");

    // Shift+F10: at the cursor.
    fx.press(KeyCode::Right);
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.as_ref().unwrap().anchor.is_some());
}

#[test]
fn a_changed_files_menu_opens_stages_and_unstages_it() {
    let Some(mut fx) = Fixture::with_git("change-menu", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let right_click = |fx: &mut Fixture| {
        let screen = fx.screen();
        let row = find_on(&screen, "    a.txt").expect(&screen);
        fx.mouse(MouseEventKind::Down(MouseButton::Right), row);
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    right_click(&mut fx);
    let screen = fx.screen();
    for item in [
        "Open Changes",
        "Open File",
        "Stage Changes",
        "Discard Changes",
        "View File History",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    assert!(!screen.contains("Unstage Changes"));
    choose(&mut fx, "Open Changes");
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));

    // Staged: unstage.
    fx.app.run_command(Command::ShowSourceControl);
    right_click(&mut fx);
    choose(&mut fx, "Stage Changes");
    fx.wait_until("staged", |app| app.git.snapshot.staged.len() == 1);
    right_click(&mut fx);
    assert!(fx.screen().contains("Unstage Changes"));
    choose(&mut fx, "Open File");
    assert_eq!(fx.app.workspace.active_diff(), None);
    assert!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .buffer
            .path()
            .unwrap()
            .ends_with("a.txt")
    );
}

#[test]
fn a_tabs_menu_closes_others_copies_and_reveals() {
    let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let files: Vec<(&str, &str)> = names.iter().map(|n| (*n, "x\n")).collect();
    let mut fx = Fixture::new("tab-menu", &files);
    for name in names {
        fx.open(name);
    }
    let tabs = |fx: &Fixture| -> Vec<String> {
        (0..fx.app.workspace.tab_count())
            .map(|i| fx.app.workspace.tab_doc(i).unwrap().buffer.name())
            .collect()
    };
    let right_click_tab = |fx: &mut Fixture, name: &str| {
        fx.draw();
        let tab = fx
            .app
            .view
            .tabs
            .iter()
            .find(|t| fx.app.workspace.tab_doc(t.index).unwrap().buffer.name() == name)
            .expect(name)
            .area;
        fx.mouse(
            MouseEventKind::Down(MouseButton::Right),
            Position::new(tab.x + 1, tab.y),
        );
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Right click activates the tab and opens its menu.
    right_click_tab(&mut fx, "b.txt");
    assert_eq!(fx.app.workspace.active_index(), Some(1));
    let screen = fx.screen();
    for item in [
        "Close Others",
        "Close to the Right",
        "Close All",
        "Keep Open",
        "Copy Path",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    choose(&mut fx, "Close to the Right");
    assert_eq!(tabs(&fx), ["a.txt", "b.txt"]);

    // Close Others keeps unsaved tabs.
    fx.open("c.txt");
    fx.type_text("y");
    fx.open("a.txt");
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Close Others");
    assert_eq!(tabs(&fx), ["a.txt", "c.txt"]);
    assert!(fx.app.message.as_deref().unwrap().contains("Kept 1 tab"));

    // Copy Path, Reveal in Explorer View.
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Copy Path");
    let path = fx.path("a.txt").display().to_string();
    assert_eq!(fx.app.clipboard.paste().unwrap().text, path);
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Reveal in Explorer View");
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert_eq!(fx.app.sidebar_view, Activity::Explorer);

    // Ctrl+K W: Close All (unsaved stays).
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('w'));
    assert_eq!(tabs(&fx), ["c.txt"]);
}

#[test]
fn an_explorer_entrys_menu_copies_pastes_and_opens_to_the_side() {
    let mut fx = Fixture::new("explorer-menu", &[("a.txt", "a\n"), ("dir/b.txt", "b\n")]);
    fx.app.run_command(Command::ShowExplorer);
    let right_click = |fx: &mut Fixture, name: &str| {
        fx.draw();
        let path = fx.path(name);
        let list = fx.app.view.sidebar_list;
        let row = (0..list.height as usize)
            .find(|&r| {
                fx.app
                    .explorer
                    .row_at(r)
                    .is_some_and(|row| row.entry.path == path)
            })
            .expect(name);
        let at = Position::new(list.x + 4, list.y + row as u16);
        fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Folder: no Open to the Side or history; nothing opens or folds.
    right_click(&mut fx, "dir");
    let screen = fx.screen();
    for item in [
        "New File...",
        "New Folder...",
        "Cut",
        "Paste",
        "Copy Path",
        "Rename...",
        "Delete",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    assert!(!screen.contains("Open to the Side"));
    assert!(fx.app.workspace.active().is_none());
    fx.press(KeyCode::Esc);

    // Copy a file, paste into the folder.
    right_click(&mut fx, "a.txt");
    assert!(fx.screen().contains("View File History"));
    choose(&mut fx, "Copy");
    right_click(&mut fx, "dir");
    choose(&mut fx, "Paste");
    assert_eq!(fs::read_to_string(fx.path("dir/a.txt")).unwrap(), "a\n");

    // Copy Path: the entry's.
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Copy Path");
    let path = fx.path("a.txt").display().to_string();
    assert_eq!(fx.app.clipboard.paste().unwrap().text, path);

    // Open to the Side: a new group once, then reused.
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Open to the Side");
    assert_eq!(fx.app.workspace.group_count(), 1, "nothing shown: no split");
    fx.app.run_command(Command::ShowExplorer);
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Open to the Side");
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    assert_eq!(fx.app.focus, Focus::Editor);
    fx.app.workspace.focus_group(0);
    fx.app.run_command(Command::ShowExplorer);
    // a.txt last; dir/b.txt above.
    fx.press(KeyCode::Up);
    fx.key(KeyCode::Enter, KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.group_count(), 2, "the next group, reused");
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn a_problems_menu_goes_to_it_and_copies_its_message() {
    let text = "fn main() {\n    bad();\n    meh(1);\n}\n";
    let mut fx = Fixture::new("problem-menu", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 2
    });
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let row = |fx: &Fixture, index: usize| {
        let (rect, _) = *fx
            .app
            .view
            .problem_rows
            .iter()
            .find(|(_, i)| *i == index)
            .unwrap();
        Position::new(rect.x + 4, rect.y)
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Right click selects without opening.
    let meh = row(&fx, 1);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), meh);
    assert_eq!(fx.app.panel.problem_selected, 1);
    assert_eq!(fx.app.focus, Focus::Terminal);
    choose(&mut fx, "Copy Message");
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "meh value");

    let bad = row(&fx, 0);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), bad);
    choose(&mut fx, "Go to Problem");
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(fx.cursor().0, 1);

    // Shift+F10; Ctrl+C copies too.
    fx.app.run_command(Command::ToggleProblems);
    fx.press(KeyCode::Down);
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.is_some());
    fx.press(KeyCode::Esc);
    fx.app.clipboard.copy(crate::clipboard::Clip {
        text: String::new(),
        linewise: false,
    });
    fx.key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "meh value");
}

#[test]
fn source_controls_title_commits_refreshes_and_opens_its_menu() {
    let Some(mut fx) = Fixture::with_git("scm-title", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let button = |fx: &Fixture, which: fn(&ScmButton) -> bool| {
        let (rect, _) = *fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| which(b))
            .expect("button");
        Position::new(rect.x + 1, rect.y)
    };
    let title_y = fx.app.view.areas.sidebar.unwrap().y;
    for which in [
        (|b: &ScmButton| *b == ScmButton::Commit) as fn(&ScmButton) -> bool,
        |b| *b == ScmButton::Refresh,
        |b| matches!(b, ScmButton::More(..)),
    ] {
        assert_eq!(button(&fx, which).y, title_y, "on the title row");
    }

    // ↻ refreshes.
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    let refresh = button(&fx, |b| *b == ScmButton::Refresh);
    fx.click(refresh);
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);

    // ⋯ opens the view menu.
    let more = button(&fx, |b| matches!(b, ScmButton::More(..)));
    fx.click(more);
    let menu = fx.app.menu.as_ref().expect("the menu");
    assert_eq!(menu.anchor, Some((more.x, more.y + 1)));
    let screen = fx.screen();
    for item in [
        "Pull",
        "Push",
        "Fetch",
        "Checkout to...",
        "Create Branch...",
        "Pop Stash...",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    let stash = find_on(&screen, "Stash ").unwrap();
    fx.click(stash);
    assert!(fx.app.prompt.is_some(), "the stash's message is asked");
}

#[test]
fn the_graph_headings_buttons_fetch_pull_and_push() {
    let Some(mut fx) = Fixture::with_git("graph-remote", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Second"]));
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 2);
    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let at = |fx: &Fixture, button: ScmButton| {
        let (rect, _) = *fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == button)
            .expect("shown");
        Position::new(rect.x + 1, rect.y)
    };
    let refresh = at(&fx, ScmButton::GraphRefresh);
    for button in [
        ScmButton::GraphFetch,
        ScmButton::GraphPull,
        ScmButton::GraphPush,
    ] {
        assert_eq!(at(&fx, button).y, refresh.y, "on the heading");
    }

    // ↑ pushes.
    let push = at(&fx, ScmButton::GraphPush);
    fx.click(push);
    let count = |dir: &Path| {
        let out = Process::new("git")
            .args(["rev-list", "--count", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    fx.wait_until("the push", |_| count(&bare) == "2");
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn the_search_titles_buttons_refresh_clear_and_collapse() {
    let mut fx = Fixture::new(
        "search-title",
        &[("a.txt", "needle\nneedle\n"), ("b.txt", "needle\n")],
    );
    fx.app.run_command(Command::FindInFiles);
    fx.type_text("needle");
    fx.press(KeyCode::Enter);
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (3, 2)
    });
    fx.draw();
    let at = |fx: &Fixture, action: crate::search::Action| {
        let (rect, _) = *fx
            .app
            .view
            .search_actions
            .iter()
            .find(|(_, a)| *a == action)
            .unwrap();
        Position::new(rect.x + 1, rect.y)
    };
    use crate::search::Action;

    // Collapse All: files only; again, everything.
    let collapse = at(&fx, Action::CollapseAll);
    fx.click(collapse);
    assert_eq!(fx.app.search.rows().len(), 2);
    assert!(fx.app.search.all_collapsed());
    fx.click(collapse);
    assert_eq!(fx.app.search.rows().len(), 5);

    // Refresh rereads.
    fs::write(fx.path("b.txt"), "needle\nneedle\n").unwrap();
    let refresh = at(&fx, Action::Refresh);
    fx.click(refresh);
    fx.wait_until("the new results", |app| {
        !app.search.running && app.search.counts() == (4, 2)
    });

    // Clear: no query or results.
    let clear = at(&fx, Action::Clear);
    fx.click(clear);
    assert!(fx.app.search.query.text.is_empty());
    assert!(fx.app.search.results().is_empty());
}

#[test]
fn a_diffs_arrows_go_from_change_to_change() {
    let text: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    let Some(mut fx) = Fixture::with_git("diff-arrows", &[("a.txt", &text)]) else {
        return;
    };
    let changed = text
        .replace("line 3\n", "three\n")
        .replace("line 15\n", "fifteen\n");
    fs::write(fx.path("a.txt"), changed).unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace
            .active()
            .is_some_and(|ed| ed.git_base().is_some())
    });
    fx.app.run_command(Command::OpenChanges);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));
    fx.draw();
    let at = |fx: &Fixture, button: DiffButton| {
        let &(rect, ..) = fx
            .app
            .view
            .diff_buttons
            .iter()
            .find(|(_, _, b)| *b == button)
            .unwrap();
        Position::new(rect.x + 1, rect.y)
    };
    let (next, previous) = (
        at(&fx, DiffButton::NextChange),
        at(&fx, DiffButton::PreviousChange),
    );
    assert!(previous.x < next.x, "↑ then ↓");
    assert!(next.x < at(&fx, DiffButton::OpenFile).x);

    fx.click(next);
    assert_eq!(fx.cursor().0, 2);
    fx.click(next);
    assert_eq!(fx.cursor().0, 14);
    fx.click(previous);
    assert_eq!(fx.cursor().0, 2);
}

#[test]
fn the_status_bars_position_and_hint_are_clickable() {
    let mut fx = Fixture::new("status-clicks", &[("a.txt", "one\ntwo\n")]);
    fx.open("a.txt");
    fx.app.message = None;

    // Ln, Col: Go to Line.
    let screen = fx.screen();
    let position = find_on(&screen, "Ln 1, Col 1").expect(&screen);
    fx.click(position);
    let prompt = fx.app.quick.as_ref().map(|q| q.field.text.clone());
    assert_eq!(prompt.as_deref(), Some(":"), "Go to Line is open");
    fx.press(KeyCode::Esc);

    // Hint parts run: Ctrl+B toggles the sidebar, Ctrl+S saves.
    fx.app.message = None;
    let visible = fx.app.layout.sidebar_visible;
    let screen = fx.screen();
    let sidebar = find_on(&screen, "Ctrl+B sidebar").expect(&screen);
    fx.click(sidebar);
    assert_ne!(fx.app.layout.sidebar_visible, visible);

    fx.type_text("x");
    fx.app.message = None;
    let screen = fx.screen();
    let save = find_on(&screen, "Ctrl+S save").expect(&screen);
    fx.click(save);
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "xone\ntwo\n");

    // Quit is key-only.
    fx.app.message = None;
    let screen = fx.screen();
    let quit = find_on(&screen, "Ctrl+Q").expect(&screen);
    fx.click(quit);
    assert!(!fx.app.should_quit);
}

#[test]
fn the_status_bars_language_and_indentation_pick() {
    let mut fx = Fixture::new("status-pickers", &[("a.txt", "x\n\ty\n")]);
    fx.open("a.txt");
    fx.app.message = None;
    let click_item = |fx: &mut Fixture, text: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, text).expect(&screen);
        fx.click(at);
    };

    // Language: picked by typing.
    click_item(&mut fx, "Plain Text");
    let quick = fx.app.quick.as_ref().expect("the languages");
    assert_eq!(quick.items[0].label, "Plain Text", "the current one first");
    fx.type_text("python");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.workspace.active().unwrap().language(), "Python");
    assert!(fx.screen().contains("Python"));
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('m'));
    assert!(fx.app.quick.is_some(), "Ctrl+K M");
    fx.press(KeyCode::Esc);

    // Indentation actions; conversion is one undo step.
    fx.app.message = None;
    click_item(&mut fx, "Tab Size: 4");
    fx.type_text("to spaces");
    fx.press(KeyCode::Enter);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.contents(), "x\n    y\n");
    assert!(fx.screen().contains("Spaces: 4"));

    // Tab size.
    fx.app.message = None;
    click_item(&mut fx, "Spaces: 4");
    fx.type_text("tab display");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.quick.as_ref().unwrap().selected, 3, "the size now");
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Enter);
    let file = fs::read_to_string(fx.app.settings_path.clone().unwrap()).unwrap();
    assert!(file.contains("\"editor.tabSize\": 2"), "{file}");
}

#[test]
fn the_new_chord_keys_run_their_commands() {
    let Some(mut fx) = Fixture::with_git("chord-keys", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let chord = |fx: &mut Fixture, code: KeyCode, modifiers: KeyModifiers| {
        fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
        fx.key(code, modifiers);
    };
    let ctrl = KeyModifiers::CONTROL;
    fx.open("a.txt");

    // Minimap and blame settings.
    let (minimap, blame) = (settings::current().minimap, settings::current().blame);
    chord(&mut fx, KeyCode::Char('m'), ctrl);
    chord(&mut fx, KeyCode::Char('b'), ctrl);
    assert_eq!(settings::current().minimap, !minimap);
    assert_eq!(settings::current().blame, !blame);

    // Ctrl+K Ctrl+D: changes.
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    fx.app.refresh_git();
    // settings.json is a change too: find a.txt's.
    let a_changed = |app: &App| {
        app.git
            .snapshot
            .unstaged
            .iter()
            .any(|c| c.path.ends_with("a.txt"))
    };
    fx.wait_until("the change", a_changed);
    fx.wait_until("the base", |app| {
        app.workspace
            .active()
            .is_some_and(|ed| ed.git_base().is_some())
    });
    chord(&mut fx, KeyCode::Char('d'), ctrl);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));

    // Ctrl+K Ctrl+Enter commits with the message.
    assert!(Fixture::git(&root, &["add", "a.txt"]));
    fx.app.refresh_git();
    fx.wait_until("staged", |app| app.git.snapshot.staged.len() == 1);
    fx.app.scm.message = crate::field::Field::new("Second");
    chord(&mut fx, KeyCode::Enter, ctrl);
    fx.wait_until("the commit", |app| app.git.snapshot.staged.is_empty());
    let out = Process::new("git")
        .args(["log", "-1", "--format=%s"])
        .current_dir(&root)
        .output();
    assert_eq!(
        String::from_utf8_lossy(&out.unwrap().stdout).trim(),
        "Second"
    );

    // Ctrl+K Ctrl+C compares conflict sides.
    fs::write(fx.path("c.txt"), "<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n").unwrap();
    fx.open("c.txt");
    chord(&mut fx, KeyCode::Char('c'), ctrl);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::Conflicts));

    // Ctrl+K Ctrl+Shift+Up pushes.
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(&root, &["init", "-q", "--bare", bare_path]));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "c\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Third"]));
    fx.app.refresh_git();
    fx.wait_until("ahead", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 1)
    });
    chord(&mut fx, KeyCode::Up, ctrl | KeyModifiers::SHIFT);
    fx.wait_until("the push", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 0)
    });
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn buttons_say_what_they_do_and_their_keys() {
    let Some(mut fx) = Fixture::with_git("tips", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.open("a.txt");
    fx.app.run_command(Command::ShowExplorer);
    fx.draw();
    let at = |rect: Rect| Position::new(rect.x + 1, rect.y);

    let new_file = fx
        .app
        .view
        .explorer_hits
        .iter()
        .find(|(_, a)| *a == crate::explorer::Action::NewFile)
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(new_file)), ["New File..."]);
    let split = fx.app.view.split_buttons[0].0;
    assert_eq!(fx.hover_lines(at(split)), ["Split Editor Right (Ctrl+\\)"]);

    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let hit = |fx: &Fixture, button: ScmButton| {
        fx.app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == button)
            .unwrap()
            .0
    };
    let stash = hit(&fx, ScmButton::Stash);
    assert_eq!(fx.hover_lines(at(stash)), ["Stash (Ctrl+K Ctrl+Z)"]);
    let stage = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, ScmButton::Stage(_)))
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(stage)), ["Stage Changes (+)"]);
    // Another button: its hover at once.
    let discard = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, ScmButton::Discard(_)))
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(discard)), ["Discard Changes (Delete)"]);

    fx.app.run_command(Command::FindInFiles);
    fx.draw();
    let case = fx
        .app
        .view
        .search_hits
        .iter()
        .find(|(_, b)| *b == Button::Case)
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(case)), ["Match Case (Alt+C)"]);
    // Off buttons: no tip.
    let input = fx
        .app
        .view
        .search_hits
        .iter()
        .find(|(_, b)| *b == Button::FindInput)
        .unwrap()
        .0;
    assert!(fx.hover_lines(at(input)).is_empty());
}

#[test]
fn status_bar_items_say_what_they_show_and_do() {
    let Some(mut fx) = Fixture::with_git("status-tips", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(&root, &["init", "-q", "--bare", bare_path]));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Second"]));
    fx.app.refresh_git();
    fx.wait_until("ahead", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 1)
    });
    fx.open("a.txt");
    fx.app.message = None;
    fx.draw();
    let item = |fx: &Fixture, item: StatusItem| {
        let rect = fx
            .app
            .view
            .status_items
            .iter()
            .find(|(_, i)| *i == item)
            .unwrap()
            .0;
        Position::new(rect.x + 1, rect.y)
    };
    let branch = fx.app.git.snapshot.branch.clone().unwrap();

    let lines = fx.hover_lines(item(&fx, StatusItem::Branch));
    assert_eq!(lines[0], format!("{branch}, tracking origin/{branch}"));
    let lines = fx.hover_lines(item(&fx, StatusItem::Sync));
    assert_eq!(
        lines[0],
        format!("0 commits to pull, 1 commit to push (origin/{branch})")
    );
    let lines = fx.hover_lines(item(&fx, StatusItem::Position));
    assert_eq!(lines, ["Go to Line/Column (Ctrl+G)"]);
    let lines = fx.hover_lines(item(&fx, StatusItem::Language));
    assert_eq!(lines, ["Select Language Mode (Ctrl+K M)"]);
    assert_eq!(
        fx.hover_lines(item(&fx, StatusItem::Badge)),
        ["No unsaved changes"]
    );
    fx.type_text("x");
    fx.app.message = None;
    fx.app.hover = None;
    let lines = fx.hover_lines(item(&fx, StatusItem::Badge));
    assert_eq!(lines, ["a.txt has unsaved changes", "Save (Ctrl+S)"]);
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn changed_and_explorer_rows_say_their_path_and_change() {
    let Some(mut fx) = Fixture::with_git(
        "row-tips",
        &[
            ("dir/a.txt", "a\n"),
            ("dir/b.txt", "b\n"),
            (".gitignore", "out/\n"),
            ("out/x.txt", "x\n"),
        ],
    ) else {
        return;
    };
    fs::write(fx.path("dir/a.txt"), "x\n").unwrap();
    fs::write(fx.path("dir/c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);
    let row_of = |fx: &mut Fixture, text: &str| {
        fx.app.hover = None;
        let screen = fx.screen();
        find_on(&screen, text).expect(&screen)
    };

    fx.app.run_command(Command::ShowSourceControl);
    let a = row_of(&mut fx, "    a.txt");
    assert_eq!(
        fx.hover_lines(Position::new(a.x + 5, a.y)),
        [native("dir/a.txt").as_str(), "Modified"]
    );
    let c = row_of(&mut fx, "    c.txt");
    assert_eq!(
        fx.hover_lines(Position::new(c.x + 5, c.y)),
        [native("dir/c.txt").as_str(), "Untracked"]
    );

    fx.app.run_command(Command::ShowExplorer);
    fx.app.explorer.reveal(&fx.path("dir/a.txt"));
    let dir = row_of(&mut fx, " dir");
    assert_eq!(
        fx.hover_lines(Position::new(dir.x + 2, dir.y)),
        ["dir", "2 changed files inside"]
    );
    let a = row_of(&mut fx, " a.txt");
    assert_eq!(
        fx.hover_lines(Position::new(a.x + 2, a.y)),
        [native("dir/a.txt").as_str(), "Modified"]
    );
    let out = row_of(&mut fx, " out");
    assert_eq!(
        fx.hover_lines(Position::new(out.x + 2, out.y)),
        ["out", "Ignored by git"]
    );
}

#[test]
fn the_blame_says_its_commit_in_full() {
    let Some(mut fx) = Fixture::with_git("blame-tip", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 1);
    let blame_at = |fx: &mut Fixture| {
        fx.app.track_blame();
        fx.app.look_up_blame();
        fx.wait_until("the commit", |app| app.blame_text().is_some());
        fx.draw();
        let rect = fx.app.view.blame.expect("drawn");
        Position::new(rect.x + 2, rect.y)
    };

    // Committed line: the full commit, then the click action.
    let at = blame_at(&mut fx);
    let lines = fx.hover_lines(at);
    let commit = &fx.app.graph.commits[0];
    assert_eq!(lines[0], commit.summary);
    assert!(lines.contains(&commit.id.to_string()), "{lines:?}");
    assert_eq!(
        lines.last().unwrap(),
        "Click to open what it did to the file"
    );

    // Changed line.
    fx.app.hover = None;
    fx.press(KeyCode::Down);
    let at = blame_at(&mut fx);
    assert_eq!(
        fx.hover_lines(at),
        ["Not committed yet", "Click to open the file's changes"]
    );
}

#[test]
fn search_outline_and_problem_rows_say_them_whole() {
    let text = "struct Point {\n    x: i32,\n}\n\nfn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("list-tips", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols and problems", |app| {
        app.doc_symbols(&path).is_some() && !app.lsp.diagnostics(&path).is_empty()
    });
    let row_of = |fx: &mut Fixture, text: &str| {
        fx.app.hover = None;
        let screen = fx.screen();
        let at = find_on(&screen, text).expect(&screen);
        Position::new(at.x + 1, at.y)
    };

    // Outline: kind and lines.
    fx.app.run_command(Command::ShowOutline);
    let point = row_of(&mut fx, "S Point");
    let lines = fx.hover_lines(point);
    assert_eq!(&lines[..2], ["Point", "struct, lines 1–3"]);

    // Problems: message, then location.
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let row = fx.app.view.problem_rows[0].0;
    let lines = fx.hover_lines(Position::new(row.x + 4, row.y));
    assert!(
        lines[0].ends_with("bad call") || lines[0].contains("bad call"),
        "{lines:?}"
    );
    assert_eq!(lines.last().unwrap(), "a.rs:6:5");

    // Search: full match line and place; file count.
    fx.app.run_command(Command::FindInFiles);
    fx.type_text("bad");
    fx.press(KeyCode::Enter);
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (1, 1)
    });
    let found = row_of(&mut fx, "bad();");
    assert_eq!(fx.hover_lines(found), ["bad();", "a.rs:6"]);
    let list = fx.app.view.sidebar_list;
    let file = Position::new(list.x + 3, list.y);
    assert_eq!(fx.hover_lines(file), ["a.rs", "1 match"]);
}

#[test]
fn a_stash_row_says_its_message_and_name() {
    let Some(mut fx) = Fixture::with_git("stash-tip", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(
        &root,
        &["stash", "push", "-q", "-m", "half done"]
    ));
    fx.app.refresh_git();
    fx.wait_until("the stash", |app| app.git.snapshot.stashes.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let screen = fx.screen();
    // Truncated by buttons: the hover is complete.
    let at = find_on(&screen, ": half").expect(&screen);
    let lines = fx.hover_lines(Position::new(at.x + 1, at.y));
    assert!(lines[0].ends_with("half done"), "{lines:?}");
    assert_eq!(lines[1], "stash@{0}");
}

#[test]
fn conflict_actions_chevrons_and_the_badge_say_what_they_are() {
    let Some(mut fx) = Fixture::with_git(
        "small-tips",
        &[("a.rs", "fn main() {\n    let a = 1;\n    let b = 2;\n}\n")],
    ) else {
        return;
    };
    fs::write(fx.path("c.txt"), "<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.change_count() == 1);
    fx.resize(200, 30);

    // Badge count under the icon name.
    fx.draw();
    let bar = fx.app.view.areas.activity_bar;
    let icon = (bar.y..bar.bottom())
        .map(|y| Position::new(bar.x + 1, y))
        .find(|&p| {
            crate::ui::activity_at(bar, p)
                == Some(crate::ui::ActivityHit::View(Activity::SourceControl))
        })
        .unwrap();
    assert_eq!(fx.hover_lines(icon), ["Source Control", "1 pending change"]);

    // Conflict action: full name and key.
    fx.app.hover = None;
    fx.open("c.txt");
    fx.draw();
    let &(rect, ..) = fx
        .app
        .view
        .conflict_actions
        .iter()
        .find(|(.., a)| *a == crate::editor::ConflictAction::Compare)
        .unwrap();
    let at = Position::new(rect.x + 1, rect.y);
    assert_eq!(fx.hover_lines(at), ["Compare Changes (Ctrl+K Ctrl+C)"]);

    // Fold chevron: action and lines.
    fx.app.hover = None;
    fx.open("a.rs");
    fx.draw();
    let text = fx.app.view.groups[0].text;
    let chevron = Position::new(text.x - 2, text.y);
    assert_eq!(
        fx.hover_lines(chevron),
        ["Fold (Ctrl+K Ctrl+L)", "lines 2–3"]
    );
    fx.app.hover = None;
    fx.click(chevron);
    assert_eq!(
        fx.hover_lines(chevron),
        ["Unfold (Ctrl+K Ctrl+L)", "lines 2–3 hidden"]
    );
}

#[test]
fn settings_turn_the_hovers_off() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("hover-settings", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the problems", |app| !app.lsp.diagnostics(&path).is_empty());
    fx.draw();
    let split = fx.app.view.split_buttons[0].0;
    let split = Position::new(split.x + 1, split.y);
    let text_area = fx.app.view.groups[0].text;
    let bad = Position::new(text_area.x + 5, text_area.y + 1);
    let target = |fx: &mut Fixture, at| {
        fx.draw();
        fx.app.hover_target(at)
    };
    assert!(matches!(
        target(&mut fx, split),
        Some(HoverTarget::Tip { .. })
    ));
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));

    // Workbench hovers off: buttons silent, text still shows.
    fx.app
        .set_setting("vcrust.workbenchHovers", Some(false.into()));
    assert_eq!(target(&mut fx, split), None);
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));

    // Text hovers off too; Ctrl+K Ctrl+I still works.
    fx.app
        .set_setting("editor.hover.enabled", Some("off".into()));
    assert_eq!(target(&mut fx, bad), None);
    fx.app.workspace.active_mut().unwrap().go_to(1, 5);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('i'), KeyModifiers::CONTROL);
    assert!(matches!(
        fx.app.hover.as_ref().map(|h| &h.target),
        Some(HoverTarget::Text { .. })
    ));

    // Back on.
    fx.app
        .set_setting("editor.hover.enabled", Some("on".into()));
    fx.app.set_setting("vcrust.workbenchHovers", None);
    assert!(matches!(
        target(&mut fx, split),
        Some(HoverTarget::Tip { .. })
    ));
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));
}

#[test]
fn each_kind_of_hover_waits_its_own_delay() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("hover-delays", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the problems", |app| !app.lsp.diagnostics(&path).is_empty());
    fx.app
        .set_setting("workbench.hover.delay", Some(3000.into()));
    fx.app.set_setting("editor.hover.delay", Some(0.into()));
    fx.draw();
    let split = fx.app.view.split_buttons[0].0;
    let text_area = fx.app.view.groups[0].text;
    let wait_at = |fx: &mut Fixture, at| {
        fx.app.hover = None;
        fx.draw();
        fx.mouse(MouseEventKind::Moved, at);
        fx.app.hover_wait().expect("a hover waiting")
    };

    let wait = wait_at(&mut fx, Position::new(split.x + 1, split.y));
    assert!(wait > Duration::from_millis(2500), "{wait:?}");
    let wait = wait_at(&mut fx, Position::new(text_area.x + 5, text_area.y + 1));
    assert_eq!(wait, Duration::ZERO);
}

#[test]
fn the_welcome_cassette_plays_unless_motion_is_reduced() {
    let mut fx = Fixture::new("welcome-cassette", &[]);
    let screen = fx.screen();
    assert!(screen.contains("BE KIND, REWIND"), "{screen}");
    assert!(screen.contains("Ctrl+P  Go to file"));
    assert!(fx.app.view.welcome_animating);
    // Rewound: all tape on the left reel.
    assert!(screen.contains("╭───╮▄▄▄▄▄▄▄▄▄▄      ╭───╮"), "{screen}");

    // Halfway.
    fx.app.welcome_since = Some(Instant::now() - Duration::from_secs(90));
    let screen = fx.screen();
    assert!(screen.contains("╭───╮▄▄▄▄▄      ▄▄▄▄▄╭───╮"), "{screen}");

    // Still: rewound, no redraws.
    fx.app
        .set_setting("workbench.reduceMotion", Some("on".into()));
    let screen = fx.screen();
    assert!(screen.contains("╭───╮▄▄▄▄▄▄▄▄▄▄      ╭───╮"), "{screen}");
    assert!(!fx.app.view.welcome_animating);

    // Too small: one-line logo.
    fx.resize(40, 20);
    let screen = fx.screen();
    assert!(!screen.contains("BE KIND, REWIND"));
    assert!(screen.contains("Ctrl+Q  Eject"));

    // A file open: no cassette, clock stopped.
    fx.resize(100, 30);
    fx.app.workspace.new_untitled();
    fx.draw();
    assert!(fx.app.welcome_since.is_none());
    assert!(!fx.app.view.welcome_animating);
}

#[test]
fn open_recent_lists_the_other_folders_and_opens_one() {
    let mut fx = Fixture::new("open-recent", &[("a.txt", "a\n")]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let other = fx.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    for root in [fx.root.clone(), other.clone()] {
        crate::session::Session {
            root,
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }

    // Ctrl+R: the other folder only.
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    let quick = fx.app.quick.as_ref().expect("Open Recent");
    assert_eq!(quick.list_title(), Some("Open Recent"));
    let screen = fx.screen();
    assert!(screen.contains("other"), "{screen}");
    assert!(
        screen.contains("just now") || screen.contains("seconds ago"),
        "{screen}"
    );

    // Unsaved changes: asks twice.
    fx.press(KeyCode::Esc);
    fx.open("a.txt");
    fx.type_text("x");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .starts_with("Unsaved changes!")
    );
    // Edited since: asks again.
    fx.type_text("y");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit, "edits made after the warning");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(fx.app.should_quit, "this folder ends");
    assert_eq!(
        fx.app.reopen.as_deref(),
        Some(other.as_path()),
        "for the other"
    );
}

#[test]
fn the_welcome_shelf_has_a_tape_per_recent_folder() {
    let mut fx = Fixture::new("welcome-shelf", &[]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let roots: Vec<PathBuf> = ["alpha", "notes"]
        .iter()
        .map(|name| fx.root.join("work").join(name))
        .collect();
    for root in &roots {
        std::fs::create_dir_all(root.join(".git")).unwrap();
        crate::session::Session {
            root: root.clone(),
            groups: vec![crate::session::GroupState {
                tabs: vec![Default::default(), Default::default()],
                active: Some(0),
            }],
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }
    std::fs::write(roots[0].join(".git/HEAD"), "ref: refs/heads/topic\n").unwrap();
    fx.resize(100, 34);

    // A tape per folder under the cassette.
    let screen = fx.screen();
    assert!(screen.contains("BE KIND, REWIND"));
    assert_eq!(fx.app.view.tapes.len(), 2, "{screen}");
    let (alpha, _) = fx
        .app
        .view
        .tapes
        .iter()
        .find(|(_, root)| *root == roots[0])
        .cloned()
        .unwrap();
    let row: String = (alpha.x..alpha.right())
        .map(|x| fx.cell_at(Position::new(x, alpha.y)).symbol().to_owned())
        .collect();
    assert!(row.starts_with("▐█ alpha  "), "{row}");
    assert!(row.ends_with(" █▌"), "{row}");

    // Hover: where, when, branch.
    let tip = fx.hover_lines(Position::new(alpha.x + 4, alpha.y));
    assert_eq!(tip[0], crate::app::tilde(&roots[0]));
    assert!(tip[1].starts_with("Left "), "{tip:?}");
    assert_eq!(tip[2..4], ["2 tabs open", "On topic"]);
    fx.app.hover = None;

    // Wide but short: beside the cassette.
    fx.resize(140, 24);
    fx.screen();
    let tape = fx.app.view.tapes[0].0;
    assert!(tape.x > fx.app.view.editor_body.x + 44, "{tape:?}");

    // Too short: logo over the shelf.
    fx.resize(80, 20);
    let screen = fx.screen();
    assert!(!screen.contains("BE KIND, REWIND"));
    assert_eq!(fx.app.view.tapes.len(), 2, "{screen}");

    // Click opens.
    let (alpha, _) = fx
        .app
        .view
        .tapes
        .iter()
        .find(|(_, r)| *r == roots[0])
        .cloned()
        .unwrap();
    fx.click(Position::new(alpha.x + 4, alpha.y));
    assert!(fx.app.should_quit);
    assert_eq!(fx.app.reopen.as_deref(), Some(roots[0].as_path()));
}

#[test]
fn a_tapes_menu_copies_and_removes_and_the_shelf_can_shrink() {
    let mut fx = Fixture::new("tape-menu", &[]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let roots: Vec<PathBuf> = ["alpha", "beta", "gamma"]
        .iter()
        .map(|name| fx.root.join("work").join(name))
        .collect();
    for root in &roots {
        std::fs::create_dir_all(root).unwrap();
        crate::session::Session {
            root: root.clone(),
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }
    fx.resize(100, 34);
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 3);
    let tape_of = |fx: &Fixture, root: &PathBuf| {
        fx.app
            .view
            .tapes
            .iter()
            .find(|(_, r)| r == root)
            .map(|(rect, _)| Position::new(rect.x + 4, rect.y))
    };

    // Right click: menu.
    let at = tape_of(&fx, &roots[1]).unwrap();
    fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    let screen = fx.screen();
    assert!(screen.contains("Remove from Recently Opened"), "{screen}");
    // Copy Path.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let copied = crate::fileops::without_verbatim(&roots[1])
        .display()
        .to_string();
    assert_eq!(fx.app.message, Some(format!("Copied {copied}")));
    assert_eq!(fx.app.clipboard.paste().map(|c| c.text), Some(copied));

    // Remove: off the shelf and Open Recent.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    fx.press(KeyCode::End);
    fx.press(KeyCode::Enter);
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 2);
    assert!(tape_of(&fx, &roots[1]).is_none());
    let left: Vec<PathBuf> = fx
        .app
        .recent_folders()
        .into_iter()
        .map(|r| r.root)
        .collect();
    assert!(!left.contains(&roots[1]) && left.len() == 2);

    // `vcrust.recentFolders` limits the shelf; 0 hides it.
    fx.app.set_setting("vcrust.recentFolders", Some(1.into()));
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 1);
    fx.app.set_setting("vcrust.recentFolders", Some(0.into()));
    let screen = fx.screen();
    assert!(fx.app.view.tapes.is_empty());
    assert!(!screen.contains("━━━━━━"), "no board either");
}
