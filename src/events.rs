//! Everything the app reacts to arrives as an [`AppEvent`] on one channel.
//! Terminal input is read on its own thread; background work (git status,
//! file watching) will send its results the same way.

use std::{
    io,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use ratatui::crossterm::event::{self, Event};

pub enum AppEvent {
    Input(Event),
    InputFailed(io::Error),
}

/// Creates the event channel and starts the terminal input thread.
pub fn channel() -> (Sender<AppEvent>, Receiver<AppEvent>) {
    let (tx, rx) = mpsc::channel();
    let input_tx = tx.clone();
    thread::spawn(move || {
        loop {
            let event = match event::read() {
                Ok(event) => AppEvent::Input(event),
                Err(err) => {
                    let _ = input_tx.send(AppEvent::InputFailed(err));
                    return;
                }
            };
            if input_tx.send(event).is_err() {
                return; // The app has exited.
            }
        }
    });
    (tx, rx)
}
