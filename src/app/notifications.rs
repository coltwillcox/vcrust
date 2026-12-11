//! Notifications: the status bar's messages kept after it moves on, listed
//! from the bell at its right end. Those that came on their own (a git
//! operation's result or hook output, a language server's failure), not
//! straight from a key or click, are counted on the bell till it is opened,
//! and with `vcrust.toasts` pop up at the bottom right for a few seconds.

use std::time::{Duration, Instant};

use super::App;
use crate::quick::{Item, QuickOpen, Target};

/// Messages kept, the oldest dropped first.
const KEPT: usize = 50;

/// Toasts shown at once, the oldest going first.
const TOASTS: usize = 3;
/// How long a toast shows, sliding in at first and fading at the end.
pub const TOAST_LIFE: Duration = Duration::from_secs(5);
pub const TOAST_SLIDE: Duration = Duration::from_millis(200);
pub const TOAST_FADE: Duration = Duration::from_millis(700);
const TOAST_FRAME: Duration = Duration::from_millis(30);

/// A notification popped up at the bottom right.
#[derive(Clone, Debug)]
pub struct Toast {
    pub text: String,
    pub at: Instant,
}

/// A status bar message, and when it came.
#[derive(Clone, Debug)]
pub struct Notification {
    pub text: String,
    pub at: Instant,
}

/// Notifications and what is new among them.
#[derive(Debug, Default)]
pub struct Notifications {
    /// Oldest first.
    pub list: Vec<Notification>,
    /// Counted ones come since the list was last opened.
    pub unread: usize,
    /// The status bar message last kept, so one shown for a while counts once.
    noted: Option<String>,
    /// Whether that one was counted.
    counted: bool,
    /// Showing, oldest first.
    pub toasts: Vec<Toast>,
}

impl Notifications {
    /// Keeps the status bar's `message` if it is new, counting it unread if
    /// it came on its own (`background`).
    pub fn note(&mut self, message: Option<&str>, background: bool) {
        let Some(text) = message else {
            self.noted = None;
            return;
        };
        // A chord's prompt for its second key isn't news.
        if self.noted.as_deref() == Some(text) || text.starts_with("(Ctrl+K) was pressed") {
            return;
        }
        self.noted = Some(text.to_string());
        self.list.push(Notification {
            text: text.to_string(),
            at: Instant::now(),
        });
        if self.list.len() > KEPT {
            self.list.remove(0);
        }
        self.counted = background;
        if background {
            self.unread = (self.unread + 1).min(KEPT);
            if crate::settings::current().toasts {
                self.toasts.push(Toast {
                    text: text.to_string(),
                    at: Instant::now(),
                });
                if self.toasts.len() > TOASTS {
                    self.toasts.remove(0);
                }
            }
        }
    }

    /// Drops toasts that have had their time.
    pub fn expire_toasts(&mut self) {
        self.toasts.retain(|toast| toast.at.elapsed() < TOAST_LIFE);
    }

    /// Time to redraw the toasts: a frame while one slides or fades, else
    /// when the next starts fading (or, held still, goes).
    pub fn toast_wait(&self, still: bool) -> Option<Duration> {
        self.toasts
            .iter()
            .map(|toast| {
                let age = toast.at.elapsed();
                if still {
                    TOAST_LIFE.saturating_sub(age)
                } else if age < TOAST_SLIDE || age >= TOAST_LIFE - TOAST_FADE {
                    TOAST_FRAME.min(TOAST_LIFE.saturating_sub(age))
                } else {
                    TOAST_LIFE - TOAST_FADE - age
                }
            })
            .min()
    }

    /// Unread ones the status bar no longer shows: the count on the bell.
    pub fn unseen(&self, message: Option<&str>) -> usize {
        let showing = self.counted
            && message.is_some()
            && self.list.last().map(|n| n.text.as_str()) == message
            && self.noted.as_deref() == message;
        self.unread - usize::from(showing && self.unread > 0)
    }
}

/// `2m ago`, as the list describes a notification's age.
fn ago(age: Duration) -> String {
    match age.as_secs() {
        0..60 => "just now".into(),
        s @ 60..3600 => format!("{}m ago", s / 60),
        s @ 3600..86_400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86_400),
    }
}

impl App {
    /// Keeps the message the last event left on the status bar. A git
    /// operation's own progress (`Pushing...`, started after a commit) isn't
    /// news: neither counted nor toasted.
    pub(super) fn note_message(&mut self, background: bool) {
        let progress = self.message.is_some() && self.message.as_deref() == self.remote_progress;
        self.notifications
            .note(self.message.as_deref(), background && !progress);
    }

    /// The bell: the notifications, newest first, in the picker; Enter
    /// copies one. Marks them read.
    pub(super) fn show_notifications(&mut self) {
        self.notifications.unread = 0;
        self.notifications.toasts.clear();
        let now = Instant::now();
        let mut items: Vec<Item> = self
            .notifications
            .list
            .iter()
            .rev()
            .map(|n| Item {
                label: n.text.split_whitespace().collect::<Vec<_>>().join(" "),
                label_hits: Vec::new(),
                description: ago(now - n.at),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::Notification(n.text.clone()),
            })
            .collect();
        if !items.is_empty() {
            let command = crate::commands::Command::ClearNotifications;
            items.push(Item {
                label: "Clear All Notifications".into(),
                label_hits: Vec::new(),
                description: String::new(),
                description_hits: Vec::new(),
                key: command.key_label(),
                target: Target::Command(command),
            });
        }
        let title = if items.is_empty() {
            "No New Notifications"
        } else {
            "Notifications"
        };
        self.quick = Some(QuickOpen::list(self.workspace.root(), title, items));
    }

    pub(super) fn clear_notifications(&mut self) {
        self.notifications.list.clear();
        self.notifications.toasts.clear();
        self.notifications.unread = 0;
        // The current message, if any, stays noted: it isn't news again.
    }

    /// A picked notification goes to the clipboard.
    pub(super) fn copy_notification(&mut self, text: String) {
        self.clipboard.copy(crate::clipboard::Clip {
            text,
            linewise: false,
        });
        // Not kept itself.
        self.notifications.noted = Some("Notification copied".into());
        self.notifications.counted = false;
        self.message = Some("Notification copied".into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_new_messages_once_and_counts_those_gone_from_the_bar() {
        let mut n = Notifications::default();
        n.note(Some("Pushed"), true);
        n.note(Some("Pushed"), true);
        assert_eq!((n.list.len(), n.unread), (1, 1));
        // Still on the bar: not counted on the bell.
        assert_eq!(n.unseen(Some("Pushed")), 0);
        n.note(None, true);
        assert_eq!(n.unseen(None), 1);
        // The same text later is news again; a key's own reply is kept, not
        // counted, and a chord's prompt not even kept.
        n.note(Some("Pushed"), true);
        n.note(
            Some("(Ctrl+K) was pressed. Waiting for second key..."),
            false,
        );
        n.note(Some("Saved"), false);
        assert_eq!((n.list.len(), n.unseen(Some("Saved"))), (3, 2));
        for i in 0..60 {
            n.note(Some(&i.to_string()), true);
        }
        assert_eq!((n.list.len(), n.unread), (KEPT, KEPT));
        assert_eq!(n.list[0].text, "10");
        assert_eq!(ago(Duration::from_secs(150)), "2m ago");
    }
}
