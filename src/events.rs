//! All app input arrives as [`AppEvent`]s on one channel, from the input
//! thread, watchers and background work.

use std::{
    io,
    panic::{self, AssertUnwindSafe},
    path::PathBuf,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};

use notify::{EventKind, Watcher};
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};

use crate::{
    git::{LineCommit, OpDone, Snapshot},
    search::SearchEvent,
};

pub enum AppEvent {
    Input(Event),
    InputFailed(io::Error),
    FilesChanged(Vec<PathBuf>),
    GitStatus(Result<Snapshot, String>),
    /// Staging, commit, etc. finished.
    GitOp(OpDone),
    /// A search hit, or the end.
    Search(SearchEvent),
    /// The workspace's TODO tags, by file.
    Todos(std::collections::BTreeMap<std::path::PathBuf, Vec<crate::lsp::Diagnostic>>),
    ShellOutput,
    ShellExited(usize),
    /// A message from the server at this index.
    Lsp(usize, crate::lsp::Incoming),
    /// A build to debug ended.
    CargoBuilt(Box<crate::app::Built>),
    /// A message from the debug adapter of this session.
    Dap(u64, crate::rpc::Incoming),
    /// A line's commit, for a tooltip.
    Blame {
        file: PathBuf,
        line: usize,
        result: Result<Option<LineCommit>, String>,
    },
    /// A history page for the graph.
    History {
        /// Which read it belongs to.
        generation: u64,
        result: Result<crate::git::Page, String>,
    },
}

/// Swapped to a new channel on folder switch, so old threads' sends are
/// dropped.
pub type InputSender = Arc<Mutex<Sender<AppEvent>>>;

/// Creates the channel and starts the input thread.
pub fn channel() -> io::Result<(Sender<AppEvent>, Receiver<AppEvent>, InputSender)> {
    let (tx, rx) = mpsc::channel();
    let input_tx: InputSender = Arc::new(Mutex::new(tx.clone()));
    let input = input_tx.clone();
    thread::Builder::new().name("input".into()).spawn(move || {
        // Without this thread no key arrives, so a panic ends the app.
        let read = panic::catch_unwind(AssertUnwindSafe(|| read_input(&input_tx)));
        if read.is_err() {
            let err = io::Error::other("reading the terminal's input panicked");
            let tx = input_tx.lock().unwrap_or_else(|e| e.into_inner());
            let _ = tx.send(AppEvent::InputFailed(err));
        }
    })?;
    Ok((tx, rx, input))
}

/// Points the input thread at a new channel.
pub fn reconnect(input: &InputSender) -> (Sender<AppEvent>, Receiver<AppEvent>) {
    let (tx, rx) = mpsc::channel();
    *input.lock().unwrap_or_else(|e| e.into_inner()) = tx.clone();
    (tx, rx)
}

/// Forwards input until it fails or the app exits.
fn read_input(tx: &InputSender) {
    let send = |event| {
        let tx = tx.lock().unwrap_or_else(|e| e.into_inner());
        tx.send(event).is_ok()
    };
    loop {
        let event = match event::read() {
            Ok(Event::Key(key)) if cfg!(windows) => AppEvent::Input(Event::Key(altgr_text(key))),
            Ok(event) => AppEvent::Input(event),
            Err(err) => {
                send(AppEvent::InputFailed(err));
                return;
            }
        };
        if !send(event) {
            return; // The app has exited.
        }
    }
}

/// Windows reports an AltGr character (`@` on German AltGr+Q) as Ctrl+Alt with
/// the character, so nothing would type it: a character no Ctrl+Alt shortcut
/// uses (not a letter, digit or space) loses the Ctrl+Alt and types. Ctrl+Alt+V
/// stays a shortcut.
fn altgr_text(mut key: KeyEvent) -> KeyEvent {
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    if key.modifiers.contains(ctrl_alt)
        && let KeyCode::Char(c) = key.code
        && !c.is_ascii_alphanumeric()
        && !c.is_whitespace()
        && !c.is_control()
    {
        key.modifiers.remove(ctrl_alt);
    }
    key
}

/// A watcher sending [`AppEvent::FilesChanged`]; watches nothing until told.
/// `None` if unavailable.
pub fn file_watcher(tx: Sender<AppEvent>) -> Option<Box<dyn Watcher>> {
    let watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        // Ignore access events: listing a folder causes them, which would loop
        // reloads.
        if let Ok(event) = result
            && !matches!(event.kind, EventKind::Access(_))
            && !event.paths.is_empty()
        {
            let _ = tx.send(AppEvent::FilesChanged(event.paths));
        }
    });
    watcher.ok().map(|w| Box::new(w) as Box<dyn Watcher>)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altgr_characters_type_and_ctrl_alt_letters_stay_shortcuts() {
        let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
        for c in ['@', '{', '\\', '€', 'ł'] {
            let key = altgr_text(KeyEvent::new(KeyCode::Char(c), ctrl_alt));
            assert_eq!(key.modifiers, KeyModifiers::NONE, "{c} types");
        }
        let shifted = altgr_text(KeyEvent::new(
            KeyCode::Char('|'),
            ctrl_alt | KeyModifiers::SHIFT,
        ));
        assert_eq!(shifted.modifiers, KeyModifiers::SHIFT);
        for c in ['v', 'V', '7', ' '] {
            let key = altgr_text(KeyEvent::new(KeyCode::Char(c), ctrl_alt));
            assert_eq!(key.modifiers, ctrl_alt, "{c:?} stays a shortcut");
        }
        let ctrl = altgr_text(KeyEvent::new(KeyCode::Char('@'), KeyModifiers::CONTROL));
        assert_eq!(
            ctrl.modifiers,
            KeyModifiers::CONTROL,
            "Ctrl alone is no AltGr"
        );
    }
}
