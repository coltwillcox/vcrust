//! VCRust: a blazing-fast, synthwave-themed terminal code editor.

mod app;
mod buffer;
mod editor;
mod events;
mod layout;
mod terminal;
mod text;
mod theme;
mod ui;
mod workspace;

use std::{env, fs, path::PathBuf};

use anyhow::{Context, bail};

use crate::{app::App, terminal::TerminalSession, workspace::Workspace};

fn main() -> anyhow::Result<()> {
    // Load files before touching the terminal so errors print normally.
    let mut app = App::new(workspace_from_args()?);

    let (mut terminal, session) = TerminalSession::start();
    let (_tx, rx) = events::channel();
    let result = app.run(&mut terminal, &rx);
    drop(session);
    result
}

/// `vcrust [FOLDER] [FILE...]`: like `codium`, a folder argument becomes the
/// workspace root (default: the current directory) and files are opened.
fn workspace_from_args() -> anyhow::Result<Workspace> {
    let mut root = None;
    let mut files = Vec::new();
    for arg in env::args_os().skip(1) {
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

    let root = match root {
        Some(dir) => fs::canonicalize(&dir)
            .with_context(|| format!("failed to open folder {}", dir.display()))?,
        None => env::current_dir().context("failed to read the current directory")?,
    };
    let mut workspace = Workspace::new(root);
    for file in files {
        workspace
            .open(&file)
            .with_context(|| format!("failed to open {}", file.display()))?;
    }
    Ok(workspace)
}
