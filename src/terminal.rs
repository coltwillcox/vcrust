//! Terminal setup and teardown.

use std::{
    io::{self, Write},
    panic,
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread::{self, ThreadId},
};

use ratatui::{
    DefaultTerminal, Terminal,
    backend::CrosstermBackend,
    crossterm::{
        cursor::{SetCursorStyle, Show},
        event::{
            DisableBracketedPaste, DisableFocusChange, DisableMouseCapture, EnableBracketedPaste,
            EnableFocusChange, EnableMouseCapture, KeyboardEnhancementFlags,
            PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
        },
        execute,
        terminal::{
            EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
            supports_keyboard_enhancement,
        },
    },
};

use crate::theme;

/// Set while the terminal is in editor mode.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Kitty keyboard flags were pushed.
static KEYBOARD_ENHANCED: AtomicBool = AtomicBool::new(false);
/// Last cursor style: 0 unset, 1 blinking bar, 2 steady bar.
static CURSOR_BLINKING: AtomicU8 = AtomicU8::new(0);
/// The drawing thread.
static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// Other threads' panics, printed on exit.
static THREAD_PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Puts the terminal in editor mode, restored on drop or a drawing thread
/// panic:
/// - raw mode, alternate screen
/// - mouse capture, focus reports (rechecks git)
/// - bracketed paste
/// - kitty keyboard protocol where supported (Ctrl+0, Ctrl+1...)
/// - the theme's cursor color (OSC 12)
///
/// Other threads' panics leave the terminal alone and print after restore.
pub struct TerminalSession {
    keyboard_enhanced: bool,
}

impl TerminalSession {
    /// Keys arrive via the kitty keyboard protocol.
    pub fn keyboard_enhanced(&self) -> bool {
        self.keyboard_enhanced
    }

    pub fn start() -> io::Result<(DefaultTerminal, Self)> {
        install_panic_hook();
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        let terminal = execute!(io::stdout(), EnterAlternateScreen)
            .and_then(|()| Terminal::new(CrosstermBackend::new(io::stdout())));
        let terminal = match terminal {
            Ok(terminal) => terminal,
            Err(err) => {
                restore();
                return Err(err);
            }
        };
        let mut out = io::stdout();
        // Before the input thread starts: reads the reply from stdin.
        let keyboard_enhanced = matches!(supports_keyboard_enhancement(), Ok(true));
        // Best effort from here: ignore errors.
        if keyboard_enhanced {
            KEYBOARD_ENHANCED.store(true, Ordering::SeqCst);
            let _ = execute!(
                out,
                PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
            );
        }
        let _ = execute!(out, EnableMouseCapture, EnableFocusChange);
        set_cursor_blinking(&crate::settings::current().cursor_blinking);
        // Unsupported on Windows; error ignored.
        let _ = execute!(out, EnableBracketedPaste);
        let _ =
            write!(out, "\x1b]12;{}\x07", theme::palette().cursor_hex()).and_then(|()| out.flush());
        Ok((terminal, Self { keyboard_enhanced }))
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        restore();
        let panics =
            std::mem::take(&mut *THREAD_PANICS.lock().unwrap_or_else(PoisonError::into_inner));
        for panic in panics {
            eprintln!("vcrust: {panic}");
        }
    }
}

/// `editor.cursorBlinking`: blinks unless `solid` (terminals have one blink
/// style).
fn cursor_style(blinking: &str) -> (u8, SetCursorStyle) {
    match blinking {
        "solid" => (2, SetCursorStyle::SteadyBar),
        _ => (1, SetCursorStyle::BlinkingBar),
    }
}

/// Applies `editor.cursorBlinking` if changed.
pub fn set_cursor_blinking(blinking: &str) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let (id, style) = cursor_style(blinking);
    if CURSOR_BLINKING.swap(id, Ordering::SeqCst) != id {
        let _ = execute!(io::stdout(), style);
    }
}

/// Undoes `start` once: panics restore before drop, and the keyboard flags must
/// pop only once.
fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = io::stdout();
    if KEYBOARD_ENHANCED.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        out,
        DisableMouseCapture,
        DisableFocusChange,
        SetCursorStyle::DefaultUserShape
    );
    CURSOR_BLINKING.store(0, Ordering::SeqCst);
    let _ = execute!(out, DisableBracketedPaste);
    let _ = write!(out, "\x1b]112\x07").and_then(|()| out.flush());
    // Raw mode first.
    let _ = disable_raw_mode();
    let _ = execute!(out, LeaveAlternateScreen, Show);
}

/// Restores the terminal before a drawing thread panic prints. Other threads'
/// panics print at exit.
fn install_panic_hook() {
    let ui_thread = *UI_THREAD.get_or_init(|| thread::current().id());
    let default = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let current = thread::current();
        if ACTIVE.load(Ordering::SeqCst) && current.id() != ui_thread {
            let name = current.name().unwrap_or("<unnamed>");
            THREAD_PANICS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(format!("thread '{name}' {info}"));
            return;
        }
        restore();
        default(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_solid_cursor_stays_still() {
        assert_eq!(cursor_style("solid").0, 2);
        for blinking in ["blink", "smooth", "phase", "expand", "unknown"] {
            assert_eq!(cursor_style(blinking).0, 1, "{blinking}");
        }
    }
}
