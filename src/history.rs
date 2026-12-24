//! Undo and redo. Runs of typing, Backspace or Delete are one step each; other
//! edits are their own. A step ends on cursor move, pause, save or undo.

use std::time::{Duration, Instant};

use crate::{buffer::LineEnding, editor::Position};

/// A pause that starts a new step.
const PAUSE: Duration = Duration::from_secs(1);
/// Steps kept.
const LIMIT: usize = 10_000;

/// Edit kind, for grouping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Backspace,
    Delete,
    /// Never grouped.
    Other,
}

/// The primary cursor and the other carets, before and after an edit.
pub struct Carets {
    pub before: (Position, Vec<Position>),
    pub after: (Position, Vec<Position>),
}

/// `removed` replaced by `inserted` at char `at`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub at: usize,
    pub removed: String,
    pub inserted: String,
}

impl Change {
    /// Merges `next`, a continuation of the same kind. Returns whether it
    /// could.
    fn absorb(&mut self, next: &Change) -> bool {
        let inserted_end = self.at + self.inserted.chars().count();
        if next.removed.is_empty() && next.at == inserted_end && !self.inserted.is_empty() {
            // Typing.
            self.inserted.push_str(&next.inserted);
        } else if self.inserted.is_empty()
            && next.inserted.is_empty()
            && next.at + next.removed.chars().count() == self.at
        {
            // Backspace.
            self.removed.insert_str(0, &next.removed);
            self.at = next.at;
        } else if self.inserted.is_empty() && next.inserted.is_empty() && next.at == self.at {
            // Delete.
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
    /// Line endings before and after a conversion.
    pub line_endings: Option<(LineEnding, LineEnding)>,
    /// The other carets before and after (multiple cursors).
    pub carets_before: Vec<Position>,
    pub carets_after: Vec<Position>,
}

#[derive(Default)]
pub struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
    next_id: u64,
    /// Step on top at last save (0: none).
    saved: u64,
    /// The last step dropped past [`LIMIT`] (0: none): with no steps left
    /// to undo, the text is as it left it, not as opened.
    dropped: u64,
    /// The next edit starts a new step.
    sealed: bool,
}

impl History {
    /// Records an edit, merged into the last step if it continues it.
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
            && top.carets_after.is_empty()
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
            carets_before: Vec::new(),
            carets_after: Vec::new(),
        });
    }

    /// Records a line ending conversion.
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
            carets_before: Vec::new(),
            carets_after: Vec::new(),
        });
    }

    /// Appends follow-on changes (snippet mirrors) to the last step.
    pub fn extend_last(&mut self, changes: Vec<Change>, cursor_after: Position) {
        match self.undo.last_mut() {
            Some(top) => {
                top.changes.extend(changes);
                top.cursor_after = cursor_after;
            }
            None => self.record_step(changes, cursor_after, cursor_after),
        }
    }

    /// Records edits made together as one step.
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
            carets_before: Vec::new(),
            carets_after: Vec::new(),
        });
    }

    /// Makes the next edit start a new step.
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    pub fn is_sealed(&self) -> bool {
        self.sealed
    }

    /// The top step's ID (with none, the last dropped one's, else 0).
    pub fn top_id(&self) -> u64 {
        self.current()
    }

    /// Joins the steps after `since` into one, made at every caret, and that
    /// into the step before if it is a run of the same kind at the same
    /// carets. `joinable`: the history was not sealed before.
    pub fn join_carets(&mut self, since: u64, kind: EditKind, joinable: bool, carets: Carets) {
        let Some(first) = self.undo.iter().position(|step| step.id > since) else {
            return;
        };
        let steps: Vec<Step> = self.undo.drain(first..).collect();
        let id = steps.last().map_or(0, |step| step.id);
        let changes: Vec<Change> = steps.into_iter().flat_map(|step| step.changes).collect();
        let now = Instant::now();
        let (cursor_before, carets_before) = carets.before;
        let (cursor_after, carets_after) = carets.after;
        if joinable
            && kind != EditKind::Other
            && let Some(top) = self.undo.last_mut()
            && top.kind == kind
            && top.id != self.saved
            && !top.carets_after.is_empty()
            && top.cursor_after == cursor_before
            && top.carets_after == carets_before
            && now.duration_since(top.last_edit) < PAUSE
        {
            top.changes.extend(changes);
            top.cursor_after = cursor_after;
            top.carets_after = carets_after;
            top.last_edit = now;
            top.id = id;
            self.sealed = false;
            return;
        }
        self.undo.push(Step {
            id,
            kind,
            last_edit: now,
            changes,
            cursor_before,
            cursor_after,
            line_endings: None,
            carets_before,
            carets_after,
        });
        self.sealed = false;
    }

    fn push(&mut self, mut step: Step) {
        self.next_id += 1;
        step.id = self.next_id;
        self.undo.push(step);
        if self.undo.len() > LIMIT {
            self.dropped = self.undo.remove(0).id;
        }
        self.sealed = false;
    }

    /// Pops a step to undo; the caller reverts it.
    pub fn undo(&mut self) -> Option<&Step> {
        let step = self.undo.pop()?;
        self.redo.push(step);
        self.sealed = true;
        self.redo.last()
    }

    /// Pops a step to redo; the caller applies it.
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

    /// Whether unchanged since last save or open.
    pub fn is_saved(&self) -> bool {
        self.current() == self.saved
    }

    fn current(&self) -> u64 {
        self.undo.last().map_or(self.dropped, |step| step.id)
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
        // Cursor moved.
        history.record(EditKind::Typing, insert(5, "b"), pos(5), pos(6), t);
        // Pause.
        history.record(EditKind::Typing, insert(6, "c"), pos(6), pos(7), t + PAUSE);
        // Different kind.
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
    fn steps_dropped_past_the_limit_leave_the_text_modified() {
        let mut history = History::default();
        let t = Instant::now();
        for i in 0..=LIMIT {
            history.record(EditKind::Other, insert(i, "a"), pos(i), pos(i + 1), t);
        }
        while history.undo().is_some() {}
        assert!(!history.is_saved(), "the oldest step can't be undone");

        // Saved at the dropped step: undoing all returns there.
        let mut history = History::default();
        history.record(EditKind::Other, insert(0, "a"), pos(0), pos(1), t);
        history.mark_saved();
        for i in 1..=LIMIT {
            history.record(EditKind::Other, insert(i, "a"), pos(i), pos(i + 1), t);
        }
        while history.undo().is_some() {}
        assert!(history.is_saved());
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

        // A new edit clears redo.
        history.undo();
        history.record(EditKind::Other, insert(0, "\n"), pos(0), pos(0), t);
        assert!(history.redo().is_none());
        assert!(!history.is_saved());
    }
}
