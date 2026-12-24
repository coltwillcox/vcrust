//! Popup menus: mouse or arrows and Enter, Esc closes.

use crate::commands::Command;

/// A menu line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// Label and command.
    Item {
        label: &'static str,
        command: Command,
    },
    /// An item that turns something on or off, checked while `on`.
    Toggle {
        label: &'static str,
        command: Command,
        on: bool,
    },
    /// A code action, by index into the app's list.
    Action(usize),
    /// An action on a welcome page tape.
    Tape(TapeAction),
    /// A line between groups of items.
    Separator,
}

/// Tape menu actions.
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
    /// Arrow selection; `None` until the keys or mouse pick one.
    pub selected: Option<usize>,
    /// Top left of a context menu; `None` above the gear.
    pub anchor: Option<(u16, u16)>,
}

/// What a tab's menu offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TabMenu {
    /// It shows a file: path, reveal and history items.
    pub file: bool,
    /// Split Right / Left: room for a group, groups side by side (or one).
    pub split_right: bool,
    /// Split Down / Up: room for a group, groups stacked (or one).
    pub split_down: bool,
    /// Move Editor into Previous / Next Group: there is one.
    pub previous_group: bool,
    pub next_group: bool,
    /// Move Editor into New Group: room for a group, and others tabs left.
    pub new_group: bool,
    /// Open Preview to the Side: a Markdown file (not its preview).
    pub markdown: bool,
}

impl Menu {
    /// The gear's Manage menu; the minimap and inline blame checked while on.
    pub fn manage(minimap: bool, blame: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let toggle = |label, command, on| Entry::Toggle { label, command, on };
        Self {
            entries: vec![
                item("Command Palette...", Command::ShowAllCommands),
                Entry::Separator,
                item("Settings", Command::OpenSettings),
                item("Keyboard Shortcuts", Command::KeyboardShortcuts),
                item("Snippets", Command::ConfigureSnippets),
                item("Themes", Command::SelectTheme),
                Entry::Separator,
                toggle("Minimap", Command::ToggleMinimap, minimap),
                toggle("Inline Blame", Command::ToggleBlame, blame),
                // Off whenever the gear shows.
                item("Zen Mode", Command::ToggleZenMode),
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

    /// A welcome page tape's menu.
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

    /// The editor context menu.
    pub fn editor(at: (u16, u16)) -> Self {
        let item = |label, command| Entry::Item { label, command };
        Self {
            entries: vec![
                item("Go to Definition", Command::GoToDefinition),
                item("Peek Definition", Command::PeekDefinition),
                item("Go to References", Command::FindReferences),
                item("Peek Call Hierarchy", Command::ShowCallHierarchy),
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

    /// A changed file's menu; `conflict` disables discard.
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

    /// A tab's menu: splits where they can go, then path, reveal and
    /// history items for a file.
    pub fn tab(at: (u16, u16), tab: TabMenu) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let mut entries = vec![
            item("Close", Command::CloseEditor),
            item("Close Others", Command::CloseOtherEditors),
            item("Close to the Right", Command::CloseEditorsToRight),
            item("Close Saved", Command::CloseSavedEditors),
            item("Close All", Command::CloseAllEditors),
            Entry::Separator,
        ];
        let splits = [
            (tab.split_right, item("Split Right", Command::SplitEditor)),
            (
                tab.split_right,
                item("Split Left", Command::SplitEditorLeft),
            ),
            (tab.split_down, item("Split Down", Command::SplitEditorDown)),
            (tab.split_down, item("Split Up", Command::SplitEditorUp)),
        ];
        let moves = [
            (
                tab.next_group,
                item("Move to Next Group", Command::MoveEditorToNextGroup),
            ),
            (
                tab.previous_group,
                item("Move to Previous Group", Command::MoveEditorToPreviousGroup),
            ),
            (
                tab.new_group,
                item("Move into New Group", Command::MoveEditorToNewGroup),
            ),
        ];
        let preview = [(
            tab.markdown,
            item("Open Preview to the Side", Command::MarkdownPreviewToSide),
        )];
        // Each section where it has items, after a separator.
        for section in [&splits[..], &moves[..], &preview[..]] {
            let shown: Vec<Entry> = section
                .iter()
                .filter(|(on, _)| *on)
                .map(|&(_, e)| e)
                .collect();
            if !shown.is_empty() {
                entries.extend(shown);
                entries.push(Entry::Separator);
            }
        }
        entries.push(item("Keep Open", Command::KeepEditor));
        if tab.file {
            entries.extend([
                Entry::Separator,
                item("Copy Path", Command::CopyPath),
                item("Copy Relative Path", Command::CopyRelativePath),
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

    /// An explorer entry's menu; `dir` drops open and history.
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
            item("Copy Relative Path", Command::CopyRelativePath),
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

    /// A problem's menu.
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

    /// A Bookmarks view row's menu; `file` for a file's row, whose items
    /// take its first bookmark or all of its.
    /// A watch expression's (or the Watch header's) menu, or a variable's.
    pub fn watch(at: (u16, u16), watch: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let entries = match watch {
            true => vec![
                item("Set Value", Command::SetValue),
                item("Copy Value", Command::CopyValue),
                item("Edit Expression", Command::EditWatchExpression),
                item("Remove Expression", Command::RemoveWatchExpression),
                Entry::Separator,
                item("Add Expression", Command::AddWatchExpression),
                item("Remove All Expressions", Command::RemoveAllWatchExpressions),
            ],
            false => vec![
                item("Set Value", Command::SetValue),
                item("Copy Value", Command::CopyValue),
                item("Add to Watch", Command::AddToWatch),
            ],
        };
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    /// The activity bar's `⋯`: the views it had no room for.
    pub fn views(hidden: &[crate::icons::Activity], at: (u16, u16)) -> Self {
        use crate::icons::Activity;
        let entries = hidden
            .iter()
            .map(|&activity| Entry::Item {
                label: activity.title(),
                command: match activity {
                    Activity::Explorer => Command::ShowExplorer,
                    Activity::Search => Command::FindInFiles,
                    Activity::SourceControl => Command::ShowSourceControl,
                    Activity::Outline => Command::ShowOutline,
                    Activity::Bookmarks => Command::ShowBookmarks,
                    Activity::Run => Command::ShowRunAndDebug,
                },
            })
            .collect();
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    pub fn bookmark(at: (u16, u16), file: bool) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let (go, remove) = match file {
            true => ("Go to First Bookmark", "Remove Bookmarks in File"),
            false => ("Go to Bookmark", "Remove Bookmark"),
        };
        Self {
            entries: vec![
                item(go, Command::BookmarksGoTo),
                item("Open to the Side", Command::BookmarksOpenToSide),
                Entry::Separator,
                item("Copy Location", Command::BookmarksCopyLocation),
                Entry::Separator,
                item(remove, Command::BookmarksRemove),
                item("Clear Bookmarks from All Files", Command::ClearAllBookmarks),
            ],
            selected: None,
            anchor: Some(at),
        }
    }

    /// The menu of a line's breakpoint cell: adds one, or edits `current`.
    pub fn breakpoint(at: (u16, u16), current: Option<&crate::editor::Breakpoint>) -> Self {
        let item = |label, command| Entry::Item { label, command };
        let entries = match current {
            None => vec![
                item("Add Breakpoint", Command::ToggleBreakpoint),
                item(
                    "Add Conditional Breakpoint...",
                    Command::AddConditionalBreakpoint,
                ),
                item("Add Logpoint...", Command::AddLogpoint),
            ],
            Some(b) => {
                let (remove, edit) = match b.is_logpoint() {
                    true => ("Remove Logpoint", "Edit Log Message..."),
                    false => ("Remove Breakpoint", "Edit Log Message (Make Logpoint)..."),
                };
                let enable = match b.enabled {
                    true => "Disable Breakpoint",
                    false => "Enable Breakpoint",
                };
                vec![
                    item(remove, Command::ToggleBreakpoint),
                    item(enable, Command::ToggleBreakpointEnabled),
                    Entry::Separator,
                    item("Edit Condition...", Command::EditBreakpoint),
                    item("Edit Hit Count...", Command::EditBreakpointHitCount),
                    item(edit, Command::EditLogpoint),
                ]
            }
        };
        Self {
            entries,
            selected: None,
            anchor: Some(at),
        }
    }

    /// Source Control `⋯` menu.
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

    /// A graph commit's menu.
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

    /// Command at `index`; `None` for separators.
    pub fn command(&self, index: usize) -> Option<Command> {
        match self.entries.get(index)? {
            Entry::Item { command, .. } | Entry::Toggle { command, .. } => Some(*command),
            Entry::Action(_) | Entry::Tape(_) | Entry::Separator => None,
        }
    }

    /// Code action at `index`, if any.
    pub fn action(&self, index: usize) -> Option<usize> {
        match self.entries.get(index)? {
            Entry::Action(i) => Some(*i),
            _ => None,
        }
    }

    /// Selected code action.
    pub fn chosen_action(&self) -> Option<usize> {
        self.action(self.selected?)
    }

    /// Tape action at `index`, if any.
    pub fn tape_action(&self, index: usize) -> Option<TapeAction> {
        match self.entries.get(index)? {
            Entry::Tape(action) => Some(*action),
            _ => None,
        }
    }

    /// Selected tape action.
    pub fn chosen_tape_action(&self) -> Option<TapeAction> {
        self.tape_action(self.selected?)
    }

    /// Whether `index` is selectable.
    fn pickable(&self, index: usize) -> bool {
        self.command(index).is_some()
            || self.action(index).is_some()
            || self.tape_action(index).is_some()
    }

    /// Selected command.
    pub fn chosen(&self) -> Option<Command> {
        self.command(self.selected?)
    }

    /// Selects `index` if selectable.
    pub fn select(&mut self, index: usize) {
        if self.pickable(index) {
            self.selected = Some(index);
        }
    }

    /// Moves down or up, skipping separators, wrapping; from none, first or
    /// last.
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

    /// Selects the first or last item.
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
        let mut menu = Menu::manage(true, false);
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
        menu = Menu::manage(true, false);
        menu.step(false);
        assert_eq!(menu.chosen(), Some(Command::ShowAbout), "up from none");
    }
}
