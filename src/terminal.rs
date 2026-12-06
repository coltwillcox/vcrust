//! Terminal setup and teardown.

use std::{
    io::{self, Write},
    panic,
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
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

/// Set while the terminal is in editor mode, until it is restored.
static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the kitty keyboard flags were pushed, to pop them again.
static KEYBOARD_ENHANCED: AtomicBool = AtomicBool::new(false);
/// The thread that set the terminal up and draws on it.
static UI_THREAD: OnceLock<ThreadId> = OnceLock::new();
/// Panics of other threads while the editor ran, told once it has ended.
static THREAD_PANICS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Puts the terminal in editor mode; restores it when dropped, or when the
/// drawing thread panics, before the panic is told:
/// - raw mode and the alternate screen
/// - mouse capture, and focus reports (git is rechecked on focus)
/// - bracketed paste, so a paste is one edit
/// - the kitty keyboard protocol where supported, so keys like Ctrl+0 and
///   Ctrl+1 are reported (most other terminals never send them)
/// - the theme's blinking pink bar cursor (OSC 12; ignored where unsupported)
///
/// A panic on another thread (git status, the search, a shell's output)
/// leaves the terminal alone, as the editor goes on without that thread:
/// its message would only scribble over the screen. It is printed once the
/// terminal is back.
pub struct TerminalSession {
    keyboard_enhanced: bool,
}

impl TerminalSession {
    /// Whether keys arrive by the kitty keyboard protocol, which tells
    /// apart combinations legacy terminals send alike.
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
        // Must run before the input thread starts: it reads the reply from stdin.
        let keyboard_enhanced = matches!(supports_keyboard_enhancement(), Ok(true));
        // The rest is cosmetic or best effort: ignore write errors.
        if keyboard_enhanced {
            KEYBOARD_ENHANCED.store(true, Ordering::SeqCst);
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
        // Pastes arrive whole, not as typed keys (unsupported on Windows,
        // where the error is ignored).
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

/// Undoes what `start` set up, once: a panic restores the terminal before
/// the session is dropped, and the keyboard flags must not be popped twice.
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
    let _ = execute!(out, DisableBracketedPaste);
    let _ = write!(out, "\x1b]112\x07").and_then(|()| out.flush());
    // Raw mode first: leaving it has more effects than leaving the screen.
    let _ = disable_raw_mode();
    let _ = execute!(out, LeaveAlternateScreen, Show);
}

/// Before the default hook prints a panic of the drawing thread, the
/// terminal is restored, so the message lands on the normal screen in
/// cooked mode. Other threads' panics are kept to print at the end.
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
