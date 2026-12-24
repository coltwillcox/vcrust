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

use crate::backend::{Anchored, Screen};
use ratatui::{
    Terminal,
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
/// Every key reported, Ctrl alone too (see `report_all_keys`).
static ALL_KEYS: AtomicBool = AtomicBool::new(false);
/// Last cursor style: 0 unset, else [`cursor_style`]'s id.
static CURSOR_SHAPE: AtomicU8 = AtomicU8::new(0);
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

    pub fn start() -> io::Result<(Screen, Self)> {
        install_panic_hook();
        enable_raw_mode()?;
        ACTIVE.store(true, Ordering::SeqCst);
        let terminal = execute!(io::stdout(), EnterAlternateScreen)
            .and_then(|()| Terminal::new(Anchored::new(CrosstermBackend::new(io::stdout()))));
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
        let settings = crate::settings::current();
        set_cursor(&settings.cursor_style, &settings.cursor_blinking);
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

/// `editor.cursorStyle` and `editor.cursorBlinking`: a bar, block or
/// underline (the thin and outline ones as the nearest), blinking unless
/// `solid` (terminals have one blink style). The id is never 0.
fn cursor_style(shape: &str, blinking: &str) -> (u8, SetCursorStyle) {
    let steady = blinking == "solid";
    match (shape, steady) {
        ("block" | "block-outline", false) => (3, SetCursorStyle::BlinkingBlock),
        ("block" | "block-outline", true) => (4, SetCursorStyle::SteadyBlock),
        ("underline" | "underline-thin", false) => (5, SetCursorStyle::BlinkingUnderScore),
        ("underline" | "underline-thin", true) => (6, SetCursorStyle::SteadyUnderScore),
        (_, true) => (2, SetCursorStyle::SteadyBar),
        (_, false) => (1, SetCursorStyle::BlinkingBar),
    }
}

/// Applies `editor.cursorStyle` and `editor.cursorBlinking` if changed.
pub fn set_cursor(shape: &str, blinking: &str) {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let (id, style) = cursor_style(shape, blinking);
    if CURSOR_SHAPE.swap(id, Ordering::SeqCst) != id {
        let _ = execute!(io::stdout(), style);
    }
}

/// Kitty's "report all keys" on or off, where the protocol is on: Ctrl
/// pressed and let go alone arrive, for the link under a resting mouse. Only
/// for a moment: typed text then arrives as keys, losing Caps Lock and dead
/// keys' accents. The flags are set on the entry `start` pushed.
pub fn report_all_keys(on: bool) {
    if !ACTIVE.load(Ordering::SeqCst) || !KEYBOARD_ENHANCED.load(Ordering::SeqCst) {
        return;
    }
    if ALL_KEYS.swap(on, Ordering::SeqCst) == on {
        return;
    }
    let mut flags = KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES;
    if on {
        flags |= KeyboardEnhancementFlags::REPORT_EVENT_TYPES
            | KeyboardEnhancementFlags::REPORT_ALTERNATE_KEYS
            | KeyboardEnhancementFlags::REPORT_ALL_KEYS_AS_ESCAPE_CODES;
    }
    let mut out = io::stdout();
    let _ = write!(out, "\x1b[={};1u", flags.bits()).and_then(|()| out.flush());
}

/// Undoes `start` once: panics restore before drop, and the keyboard flags must
/// pop only once.
fn restore() {
    if !ACTIVE.swap(false, Ordering::SeqCst) {
        return;
    }
    let mut out = io::stdout();
    ALL_KEYS.store(false, Ordering::SeqCst);
    if KEYBOARD_ENHANCED.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, PopKeyboardEnhancementFlags);
    }
    let _ = execute!(
        out,
        DisableMouseCapture,
        DisableFocusChange,
        SetCursorStyle::DefaultUserShape
    );
    CURSOR_SHAPE.store(0, Ordering::SeqCst);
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
        assert_eq!(cursor_style("line", "solid").0, 2);
        for blinking in ["blink", "smooth", "phase", "expand", "unknown"] {
            assert_eq!(cursor_style("line", blinking).0, 1, "{blinking}");
        }
    }

    #[test]
    fn cursor_shapes_go_to_the_nearest_the_terminal_has() {
        assert_eq!(cursor_style("block", "blink").0, 3);
        assert_eq!(cursor_style("block-outline", "solid").0, 4);
        assert_eq!(cursor_style("underline-thin", "blink").0, 5);
        assert_eq!(cursor_style("underline", "solid").0, 6);
        assert_eq!(cursor_style("line-thin", "blink").0, 1);
    }
}
