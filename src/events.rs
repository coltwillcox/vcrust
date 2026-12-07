//! Everything the app reacts to arrives as an [`AppEvent`] on one channel.
//! Terminal input is read on its own thread; the file watcher, and later
//! background work such as git status, send to the same channel.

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
use ratatui::crossterm::event::{self, Event};

use crate::{
    git::{LineCommit, OpDone, Snapshot},
    search::SearchEvent,
};

pub enum AppEvent {
    Input(Event),
    InputFailed(io::Error),
    /// Files or folders were created, changed or removed.
    FilesChanged(Vec<PathBuf>),
    /// A git status run finished.
    GitStatus(Result<Snapshot, String>),
    /// A git operation (staging, a commit) finished.
    GitOp(OpDone),
    /// The search in files found a file, or finished.
    Search(SearchEvent),
    /// A shell in the terminal panel wrote output.
    ShellOutput,
    /// A shell in the terminal panel ended.
    ShellExited(usize),
    /// A language server's message, by the server's index.
    Lsp(usize, crate::lsp::Incoming),
    /// A line's commit, for a gutter marker's hover.
    Blame {
        file: PathBuf,
        line: usize,
        result: Result<Option<LineCommit>, String>,
    },
    /// A page of the history, for the Source Control Graph.
    History {
        /// Which read from the start it belongs to.
        generation: u64,
        result: Result<crate::git::Page, String>,
    },
}

/// Where the input thread sends: moved to a new channel when another
/// folder opens, so what the old folder's threads still send is lost with
/// its channel.
pub type InputSender = Arc<Mutex<Sender<AppEvent>>>;

/// Creates the event channel and starts the terminal input thread.
pub fn channel() -> (Sender<AppEvent>, Receiver<AppEvent>, InputSender) {
    let (tx, rx) = mpsc::channel();
    let input_tx: InputSender = Arc::new(Mutex::new(tx.clone()));
    let input = input_tx.clone();
    thread::Builder::new()
        .name("input".into())
        .spawn(move || {
            // Without this thread no key would ever arrive, Ctrl+Q included:
            // should it panic, the app ends as when the input fails.
            let read = panic::catch_unwind(AssertUnwindSafe(|| read_input(&input_tx)));
            if read.is_err() {
                let err = io::Error::other("reading the terminal's input panicked");
                let tx = input_tx.lock().unwrap_or_else(|e| e.into_inner());
                let _ = tx.send(AppEvent::InputFailed(err));
            }
        })
        .expect("failed to start the input thread");
    (tx, rx, input)
}

/// A new channel, the input thread's keys going to it from now on.
pub fn reconnect(input: &InputSender) -> (Sender<AppEvent>, Receiver<AppEvent>) {
    let (tx, rx) = mpsc::channel();
    *input.lock().unwrap_or_else(|e| e.into_inner()) = tx.clone();
    (tx, rx)
}

/// Sends the terminal's input on until it fails or the app has exited.
fn read_input(tx: &InputSender) {
    let send = |event| {
        let tx = tx.lock().unwrap_or_else(|e| e.into_inner());
        tx.send(event).is_ok()
    };
    loop {
        let event = match event::read() {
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

/// A file watcher that reports changes as [`AppEvent::FilesChanged`]. It
/// watches nothing until told to; `None` if the platform watcher could not
/// start.
pub fn file_watcher(tx: Sender<AppEvent>) -> Option<Box<dyn Watcher>> {
    let watcher = notify::recommended_watcher(move |result: notify::Result<notify::Event>| {
        // Access events (a file or folder being read, which listing a folder
        // does) change nothing and would make every reload trigger another.
        if let Ok(event) = result
            && !matches!(event.kind, EventKind::Access(_))
            && !event.paths.is_empty()
        {
            let _ = tx.send(AppEvent::FilesChanged(event.paths));
        }
    });
    watcher.ok().map(|w| Box::new(w) as Box<dyn Watcher>)
}
