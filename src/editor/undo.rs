//! Undo and redo.

use std::time::Instant;

use super::{Editor, Position, apply};
use crate::history::{Change, EditKind};

impl Editor {
    pub(super) fn record(
        &mut self,
        kind: EditKind,
        at: usize,
        removed: String,
        inserted: String,
        before: Position,
    ) {
        let change = Change {
            at,
            removed,
            inserted,
        };
        self.history
            .record(kind, change, before, self.cursor, Instant::now());
    }

    /// Undoes a step. Returns whether there was one.
    pub fn undo(&mut self) -> bool {
        // Edits not yet followed are by char of the text before.
        self.sync_folds();
        let Some(step) = self.history.undo() else {
            return false;
        };
        apply(&mut self.buffer, step, true);
        let rebroken = step.line_endings.is_some();
        let (cursor, carets) = (step.cursor_before, step.carets_before.clone());
        if rebroken {
            self.lines_rebroken();
        }
        self.after_history(cursor, carets);
        true
    }

    /// Redoes a step. Returns whether there was one.
    pub fn redo(&mut self) -> bool {
        self.sync_folds();
        let Some(step) = self.history.redo() else {
            return false;
        };
        apply(&mut self.buffer, step, false);
        let rebroken = step.line_endings.is_some();
        let (cursor, carets) = (step.cursor_after, step.carets_after.clone());
        if rebroken {
            self.lines_rebroken();
        }
        self.after_history(cursor, carets);
        true
    }

    fn after_history(&mut self, cursor: Position, carets: Vec<Position>) {
        self.buffer.set_dirty(!self.history.is_saved());
        self.anchor = None;
        self.cursor.line = cursor.line.min(self.last_line());
        self.set_col(cursor.col.min(self.current_line_len()));
        self.restore_carets(carets);
    }
}
