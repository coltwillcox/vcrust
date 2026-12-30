//! Every action by name and key, for the command palette and the keyboard
//! shortcuts list.

use std::{
    collections::HashMap,
    sync::{LazyLock, RwLock},
};

/// Keys from keybindings.json, for the shortcuts list.
static USER_KEYS: LazyLock<RwLock<HashMap<Command, String>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

pub fn set_user_keys(keys: HashMap<Command, String>) {
    if let Ok(mut user) = USER_KEYS.write() {
        *user = keys;
    }
}

/// Declares every command, in shortcuts-list order: its palette title, its
/// default key as KEYS.md writes it (empty if none) and VS Code's command id.
macro_rules! commands {
    ($($name:ident => $title:literal, $key:literal, $id:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Command {
            $($name,)*
        }

        impl Command {
            /// In shortcuts-list order.
            pub const ALL: [Self; [$(stringify!($name)),*].len()] = [$(Self::$name),*];

            pub fn title(self) -> &'static str {
                match self {
                    $(Self::$name => $title,)*
                }
            }

            /// The default key as KEYS.md writes it; empty if none.
            pub fn key(self) -> &'static str {
                match self {
                    $(Self::$name => $key,)*
                }
            }

            /// VS Code's command id.
            pub fn id(self) -> &'static str {
                match self {
                    $(Self::$name => $id,)*
                }
            }
        }
    };
}

commands! {
    ShowAllCommands => "Show All Commands", "Ctrl+Shift+P", "workbench.action.showCommands";
    KeyboardShortcuts => "Preferences: Open Keyboard Shortcuts", "Ctrl+K Ctrl+S", "workbench.action.openGlobalKeybindings";
    OpenSettings => "Preferences: Open Settings", "Ctrl+,", "workbench.action.openSettings";
    SelectTheme => "Preferences: Color Theme", "Ctrl+K Ctrl+T", "workbench.action.selectTheme";
    ShowAbout => "Help: About", "", "workbench.action.showAboutDialog";
    OpenSettingsJson => "Preferences: Open User Settings (JSON)", "", "workbench.action.openSettingsJson";
    OpenWorkspaceSettings => "Preferences: Open Workspace Settings", "", "workbench.action.openWorkspaceSettings";
    OpenWorkspaceSettingsJson => "Preferences: Open Workspace Settings (JSON)", "", "workbench.action.openWorkspaceSettingsFile";
    ResetSettings => "Preferences: Reset Modified Settings", "", "vcrust.resetModifiedSettings";
    OpenKeybindings => "Preferences: Open Keyboard Shortcuts (JSON)", "", "workbench.action.openGlobalKeybindingsFile";
    ToggleMinimap => "View: Toggle Minimap", "Ctrl+K Ctrl+M", "editor.action.toggleMinimap";
    ToggleColumnHighlight => "View: Toggle Column Highlight", "", "vcrust.toggleColumnHighlight";
    ToggleZenMode => "View: Toggle Zen Mode", "Ctrl+K Z", "workbench.action.toggleZenMode";
    ToggleWordWrap => "View: Toggle Word Wrap", "Alt+Z", "editor.action.toggleWordWrap";
    ToggleBlame => "Git: Toggle Blame Editor Decoration", "Ctrl+K Ctrl+B", "git.blame.toggleEditorDecoration";
    KeepEditor => "View: Keep Editor", "Ctrl+K Enter", "workbench.action.keepEditor";
    ToggleTerminal => "View: Toggle Terminal", "Ctrl+`", "workbench.action.terminal.toggleTerminal";
    NewTerminal => "Terminal: Create New Terminal", "Ctrl+Shift+`", "workbench.action.terminal.new";
    KillTerminal => "Terminal: Kill the Active Terminal Instance", "", "workbench.action.terminal.kill";
    OpenChanges => "Git: Open Changes", "Ctrl+K Ctrl+D", "git.openChange";
    OpenFileOfDiff => "Git: Open File", "", "git.openFile";
    ToggleInlineDiff => "Toggle Inline View", "", "toggle.diff.renderSideBySide";
    MarkdownPreview => "Markdown: Open Preview", "Ctrl+Alt+V", "markdown.showPreview";
    MarkdownPreviewToSide => "Markdown: Open Preview to the Side", "Ctrl+K V", "markdown.showPreviewToSide";
    NextChange => "Go to Next Change", "Alt+F5", "workbench.action.editor.nextChange";
    PreviousChange => "Go to Previous Change", "Shift+Alt+F5", "workbench.action.editor.previousChange";
    GitCommit => "Git: Commit", "Ctrl+K Ctrl+Enter", "git.commit";
    GitStage => "Git: Stage Changes", "", "git.stage";
    GitUnstage => "Git: Unstage Changes", "", "git.unstage";
    GitDiscard => "Git: Discard Changes", "", "git.clean";
    GitStageAll => "Git: Stage All Changes", "", "git.stageAll";
    GitUnstageAll => "Git: Unstage All Changes", "", "git.unstageAll";
    GitDiscardAll => "Git: Discard All Changes", "", "git.cleanAll";
    GitStageRanges => "Git: Stage Selected Ranges", "Ctrl+K Ctrl+Alt+S", "git.stageSelectedRanges";
    GitUnstageRanges => "Git: Unstage Selected Ranges", "Ctrl+K Ctrl+N", "git.unstageSelectedRanges";
    GitRevertRanges => "Git: Revert Selected Ranges", "Ctrl+K Ctrl+R", "git.revertSelectedRanges";
    GitCheckout => "Git: Checkout to...", "", "git.checkout";
    GitCreateBranch => "Git: Create Branch...", "", "git.branch";
    GitPush => "Git: Push", "Ctrl+K Ctrl+Shift+Up", "git.push";
    GitPull => "Git: Pull", "Ctrl+K Ctrl+Shift+Down", "git.pull";
    GitFetch => "Git: Fetch", "", "git.fetch";
    GitRefresh => "Git: Refresh", "", "git.refresh";
    GitSync => "Git: Sync", "", "git.sync";
    GitPublish => "Git: Publish Branch", "", "git.publish";
    FocusGraph => "Source Control: Focus on Graph View", "", "workbench.scm.history.focus";
    GitCopyCommitId => "Git: Copy Commit ID", "", "git.copyCommitId";
    GitCopyCommitMessage => "Git: Copy Commit Message", "", "git.copyCommitMessage";
    GitViewFileHistory => "Git: View File History", "Ctrl+K Ctrl+H", "git.viewFileHistory";
    GitCheckoutDetached => "Git: Checkout Commit (Detached)", "", "git.graph.checkoutDetached";
    GitCreateBranchFrom => "Git: Create Branch from Commit...", "", "git.graph.branch";
    GitCherryPick => "Git: Cherry Pick Commit", "", "git.graph.cherryPick";
    GitRevertCommit => "Git: Revert Commit", "", "git.graph.revert";
    GitStash => "Git: Stash", "Ctrl+K Ctrl+Z", "git.stash";
    GitStashPop => "Git: Pop Stash...", "Ctrl+K Ctrl+Shift+Z", "git.stashPop";
    GitStashApply => "Git: Apply Stash...", "", "git.stashApply";
    GitStashDrop => "Git: Drop Stash...", "", "git.stashDrop";
    MergeAcceptCurrent => "Merge Conflict: Accept Current", "Ctrl+K C", "merge-conflict.accept.current";
    MergeAcceptIncoming => "Merge Conflict: Accept Incoming", "Ctrl+K I", "merge-conflict.accept.incoming";
    MergeAcceptBoth => "Merge Conflict: Accept Both", "Ctrl+K B", "merge-conflict.accept.both";
    MergeAcceptAllCurrent => "Merge Conflict: Accept All Current", "", "merge-conflict.accept.all-current";
    MergeAcceptAllIncoming => "Merge Conflict: Accept All Incoming", "", "merge-conflict.accept.all-incoming";
    MergeAcceptAllBoth => "Merge Conflict: Accept All Both", "", "merge-conflict.accept.all-both";
    MergeNext => "Merge Conflict: Next Conflict", "Alt+F8", "merge-conflict.next";
    MergePrevious => "Merge Conflict: Previous Conflict", "Shift+Alt+F8", "merge-conflict.previous";
    MergeCompare => "Merge Conflict: Compare Current Conflict", "Ctrl+K Ctrl+C", "merge-conflict.compare";
    GoToDefinition => "Go to Definition", "F12", "editor.action.revealDefinition";
    PeekDefinition => "Peek Definition", "Alt+F12", "editor.action.peekDefinition";
    FindReferences => "Go to References", "Shift+F12", "editor.action.goToReferences";
    ShowCallHierarchy => "Calls: Show Call Hierarchy", "Shift+Alt+H", "references-view.showCallHierarchy";
    RenameSymbol => "Rename Symbol", "F2", "editor.action.rename";
    QuickFix => "Quick Fix...", "Ctrl+.", "editor.action.quickFix";
    FormatDocument => "Format Document", "Shift+Alt+F", "editor.action.formatDocument";
    TriggerSuggest => "Trigger Suggest", "Ctrl+Space", "editor.action.triggerSuggest";
    TriggerParameterHints => "Trigger Parameter Hints", "Ctrl+Shift+Space", "editor.action.triggerParameterHints";
    ShowHover => "Show or Focus Hover", "Ctrl+K Ctrl+I", "editor.action.showHover";
    NextProblem => "Go to Next Problem (Error, Warning, Info)", "F8", "editor.action.marker.next";
    PreviousProblem => "Go to Previous Problem (Error, Warning, Info)", "Shift+F8", "editor.action.marker.prev";
    ToggleProblems => "View: Toggle Problems", "Ctrl+Shift+M", "workbench.actions.view.problems";
    ProblemsGoTo => "Problems: Go to Problem", "Enter", "problems.action.open";
    ProblemsCopyMessage => "Problems: Copy Message", "Ctrl+C", "problems.action.copyMessage";
    QuickOpen => "Go to File...", "Ctrl+P", "workbench.action.quickOpen";
    GoToLine => "Go to Line/Column...", "Ctrl+G", "workbench.action.gotoLine";
    GoBack => "Go Back", "Alt+Left", "workbench.action.navigateBack";
    GoForward => "Go Forward", "Alt+Right", "workbench.action.navigateForward";
    NewFile => "File: New Untitled Text File", "Ctrl+N", "workbench.action.files.newUntitledFile";
    Save => "File: Save", "Ctrl+S", "workbench.action.files.save";
    SaveAs => "File: Save As...", "Ctrl+Shift+S", "workbench.action.files.saveAs";
    SaveAll => "File: Save All Files", "Ctrl+K S", "workbench.action.files.saveAll";
    CloseEditor => "View: Close Editor", "Ctrl+W", "workbench.action.closeActiveEditor";
    CloseOtherEditors => "View: Close Other Editors in Group", "", "workbench.action.closeOtherEditors";
    CloseEditorsToRight => "View: Close Editors to the Right in Group", "", "workbench.action.closeEditorsToTheRight";
    CloseAllEditors => "View: Close All Editors in Group", "Ctrl+K W", "workbench.action.closeEditorsInGroup";
    CloseSavedEditors => "View: Close Saved Editors in Group", "Ctrl+K U", "workbench.action.closeUnmodifiedEditors";
    CopyPath => "File: Copy Path of Active File", "Ctrl+K P", "copyFilePath";
    CopyRelativePath => "File: Copy Relative Path of Active File", "Ctrl+K Shift+P", "copyRelativeFilePath";
    ReopenClosedEditor => "View: Reopen Closed Editor", "Ctrl+Shift+T", "workbench.action.reopenClosedEditor";
    RevealInExplorer => "File: Reveal Active File in Explorer View", "", "workbench.files.action.showActiveFileInExplorer";
    Quit => "File: Exit", "Ctrl+Q", "workbench.action.quit";
    OpenFile => "File: Open File...", "Ctrl+O", "workbench.action.files.openFile";
    OpenFolder => "File: Open Folder...", "Ctrl+K Ctrl+O", "workbench.action.files.openFolder";
    OpenRecent => "File: Open Recent...", "Ctrl+R", "workbench.action.openRecent";
    NextEditor => "View: Open Next Editor", "Ctrl+PgDn", "workbench.action.nextEditor";
    PreviousEditor => "View: Open Previous Editor", "Ctrl+PgUp", "workbench.action.previousEditor";
    ToggleSidebar => "View: Toggle Primary Side Bar Visibility", "Ctrl+B", "workbench.action.toggleSidebarVisibility";
    ShowExplorer => "View: Show Explorer", "Ctrl+Shift+E", "workbench.view.explorer";
    ExplorerNewFile => "Explorer: New File...", "", "explorer.newFile";
    ExplorerNewFolder => "Explorer: New Folder...", "", "explorer.newFolder";
    ExplorerRename => "Explorer: Rename...", "F2", "renameFile";
    ExplorerDelete => "Explorer: Delete", "Delete", "deleteFile";
    ExplorerCollapse => "Explorer: Collapse Folders in Explorer", "", "workbench.files.action.collapseExplorerFolders";
    ExplorerCut => "Explorer: Cut", "Ctrl+X", "filesExplorer.cut";
    ExplorerCopy => "Explorer: Copy", "Ctrl+C", "filesExplorer.copy";
    ExplorerPaste => "Explorer: Paste", "Ctrl+V", "filesExplorer.paste";
    ExplorerOpenToSide => "Explorer: Open to the Side", "Ctrl+Enter", "explorer.openToSide";
    ShowSourceControl => "View: Show Source Control", "Ctrl+Shift+G", "workbench.view.scm";
    ShowOutline => "View: Show Outline", "", "outline.focus";
    ShowBookmarks => "View: Show Bookmarks", "", "bookmarksExplorer.focus";
    ShowRunAndDebug => "View: Show Run and Debug", "Ctrl+Shift+D", "workbench.view.debug";
    AddWatchExpression => "Debug: Add Watch Expression", "", "workbench.debug.viewlet.action.addWatchExpression";
    AddToWatch => "Debug: Add to Watch", "", "editor.debug.action.selectionToWatch";
    EditWatchExpression => "Debug: Edit Watch Expression", "", "debug.renameWatchExpression";
    RemoveWatchExpression => "Debug: Remove Expression", "", "debug.removeWatchExpression";
    RemoveAllWatchExpressions => "Debug: Remove All Expressions", "", "workbench.debug.viewlet.action.removeAllWatchExpressions";
    CopyValue => "Debug: Copy Value", "", "workbench.debug.viewlet.action.copyValue";
    SetValue => "Debug: Set Value", "", "debug.setVariable";
    OutlineFollowCursor => "Outline: Follow Cursor", "", "outline.followCursor";
    OutlineSortByPosition => "Outline: Sort By: Position", "", "outline.sortByPosition";
    OutlineSortByName => "Outline: Sort By: Name", "", "outline.sortByName";
    OutlineSortByCategory => "Outline: Sort By: Category", "", "outline.sortByKind";
    GoToSymbol => "Go to Symbol in Editor...", "Ctrl+Shift+O", "workbench.action.gotoSymbol";
    GoToWorkspaceSymbol => "Go to Symbol in Workspace...", "Ctrl+Alt+T", "workbench.action.showAllSymbols";
    ShowCodeLensCommands => "Show CodeLens Commands for Current Line", "", "codelens.showLensesInCurrentLine";
    Fold => "Fold", "Ctrl+Shift+[", "editor.fold";
    Unfold => "Unfold", "Ctrl+Shift+]", "editor.unfold";
    ToggleFold => "Toggle Fold", "Ctrl+K Ctrl+L", "editor.toggleFold";
    FoldAll => "Fold All", "Ctrl+K Ctrl+0", "editor.foldAll";
    UnfoldAll => "Unfold All", "Ctrl+K Ctrl+J", "editor.unfoldAll";
    InsertSnippet => "Snippets: Insert Snippet", "", "editor.action.insertSnippet";
    ConfigureSnippets => "Snippets: Configure Snippets", "", "workbench.action.openSnippets";
    FindInFiles => "Search: Find in Files", "Ctrl+Shift+F", "workbench.action.findInFiles";
    ReplaceInFiles => "Search: Replace in Files", "Ctrl+Shift+H", "workbench.action.replaceInFiles";
    SearchReplace => "Search: Replace", "Ctrl+Enter", "search.action.replace";
    SearchReplaceAll => "Search: Replace All", "Ctrl+Alt+Enter", "search.action.replaceAll";
    SearchRefresh => "Search: Refresh", "", "search.action.refreshSearchResults";
    SearchClear => "Search: Clear Search Results", "", "search.action.clearSearchResults";
    SearchCollapseAll => "Search: Collapse All", "", "search.action.collapseSearchResults";
    FocusEditor => "View: Focus First Editor Group", "Ctrl+1", "workbench.action.focusFirstEditorGroup";
    FocusSecondGroup => "View: Focus Second Editor Group", "Ctrl+2", "workbench.action.focusSecondEditorGroup";
    FocusThirdGroup => "View: Focus Third Editor Group", "Ctrl+3", "workbench.action.focusThirdEditorGroup";
    SplitEditor => "View: Split Editor", "Ctrl+\\", "workbench.action.splitEditor";
    SplitEditorDown => "View: Split Editor Down", "Ctrl+K Ctrl+\\", "workbench.action.splitEditorDown";
    SplitEditorLeft => "View: Split Editor Left", "", "workbench.action.splitEditorLeft";
    SplitEditorUp => "View: Split Editor Up", "", "workbench.action.splitEditorUp";
    ToggleMaximizeEditorGroup => "View: Toggle Maximize Editor Group", "Ctrl+K Shift+M", "workbench.action.toggleMaximizeEditorGroup";
    MoveEditorToNextGroup => "View: Move Editor into Next Group", "Ctrl+Alt+Right", "workbench.action.moveEditorToNextGroup";
    MoveEditorToPreviousGroup => "View: Move Editor into Previous Group", "Ctrl+Alt+Left", "workbench.action.moveEditorToPreviousGroup";
    MoveEditorToNewGroup => "View: Move Editor into New Group", "", "workbench.action.moveEditorToNewGroup";
    ToggleMaximizedPanel => "View: Toggle Maximized Panel", "", "workbench.action.toggleMaximizedPanel";
    ShowNotifications => "Notifications: Show Notifications", "", "notifications.showList";
    ClearNotifications => "Notifications: Clear All Notifications", "", "notifications.clearAll";
    Undo => "Undo", "Ctrl+Z", "undo";
    Redo => "Redo", "Ctrl+Y", "redo";
    Cut => "Cut", "Ctrl+X", "editor.action.clipboardCutAction";
    Copy => "Copy", "Ctrl+C", "editor.action.clipboardCopyAction";
    Paste => "Paste", "Ctrl+V", "editor.action.clipboardPasteAction";
    SelectAll => "Select All", "Ctrl+A", "editor.action.selectAll";
    Find => "Find", "Ctrl+F", "actions.find";
    Replace => "Replace", "Ctrl+H", "editor.action.startFindReplaceAction";
    FindNext => "Find Next", "F3", "editor.action.nextMatchFindAction";
    FindPrevious => "Find Previous", "Shift+F3", "editor.action.previousMatchFindAction";
    ToggleComment => "Toggle Line Comment", "Ctrl+/", "editor.action.commentLine";
    GoToBracket => "Go to Bracket", "Ctrl+Shift+\\", "editor.action.jumpToBracket";
    ExpandSelection => "Expand Selection", "Shift+Alt+Right", "editor.action.smartSelect.expand";
    ShrinkSelection => "Shrink Selection", "Shift+Alt+Left", "editor.action.smartSelect.shrink";
    AddSelectionToNextFindMatch => "Add Selection to Next Find Match", "Ctrl+D", "editor.action.addSelectionToNextFindMatch";
    SelectHighlights => "Select All Occurrences of Find Match", "Ctrl+Shift+L", "editor.action.selectHighlights";
    ToggleBookmark => "Bookmarks: Toggle", "Ctrl+Alt+B", "bookmarks.toggle";
    NextBookmark => "Bookmarks: Jump to Next", "Ctrl+Alt+L", "bookmarks.jumpToNext";
    PreviousBookmark => "Bookmarks: Jump to Previous", "Ctrl+Alt+J", "bookmarks.jumpToPrevious";
    ListBookmarks => "Bookmarks: List from All Files", "", "bookmarks.listFromAllFiles";
    ClearBookmarks => "Bookmarks: Clear", "", "bookmarks.clear";
    BookmarksGoTo => "Bookmarks: Go to Bookmark", "Enter", "bookmarksExplorer.goTo";
    BookmarksOpenToSide => "Bookmarks: Open to the Side", "Ctrl+Enter", "bookmarksExplorer.openToSide";
    BookmarksCopyLocation => "Bookmarks: Copy Location", "Ctrl+C", "bookmarksExplorer.copyLocation";
    BookmarksRemove => "Bookmarks: Remove", "Delete", "bookmarksExplorer.remove";
    ClearAllBookmarks => "Bookmarks: Clear from All Files", "", "bookmarks.clearFromAllFiles";
    ToggleBreakpoint => "Debug: Toggle Breakpoint", "F9", "editor.debug.action.toggleBreakpoint";
    AddConditionalBreakpoint => "Debug: Add Conditional Breakpoint...", "", "editor.debug.action.conditionalBreakpoint";
    AddLogpoint => "Debug: Add Logpoint...", "", "editor.debug.action.addLogPoint";
    EditBreakpoint => "Debug: Edit Breakpoint Condition...", "", "editor.debug.action.editBreakpoint";
    EditBreakpointHitCount => "Debug: Edit Breakpoint Hit Count...", "", "vcrust.debug.editBreakpointHitCount";
    EditLogpoint => "Debug: Edit Log Message...", "", "vcrust.debug.editLogMessage";
    ToggleBreakpointEnabled => "Debug: Enable or Disable Breakpoint", "", "vcrust.debug.toggleBreakpointEnabled";
    EnableAllBreakpoints => "Debug: Enable All Breakpoints", "", "workbench.debug.viewlet.action.enableAllBreakpoints";
    DisableAllBreakpoints => "Debug: Disable All Breakpoints", "", "workbench.debug.viewlet.action.disableAllBreakpoints";
    RemoveAllBreakpoints => "Debug: Remove All Breakpoints", "", "workbench.debug.viewlet.action.removeAllBreakpoints";
    CheckDebugAdapter => "Debug: Check Debug Adapter", "", "vcrust.debug.checkAdapter";
    StartDebugging => "Debug: Start Debugging", "F5", "workbench.action.debug.start";
    ContinueDebugging => "Debug: Continue", "F5", "workbench.action.debug.continue";
    SelectAndStartDebugging => "Debug: Select and Start Debugging", "", "workbench.action.debug.selectandstart";
    StopDebugging => "Debug: Stop", "Shift+F5", "workbench.action.debug.stop";
    RestartDebugging => "Debug: Restart", "Ctrl+Shift+F5", "workbench.action.debug.restart";
    PauseDebugging => "Debug: Pause", "F6", "workbench.action.debug.pause";
    StepOver => "Debug: Step Over", "F10", "workbench.action.debug.stepOver";
    StepInto => "Debug: Step Into", "F11", "workbench.action.debug.stepInto";
    StepOut => "Debug: Step Out", "Shift+F11", "workbench.action.debug.stepOut";
    ToggleDebugConsole => "View: Toggle Debug Console", "", "workbench.debug.action.toggleRepl";
    InsertCursorAbove => "Add Cursor Above", "Ctrl+Alt+Up", "editor.action.insertCursorAbove";
    ColumnSelectUp => "Column Select Up", "Ctrl+Shift+Alt+Up", "cursorColumnSelectUp";
    ColumnSelectDown => "Column Select Down", "Ctrl+Shift+Alt+Down", "cursorColumnSelectDown";
    ColumnSelectLeft => "Column Select Left", "Ctrl+Shift+Alt+Left", "cursorColumnSelectLeft";
    ColumnSelectRight => "Column Select Right", "Ctrl+Shift+Alt+Right", "cursorColumnSelectRight";
    ColumnSelectPageUp => "Column Select Page Up", "Ctrl+Shift+Alt+PageUp", "cursorColumnSelectPageUp";
    ColumnSelectPageDown => "Column Select Page Down", "Ctrl+Shift+Alt+PageDown", "cursorColumnSelectPageDown";
    InsertCursorBelow => "Add Cursor Below", "Ctrl+Alt+Down", "editor.action.insertCursorBelow";
    DeleteLine => "Delete Line", "Ctrl+Shift+K", "editor.action.deleteLines";
    MoveLineUp => "Move Line Up", "Alt+Up", "editor.action.moveLinesUpAction";
    MoveLineDown => "Move Line Down", "Alt+Down", "editor.action.moveLinesDownAction";
    CopyLineUp => "Copy Line Up", "Shift+Alt+Up", "editor.action.copyLinesUpAction";
    CopyLineDown => "Copy Line Down", "Shift+Alt+Down", "editor.action.copyLinesDownAction";
    InsertLineBelow => "Insert Line Below", "Ctrl+Enter", "editor.action.insertLineAfter";
    InsertLineAbove => "Insert Line Above", "Ctrl+Shift+Enter", "editor.action.insertLineBefore";
    IndentLine => "Indent Line", "Tab", "editor.action.indentLines";
    OutdentLine => "Outdent Line", "Shift+Tab", "editor.action.outdentLines";
    ChangeLineEnding => "Change End of Line Sequence", "", "workbench.action.editor.changeEOL";
    ChangeEncoding => "Change File Encoding", "", "workbench.action.editor.changeEncoding";
    ChangeLanguageMode => "Change Language Mode", "Ctrl+K M", "workbench.action.editor.changeLanguageMode";
    IndentUsingSpaces => "Indent Using Spaces", "", "editor.action.indentUsingSpaces";
    IndentUsingTabs => "Indent Using Tabs", "", "editor.action.indentUsingTabs";
    ChangeTabSize => "Change Tab Display Size", "", "editor.action.changeTabDisplaySize";
    ConvertIndentationToSpaces => "Convert Indentation to Spaces", "", "editor.action.indentationToSpaces";
    ConvertIndentationToTabs => "Convert Indentation to Tabs", "", "editor.action.indentationToTabs";
}

impl Command {
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|command| command.id() == id)
    }

    /// The user's key, else the default.
    pub fn key_label(self) -> String {
        USER_KEYS
            .read()
            .ok()
            .and_then(|keys| keys.get(&self).cloned())
            .unwrap_or_else(|| self.key().to_string())
    }

    /// Whether it edits text (refused on read-only large files).
    pub fn changes_text(self) -> bool {
        self.edits()
            && !matches!(
                self,
                Self::Copy
                    | Self::SelectAll
                    | Self::Find
                    | Self::Replace
                    | Self::FindNext
                    | Self::FindPrevious
                    | Self::GoToBracket
                    | Self::ExpandSelection
                    | Self::ShrinkSelection
                    | Self::AddSelectionToNextFindMatch
                    | Self::SelectHighlights
                    | Self::InsertCursorAbove
                    | Self::InsertCursorBelow
                    | Self::ColumnSelectUp
                    | Self::ColumnSelectDown
                    | Self::ColumnSelectLeft
                    | Self::ColumnSelectRight
                    | Self::ColumnSelectPageUp
                    | Self::ColumnSelectPageDown
                    | Self::ChangeEncoding
                    | Self::ChangeLanguageMode
                    | Self::IndentUsingSpaces
                    | Self::IndentUsingTabs
                    | Self::NextChange
                    | Self::PreviousChange
                    | Self::GitStageRanges
                    | Self::GitUnstageRanges
                    | Self::GoToDefinition
                    | Self::PeekDefinition
                    | Self::FindReferences
                    | Self::ShowCallHierarchy
                    | Self::TriggerParameterHints
                    | Self::ShowHover
                    | Self::NextProblem
                    | Self::PreviousProblem
                    | Self::ToggleBreakpoint
                    | Self::AddConditionalBreakpoint
                    | Self::AddLogpoint
                    | Self::EditBreakpoint
                    | Self::EditBreakpointHitCount
                    | Self::EditLogpoint
                    | Self::ToggleBreakpointEnabled
                    | Self::Fold
                    | Self::Unfold
                    | Self::ToggleFold
                    | Self::FoldAll
                    | Self::UnfoldAll
            )
    }

    /// Whether it needs an open file and focuses the editor.
    pub fn edits(self) -> bool {
        matches!(
            self,
            Self::Undo
                | Self::Redo
                | Self::Cut
                | Self::Copy
                | Self::Paste
                | Self::SelectAll
                | Self::Find
                | Self::Replace
                | Self::FindNext
                | Self::FindPrevious
                | Self::ToggleComment
                | Self::GoToBracket
                | Self::ExpandSelection
                | Self::ShrinkSelection
                | Self::AddSelectionToNextFindMatch
                | Self::SelectHighlights
                | Self::InsertCursorAbove
                | Self::InsertCursorBelow
                | Self::ColumnSelectUp
                | Self::ColumnSelectDown
                | Self::ColumnSelectLeft
                | Self::ColumnSelectRight
                | Self::ColumnSelectPageUp
                | Self::ColumnSelectPageDown
                | Self::DeleteLine
                | Self::MoveLineUp
                | Self::MoveLineDown
                | Self::CopyLineUp
                | Self::CopyLineDown
                | Self::InsertLineBelow
                | Self::InsertLineAbove
                | Self::IndentLine
                | Self::OutdentLine
                | Self::ChangeLineEnding
                | Self::ChangeEncoding
                | Self::ChangeLanguageMode
                | Self::IndentUsingSpaces
                | Self::IndentUsingTabs
                | Self::ConvertIndentationToSpaces
                | Self::ConvertIndentationToTabs
                | Self::NextChange
                | Self::PreviousChange
                | Self::GitStageRanges
                | Self::GitUnstageRanges
                | Self::GitRevertRanges
                | Self::GoToDefinition
                | Self::PeekDefinition
                | Self::FindReferences
                | Self::ShowCallHierarchy
                | Self::RenameSymbol
                | Self::QuickFix
                | Self::FormatDocument
                | Self::TriggerSuggest
                | Self::TriggerParameterHints
                | Self::ShowHover
                | Self::NextProblem
                | Self::PreviousProblem
                | Self::ToggleBreakpoint
                | Self::AddConditionalBreakpoint
                | Self::AddLogpoint
                | Self::EditBreakpoint
                | Self::EditBreakpointHitCount
                | Self::EditLogpoint
                | Self::ToggleBreakpointEnabled
                | Self::Fold
                | Self::Unfold
                | Self::ToggleFold
                | Self::FoldAll
                | Self::UnfoldAll
                | Self::InsertSnippet
                | Self::MergeAcceptCurrent
                | Self::MergeAcceptIncoming
                | Self::MergeAcceptBoth
                | Self::MergeAcceptAllCurrent
                | Self::MergeAcceptAllIncoming
                | Self::MergeAcceptAllBoth
        )
    }
}

/// Char indexes of each `query` word in `text`, case-insensitive; `None` if any
/// is missing.
pub fn match_words(query: &str, text: &str) -> Option<Vec<usize>> {
    let lower: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let mut hits = Vec::new();
    for word in query.split_whitespace() {
        let word: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
        let at = lower
            .windows(word.len())
            .position(|w| w == word.as_slice())?;
        hits.extend(at..at + word.len());
    }
    hits.sort_unstable();
    hits.dedup();
    Some(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_listed_once() {
        for command in Command::ALL {
            assert_eq!(Command::ALL.iter().filter(|&&c| c == command).count(), 1);
            assert!(!command.title().is_empty());
        }
    }

    /// doc/COMMANDS.md: every command's title, ID and default key.
    fn commands_doc() -> String {
        let cell = |text: &str| match text {
            "" => String::new(),
            text if text.contains('`') => format!("`` {} ``", text.replace('|', "\\|")),
            text => format!("`{}`", text.replace('|', "\\|")),
        };
        let mut doc = String::from(
            "# 📼 VCRust - Commands\n\n\
             Every command, by its palette title, with the ID to use in\n\
             `keybindings.json` and its default key. In VCRust, `Ctrl+K Ctrl+S` lists\n\
             the same, and `Ctrl+C` there copies the selected command's ID.\n\n\
             ```jsonc\n\
             [\n    { \"key\": \"ctrl+alt+d\", \"command\": \"editor.action.copyLinesDownAction\" }\n]\n\
             ```\n\n\
             *Generated by `UPDATE_DOCS=1 cargo test commands_doc`; do not edit.*\n\n\
             | Command | ID | Key |\n|---|---|---|\n",
        );
        for command in Command::ALL {
            doc.push_str(&format!(
                "| {} | {} | {} |\n",
                command.title().replace('|', "\\|"),
                cell(command.id()),
                cell(command.key())
            ));
        }
        doc
    }

    #[test]
    fn commands_doc_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("doc/COMMANDS.md");
        let doc = commands_doc();
        if std::env::var_os("UPDATE_DOCS").is_some() {
            std::fs::write(&path, &doc).unwrap();
        }
        // A Windows checkout may have turned the newlines into CRLF.
        let current = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        assert!(
            current == doc,
            "doc/COMMANDS.md is out of date: run `UPDATE_DOCS=1 cargo test commands_doc`"
        );
    }

    #[test]
    fn every_command_has_its_own_vs_code_id() {
        for command in Command::ALL {
            assert_eq!(Command::from_id(command.id()), Some(command));
        }
    }

    #[test]
    fn words_match_anywhere_in_any_order() {
        assert_eq!(
            match_words("save fil", "File: Save"),
            Some(vec![0, 1, 2, 6, 7, 8, 9])
        );
        assert_eq!(match_words("line", "Delete Line"), Some(vec![7, 8, 9, 10]));
        assert_eq!(match_words("line zap", "Delete Line"), None);
        assert_eq!(match_words("", "Undo"), Some(vec![]));
    }
}
