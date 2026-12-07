//! Merge conflicts in the editor, as VS Code's merge-conflict extension
//! has them: each conflict's actions over its `<<<<<<<` line, and the
//! `Merge Conflict:` commands.

use super::App;
use crate::{
    diff::DiffKind,
    editor::{ConflictAction, Resolution},
};

impl App {
    /// Accepts a side of the conflict the cursor is in, or of every
    /// conflict in the file (`all`).
    pub(super) fn accept_conflict(&mut self, resolution: Resolution, all: bool) {
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if all {
            if ed.resolve_all_conflicts(resolution) == 0 {
                self.message = Some("No merge conflicts found in this file".into());
            }
        } else if !ed.resolve_conflict(ed.cursor().line, resolution) {
            self.message = Some("Editor cursor is not within a merge conflict".into());
        }
    }

    /// The next (or previous) conflict's `<<<<<<<` line, from the cursor,
    /// round the file's end.
    pub(super) fn go_to_conflict(&mut self, next: bool) {
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let conflicts = ed.conflicts();
        let line = ed.cursor().line;
        let found = if next {
            let after = conflicts.iter().find(|c| c.start > line);
            after.or(conflicts.first())
        } else {
            let before = conflicts.iter().rev().find(|c| c.start < line);
            before.or(conflicts.last())
        };
        match found {
            Some(conflict) => {
                let start = conflict.start;
                ed.go_to(start, 0);
            }
            None => self.message = Some("No merge conflicts found in this file".into()),
        }
    }

    /// Compare Changes: every conflict's current change against its
    /// incoming one, in a diff tab.
    pub(super) fn compare_conflicts(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(|p| p.to_path_buf()) else {
            return;
        };
        if ed.conflicts().is_empty() {
            self.message = Some("No merge conflicts found in this file".into());
            return;
        }
        self.open_diff(path, DiffKind::Conflicts, true);
    }

    /// A click on a conflict's action, in the focused group's editor.
    pub(super) fn press_conflict_action(&mut self, at: ratatui::layout::Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(&(_, _, line, action)) = self
            .view
            .conflict_actions
            .iter()
            .find(|(rect, g, ..)| *g == group && rect.contains(at))
        else {
            return false;
        };
        match action {
            ConflictAction::Accept(resolution) => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.resolve_conflict(line, resolution);
                }
            }
            ConflictAction::Compare => self.compare_conflicts(),
        }
        true
    }
}
