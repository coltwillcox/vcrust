//! Every action, by name and key: the command palette (Ctrl+Shift+P) and
//! the keyboard shortcuts list (Ctrl+K Ctrl+S) show them, titled as VS Code
//! titles its own.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    NewFile,
    Save,
    SaveAs,
    SaveAll,
    CloseEditor,
    Quit,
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
    ShowSourceControl,
    FindInFiles,
    GoBack,
    GoForward,
    FocusEditor,
    FocusSecondGroup,
    FocusThirdGroup,
    SplitEditor,
    SplitEditorDown,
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
    ShowAllCommands,
    KeyboardShortcuts,
    OpenSettings,
}

impl Command {
    /// Every command, in the order the keyboard shortcuts list shows them.
    pub const ALL: [Self; 51] = [
        Self::ShowAllCommands,
        Self::KeyboardShortcuts,
        Self::OpenSettings,
        Self::QuickOpen,
        Self::GoToLine,
        Self::GoBack,
        Self::GoForward,
        Self::NewFile,
        Self::Save,
        Self::SaveAs,
        Self::SaveAll,
        Self::CloseEditor,
        Self::Quit,
        Self::NextEditor,
        Self::PreviousEditor,
        Self::ToggleSidebar,
        Self::ShowExplorer,
        Self::ExplorerNewFile,
        Self::ExplorerNewFolder,
        Self::ExplorerRename,
        Self::ExplorerDelete,
        Self::ExplorerCollapse,
        Self::ShowSourceControl,
        Self::FindInFiles,
        Self::FocusEditor,
        Self::FocusSecondGroup,
        Self::FocusThirdGroup,
        Self::SplitEditor,
        Self::SplitEditorDown,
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
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::NewFile => "File: New Untitled Text File",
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
            Self::FindInFiles => "Search: Find in Files",
            Self::GoBack => "Go Back",
            Self::GoForward => "Go Forward",
            Self::FocusEditor => "View: Focus First Editor Group",
            Self::FocusSecondGroup => "View: Focus Second Editor Group",
            Self::FocusThirdGroup => "View: Focus Third Editor Group",
            Self::SplitEditor => "View: Split Editor",
            Self::SplitEditorDown => "View: Split Editor Down",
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
            Self::ShowAllCommands => "Show All Commands",
            Self::KeyboardShortcuts => "Preferences: Open Keyboard Shortcuts",
            Self::OpenSettings => "Preferences: Open User Settings (JSON)",
        }
    }

    /// The key, as KEYS.md names it; empty for commands without one.
    pub fn key(self) -> &'static str {
        match self {
            Self::NewFile => "Ctrl+N",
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
            Self::ExplorerNewFile | Self::ExplorerNewFolder | Self::ExplorerCollapse => "",
            Self::ExplorerRename => "F2",
            Self::ExplorerDelete => "Delete",
            Self::ShowSourceControl => "Ctrl+Shift+G",
            Self::FindInFiles => "Ctrl+Shift+F",
            Self::GoBack => "Alt+Left",
            Self::GoForward => "Alt+Right",
            Self::FocusEditor => "Ctrl+1",
            Self::FocusSecondGroup => "Ctrl+2",
            Self::FocusThirdGroup => "Ctrl+3",
            Self::SplitEditor => "Ctrl+\\",
            Self::SplitEditorDown => "Ctrl+K Ctrl+\\",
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
            Self::DeleteLine => "Ctrl+Shift+K",
            Self::MoveLineUp => "Alt+Up",
            Self::MoveLineDown => "Alt+Down",
            Self::CopyLineUp => "Shift+Alt+Up",
            Self::CopyLineDown => "Shift+Alt+Down",
            Self::InsertLineBelow => "Ctrl+Enter",
            Self::InsertLineAbove => "Ctrl+Shift+Enter",
            Self::IndentLine => "Tab",
            Self::OutdentLine => "Shift+Tab",
            Self::ChangeLineEnding => "",
            Self::ShowAllCommands => "Ctrl+Shift+P",
            Self::KeyboardShortcuts => "Ctrl+K Ctrl+S",
            Self::OpenSettings => "Ctrl+,",
        }
    }

    /// Whether it works on the text: it needs an open file, and the editor
    /// gets the focus.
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
        )
    }
}

/// Where every word of `query` (ignoring case) is in `text`, as char
/// indexes; `None` if a word is not there.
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
