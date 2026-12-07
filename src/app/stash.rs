//! Stashes, as VS Code's git has them: `Git: Stash` puts the changes away
//! (untracked files too) under a message; `Git: Pop Stash...`, `Git:
//! Apply Stash...` and `Git: Drop Stash...` pick one; Source Control lists
//! them under Stashes, each unfolding into its files.

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{App, PromptAction};
use crate::{
    git::{Op, StashAction},
    prompt::Prompt,
    quick::{Item, QuickOpen, Target},
    scm::ScmRow,
};

impl App {
    /// `Git: Stash`: asks the stash's message (none: git's own).
    pub(super) fn ask_stash(&mut self) {
        if !self.git.has_repo() {
            self.message = Some("The folder currently open doesn't have a git repository".into());
            return;
        }
        if self.git.snapshot.change_count() == 0 {
            self.message = Some("There are no local changes to stash".into());
            return;
        }
        self.prompt = Some(Prompt::new("Stash message (optional; Enter to stash)", ""));
        self.prompt_action = PromptAction::StashMessage;
    }

    /// The stash message's keys: Enter stashes; the rest edit it.
    pub(super) fn on_stash_message_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Enter => {}
            KeyCode::Tab | KeyCode::BackTab => return true,
            _ => return false,
        }
        let message = self.prompt.take().map(|p| p.field.text).unwrap_or_default();
        self.prompt_action = PromptAction::SaveAs;
        self.save_all();
        self.run_git(Op::Stash { message });
        true
    }

    /// `Git: Pop Stash...`, `Git: Apply Stash...`, `Git: Drop Stash...`:
    /// the stashes to pick one from.
    pub(super) fn pick_stash(&mut self, action: StashAction) {
        let stashes = &self.git.snapshot.stashes;
        if stashes.is_empty() {
            self.message = Some("There are no stashes in the repository".into());
            return;
        }
        let items = stashes
            .iter()
            .map(|stash| Item {
                label: stash.message.clone(),
                label_hits: Vec::new(),
                description: stash.name(),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::Stash {
                    index: stash.index,
                    action,
                },
            })
            .collect();
        let title = match action {
            StashAction::Pop => "Pick a stash to pop",
            StashAction::Apply => "Pick a stash to apply",
            StashAction::Drop => "Pick a stash to drop",
        };
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, title, items));
    }

    /// Pops or applies `stash@{index}`, or drops it once confirmed.
    pub(super) fn stash_action(&mut self, index: usize, action: StashAction) {
        match action {
            StashAction::Pop | StashAction::Apply => {
                self.save_all();
                let pop = action == StashAction::Pop;
                self.run_git(Op::StashApply { index, pop });
            }
            StashAction::Drop => {
                let Some(stash) = self.git.snapshot.stashes.get(index) else {
                    return;
                };
                let title = format!(
                    "Drop {} \"{}\"? It cannot be undone",
                    stash.name(),
                    stash.message
                );
                self.prompt = Some(Prompt::choice(title, &["Drop Stash", "Cancel"]));
                self.prompt_action = PromptAction::ConfirmGit(Op::StashDrop(index));
            }
        }
    }

    /// Source Control's selected stash row: a stash unfolds into its files
    /// or folds them; a file opens what the stash holds of it.
    pub(super) fn open_stash_row(&mut self, focus_editor: bool) -> bool {
        let Some(row) = self.scm.selected_row().cloned() else {
            return false;
        };
        match row {
            ScmRow::Stash { stash, expanded } => self.fold_stash(stash.id, !expanded),
            ScmRow::StashFile { stash, file } => self.open_change_of(stash.id, &file, focus_editor),
            ScmRow::Header { .. } | ScmRow::File { .. } => return false,
        }
        true
    }

    /// Lists a stash's files under it (`open`), or folds them away.
    pub(super) fn fold_stash(&mut self, stash: gix::ObjectId, open: bool) {
        if !open {
            return self.scm.collapse_stash(stash);
        }
        match self.git.stash_files(stash) {
            Ok(files) => self.scm.expand_stash(stash, files),
            Err(err) => self.message = Some(format!("Cannot read the stash: {err}")),
        }
    }
}
