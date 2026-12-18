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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    NewFile,
    Save,
    SaveAs,
    SaveAll,
    CloseEditor,
    CloseOtherEditors,
    CloseEditorsToRight,
    CloseAllEditors,
    CloseSavedEditors,
    CopyPath,
    CopyRelativePath,
    ReopenClosedEditor,
    RevealInExplorer,
    Quit,
    OpenRecent,
    QuickOpen,
    GoToLine,
    NextEditor,
    PreviousEditor,
    ToggleSidebar,
    ShowExplorer,
    ExplorerNewFile,
    ExplorerNewFolder,
    ExplorerRename,
    ExplorerDelete,
    ExplorerCollapse,
    ExplorerCut,
    ExplorerCopy,
    ExplorerPaste,
    ExplorerOpenToSide,
    ShowSourceControl,
    ShowOutline,
    ShowBookmarks,
    ShowRunAndDebug,
    AddWatchExpression,
    AddToWatch,
    EditWatchExpression,
    RemoveWatchExpression,
    RemoveAllWatchExpressions,
    CopyValue,
    SetValue,
    GoToSymbol,
    GoToWorkspaceSymbol,
    ShowCodeLensCommands,
    Fold,
    Unfold,
    ToggleFold,
    FoldAll,
    UnfoldAll,
    InsertSnippet,
    ConfigureSnippets,
    FindInFiles,
    ReplaceInFiles,
    SearchReplace,
    SearchReplaceAll,
    SearchRefresh,
    SearchClear,
    SearchCollapseAll,
    GoBack,
    GoForward,
    FocusEditor,
    FocusSecondGroup,
    FocusThirdGroup,
    SplitEditor,
    SplitEditorDown,
    SplitEditorLeft,
    SplitEditorUp,
    ToggleMaximizeEditorGroup,
    MoveEditorToNextGroup,
    MoveEditorToPreviousGroup,
    MoveEditorToNewGroup,
    ToggleMaximizedPanel,
    ShowNotifications,
    ClearNotifications,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    Replace,
    FindNext,
    FindPrevious,
    ToggleComment,
    GoToBracket,
    ExpandSelection,
    ShrinkSelection,
    AddSelectionToNextFindMatch,
    SelectHighlights,
    ToggleBookmark,
    NextBookmark,
    PreviousBookmark,
    ListBookmarks,
    ClearBookmarks,
    BookmarksGoTo,
    BookmarksOpenToSide,
    BookmarksCopyLocation,
    BookmarksRemove,
    ClearAllBookmarks,
    ToggleBreakpoint,
    AddConditionalBreakpoint,
    AddLogpoint,
    EditBreakpoint,
    EditBreakpointHitCount,
    EditLogpoint,
    ToggleBreakpointEnabled,
    EnableAllBreakpoints,
    DisableAllBreakpoints,
    RemoveAllBreakpoints,
    CheckDebugAdapter,
    StartDebugging,
    ContinueDebugging,
    SelectAndStartDebugging,
    StopDebugging,
    RestartDebugging,
    PauseDebugging,
    StepOver,
    StepInto,
    StepOut,
    ToggleDebugConsole,
    InsertCursorAbove,
    ColumnSelectUp,
    ColumnSelectDown,
    ColumnSelectLeft,
    ColumnSelectRight,
    ColumnSelectPageUp,
    ColumnSelectPageDown,
    InsertCursorBelow,
    DeleteLine,
    MoveLineUp,
    MoveLineDown,
    CopyLineUp,
    CopyLineDown,
    InsertLineBelow,
    InsertLineAbove,
    IndentLine,
    OutdentLine,
    ChangeLineEnding,
    ChangeEncoding,
    ChangeLanguageMode,
    IndentUsingSpaces,
    IndentUsingTabs,
    ChangeTabSize,
    ConvertIndentationToSpaces,
    ConvertIndentationToTabs,
    ShowAllCommands,
    KeyboardShortcuts,
    OpenSettings,
    SelectTheme,
    ShowAbout,
    OpenSettingsJson,
    OpenWorkspaceSettings,
    OpenWorkspaceSettingsJson,
    ResetSettings,
    OpenKeybindings,
    ToggleTerminal,
    NewTerminal,
    KillTerminal,
    OpenChanges,
    OpenFileOfDiff,
    ToggleInlineDiff,
    MarkdownPreview,
    MarkdownPreviewToSide,
    NextChange,
    PreviousChange,
    GitCommit,
    GitStage,
    GitUnstage,
    GitDiscard,
    GitStageAll,
    GitUnstageAll,
    GitDiscardAll,
    GitStageRanges,
    GitUnstageRanges,
    GitRevertRanges,
    GitCheckout,
    GitCreateBranch,
    GitPush,
    GitPull,
    GitFetch,
    GitRefresh,
    GitSync,
    GitPublish,
    FocusGraph,
    GitCopyCommitId,
    GitCopyCommitMessage,
    GitViewFileHistory,
    GitCheckoutDetached,
    GitCreateBranchFrom,
    GitCherryPick,
    GitRevertCommit,
    GitStash,
    GitStashPop,
    GitStashApply,
    GitStashDrop,
    MergeAcceptCurrent,
    MergeAcceptIncoming,
    MergeAcceptBoth,
    MergeAcceptAllCurrent,
    MergeAcceptAllIncoming,
    MergeAcceptAllBoth,
    MergeNext,
    MergePrevious,
    MergeCompare,
    GoToDefinition,
    PeekDefinition,
    FindReferences,
    RenameSymbol,
    QuickFix,
    FormatDocument,
    TriggerSuggest,
    TriggerParameterHints,
    ShowHover,
    NextProblem,
    PreviousProblem,
    ToggleProblems,
    ProblemsGoTo,
    ProblemsCopyMessage,
    ToggleMinimap,
    ToggleZenMode,
    ToggleWordWrap,
    ToggleBlame,
    KeepEditor,
    OutlineFollowCursor,
    OutlineSortByPosition,
    OutlineSortByName,
    OutlineSortByCategory,
}

impl Command {
    /// In shortcuts-list order.
    pub const ALL: [Self; 228] = [
        Self::ShowAllCommands,
        Self::KeyboardShortcuts,
        Self::OpenSettings,
        Self::SelectTheme,
        Self::ShowAbout,
        Self::OpenSettingsJson,
        Self::OpenWorkspaceSettings,
        Self::OpenWorkspaceSettingsJson,
        Self::ResetSettings,
        Self::OpenKeybindings,
        Self::ToggleMinimap,
        Self::ToggleZenMode,
        Self::ToggleWordWrap,
        Self::ToggleBlame,
        Self::KeepEditor,
        Self::ToggleTerminal,
        Self::NewTerminal,
        Self::KillTerminal,
        Self::OpenChanges,
        Self::OpenFileOfDiff,
        Self::ToggleInlineDiff,
        Self::MarkdownPreview,
        Self::MarkdownPreviewToSide,
        Self::NextChange,
        Self::PreviousChange,
        Self::GitCommit,
        Self::GitStage,
        Self::GitUnstage,
        Self::GitDiscard,
        Self::GitStageAll,
        Self::GitUnstageAll,
        Self::GitDiscardAll,
        Self::GitStageRanges,
        Self::GitUnstageRanges,
        Self::GitRevertRanges,
        Self::GitCheckout,
        Self::GitCreateBranch,
        Self::GitPush,
        Self::GitPull,
        Self::GitFetch,
        Self::GitRefresh,
        Self::GitSync,
        Self::GitPublish,
        Self::FocusGraph,
        Self::GitCopyCommitId,
        Self::GitCopyCommitMessage,
        Self::GitViewFileHistory,
        Self::GitCheckoutDetached,
        Self::GitCreateBranchFrom,
        Self::GitCherryPick,
        Self::GitRevertCommit,
        Self::GitStash,
        Self::GitStashPop,
        Self::GitStashApply,
        Self::GitStashDrop,
        Self::MergeAcceptCurrent,
        Self::MergeAcceptIncoming,
        Self::MergeAcceptBoth,
        Self::MergeAcceptAllCurrent,
        Self::MergeAcceptAllIncoming,
        Self::MergeAcceptAllBoth,
        Self::MergeNext,
        Self::MergePrevious,
        Self::MergeCompare,
        Self::GoToDefinition,
        Self::PeekDefinition,
        Self::FindReferences,
        Self::RenameSymbol,
        Self::QuickFix,
        Self::FormatDocument,
        Self::TriggerSuggest,
        Self::TriggerParameterHints,
        Self::ShowHover,
        Self::NextProblem,
        Self::PreviousProblem,
        Self::ToggleProblems,
        Self::ProblemsGoTo,
        Self::ProblemsCopyMessage,
        Self::QuickOpen,
        Self::GoToLine,
        Self::GoBack,
        Self::GoForward,
        Self::NewFile,
        Self::Save,
        Self::SaveAs,
        Self::SaveAll,
        Self::CloseEditor,
        Self::CloseOtherEditors,
        Self::CloseEditorsToRight,
        Self::CloseAllEditors,
        Self::CloseSavedEditors,
        Self::CopyPath,
        Self::CopyRelativePath,
        Self::ReopenClosedEditor,
        Self::RevealInExplorer,
        Self::Quit,
        Self::OpenRecent,
        Self::NextEditor,
        Self::PreviousEditor,
        Self::ToggleSidebar,
        Self::ShowExplorer,
        Self::ExplorerNewFile,
        Self::ExplorerNewFolder,
        Self::ExplorerRename,
        Self::ExplorerDelete,
        Self::ExplorerCollapse,
        Self::ExplorerCut,
        Self::ExplorerCopy,
        Self::ExplorerPaste,
        Self::ExplorerOpenToSide,
        Self::ShowSourceControl,
        Self::ShowOutline,
        Self::ShowBookmarks,
        Self::ShowRunAndDebug,
        Self::AddWatchExpression,
        Self::AddToWatch,
        Self::EditWatchExpression,
        Self::RemoveWatchExpression,
        Self::RemoveAllWatchExpressions,
        Self::CopyValue,
        Self::SetValue,
        Self::OutlineFollowCursor,
        Self::OutlineSortByPosition,
        Self::OutlineSortByName,
        Self::OutlineSortByCategory,
        Self::GoToSymbol,
        Self::GoToWorkspaceSymbol,
        Self::ShowCodeLensCommands,
        Self::Fold,
        Self::Unfold,
        Self::ToggleFold,
        Self::FoldAll,
        Self::UnfoldAll,
        Self::InsertSnippet,
        Self::ConfigureSnippets,
        Self::FindInFiles,
        Self::ReplaceInFiles,
        Self::SearchReplace,
        Self::SearchReplaceAll,
        Self::SearchRefresh,
        Self::SearchClear,
        Self::SearchCollapseAll,
        Self::FocusEditor,
        Self::FocusSecondGroup,
        Self::FocusThirdGroup,
        Self::SplitEditor,
        Self::SplitEditorDown,
        Self::SplitEditorLeft,
        Self::SplitEditorUp,
        Self::ToggleMaximizeEditorGroup,
        Self::MoveEditorToNextGroup,
        Self::MoveEditorToPreviousGroup,
        Self::MoveEditorToNewGroup,
        Self::ToggleMaximizedPanel,
        Self::ShowNotifications,
        Self::ClearNotifications,
        Self::Undo,
        Self::Redo,
        Self::Cut,
        Self::Copy,
        Self::Paste,
        Self::SelectAll,
        Self::Find,
        Self::Replace,
        Self::FindNext,
        Self::FindPrevious,
        Self::ToggleComment,
        Self::GoToBracket,
        Self::ExpandSelection,
        Self::ShrinkSelection,
        Self::AddSelectionToNextFindMatch,
        Self::SelectHighlights,
        Self::ToggleBookmark,
        Self::NextBookmark,
        Self::PreviousBookmark,
        Self::ListBookmarks,
        Self::ClearBookmarks,
        Self::BookmarksGoTo,
        Self::BookmarksOpenToSide,
        Self::BookmarksCopyLocation,
        Self::BookmarksRemove,
        Self::ClearAllBookmarks,
        Self::ToggleBreakpoint,
        Self::AddConditionalBreakpoint,
        Self::AddLogpoint,
        Self::EditBreakpoint,
        Self::EditBreakpointHitCount,
        Self::EditLogpoint,
        Self::ToggleBreakpointEnabled,
        Self::EnableAllBreakpoints,
        Self::DisableAllBreakpoints,
        Self::RemoveAllBreakpoints,
        Self::CheckDebugAdapter,
        Self::StartDebugging,
        Self::ContinueDebugging,
        Self::SelectAndStartDebugging,
        Self::StopDebugging,
        Self::RestartDebugging,
        Self::PauseDebugging,
        Self::StepOver,
        Self::StepInto,
        Self::StepOut,
        Self::ToggleDebugConsole,
        Self::InsertCursorAbove,
        Self::ColumnSelectUp,
        Self::ColumnSelectDown,
        Self::ColumnSelectLeft,
        Self::ColumnSelectRight,
        Self::ColumnSelectPageUp,
        Self::ColumnSelectPageDown,
        Self::InsertCursorBelow,
        Self::DeleteLine,
        Self::MoveLineUp,
        Self::MoveLineDown,
        Self::CopyLineUp,
        Self::CopyLineDown,
        Self::InsertLineBelow,
        Self::InsertLineAbove,
        Self::IndentLine,
        Self::OutdentLine,
        Self::ChangeLineEnding,
        Self::ChangeEncoding,
        Self::ChangeLanguageMode,
        Self::IndentUsingSpaces,
        Self::IndentUsingTabs,
        Self::ChangeTabSize,
        Self::ConvertIndentationToSpaces,
        Self::ConvertIndentationToTabs,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::NewFile => "File: New Untitled Text File",
            Self::OpenRecent => "File: Open Recent...",
            Self::QuickFix => "Quick Fix...",
            Self::ChangeLanguageMode => "Change Language Mode",
            Self::IndentUsingSpaces => "Indent Using Spaces",
            Self::IndentUsingTabs => "Indent Using Tabs",
            Self::ChangeTabSize => "Change Tab Display Size",
            Self::ConvertIndentationToSpaces => "Convert Indentation to Spaces",
            Self::ConvertIndentationToTabs => "Convert Indentation to Tabs",
            Self::SearchRefresh => "Search: Refresh",
            Self::SearchClear => "Search: Clear Search Results",
            Self::SearchCollapseAll => "Search: Collapse All",
            Self::GitRefresh => "Git: Refresh",
            Self::ProblemsGoTo => "Problems: Go to Problem",
            Self::ProblemsCopyMessage => "Problems: Copy Message",
            Self::ExplorerCut => "Explorer: Cut",
            Self::ExplorerCopy => "Explorer: Copy",
            Self::ExplorerPaste => "Explorer: Paste",
            Self::ExplorerOpenToSide => "Explorer: Open to the Side",
            Self::CloseOtherEditors => "View: Close Other Editors in Group",
            Self::CloseEditorsToRight => "View: Close Editors to the Right in Group",
            Self::CloseAllEditors => "View: Close All Editors in Group",
            Self::CloseSavedEditors => "View: Close Saved Editors in Group",
            Self::CopyPath => "File: Copy Path of Active File",
            Self::CopyRelativePath => "File: Copy Relative Path of Active File",
            Self::ReopenClosedEditor => "View: Reopen Closed Editor",
            Self::RevealInExplorer => "File: Reveal Active File in Explorer View",
            Self::Save => "File: Save",
            Self::SaveAs => "File: Save As...",
            Self::SaveAll => "File: Save All Files",
            Self::CloseEditor => "View: Close Editor",
            Self::Quit => "File: Exit",
            Self::QuickOpen => "Go to File...",
            Self::GoToLine => "Go to Line/Column...",
            Self::NextEditor => "View: Open Next Editor",
            Self::PreviousEditor => "View: Open Previous Editor",
            Self::ToggleSidebar => "View: Toggle Primary Side Bar Visibility",
            Self::ShowExplorer => "View: Show Explorer",
            Self::ExplorerNewFile => "Explorer: New File...",
            Self::ExplorerNewFolder => "Explorer: New Folder...",
            Self::ExplorerRename => "Explorer: Rename...",
            Self::ExplorerDelete => "Explorer: Delete",
            Self::ExplorerCollapse => "Explorer: Collapse Folders in Explorer",
            Self::ShowSourceControl => "View: Show Source Control",
            Self::ShowOutline => "View: Show Outline",
            Self::ShowBookmarks => "View: Show Bookmarks",
            Self::ShowRunAndDebug => "View: Show Run and Debug",
            Self::AddWatchExpression => "Debug: Add Watch Expression",
            Self::AddToWatch => "Debug: Add to Watch",
            Self::EditWatchExpression => "Debug: Edit Watch Expression",
            Self::RemoveWatchExpression => "Debug: Remove Expression",
            Self::RemoveAllWatchExpressions => "Debug: Remove All Expressions",
            Self::CopyValue => "Debug: Copy Value",
            Self::SetValue => "Debug: Set Value",
            Self::OutlineFollowCursor => "Outline: Follow Cursor",
            Self::OutlineSortByPosition => "Outline: Sort By: Position",
            Self::OutlineSortByName => "Outline: Sort By: Name",
            Self::OutlineSortByCategory => "Outline: Sort By: Category",
            Self::GoToSymbol => "Go to Symbol in Editor...",
            Self::GoToWorkspaceSymbol => "Go to Symbol in Workspace...",
            Self::ShowCodeLensCommands => "Show CodeLens Commands for Current Line",
            Self::Fold => "Fold",
            Self::Unfold => "Unfold",
            Self::ToggleFold => "Toggle Fold",
            Self::FoldAll => "Fold All",
            Self::UnfoldAll => "Unfold All",
            Self::InsertSnippet => "Snippets: Insert Snippet",
            Self::ConfigureSnippets => "Snippets: Configure Snippets",
            Self::FindInFiles => "Search: Find in Files",
            Self::ReplaceInFiles => "Search: Replace in Files",
            Self::SearchReplace => "Search: Replace",
            Self::SearchReplaceAll => "Search: Replace All",
            Self::GoBack => "Go Back",
            Self::GoForward => "Go Forward",
            Self::FocusEditor => "View: Focus First Editor Group",
            Self::FocusSecondGroup => "View: Focus Second Editor Group",
            Self::FocusThirdGroup => "View: Focus Third Editor Group",
            Self::SplitEditor => "View: Split Editor",
            Self::SplitEditorDown => "View: Split Editor Down",
            Self::SplitEditorLeft => "View: Split Editor Left",
            Self::SplitEditorUp => "View: Split Editor Up",
            Self::ToggleMaximizeEditorGroup => "View: Toggle Maximize Editor Group",
            Self::MoveEditorToNextGroup => "View: Move Editor into Next Group",
            Self::MoveEditorToPreviousGroup => "View: Move Editor into Previous Group",
            Self::MoveEditorToNewGroup => "View: Move Editor into New Group",
            Self::ToggleMaximizedPanel => "View: Toggle Maximized Panel",
            Self::ShowNotifications => "Notifications: Show Notifications",
            Self::ClearNotifications => "Notifications: Clear All Notifications",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Cut => "Cut",
            Self::Copy => "Copy",
            Self::Paste => "Paste",
            Self::SelectAll => "Select All",
            Self::Find => "Find",
            Self::Replace => "Replace",
            Self::FindNext => "Find Next",
            Self::FindPrevious => "Find Previous",
            Self::ToggleComment => "Toggle Line Comment",
            Self::GoToBracket => "Go to Bracket",
            Self::ExpandSelection => "Expand Selection",
            Self::ShrinkSelection => "Shrink Selection",
            Self::AddSelectionToNextFindMatch => "Add Selection to Next Find Match",
            Self::SelectHighlights => "Select All Occurrences of Find Match",
            Self::ToggleBookmark => "Bookmarks: Toggle",
            Self::NextBookmark => "Bookmarks: Jump to Next",
            Self::PreviousBookmark => "Bookmarks: Jump to Previous",
            Self::ListBookmarks => "Bookmarks: List from All Files",
            Self::ClearBookmarks => "Bookmarks: Clear",
            Self::BookmarksGoTo => "Bookmarks: Go to Bookmark",
            Self::BookmarksOpenToSide => "Bookmarks: Open to the Side",
            Self::BookmarksCopyLocation => "Bookmarks: Copy Location",
            Self::BookmarksRemove => "Bookmarks: Remove",
            Self::ClearAllBookmarks => "Bookmarks: Clear from All Files",
            Self::ToggleBreakpoint => "Debug: Toggle Breakpoint",
            Self::AddConditionalBreakpoint => "Debug: Add Conditional Breakpoint...",
            Self::AddLogpoint => "Debug: Add Logpoint...",
            Self::EditBreakpoint => "Debug: Edit Breakpoint Condition...",
            Self::EditBreakpointHitCount => "Debug: Edit Breakpoint Hit Count...",
            Self::EditLogpoint => "Debug: Edit Log Message...",
            Self::ToggleBreakpointEnabled => "Debug: Enable or Disable Breakpoint",
            Self::EnableAllBreakpoints => "Debug: Enable All Breakpoints",
            Self::DisableAllBreakpoints => "Debug: Disable All Breakpoints",
            Self::RemoveAllBreakpoints => "Debug: Remove All Breakpoints",
            Self::CheckDebugAdapter => "Debug: Check Debug Adapter",
            Self::StartDebugging => "Debug: Start Debugging",
            Self::ContinueDebugging => "Debug: Continue",
            Self::SelectAndStartDebugging => "Debug: Select and Start Debugging",
            Self::StopDebugging => "Debug: Stop",
            Self::RestartDebugging => "Debug: Restart",
            Self::PauseDebugging => "Debug: Pause",
            Self::StepOver => "Debug: Step Over",
            Self::StepInto => "Debug: Step Into",
            Self::StepOut => "Debug: Step Out",
            Self::ToggleDebugConsole => "View: Toggle Debug Console",
            Self::InsertCursorAbove => "Add Cursor Above",
            Self::ColumnSelectUp => "Column Select Up",
            Self::ColumnSelectDown => "Column Select Down",
            Self::ColumnSelectLeft => "Column Select Left",
            Self::ColumnSelectRight => "Column Select Right",
            Self::ColumnSelectPageUp => "Column Select Page Up",
            Self::ColumnSelectPageDown => "Column Select Page Down",
            Self::InsertCursorBelow => "Add Cursor Below",
            Self::DeleteLine => "Delete Line",
            Self::MoveLineUp => "Move Line Up",
            Self::MoveLineDown => "Move Line Down",
            Self::CopyLineUp => "Copy Line Up",
            Self::CopyLineDown => "Copy Line Down",
            Self::InsertLineBelow => "Insert Line Below",
            Self::InsertLineAbove => "Insert Line Above",
            Self::IndentLine => "Indent Line",
            Self::OutdentLine => "Outdent Line",
            Self::ChangeLineEnding => "Change End of Line Sequence",
            Self::ChangeEncoding => "Change File Encoding",
            Self::ShowAllCommands => "Show All Commands",
            Self::KeyboardShortcuts => "Preferences: Open Keyboard Shortcuts",
            Self::OpenSettings => "Preferences: Open Settings",
            Self::SelectTheme => "Preferences: Color Theme",
            Self::ShowAbout => "Help: About",
            Self::OpenSettingsJson => "Preferences: Open User Settings (JSON)",
            Self::ResetSettings => "Preferences: Reset Modified Settings",
            Self::OpenWorkspaceSettings => "Preferences: Open Workspace Settings",
            Self::OpenWorkspaceSettingsJson => "Preferences: Open Workspace Settings (JSON)",
            Self::OpenKeybindings => "Preferences: Open Keyboard Shortcuts (JSON)",
            Self::ToggleTerminal => "View: Toggle Terminal",
            Self::NewTerminal => "Terminal: Create New Terminal",
            Self::KillTerminal => "Terminal: Kill the Active Terminal Instance",
            Self::OpenChanges => "Git: Open Changes",
            Self::OpenFileOfDiff => "Git: Open File",
            Self::ToggleInlineDiff => "Toggle Inline View",
            Self::MarkdownPreview => "Markdown: Open Preview",
            Self::MarkdownPreviewToSide => "Markdown: Open Preview to the Side",
            Self::NextChange => "Go to Next Change",
            Self::PreviousChange => "Go to Previous Change",
            Self::GitCommit => "Git: Commit",
            Self::GitStage => "Git: Stage Changes",
            Self::GitUnstage => "Git: Unstage Changes",
            Self::GitDiscard => "Git: Discard Changes",
            Self::GitStageAll => "Git: Stage All Changes",
            Self::GitUnstageAll => "Git: Unstage All Changes",
            Self::GitDiscardAll => "Git: Discard All Changes",
            Self::GitStageRanges => "Git: Stage Selected Ranges",
            Self::GitUnstageRanges => "Git: Unstage Selected Ranges",
            Self::GitRevertRanges => "Git: Revert Selected Ranges",
            Self::GitCheckout => "Git: Checkout to...",
            Self::GitCreateBranch => "Git: Create Branch...",
            Self::GitPush => "Git: Push",
            Self::GitPull => "Git: Pull",
            Self::GitFetch => "Git: Fetch",
            Self::GitSync => "Git: Sync",
            Self::GitPublish => "Git: Publish Branch",
            Self::FocusGraph => "Source Control: Focus on Graph View",
            Self::GitCopyCommitId => "Git: Copy Commit ID",
            Self::GitCopyCommitMessage => "Git: Copy Commit Message",
            Self::GitViewFileHistory => "Git: View File History",
            Self::GitCheckoutDetached => "Git: Checkout Commit (Detached)",
            Self::GitCreateBranchFrom => "Git: Create Branch from Commit...",
            Self::GitCherryPick => "Git: Cherry Pick Commit",
            Self::GitRevertCommit => "Git: Revert Commit",
            Self::GitStash => "Git: Stash",
            Self::GitStashPop => "Git: Pop Stash...",
            Self::GitStashApply => "Git: Apply Stash...",
            Self::GitStashDrop => "Git: Drop Stash...",
            Self::MergeAcceptCurrent => "Merge Conflict: Accept Current",
            Self::MergeAcceptIncoming => "Merge Conflict: Accept Incoming",
            Self::MergeAcceptBoth => "Merge Conflict: Accept Both",
            Self::MergeAcceptAllCurrent => "Merge Conflict: Accept All Current",
            Self::MergeAcceptAllIncoming => "Merge Conflict: Accept All Incoming",
            Self::MergeAcceptAllBoth => "Merge Conflict: Accept All Both",
            Self::MergeNext => "Merge Conflict: Next Conflict",
            Self::MergePrevious => "Merge Conflict: Previous Conflict",
            Self::MergeCompare => "Merge Conflict: Compare Current Conflict",
            Self::GoToDefinition => "Go to Definition",
            Self::PeekDefinition => "Peek Definition",
            Self::FindReferences => "Go to References",
            Self::RenameSymbol => "Rename Symbol",
            Self::FormatDocument => "Format Document",
            Self::TriggerSuggest => "Trigger Suggest",
            Self::TriggerParameterHints => "Trigger Parameter Hints",
            Self::ShowHover => "Show or Focus Hover",
            Self::NextProblem => "Go to Next Problem (Error, Warning, Info)",
            Self::PreviousProblem => "Go to Previous Problem (Error, Warning, Info)",
            Self::ToggleProblems => "View: Toggle Problems",
            Self::ToggleMinimap => "View: Toggle Minimap",
            Self::ToggleZenMode => "View: Toggle Zen Mode",
            Self::ToggleWordWrap => "View: Toggle Word Wrap",
            Self::ToggleBlame => "Git: Toggle Blame Editor Decoration",
            Self::KeepEditor => "View: Keep Editor",
        }
    }

    /// The default key as KEYS.md writes it; empty if none.
    pub fn key(self) -> &'static str {
        match self {
            Self::NewFile => "Ctrl+N",
            Self::OpenRecent => "Ctrl+R",
            Self::QuickFix => "Ctrl+.",
            Self::ToggleMinimap => "Ctrl+K Ctrl+M",
            Self::ToggleZenMode => "Ctrl+K Z",
            Self::ToggleBlame => "Ctrl+K Ctrl+B",
            Self::OpenChanges => "Ctrl+K Ctrl+D",
            Self::GitCommit => "Ctrl+K Ctrl+Enter",
            Self::GitPull => "Ctrl+K Ctrl+Shift+Down",
            Self::GitPush => "Ctrl+K Ctrl+Shift+Up",
            Self::MergeCompare => "Ctrl+K Ctrl+C",
            Self::ChangeLanguageMode => "Ctrl+K M",
            Self::IndentUsingSpaces => "",
            Self::IndentUsingTabs => "",
            Self::ChangeTabSize => "",
            Self::ConvertIndentationToSpaces => "",
            Self::ConvertIndentationToTabs => "",
            Self::SearchRefresh => "",
            Self::SearchClear => "",
            Self::SearchCollapseAll => "",
            Self::GitRefresh => "",
            Self::ProblemsGoTo => "Enter",
            Self::ProblemsCopyMessage => "Ctrl+C",
            Self::ExplorerCut => "Ctrl+X",
            Self::ExplorerCopy => "Ctrl+C",
            Self::ExplorerPaste => "Ctrl+V",
            Self::ExplorerOpenToSide => "Ctrl+Enter",
            Self::CloseOtherEditors => "",
            Self::CloseEditorsToRight => "",
            Self::CloseAllEditors => "Ctrl+K W",
            Self::CloseSavedEditors => "Ctrl+K U",
            Self::CopyPath => "Ctrl+K P",
            Self::CopyRelativePath => "Ctrl+K Shift+P",
            Self::ReopenClosedEditor => "Ctrl+Shift+T",
            Self::RevealInExplorer => "",
            Self::Save => "Ctrl+S",
            Self::SaveAs => "Ctrl+Shift+S",
            Self::SaveAll => "Ctrl+K S",
            Self::CloseEditor => "Ctrl+W",
            Self::Quit => "Ctrl+Q",
            Self::QuickOpen => "Ctrl+P",
            Self::GoToLine => "Ctrl+G",
            Self::NextEditor => "Ctrl+PgDn",
            Self::PreviousEditor => "Ctrl+PgUp",
            Self::ToggleSidebar => "Ctrl+B",
            Self::ShowExplorer => "Ctrl+Shift+E",
            Self::ShowRunAndDebug => "Ctrl+Shift+D",
            Self::ExplorerNewFile | Self::ExplorerNewFolder | Self::ExplorerCollapse => "",
            Self::ExplorerRename => "F2",
            Self::ExplorerDelete => "Delete",
            Self::ShowSourceControl => "Ctrl+Shift+G",
            Self::GoToSymbol => "Ctrl+Shift+O",
            Self::GoToWorkspaceSymbol => "Ctrl+Alt+T",
            Self::ShowCodeLensCommands => "",
            Self::Fold => "Ctrl+Shift+[",
            Self::Unfold => "Ctrl+Shift+]",
            Self::ToggleFold => "Ctrl+K Ctrl+L",
            Self::FoldAll => "Ctrl+K Ctrl+0",
            Self::UnfoldAll => "Ctrl+K Ctrl+J",
            Self::FindInFiles => "Ctrl+Shift+F",
            Self::ReplaceInFiles => "Ctrl+Shift+H",
            Self::SearchReplace => "Ctrl+Enter",
            Self::SearchReplaceAll => "Ctrl+Alt+Enter",
            Self::GoBack => "Alt+Left",
            Self::GoForward => "Alt+Right",
            Self::FocusEditor => "Ctrl+1",
            Self::FocusSecondGroup => "Ctrl+2",
            Self::FocusThirdGroup => "Ctrl+3",
            Self::SplitEditor => "Ctrl+\\",
            Self::SplitEditorDown => "Ctrl+K Ctrl+\\",
            Self::SplitEditorLeft => "",
            Self::SplitEditorUp => "",
            Self::ToggleMaximizeEditorGroup => "Ctrl+K Shift+M",
            Self::MoveEditorToNextGroup => "Ctrl+Alt+Right",
            Self::MoveEditorToPreviousGroup => "Ctrl+Alt+Left",
            Self::MoveEditorToNewGroup => "",
            Self::ToggleMaximizedPanel => "",
            Self::ShowNotifications => "",
            Self::ClearNotifications => "",
            Self::Undo => "Ctrl+Z",
            Self::Redo => "Ctrl+Y",
            Self::Cut => "Ctrl+X",
            Self::Copy => "Ctrl+C",
            Self::Paste => "Ctrl+V",
            Self::SelectAll => "Ctrl+A",
            Self::Find => "Ctrl+F",
            Self::Replace => "Ctrl+H",
            Self::FindNext => "F3",
            Self::FindPrevious => "Shift+F3",
            Self::ToggleComment => "Ctrl+/",
            Self::GoToBracket => "Ctrl+Shift+\\",
            Self::ExpandSelection => "Shift+Alt+Right",
            Self::ShrinkSelection => "Shift+Alt+Left",
            Self::AddSelectionToNextFindMatch => "Ctrl+D",
            Self::SelectHighlights => "Ctrl+Shift+L",
            Self::ToggleBookmark => "Ctrl+Alt+B",
            Self::NextBookmark => "Ctrl+Alt+L",
            Self::PreviousBookmark => "Ctrl+Alt+J",
            Self::ListBookmarks => "",
            Self::ClearBookmarks => "",
            Self::BookmarksGoTo => "Enter",
            Self::BookmarksOpenToSide => "Ctrl+Enter",
            Self::BookmarksCopyLocation => "Ctrl+C",
            Self::BookmarksRemove => "Delete",
            Self::ClearAllBookmarks => "",
            Self::ToggleBreakpoint => "F9",
            Self::AddConditionalBreakpoint => "",
            Self::AddLogpoint => "",
            Self::EditBreakpoint => "",
            Self::EditBreakpointHitCount => "",
            Self::EditLogpoint => "",
            Self::ToggleBreakpointEnabled => "",
            Self::EnableAllBreakpoints => "",
            Self::DisableAllBreakpoints => "",
            Self::RemoveAllBreakpoints => "",
            Self::CheckDebugAdapter => "",
            Self::StartDebugging => "F5",
            Self::ContinueDebugging => "F5",
            Self::SelectAndStartDebugging => "",
            Self::StopDebugging => "Shift+F5",
            Self::RestartDebugging => "Ctrl+Shift+F5",
            Self::PauseDebugging => "F6",
            Self::StepOver => "F10",
            Self::StepInto => "F11",
            Self::StepOut => "Shift+F11",
            Self::ToggleDebugConsole => "",
            Self::InsertCursorAbove => "Ctrl+Alt+Up",
            Self::ColumnSelectUp => "Ctrl+Shift+Alt+Up",
            Self::ColumnSelectDown => "Ctrl+Shift+Alt+Down",
            Self::ColumnSelectLeft => "Ctrl+Shift+Alt+Left",
            Self::ColumnSelectRight => "Ctrl+Shift+Alt+Right",
            Self::ColumnSelectPageUp => "Ctrl+Shift+Alt+PageUp",
            Self::ColumnSelectPageDown => "Ctrl+Shift+Alt+PageDown",
            Self::InsertCursorBelow => "Ctrl+Alt+Down",
            Self::DeleteLine => "Ctrl+Shift+K",
            Self::MoveLineUp => "Alt+Up",
            Self::MoveLineDown => "Alt+Down",
            Self::CopyLineUp => "Shift+Alt+Up",
            Self::CopyLineDown => "Shift+Alt+Down",
            Self::InsertLineBelow => "Ctrl+Enter",
            Self::InsertLineAbove => "Ctrl+Shift+Enter",
            Self::IndentLine => "Tab",
            Self::OutdentLine => "Shift+Tab",
            Self::ChangeLineEnding
            | Self::ChangeEncoding
            | Self::ShowOutline
            | Self::ShowBookmarks
            | Self::AddWatchExpression
            | Self::AddToWatch
            | Self::EditWatchExpression
            | Self::RemoveWatchExpression
            | Self::RemoveAllWatchExpressions
            | Self::CopyValue
            | Self::SetValue
            | Self::OutlineFollowCursor
            | Self::OutlineSortByPosition
            | Self::OutlineSortByName
            | Self::OutlineSortByCategory
            | Self::InsertSnippet
            | Self::ConfigureSnippets => "",
            Self::ShowAllCommands => "Ctrl+Shift+P",
            Self::KeyboardShortcuts => "Ctrl+K Ctrl+S",
            Self::OpenSettings => "Ctrl+,",
            Self::SelectTheme => "Ctrl+K Ctrl+T",
            Self::ShowAbout => "",
            Self::ToggleWordWrap => "Alt+Z",
            Self::KeepEditor => "Ctrl+K Enter",
            Self::OpenSettingsJson
            | Self::ResetSettings
            | Self::OpenWorkspaceSettings
            | Self::OpenWorkspaceSettingsJson
            | Self::OpenKeybindings
            | Self::KillTerminal => "",
            Self::OpenFileOfDiff | Self::ToggleInlineDiff => "",
            Self::MarkdownPreview => "Ctrl+Alt+V",
            Self::MarkdownPreviewToSide => "Ctrl+K V",
            Self::NextChange => "Alt+F5",
            Self::PreviousChange => "Shift+Alt+F5",
            Self::ToggleTerminal => "Ctrl+`",
            Self::NewTerminal => "Ctrl+Shift+`",
            Self::GitStageRanges => "Ctrl+K Ctrl+Alt+S",
            Self::GitUnstageRanges => "Ctrl+K Ctrl+N",
            Self::GitRevertRanges => "Ctrl+K Ctrl+R",
            Self::GitStage
            | Self::GitUnstage
            | Self::GitDiscard
            | Self::GitStageAll
            | Self::GitUnstageAll
            | Self::GitDiscardAll
            | Self::GitCheckout
            | Self::GitCreateBranch
            | Self::GitFetch
            | Self::GitSync
            | Self::GitPublish
            | Self::FocusGraph
            | Self::GitCopyCommitId
            | Self::GitCopyCommitMessage
            | Self::GitCheckoutDetached
            | Self::GitCreateBranchFrom
            | Self::GitCherryPick
            | Self::GitRevertCommit
            | Self::GitStashApply
            | Self::GitStashDrop
            | Self::MergeAcceptAllCurrent
            | Self::MergeAcceptAllIncoming
            | Self::MergeAcceptAllBoth => "",
            Self::GoToDefinition => "F12",
            Self::PeekDefinition => "Alt+F12",
            Self::FindReferences => "Shift+F12",
            Self::RenameSymbol => "F2",
            Self::FormatDocument => "Shift+Alt+F",
            Self::TriggerSuggest => "Ctrl+Space",
            Self::TriggerParameterHints => "Ctrl+Shift+Space",
            Self::ShowHover => "Ctrl+K Ctrl+I",
            Self::NextProblem => "F8",
            Self::GitViewFileHistory => "Ctrl+K Ctrl+H",
            Self::GitStash => "Ctrl+K Ctrl+Z",
            Self::GitStashPop => "Ctrl+K Ctrl+Shift+Z",
            Self::MergeAcceptCurrent => "Ctrl+K C",
            Self::MergeAcceptIncoming => "Ctrl+K I",
            Self::MergeAcceptBoth => "Ctrl+K B",
            Self::MergeNext => "Alt+F8",
            Self::MergePrevious => "Shift+Alt+F8",
            Self::PreviousProblem => "Shift+F8",
            Self::ToggleProblems => "Ctrl+Shift+M",
        }
    }

    /// VS Code's command id.
    pub fn id(self) -> &'static str {
        match self {
            Self::NewFile => "workbench.action.files.newUntitledFile",
            Self::OpenRecent => "workbench.action.openRecent",
            Self::QuickFix => "editor.action.quickFix",
            Self::ChangeLanguageMode => "workbench.action.editor.changeLanguageMode",
            Self::IndentUsingSpaces => "editor.action.indentUsingSpaces",
            Self::IndentUsingTabs => "editor.action.indentUsingTabs",
            Self::ChangeTabSize => "editor.action.changeTabDisplaySize",
            Self::ConvertIndentationToSpaces => "editor.action.indentationToSpaces",
            Self::ConvertIndentationToTabs => "editor.action.indentationToTabs",
            Self::SearchRefresh => "search.action.refreshSearchResults",
            Self::SearchClear => "search.action.clearSearchResults",
            Self::SearchCollapseAll => "search.action.collapseSearchResults",
            Self::GitRefresh => "git.refresh",
            Self::ProblemsGoTo => "problems.action.open",
            Self::ProblemsCopyMessage => "problems.action.copyMessage",
            Self::ExplorerCut => "filesExplorer.cut",
            Self::ExplorerCopy => "filesExplorer.copy",
            Self::ExplorerPaste => "filesExplorer.paste",
            Self::ExplorerOpenToSide => "explorer.openToSide",
            Self::CloseOtherEditors => "workbench.action.closeOtherEditors",
            Self::CloseEditorsToRight => "workbench.action.closeEditorsToTheRight",
            Self::CloseAllEditors => "workbench.action.closeEditorsInGroup",
            Self::CloseSavedEditors => "workbench.action.closeUnmodifiedEditors",
            Self::CopyPath => "copyFilePath",
            Self::CopyRelativePath => "copyRelativeFilePath",
            Self::ReopenClosedEditor => "workbench.action.reopenClosedEditor",
            Self::RevealInExplorer => "workbench.files.action.showActiveFileInExplorer",
            Self::Save => "workbench.action.files.save",
            Self::SaveAs => "workbench.action.files.saveAs",
            Self::SaveAll => "workbench.action.files.saveAll",
            Self::CloseEditor => "workbench.action.closeActiveEditor",
            Self::Quit => "workbench.action.quit",
            Self::QuickOpen => "workbench.action.quickOpen",
            Self::GoToLine => "workbench.action.gotoLine",
            Self::GoBack => "workbench.action.navigateBack",
            Self::GoForward => "workbench.action.navigateForward",
            Self::NextEditor => "workbench.action.nextEditor",
            Self::PreviousEditor => "workbench.action.previousEditor",
            Self::ToggleSidebar => "workbench.action.toggleSidebarVisibility",
            Self::ShowExplorer => "workbench.view.explorer",
            Self::ExplorerNewFile => "explorer.newFile",
            Self::ExplorerNewFolder => "explorer.newFolder",
            Self::ExplorerRename => "renameFile",
            Self::ExplorerDelete => "deleteFile",
            Self::ExplorerCollapse => "workbench.files.action.collapseExplorerFolders",
            Self::ShowSourceControl => "workbench.view.scm",
            Self::ShowOutline => "outline.focus",
            Self::ShowBookmarks => "bookmarksExplorer.focus",
            Self::ShowRunAndDebug => "workbench.view.debug",
            Self::AddWatchExpression => "workbench.debug.viewlet.action.addWatchExpression",
            Self::AddToWatch => "editor.debug.action.selectionToWatch",
            Self::EditWatchExpression => "debug.renameWatchExpression",
            Self::RemoveWatchExpression => "debug.removeWatchExpression",
            Self::RemoveAllWatchExpressions => {
                "workbench.debug.viewlet.action.removeAllWatchExpressions"
            }
            Self::CopyValue => "workbench.debug.viewlet.action.copyValue",
            Self::SetValue => "debug.setVariable",
            Self::OutlineFollowCursor => "outline.followCursor",
            Self::OutlineSortByPosition => "outline.sortByPosition",
            Self::OutlineSortByName => "outline.sortByName",
            Self::OutlineSortByCategory => "outline.sortByKind",
            Self::GoToSymbol => "workbench.action.gotoSymbol",
            Self::GoToWorkspaceSymbol => "workbench.action.showAllSymbols",
            Self::ShowCodeLensCommands => "codelens.showLensesInCurrentLine",
            Self::Fold => "editor.fold",
            Self::Unfold => "editor.unfold",
            Self::ToggleFold => "editor.toggleFold",
            Self::FoldAll => "editor.foldAll",
            Self::UnfoldAll => "editor.unfoldAll",
            Self::InsertSnippet => "editor.action.insertSnippet",
            Self::ConfigureSnippets => "workbench.action.openSnippets",
            Self::FindInFiles => "workbench.action.findInFiles",
            Self::ReplaceInFiles => "workbench.action.replaceInFiles",
            Self::SearchReplace => "search.action.replace",
            Self::SearchReplaceAll => "search.action.replaceAll",
            Self::FocusEditor => "workbench.action.focusFirstEditorGroup",
            Self::FocusSecondGroup => "workbench.action.focusSecondEditorGroup",
            Self::FocusThirdGroup => "workbench.action.focusThirdEditorGroup",
            Self::SplitEditor => "workbench.action.splitEditor",
            Self::SplitEditorDown => "workbench.action.splitEditorDown",
            Self::SplitEditorLeft => "workbench.action.splitEditorLeft",
            Self::SplitEditorUp => "workbench.action.splitEditorUp",
            Self::ToggleMaximizeEditorGroup => "workbench.action.toggleMaximizeEditorGroup",
            Self::MoveEditorToNextGroup => "workbench.action.moveEditorToNextGroup",
            Self::MoveEditorToPreviousGroup => "workbench.action.moveEditorToPreviousGroup",
            Self::MoveEditorToNewGroup => "workbench.action.moveEditorToNewGroup",
            Self::ToggleMaximizedPanel => "workbench.action.toggleMaximizedPanel",
            Self::ShowNotifications => "notifications.showList",
            Self::ClearNotifications => "notifications.clearAll",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::Cut => "editor.action.clipboardCutAction",
            Self::Copy => "editor.action.clipboardCopyAction",
            Self::Paste => "editor.action.clipboardPasteAction",
            Self::SelectAll => "editor.action.selectAll",
            Self::Find => "actions.find",
            Self::Replace => "editor.action.startFindReplaceAction",
            Self::FindNext => "editor.action.nextMatchFindAction",
            Self::FindPrevious => "editor.action.previousMatchFindAction",
            Self::ToggleComment => "editor.action.commentLine",
            Self::GoToBracket => "editor.action.jumpToBracket",
            Self::ExpandSelection => "editor.action.smartSelect.expand",
            Self::ShrinkSelection => "editor.action.smartSelect.shrink",
            Self::AddSelectionToNextFindMatch => "editor.action.addSelectionToNextFindMatch",
            Self::SelectHighlights => "editor.action.selectHighlights",
            Self::ToggleBookmark => "bookmarks.toggle",
            Self::NextBookmark => "bookmarks.jumpToNext",
            Self::PreviousBookmark => "bookmarks.jumpToPrevious",
            Self::ListBookmarks => "bookmarks.listFromAllFiles",
            Self::ClearBookmarks => "bookmarks.clear",
            Self::BookmarksGoTo => "bookmarksExplorer.goTo",
            Self::BookmarksOpenToSide => "bookmarksExplorer.openToSide",
            Self::BookmarksCopyLocation => "bookmarksExplorer.copyLocation",
            Self::BookmarksRemove => "bookmarksExplorer.remove",
            Self::ClearAllBookmarks => "bookmarks.clearFromAllFiles",
            Self::ToggleBreakpoint => "editor.debug.action.toggleBreakpoint",
            Self::AddConditionalBreakpoint => "editor.debug.action.conditionalBreakpoint",
            Self::AddLogpoint => "editor.debug.action.addLogPoint",
            Self::EditBreakpoint => "editor.debug.action.editBreakpoint",
            Self::EditBreakpointHitCount => "vcrust.debug.editBreakpointHitCount",
            Self::EditLogpoint => "vcrust.debug.editLogMessage",
            Self::ToggleBreakpointEnabled => "vcrust.debug.toggleBreakpointEnabled",
            Self::EnableAllBreakpoints => "workbench.debug.viewlet.action.enableAllBreakpoints",
            Self::DisableAllBreakpoints => "workbench.debug.viewlet.action.disableAllBreakpoints",
            Self::RemoveAllBreakpoints => "workbench.debug.viewlet.action.removeAllBreakpoints",
            Self::CheckDebugAdapter => "vcrust.debug.checkAdapter",
            Self::StartDebugging => "workbench.action.debug.start",
            Self::ContinueDebugging => "workbench.action.debug.continue",
            Self::SelectAndStartDebugging => "workbench.action.debug.selectandstart",
            Self::StopDebugging => "workbench.action.debug.stop",
            Self::RestartDebugging => "workbench.action.debug.restart",
            Self::PauseDebugging => "workbench.action.debug.pause",
            Self::StepOver => "workbench.action.debug.stepOver",
            Self::StepInto => "workbench.action.debug.stepInto",
            Self::StepOut => "workbench.action.debug.stepOut",
            Self::ToggleDebugConsole => "workbench.debug.action.toggleRepl",
            Self::InsertCursorAbove => "editor.action.insertCursorAbove",
            Self::ColumnSelectUp => "cursorColumnSelectUp",
            Self::ColumnSelectDown => "cursorColumnSelectDown",
            Self::ColumnSelectLeft => "cursorColumnSelectLeft",
            Self::ColumnSelectRight => "cursorColumnSelectRight",
            Self::ColumnSelectPageUp => "cursorColumnSelectPageUp",
            Self::ColumnSelectPageDown => "cursorColumnSelectPageDown",
            Self::InsertCursorBelow => "editor.action.insertCursorBelow",
            Self::DeleteLine => "editor.action.deleteLines",
            Self::MoveLineUp => "editor.action.moveLinesUpAction",
            Self::MoveLineDown => "editor.action.moveLinesDownAction",
            Self::CopyLineUp => "editor.action.copyLinesUpAction",
            Self::CopyLineDown => "editor.action.copyLinesDownAction",
            Self::InsertLineBelow => "editor.action.insertLineAfter",
            Self::InsertLineAbove => "editor.action.insertLineBefore",
            Self::IndentLine => "editor.action.indentLines",
            Self::OutdentLine => "editor.action.outdentLines",
            Self::ChangeLineEnding => "workbench.action.editor.changeEOL",
            Self::ChangeEncoding => "workbench.action.editor.changeEncoding",
            Self::ShowAllCommands => "workbench.action.showCommands",
            Self::KeyboardShortcuts => "workbench.action.openGlobalKeybindings",
            Self::OpenSettings => "workbench.action.openSettings",
            Self::SelectTheme => "workbench.action.selectTheme",
            Self::ShowAbout => "workbench.action.showAboutDialog",
            Self::OpenSettingsJson => "workbench.action.openSettingsJson",
            Self::ResetSettings => "vcrust.resetModifiedSettings",
            Self::OpenWorkspaceSettings => "workbench.action.openWorkspaceSettings",
            Self::OpenWorkspaceSettingsJson => "workbench.action.openWorkspaceSettingsFile",
            Self::OpenKeybindings => "workbench.action.openGlobalKeybindingsFile",
            Self::ToggleTerminal => "workbench.action.terminal.toggleTerminal",
            Self::NewTerminal => "workbench.action.terminal.new",
            Self::KillTerminal => "workbench.action.terminal.kill",
            Self::OpenChanges => "git.openChange",
            Self::OpenFileOfDiff => "git.openFile",
            Self::ToggleInlineDiff => "toggle.diff.renderSideBySide",
            Self::MarkdownPreview => "markdown.showPreview",
            Self::MarkdownPreviewToSide => "markdown.showPreviewToSide",
            Self::NextChange => "workbench.action.editor.nextChange",
            Self::PreviousChange => "workbench.action.editor.previousChange",
            Self::GitCommit => "git.commit",
            Self::GitStage => "git.stage",
            Self::GitUnstage => "git.unstage",
            Self::GitDiscard => "git.clean",
            Self::GitStageAll => "git.stageAll",
            Self::GitUnstageAll => "git.unstageAll",
            Self::GitDiscardAll => "git.cleanAll",
            Self::GitStageRanges => "git.stageSelectedRanges",
            Self::GitUnstageRanges => "git.unstageSelectedRanges",
            Self::GitRevertRanges => "git.revertSelectedRanges",
            Self::GitCheckout => "git.checkout",
            Self::GitCreateBranch => "git.branch",
            Self::GitPush => "git.push",
            Self::GitPull => "git.pull",
            Self::GitFetch => "git.fetch",
            Self::GitSync => "git.sync",
            Self::GitPublish => "git.publish",
            Self::FocusGraph => "workbench.scm.history.focus",
            Self::GitCopyCommitId => "git.copyCommitId",
            Self::GitCopyCommitMessage => "git.copyCommitMessage",
            Self::GitViewFileHistory => "git.viewFileHistory",
            Self::GitCheckoutDetached => "git.graph.checkoutDetached",
            Self::GitCreateBranchFrom => "git.graph.branch",
            Self::GitCherryPick => "git.graph.cherryPick",
            Self::GitRevertCommit => "git.graph.revert",
            Self::GitStash => "git.stash",
            Self::GitStashPop => "git.stashPop",
            Self::GitStashApply => "git.stashApply",
            Self::GitStashDrop => "git.stashDrop",
            Self::MergeAcceptCurrent => "merge-conflict.accept.current",
            Self::MergeAcceptIncoming => "merge-conflict.accept.incoming",
            Self::MergeAcceptBoth => "merge-conflict.accept.both",
            Self::MergeAcceptAllCurrent => "merge-conflict.accept.all-current",
            Self::MergeAcceptAllIncoming => "merge-conflict.accept.all-incoming",
            Self::MergeAcceptAllBoth => "merge-conflict.accept.all-both",
            Self::MergeNext => "merge-conflict.next",
            Self::MergePrevious => "merge-conflict.previous",
            Self::MergeCompare => "merge-conflict.compare",
            Self::GoToDefinition => "editor.action.revealDefinition",
            Self::PeekDefinition => "editor.action.peekDefinition",
            Self::FindReferences => "editor.action.goToReferences",
            Self::RenameSymbol => "editor.action.rename",
            Self::FormatDocument => "editor.action.formatDocument",
            Self::TriggerSuggest => "editor.action.triggerSuggest",
            Self::TriggerParameterHints => "editor.action.triggerParameterHints",
            Self::ShowHover => "editor.action.showHover",
            Self::NextProblem => "editor.action.marker.next",
            Self::PreviousProblem => "editor.action.marker.prev",
            Self::ToggleProblems => "workbench.actions.view.problems",
            Self::ToggleMinimap => "editor.action.toggleMinimap",
            Self::ToggleZenMode => "workbench.action.toggleZenMode",
            Self::ToggleWordWrap => "editor.action.toggleWordWrap",
            Self::ToggleBlame => "git.blame.toggleEditorDecoration",
            Self::KeepEditor => "workbench.action.keepEditor",
        }
    }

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
