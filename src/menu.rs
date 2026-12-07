//! A menu, as VS Code's: a box of commands to pick one from, the mouse or
//! the arrows and Enter, Esc to close. The gear at the bottom of the
//! activity bar opens the Manage menu.

use crate::commands::Command;

/// A line of a menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// What the menu says, and the command it runs.
    Item {
        label: &'static str,
        command: Command,
    },
    /// A code action: its index among the app's choices, which say what.
    Action(usize),
    /// Something to do to a tape of the welcome page's shelf.
    Tape(TapeAction),
    /// A line between groups of items.
    Separator,
}

/// What a tape's menu does to its folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeAction {
    Open,
    CopyPath,
    Remove,
}

impl TapeAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::CopyPath => "Copy Path",
            Self::Remove => "Remove from Recently Opened",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Menu {
    pub entries: Vec<Entry>,
    /// The item the arrows are on: `None` until they or the mouse go to
    /// one, as in VS Code.
    pub selected: Option<usize>,
    /// Where a context menu opens (its top left corner); `None`: the
    /// gear's, over it.
    pub anchor: Option<(u16, u16)>,
}

impl Menu {
    /// The gear's: the ways into VCRust's configuration.
    pub fn manage() -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Command Palette...", Command::ShowAllCommands),
                Entry::Separator,
                item("Settings", Command::OpenSettings),
                item("Keyboard Shortcuts", Command::KeyboardShortcuts),
                item("Snippets", Command::ConfigureSnippets),
                item("Themes", Command::SelectTheme),
                Entry::Separator,
                item("Settings (JSON)", Command::OpenSettingsJson),
                item("Keyboard Shortcuts (JSON)", Command::OpenKeybindings),
                Entry::Separator,
                item("About", Command::ShowAbout),
            ],
            selected: None,
            anchor: None,
        }
    }

    /// A tape's on the welcome page's shelf.
    pub fn tape(at: (u16, u16)) -> Self {
        Self {
            entries: vec![
                Entry::Tape(TapeAction::Open),
                Entry::Tape(TapeAction::CopyPath),
                Entry::Separator,
                Entry::Tape(TapeAction::Remove),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// The editor's, as VS Code's context menu in the text.
    pub fn editor(at: (u16, u16)) -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Go to Definition", Command::GoToDefinition),
                item("Go to References", Command::FindReferences),
                Entry::Separator,
                item("Rename Symbol", Command::RenameSymbol),
                item("Quick Fix...", Command::QuickFix),
                item("Format Document", Command::FormatDocument),
                Entry::Separator,
                item("Cut", Command::Cut),
                item("Copy", Command::Copy),
                item("Paste", Command::Paste),
                Entry::Separator,
                item("Command Palette...", Command::ShowAllCommands),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// A changed file's in Source Control: staged, its staged changes';
    /// in conflict, no discarding (git refuses it).
    pub fn change(at: (u16, u16), staged: bool, conflict: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let mut entries = vec![
            item("Open Changes", Command::OpenChanges),
            item("Open File", Command::OpenFileOfDiff),
            Entry::Separator,
        ];
        if staged {
            entries.push(item("Unstage Changes", Command::GitUnstage));
        } else {
            entries.push(item("Stage Changes", Command::GitStage));
            if !conflict {
                entries.push(item("Discard Changes", Command::GitDiscard));
            }
        }
        entries.push(Entry::Separator);
        entries.push(item("View File History", Command::GitViewFileHistory));
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    /// A tab's, as VS Code's (`file`: one of a file, which can be copied,
    /// revealed and looked back through).
    pub fn tab(at: (u16, u16), file: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let mut entries = vec![
            item("Close", Command::CloseEditor),
            item("Close Others", Command::CloseOtherEditors),
            item("Close to the Right", Command::CloseEditorsToRight),
            item("Close All", Command::CloseAllEditors),
            Entry::Separator,
            item("Keep Open", Command::KeepEditor),
        ];
        if file {
            entries.extend([
                Entry::Separator,
                item("Copy Path", Command::CopyPath),
                item("Reveal in Explorer View", Command::RevealInExplorer),
                item("View File History", Command::GitViewFileHistory),
            ]);
        }
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    /// An explorer entry's, as VS Code's (`dir`: a folder's, which has
    /// nothing to open nor a history).
    pub fn explorer(at: (u16, u16), dir: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let mut entries = vec![
            item("New File...", Command::ExplorerNewFile),
            item("New Folder...", Command::ExplorerNewFolder),
            Entry::Separator,
        ];
        if !dir {
            entries.extend([
                item("Open to the Side", Command::ExplorerOpenToSide),
                Entry::Separator,
            ]);
        }
        entries.extend([
            item("Cut", Command::ExplorerCut),
            item("Copy", Command::ExplorerCopy),
            item("Paste", Command::ExplorerPaste),
            Entry::Separator,
            item("Copy Path", Command::CopyPath),
            Entry::Separator,
            item("Rename...", Command::ExplorerRename),
            item("Delete", Command::ExplorerDelete),
        ]);
        if !dir {
            entries.extend([
                Entry::Separator,
                item("View File History", Command::GitViewFileHistory),
            ]);
        }
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    /// A problem's, in the Problems view.
    pub fn problem(at: (u16, u16)) -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Go to Problem", Command::ProblemsGoTo),
                item("Copy Message", Command::ProblemsCopyMessage),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// Source Control's `⋯`, as VS Code's view menu: pull, push, branches,
    /// stashes.
    pub fn source_control(at: (u16, u16)) -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Pull", Command::GitPull),
                item("Push", Command::GitPush),
                item("Fetch", Command::GitFetch),
                item("Sync", Command::GitSync),
                Entry::Separator,
                item("Checkout to...", Command::GitCheckout),
                item("Create Branch...", Command::GitCreateBranch),
                item("Publish Branch", Command::GitPublish),
                Entry::Separator,
                item("Stash", Command::GitStash),
                item("Pop Stash...", Command::GitStashPop),
                item("Apply Stash...", Command::GitStashApply),
                item("Drop Stash...", Command::GitStashDrop),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// A graph commit's, as VS Code's context menu on a commit.
    pub fn commit(at: (u16, u16)) -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Checkout (Detached)", Command::GitCheckoutDetached),
                item("Create Branch...", Command::GitCreateBranchFrom),
                Entry::Separator,
                item("Cherry Pick", Command::GitCherryPick),
                item("Revert", Command::GitRevertCommit),
                Entry::Separator,
                item("Copy Commit ID", Command::GitCopyCommitId),
                item("Copy Commit Message", Command::GitCopyCommitMessage),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// The command of the item at `index`; `None` on a separator.
    pub fn command(&self, index: usize) -> Option<Command> {
        match self.entries.get(index)? {
            Entry::Item { command, .. } => Some(*command),
            Entry::Action(_) | Entry::Tape(_) | Entry::Separator => None,
        }
    }

    /// The code action at `index`, if it is one.
    pub fn action(&self, index: usize) -> Option<usize> {
        match self.entries.get(index)? {
            Entry::Action(i) => Some(*i),
            _ => None,
        }
    }

    /// The selected code action.
    pub fn chosen_action(&self) -> Option<usize> {
        self.action(self.selected?)
    }

    /// The tape action at `index`, if it is one.
    pub fn tape_action(&self, index: usize) -> Option<TapeAction> {
        match self.entries.get(index)? {
            Entry::Tape(action) => Some(*action),
            _ => None,
        }
    }

    /// The selected tape action.
    pub fn chosen_tape_action(&self) -> Option<TapeAction> {
        self.tape_action(self.selected?)
    }

    /// Whether the entry at `index` can be picked.
    fn pickable(&self, index: usize) -> bool {
        self.command(index).is_some()
            || self.action(index).is_some()
            || self.tape_action(index).is_some()
    }

    /// The selected item's command.
    pub fn chosen(&self) -> Option<Command> {
        self.command(self.selected?)
    }

    /// Selects the item at `index`, if it is one.
    pub fn select(&mut self, index: usize) {
        if self.pickable(index) {
            self.selected = Some(index);
        }
    }

    /// The next item down (`forward`) or up, past separators, around the
    /// ends; from none, the first or the last.
    pub fn step(&mut self, forward: bool) {
        let len = self.entries.len();
        let mut at = match (self.selected, forward) {
            (Some(i), _) => i,
            (None, true) => len - 1,
            (None, false) => 0,
        };
        for _ in 0..len {
            at = if forward {
                (at + 1) % len
            } else {
                (at + len - 1) % len
            };
            if self.pickable(at) {
                self.selected = Some(at);
                return;
            }
        }
    }

    /// The first item (`first`) or the last.
    pub fn select_end(&mut self, first: bool) {
        self.selected = None;
        self.step(first);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_skip_separators_and_wrap() {
        let mut menu = Menu::manage();
        assert_eq!(menu.chosen(), None, "nothing selected at first");
        menu.step(true);
        assert_eq!(menu.chosen(), Some(Command::ShowAllCommands));
        menu.step(true);
        assert_eq!(menu.chosen(), Some(Command::OpenSettings), "past the line");
        menu.step(false);
        menu.step(false);
        assert_eq!(menu.chosen(), Some(Command::ShowAbout), "around");
        menu.select_end(true);
        assert_eq!(menu.selected, Some(0));
        menu.select(1);
        assert_eq!(menu.selected, Some(0), "a separator is not selected");
        menu = Menu::manage();
        menu.step(false);
        assert_eq!(menu.chosen(), Some(Command::ShowAbout), "up from none");
    }
}
