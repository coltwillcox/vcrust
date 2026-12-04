//! VCRust — a blazing-fast, synthwave-themed terminal code editor.

mod app;
mod buffer;
mod editor;
mod theme;
mod ui;

use std::path::PathBuf;

use anyhow::Context;

use crate::{app::App, buffer::Buffer, editor::Editor};

fn main() -> anyhow::Result<()> {
    // Load the file before touching the terminal so errors print normally.
    let buffer = match std::env::args_os().nth(1) {
        Some(arg) => {
            let path = PathBuf::from(arg);
            Buffer::open(&path).with_context(|| format!("failed to open {}", path.display()))?
        }
        None => Buffer::empty(),
    };

    let mut app = App::new(Editor::new(buffer));

    // `ratatui::init` enters raw mode + alternate screen and installs a panic
    // hook that restores the terminal.
    let mut terminal = ratatui::init();
    let result = app.run(&mut terminal);
    ratatui::restore();
    result
}
