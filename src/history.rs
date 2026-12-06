//! Undo and redo: the edits of a document, grouped into steps.
//!
//! A run of typing is one step, as is a run of Backspace or of Delete; Enter
//! and other edits are steps of their own. A step ends when the cursor moves
//! away, after a pause, on save and on undo.

use std::time::{Duration, Instant};

use crate::{buffer::LineEnding, editor::Position};

/// A pause this long between edits starts a new step.
const PAUSE: Duration = Duration::from_secs(1);
/// Steps kept; the oldest are forgotten past this.
const LIMIT: usize = 10_000;

/// What made an edit, for grouping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Backspace,
    Delete,
    /// Never grouped: Enter, line ending conversion.
    Other,
}

/// `removed` was replaced by `inserted` at char index `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Change {
    /// Folds `next`, made right after this change by the same kind of edit,
    /// into this one. Returns whether it could.
    fn absorb(&mut self, next: &Change) -> bool {
        let inserted_end = self.at + self.inserted.chars().count();
        if next.removed.is_empty() && next.at == inserted_end && !self.inserted.is_empty() {
            // Typing on (also after typing over a selection).
            self.inserted.push_str(&next.inserted);
        } else if self.inserted.is_empty()
            && next.inserted.is_empty()
            && next.at + next.removed.chars().count() == self.at
        {
            // Backspace on.
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
        } else if self.inserted.is_empty() && next.inserted.is_empty() && next.at == self.at {
            // Delete on.
            self.removed.push_str(&next.removed);
        } else {
            return false;
        }
        true
    }
}

pub struct Step {
    id: u64,
    kind: EditKind,
    last_edit: Instant,
    pub changes: Vec<Change>,
    pub cursor_before: Position,
    pub cursor_after: Position,
    /// A line ending conversion: the endings before and after.
    pub line_endings: Option<(LineEnding, LineEnding)>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    next_id: u64,
    /// The step on top when the document was last saved (0: none, as when
    /// opened).
    saved: u64,
    /// Set when the next edit must start a new step.
    sealed: bool,
}

impl History {
    /// Records an edit, grouping it into the last step where it continues it.
    pub fn record(
        &mut self,
        kind: EditKind,
        change: Change,
        cursor_before: Position,
        cursor_after: Position,
        now: Instant,
    ) {
        self.redo.clear();
        if !self.sealed
            && kind != EditKind::Other
            && let Some(top) = self.undo.last_mut()
            && top.kind == kind
            && top.id != self.saved
            && top.cursor_after == cursor_before
            && now.duration_since(top.last_edit) < PAUSE
        {
            if !top
                .changes
                .last_mut()
                .is_some_and(|last| last.absorb(&change))
            {
                top.changes.push(change);
            }
            top.cursor_after = cursor_after;
            top.last_edit = now;
            return;
        }
        self.push(Step {
            id: 0,
            kind,
            last_edit: now,
            changes: vec![change],
            cursor_before,
            cursor_after,
            line_endings: None,
        });
    }

    /// Records a line ending conversion, the whole text before and after.
    pub fn record_line_endings(
        &mut self,
        change: Change,
        endings: (LineEnding, LineEnding),
        cursor: Position,
    ) {
        self.redo.clear();
        self.push(Step {
            id: 0,
            kind: EditKind::Other,
            last_edit: Instant::now(),
            changes: vec![change],
            cursor_before: cursor,
            cursor_after: cursor,
            line_endings: Some(endings),
        });
    }

    /// Adds changes that follow from the last step's (a snippet's mirrors
    /// of what was typed) to it, so one undo takes them all.
    pub fn extend_last(&mut self, changes: Vec<Change>, cursor_after: Position) {
        match self.undo.last_mut() {
            Some(top) => {
                top.changes.extend(changes);
                top.cursor_after = cursor_after;
            }
            None => self.record_step(changes, cursor_after, cursor_after),
        }
    }

    /// Records edits made together (indenting lines) as one step.
    pub fn record_step(
        &mut self,
        changes: Vec<Change>,
        cursor_before: Position,
        cursor_after: Position,
    ) {
        self.redo.clear();
        self.push(Step {
            id: 0,
            kind: EditKind::Other,
            last_edit: Instant::now(),
            changes,
            cursor_before,
            cursor_after,
            line_endings: None,
        });
    }

    /// Makes the next edit start a new step.
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    fn push(&mut self, mut step: Step) {
        self.next_id += 1;
        step.id = self.next_id;
        self.undo.push(step);
        if self.undo.len() > LIMIT {
            self.undo.remove(0);
        }
        self.sealed = false;
    }

    /// Takes the last step to undo; the caller reverts its changes.
    pub fn undo(&mut self) -> Option<&Step> {
        let step = self.undo.pop()?;
        self.redo.push(step);
        self.sealed = true;
        self.redo.last()
    }

    /// Takes the last undone step to redo; the caller applies its changes.
    pub fn redo(&mut self) -> Option<&Step> {
        let step = self.redo.pop()?;
        self.undo.push(step);
        self.sealed = true;
        self.undo.last()
    }

    pub fn mark_saved(&mut self) {
        self.saved = self.current();
        self.sealed = true;
    }

    /// Whether the document is as it was last saved (or opened).
    pub fn is_saved(&self) -> bool {
        self.current() == self.saved
    }

    fn current(&self) -> u64 {
        self.undo.last().map_or(0, |step| step.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pos(col: usize) -> Position {
        Position { line: 0, col }
    }

    fn insert(at: usize, text: &str) -> Change {
        Change {
            at,
            removed: String::new(),
            inserted: text.into(),
        }
    }

    fn remove(at: usize, text: &str) -> Change {
        Change {
            at,
            removed: text.into(),
            inserted: String::new(),
        }
    }

    #[test]
    fn typing_groups_into_one_step() {
        let mut history = History::default();
        let t = Instant::now();
        for (i, c) in ["a", "b", "c"].into_iter().enumerate() {
            history.record(EditKind::Typing, insert(i, c), pos(i), pos(i + 1), t);
        }
        let step = history.undo().unwrap();
        assert_eq!(step.changes, [insert(0, "abc")]);
        assert_eq!((step.cursor_before, step.cursor_after), (pos(0), pos(3)));
        assert!(history.undo().is_none());
    }

    #[test]
    fn backspace_and_delete_runs_fold() {
        let mut history = History::default();
        let t = Instant::now();
        history.record(EditKind::Backspace, remove(2, "c"), pos(3), pos(2), t);
        history.record(EditKind::Backspace, remove(1, "b"), pos(2), pos(1), t);
        assert_eq!(history.undo().unwrap().changes, [remove(1, "bc")]);

        let mut history = History::default();
        history.record(EditKind::Delete, remove(1, "b"), pos(1), pos(1), t);
        history.record(EditKind::Delete, remove(1, "c"), pos(1), pos(1), t);
        assert_eq!(history.undo().unwrap().changes, [remove(1, "bc")]);
    }

    #[test]
    fn steps_end_on_move_pause_kind_and_save() {
        let mut history = History::default();
        let t = Instant::now();
        history.record(EditKind::Typing, insert(0, "a"), pos(0), pos(1), t);
        // The cursor moved before this edit.
        history.record(EditKind::Typing, insert(5, "b"), pos(5), pos(6), t);
        // A pause.
        history.record(EditKind::Typing, insert(6, "c"), pos(6), pos(7), t + PAUSE);
        // Another kind.
        history.record(
            EditKind::Backspace,
            remove(6, "c"),
            pos(7),
            pos(6),
            t + PAUSE,
        );
        history.mark_saved();
        history.record(
            EditKind::Backspace,
            remove(5, "b"),
            pos(6),
            pos(5),
            t + PAUSE,
        );
        let mut steps = 0;
        while history.undo().is_some() {
            steps += 1;
        }
        assert_eq!(steps, 5);
    }

    #[test]
    fn saved_state_and_redo() {
        let mut history = History::default();
        let t = Instant::now();
        assert!(history.is_saved());
        history.record(EditKind::Typing, insert(0, "a"), pos(0), pos(1), t);
        assert!(!history.is_saved());
        history.undo();
        assert!(history.is_saved(), "back to the opened text");
        history.redo();
        history.mark_saved();
        assert!(history.is_saved());
        history.undo();
        assert!(!history.is_saved());
        history.redo();
        assert!(history.is_saved());

        // A new edit drops what could be redone.
        history.undo();
        history.record(EditKind::Other, insert(0, "\n"), pos(0), pos(0), t);
        assert!(history.redo().is_none());
        assert!(!history.is_saved());
    }
}
