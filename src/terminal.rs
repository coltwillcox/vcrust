//! Terminal setup and teardown.

use std::io::{self, Write};

use ratatui::{
    DefaultTerminal,
    crossterm::{
        cursor::SetCursorStyle,
        event::{
            DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture,
            KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
        },
        execute,
        terminal::supports_keyboard_enhancement,
    },
};

use crate::theme;

/// Puts the terminal in editor mode; restores it when dropped (also on panic
/// unwind):
/// - raw mode and the alternate screen (via `ratatui::init`)
/// - mouse capture, and focus reports (git is rechecked on focus)
/// - the kitty keyboard protocol where supported, so keys like Ctrl+0 and
///   Ctrl+1 are reported (most other terminals never send them)
/// - the theme's blinking pink bar cursor (OSC 12; ignored where unsupported)
pub struct TerminalSession {
    keyboard_enhanced: bool,
}

impl TerminalSession {
    pub fn start() -> (DefaultTerminal, Self) {
        let terminal = ratatui::init();
        let mut out = io::stdout();
        // Must run before the input thread starts: it reads the reply from stdin.
        let keyboard_enhanced = matches!(supports_keyboard_enhancement(), Ok(true));
        // The rest is cosmetic or best effort: ignore write errors.
        if keyboard_enhanced {
            let _ = execute!(
                out,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            );
        }
        let _ = execute!(
            out,
            EnableMouseCapture,
            EnableFocusChange,
            SetCursorStyle::BlinkingBar
        );
        let _ = write!(out, "\x1b]12;{}\x07", theme::CURSOR_HEX).and_then(|()| out.flush());
        (terminal, Self { keyboard_enhanced })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let mut out = io::stdout();
        if self.keyboard_enhanced {
            let _ = execute!(out, PopKeyboardEnhancementFlags);
        }
        let _ = execute!(
            out,
            DisableMouseCapture,
            DisableFocusChange,
            SetCursorStyle::DefaultUserShape
        );
        let _ = write!(out, "\x1b]112\x07").and_then(|()| out.flush());
        ratatui::restore();
    }
}
