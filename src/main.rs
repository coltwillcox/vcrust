//! VCRust — a blazing-fast, synthwave-themed terminal code editor.

mod app;
mod buffer;
mod editor;
mod theme;
mod ui;

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::Context;
use ratatui::crossterm::{cursor::SetCursorStyle, execute};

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
    let cursor = NeonCursor::enable();
    let result = app.run(&mut terminal);
    drop(cursor);
    ratatui::restore();
    result
}

/// Switches the terminal cursor to the theme's blinking pink bar, and back to
/// the user's own cursor when dropped (also on panic unwind). Terminals that
/// don't support the cursor color escape (OSC 12) ignore it.
struct NeonCursor;

impl NeonCursor {
    fn enable() -> Self {
        let mut out = io::stdout();
        // Cosmetic only: ignore write errors.
        let _ = execute!(out, SetCursorStyle::BlinkingBar);
        let _ = write!(out, "\x1b]12;{}\x07", theme::CURSOR_HEX).and_then(|()| out.flush());
        Self
    }
}

impl Drop for NeonCursor {
    fn drop(&mut self) {
        let mut out = io::stdout();
        let _ = execute!(out, SetCursorStyle::DefaultUserShape);
        let _ = write!(out, "\x1b]112\x07").and_then(|()| out.flush());
    }
}
