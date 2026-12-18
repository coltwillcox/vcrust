//! VCRust: a fast, synthwave-themed terminal code editor.

mod about;
mod app;
mod backend;
mod buffer;
mod clipboard;
mod colors;
mod commands;
mod dap;
mod diff;
mod editor;
mod events;
mod exclude;
mod explorer;
mod field;
mod fileops;
mod find;
#[cfg(test)]
mod fuzz_pure;
mod git;
mod graph;
mod history;
mod icons;
mod keybindings;
mod language;
mod layout;
mod lsp;
mod markdown;
mod menu;
mod minimap;
mod navigation;
mod opener;
mod paths;
mod prompt;
mod quick;
mod rpc;
mod scm;
mod scm_graph;
mod scrollbar;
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
mod todos;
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
    // Before terminal setup, so errors print normally.
    let Some((workspace, files_given)) = workspace_from_args()? else {
        return Ok(());
    };

    let (mut terminal, session) =
        TerminalSession::start().context("failed to set up the terminal")?;
    // After terminal setup, which reads replies from stdin itself.
    let (mut tx, mut rx, input) =
        events::channel().context("failed to start reading the terminal")?;
    let (mut workspace, mut files_given) = (workspace, files_given);
    // Open Recent restarts everything but the terminal and input thread, on a
    // new channel.
    loop {
        let mut app = start_app(workspace, files_given, &session, tx);
        let result = app.run(&mut terminal, &rx);
        let Some(folder) = app.reopen.take().filter(|_| result.is_ok()) else {
            drop(session);
            // Ignore save errors at exit.
            let _ = app.session().save();
            return result;
        };
        let _ = app.session().save();
        // Ends its shells, servers and watchers.
        drop(app);
        (tx, rx) = events::reconnect(&input);
        workspace = Workspace::new(folder);
        files_given = false;
        // `Terminal::clear` queries the cursor position, but the input thread
        // eats the reply, so it stalls two seconds.
        let _ = ratatui::backend::Backend::clear(terminal.backend_mut());
        terminal.swap_buffers();
    }
}

/// Builds the app: explorer, git, watchers on `tx`, settings, keybindings, and
/// the saved session unless files were given.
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
    // Watch `.git` for commits, checkouts, staging and fetches by other tools.
    let repo = Repo::discover(workspace.root());
    let mut git_watcher = repo.as_ref().and_then(|_| events::file_watcher(tx.clone()));
    if let (Some(repo), Some(watcher)) = (&repo, &mut git_watcher) {
        let _ = watcher.watch(repo.git_dir(), notify::RecursiveMode::NonRecursive);
        let _ = watcher.watch(
            &repo.git_dir().join("refs"),
            notify::RecursiveMode::Recursive,
        );
    }
    // Watch open files' folders.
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
    // Windows reports Ctrl+H as itself.
    app.ctrl_h_is_backspace = !session.keyboard_enhanced() && !cfg!(windows);
    app.keyboard_enhanced = session.keyboard_enhanced();
    app.load_settings();
    app.load_keybindings();
    // Restore the session unless files were given.
    if !files_given {
        app.restore_session();
        app.open_startup_editor();
    }
    app
}

/// `vcrust [FOLDER] [FILE...]`: the folder (default: cwd) is the root; files
/// open. Returns whether files were given, or `None` after `--help` or
/// `--version`.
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

    // Canonical, to match watcher paths.
    let root = match root {
        Some(dir) => dir,
        None => env::current_dir().context("failed to read the current directory")?,
    };
    let root = fs::canonicalize(&root)
        .with_context(|| format!("failed to open folder {}", root.display()))?;
    // Settings first, for the files' encoding and line endings; errors are
    // said once the app loads them again.
    let workspace_settings = root.join(".vscode").join("settings.json");
    if let Ok(layers) =
        settings::load_layers(settings::path().as_deref(), Some(&workspace_settings))
    {
        settings::apply(layers.merged);
    }
    let mut workspace = Workspace::new(root);
    let files_given = !files.is_empty();
    for file in files {
        workspace
            .open(&file)
            .with_context(|| format!("failed to open {}", file.display()))?;
    }
    Ok(Some((workspace, files_given)))
}
