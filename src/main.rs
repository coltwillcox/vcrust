//! VCRust: a blazing-fast, synthwave-themed terminal code editor.

mod about;
mod app;
mod buffer;
mod clipboard;
mod commands;
mod diff;
mod editor;
mod events;
mod exclude;
mod explorer;
mod field;
mod fileops;
mod find;
mod git;
mod graph;
mod history;
mod icons;
mod keybindings;
mod language;
mod layout;
mod lsp;
mod menu;
mod minimap;
mod navigation;
mod paths;
mod prompt;
mod quick;
mod scm;
mod scm_graph;
mod search;
mod session;
mod settings;
mod settings_editor;
mod shell;
mod snippet;
mod symbols;
mod syntax;
mod terminal;
mod text;
mod theme;
mod ui;
mod workspace;

use std::{env, fs, path::PathBuf};

use anyhow::{Context, bail};

use crate::{
    app::{App, AutoSave},
    explorer::Explorer,
    git::{Git, Repo},
    icons::IconSet,
    terminal::TerminalSession,
    workspace::Workspace,
};

const USAGE: &str = "\
VCRust: a synthwave terminal code editor

Usage: vcrust [FOLDER] [FILE...]

  FOLDER          workspace shown in the explorer (default: current directory)
  FILE            files to open in tabs
  -h, --help      print this help
  -V, --version   print the version (and the commit built from)
  --              treat every later argument as a path

Environment:
  VCRUST_ICONS=plain   no Nerd Font icons (for terminals without one)
  VCRUST_AUTOSAVE=onFocusChange | onWindowChange
                       save by themselves: the file being edited when the
                       editor loses focus, or every file when the window does
";

fn main() -> anyhow::Result<()> {
    // Load files before touching the terminal so errors print normally.
    let Some((workspace, files_given)) = workspace_from_args()? else {
        return Ok(());
    };

    let (mut terminal, session) =
        TerminalSession::start().context("failed to set up the terminal")?;
    // The input thread starts here: after the terminal setup, which reads
    // the terminal's replies from stdin itself.
    let (mut tx, mut rx, input) = events::channel();
    let (mut workspace, mut files_given) = (workspace, files_given);
    // A folder opened from Open Recent: everything but the terminal and
    // its input starts over there, on a new channel (what the old
    // folder's threads still send goes nowhere).
    loop {
        let mut app = start_app(workspace, files_given, &session, tx);
        let result = app.run(&mut terminal, &rx);
        let Some(folder) = app.reopen.take().filter(|_| result.is_ok()) else {
            drop(session);
            // A session that cannot be written is not worth an error at
            // exit.
            let _ = app.session().save();
            return result;
        };
        let _ = app.session().save();
        // Its shells, language servers and watchers end with it.
        drop(app);
        (tx, rx) = events::reconnect(&input);
        workspace = Workspace::new(folder);
        files_given = false;
        // A blank screen, all of which the next folder draws. Not
        // `Terminal::clear`: it asks the terminal where the cursor is, and
        // the input thread takes the answer, so it waits out crossterm's
        // two seconds for one (and then clears nothing).
        let _ = ratatui::backend::Backend::clear(terminal.backend_mut());
        terminal.swap_buffers();
    }
}

/// The app for `workspace`: its explorer, git and watchers sending on
/// `tx`, its settings and keybindings read, and (unless files were named)
/// the folder as it was left.
fn start_app(
    workspace: Workspace,
    files_given: bool,
    session: &TerminalSession,
    tx: std::sync::mpsc::Sender<events::AppEvent>,
) -> App {
    let explorer = Explorer::new(
        workspace.root().to_path_buf(),
        events::file_watcher(tx.clone()),
    );
    // A second watcher on the `.git` folder: commits, checkouts and staging
    // from other tools change the index and HEAD there, and pushes and
    // fetches the refs under it.
    let repo = Repo::discover(workspace.root());
    let mut git_watcher = repo.as_ref().and_then(|_| events::file_watcher(tx.clone()));
    if let (Some(repo), Some(watcher)) = (&repo, &mut git_watcher) {
        let _ = watcher.watch(repo.git_dir(), notify::RecursiveMode::NonRecursive);
        let _ = watcher.watch(
            &repo.git_dir().join("refs"),
            notify::RecursiveMode::Recursive,
        );
    }
    // A third watcher on the open files' folders, wherever they are.
    let doc_watcher = events::file_watcher(tx.clone());
    let git = Git::new(repo, tx.clone());
    let mut app = App::new(
        workspace,
        explorer,
        git,
        IconSet::from_env(),
        doc_watcher,
        AutoSave::Off,
        tx,
    );
    // Windows reports keys themselves, so Ctrl+H is Ctrl+H there.
    app.ctrl_h_is_backspace = !session.keyboard_enhanced() && !cfg!(windows);
    app.keyboard_enhanced = session.keyboard_enhanced();
    app.load_settings();
    app.load_keybindings();
    // The folder as it was left, unless files to open were named.
    if !files_given {
        app.restore_session();
    }
    app
}

/// `vcrust [FOLDER] [FILE...]`: like `codium`, a folder argument becomes the
/// workspace root (default: the current directory) and files are opened.
/// `None` when `--help` or `--version` was answered instead; with it,
/// whether files were named.
fn workspace_from_args() -> anyhow::Result<Option<(Workspace, bool)>> {
    let mut root = None;
    let mut files = Vec::new();
    let mut options = true;
    for arg in env::args_os().skip(1) {
        if options {
            match arg.to_str() {
                Some("-h" | "--help") => {
                    print!("{USAGE}");
                    return Ok(None);
                }
                Some("-V" | "--version") => {
                    println!("{}", about::version_line());
                    return Ok(None);
                }
                Some("--") => {
                    options = false;
                    continue;
                }
                Some(flag) if flag.starts_with('-') && flag.len() > 1 => {
                    bail!("unknown option {flag} (see vcrust --help)");
                }
                _ => {}
            }
        }
        let path = PathBuf::from(arg);
        if path.is_dir() {
            if root.is_some() {
                bail!("only one folder can be opened");
            }
            root = Some(path);
        } else {
            files.push(path);
        }
    }

    // Canonical, so paths from the file watcher compare equal to ours.
    let root = match root {
        Some(dir) => dir,
        None => env::current_dir().context("failed to read the current directory")?,
    };
    let root = fs::canonicalize(&root)
        .with_context(|| format!("failed to open folder {}", root.display()))?;
    let mut workspace = Workspace::new(root);
    let files_given = !files.is_empty();
    for file in files {
        workspace
            .open(&file)
            .with_context(|| format!("failed to open {}", file.display()))?;
    }
    Ok(Some((workspace, files_given)))
}
