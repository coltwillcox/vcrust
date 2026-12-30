//! Running commands, from keys, menus and the Command Palette.

use crate::editor::BreakpointField;
use crate::{
    commands::Command,
    editor::Resolution,
    explorer::{self},
    git::{self, Op},
    icons::Activity,
    quick::QuickOpen,
    settings,
};

use super::{
    App, CommitAction, Focus, OutlineSort, ScmButton, StatusItem, TabsToClose, TapeFlash,
    groups::GroupMove,
};

impl App {
    /// Runs a palette or shortcuts list command.
    pub(super) fn run_command(&mut self, command: Command) {
        if command.edits() {
            if self.workspace.active().is_none() {
                self.message = Some(format!("{}: open a file first", command.title()));
                return;
            }
            self.focus = Focus::Editor;
        }
        if command.changes_text() && self.refuse_read_only() {
            return;
        }
        match command {
            Command::NewFile => {
                self.workspace.new_untitled();
                self.focus = Focus::Editor;
            }
            Command::Save => self.save(),
            Command::SaveAs => self.open_save_as(),
            Command::SaveAll => self.save_all(),
            Command::CloseEditor => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, None);
                }
            }
            Command::Quit => self.quit(false),
            Command::OpenFile => self.browse_for_file(),
            Command::OpenFolder => self.browse_for_folder(),
            Command::OpenRecent => self.pick_recent_folder(),
            Command::QuickOpen => self.open_quick(""),
            Command::GoToLine => self.open_quick(":"),
            Command::ShowAllCommands => self.open_quick(">"),
            Command::KeyboardShortcuts => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            Command::NextEditor | Command::PreviousEditor => {
                let delta = if command == Command::NextEditor {
                    1
                } else {
                    -1
                };
                self.workspace.cycle(delta);
                self.reveal_active();
            }
            Command::ToggleSidebar => self.toggle_sidebar(),
            Command::ShowExplorer => self.show_explorer(),
            Command::ShowSourceControl => self.show_view(Activity::SourceControl),
            Command::ShowOutline => self.show_view(Activity::Outline),
            Command::ShowBookmarks => self.show_view(Activity::Bookmarks),
            Command::ShowRunAndDebug => self.show_view(Activity::Run),
            Command::AddWatchExpression => self.add_watch_expression(),
            Command::AddToWatch => self.add_to_watch(),
            Command::EditWatchExpression => self.edit_watch_expression(),
            Command::RemoveWatchExpression => self.remove_watch_expression(),
            Command::RemoveAllWatchExpressions => self.remove_all_watch_expressions(),
            Command::CopyValue => self.copy_value(),
            Command::SetValue => self.set_value(),
            Command::OutlineFollowCursor => self.toggle_outline_follow(),
            Command::OutlineSortByPosition => self.sort_outline(OutlineSort::Position),
            Command::OutlineSortByName => self.sort_outline(OutlineSort::Name),
            Command::OutlineSortByCategory => self.sort_outline(OutlineSort::Category),
            Command::GoToSymbol => self.go_to_symbol(),
            Command::GoToWorkspaceSymbol => self.open_quick("#"),
            Command::ShowCodeLensCommands => self.show_code_lens_commands(),
            Command::ToggleBookmark => self.toggle_bookmark(),
            Command::NextBookmark => self.jump_to_bookmark(true),
            Command::PreviousBookmark => self.jump_to_bookmark(false),
            Command::ListBookmarks => self.list_bookmarks(),
            Command::ClearBookmarks => self.clear_bookmarks(),
            Command::BookmarksGoTo => self.go_to_bookmark_row(true),
            Command::BookmarksOpenToSide => self.open_bookmark_to_side(),
            Command::BookmarksCopyLocation => self.copy_bookmark_location(),
            Command::BookmarksRemove => self.remove_selected_bookmark(),
            Command::ClearAllBookmarks => self.clear_all_bookmarks(),
            Command::ToggleBreakpoint => self.toggle_breakpoint(),
            Command::AddConditionalBreakpoint | Command::EditBreakpoint => {
                self.edit_breakpoint(BreakpointField::Condition)
            }
            Command::EditBreakpointHitCount => self.edit_breakpoint(BreakpointField::HitCount),
            Command::AddLogpoint | Command::EditLogpoint => {
                self.edit_breakpoint(BreakpointField::LogMessage)
            }
            Command::ToggleBreakpointEnabled => self.toggle_breakpoint_enabled(),
            Command::EnableAllBreakpoints => self.enable_all_breakpoints(true),
            Command::DisableAllBreakpoints => self.enable_all_breakpoints(false),
            Command::RemoveAllBreakpoints => self.remove_all_breakpoints(),
            Command::CheckDebugAdapter => self.check_debug_adapter(),
            Command::StartDebugging => self.start_debugging(),
            Command::ContinueDebugging => {
                if !self.dap.resume() {
                    self.message = Some("Not paused".into());
                }
            }
            Command::SelectAndStartDebugging => self.select_and_start_debugging(),
            Command::StopDebugging => self.stop_debugging(),
            Command::RestartDebugging => self.restart_debugging(),
            Command::PauseDebugging => self.pause_debugging(),
            Command::StepOver => self.debug_step(crate::dap::Step::Over),
            Command::StepInto => self.debug_step(crate::dap::Step::Into),
            Command::StepOut => self.debug_step(crate::dap::Step::Out),
            Command::ToggleDebugConsole => self.toggle_debug_console(),
            Command::InsertSnippet => self.pick_snippet(),
            Command::ConfigureSnippets => self.configure_snippets(),
            Command::Fold | Command::Unfold | Command::ToggleFold => {
                if let Some(ed) = self.workspace.active_mut() {
                    let done = match command {
                        Command::Fold => ed.fold(),
                        Command::Unfold => ed.unfold(),
                        _ => ed.toggle_fold(),
                    };
                    if !done {
                        self.message = Some("No region to fold or unfold here".into());
                    }
                }
            }
            Command::FoldAll => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.fold_all();
                }
            }
            Command::UnfoldAll => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.unfold_all();
                }
            }
            Command::ExplorerNewFile => self.explorer_action(explorer::Action::NewFile),
            Command::ExplorerNewFolder => self.explorer_action(explorer::Action::NewFolder),
            Command::ExplorerCollapse => self.explorer_action(explorer::Action::CollapseAll),
            Command::ExplorerRename => self.open_rename(),
            Command::ExplorerDelete => self.ask_delete(),
            Command::FindInFiles => self.open_search(),
            Command::OpenSettings => self.open_settings_editor(),
            Command::OpenWorkspaceSettings => {
                self.show_settings_of(crate::settings::File::Workspace)
            }
            Command::OpenWorkspaceSettingsJson => self.open_workspace_settings_json(),
            Command::SelectTheme => self.pick_theme(),
            Command::ShowAbout => {
                self.quick = None;
                self.prompt = None;
                self.menu = None;
                self.about = Some(crate::about::About::new(self.keyboard_enhanced));
            }
            Command::OpenSettingsJson => self.open_settings_json(),
            Command::ResetSettings => self.ask_reset_settings(),
            Command::OpenKeybindings => self.open_keybindings(),
            Command::ToggleMinimap => {
                let on = settings::current().minimap;
                self.set_setting("editor.minimap.enabled", Some((!on).into()));
            }
            Command::ToggleColumnHighlight => {
                let on = settings::current().column_highlight;
                self.set_setting("vcrust.columnHighlight", Some((!on).into()));
            }
            Command::ToggleZenMode => self.toggle_zen(),
            Command::ToggleWordWrap => self.toggle_word_wrap(),
            Command::KeepEditor => {
                if let Some(tab) = self.workspace.active_index() {
                    self.workspace.keep(tab);
                }
            }
            Command::ToggleBlame => {
                let on = settings::current().blame;
                self.set_setting("git.blame.editorDecoration.enabled", Some((!on).into()));
            }
            Command::ToggleTerminal => self.toggle_terminal(),
            Command::ToggleMaximizedPanel => self.toggle_maximized_panel(),
            Command::ShowNotifications => self.show_notifications(),
            Command::ClearNotifications => self.clear_notifications(),
            Command::ToggleMaximizeEditorGroup => self.toggle_zoom(),
            // From Source Control: its selected file.
            Command::OpenChanges if self.scm_file_focused() => self.open_selected_change(true),
            Command::OpenFileOfDiff if self.scm_file_focused() => {
                if let Some((change, _)) = self.scm.selected_file() {
                    self.open_file(change.path, true);
                }
            }
            Command::OpenChanges => self.open_changes(),
            Command::OpenFileOfDiff => self.open_file_of_diff(),
            Command::ToggleInlineDiff => self.diff_inline = !self.diff_inline,
            Command::MarkdownPreview => self.open_markdown_preview(false),
            Command::MarkdownPreviewToSide => self.open_markdown_preview(true),
            Command::NextChange => self.go_to_change(true),
            Command::PreviousChange => self.go_to_change(false),
            Command::NewTerminal => self.new_terminal(),
            Command::KillTerminal => self.kill_terminal(),
            Command::GoBack => self.navigate(false),
            Command::GoForward => self.navigate(true),
            Command::FocusEditor => self.focus_group(0),
            Command::FocusSecondGroup => self.focus_group(1),
            Command::FocusThirdGroup => self.focus_group(2),
            Command::SplitEditor => self.split(false),
            Command::SplitEditorDown => self.split(true),
            Command::SplitEditorLeft => self.split_to(false, false),
            Command::SplitEditorUp => self.split_to(true, false),
            Command::MoveEditorToNextGroup => self.move_editor(GroupMove::Next),
            Command::MoveEditorToPreviousGroup => self.move_editor(GroupMove::Previous),
            Command::MoveEditorToNewGroup => self.move_editor(GroupMove::New),
            Command::ChangeLineEnding => self.click_status_item(StatusItem::LineEnding),
            Command::ChangeEncoding => self.click_status_item(StatusItem::Encoding),
            Command::GitCommit => self.commit(),
            Command::GitCheckout => self.pick_branch(false),
            Command::GitCreateBranch => self.pick_branch(true),
            Command::GitPush => self.run_git(Op::Push),
            Command::GitPull => self.run_git(Op::Pull),
            Command::GitFetch => self.run_git(Op::Fetch),
            Command::GitSync => self.run_git(Op::Sync),
            Command::GitPublish => self.run_git(Op::Publish),
            Command::FocusGraph => self.focus_graph(),
            Command::GitCopyCommitId => self.copy_commit(false),
            Command::GitCopyCommitMessage => self.copy_commit(true),
            Command::GitViewFileHistory => self.view_file_history(),
            Command::GitCheckoutDetached => self.commit_action(CommitAction::CheckoutDetached),
            Command::GitCreateBranchFrom => self.commit_action(CommitAction::CreateBranch),
            Command::GitCherryPick => self.commit_action(CommitAction::CherryPick),
            Command::GitRevertCommit => self.commit_action(CommitAction::Revert),
            Command::GitStash => self.ask_stash(),
            Command::GitStashPop => self.pick_stash(git::StashAction::Pop),
            Command::GitStashApply => self.pick_stash(git::StashAction::Apply),
            Command::GitStashDrop => self.pick_stash(git::StashAction::Drop),
            Command::MergeAcceptCurrent => self.accept_conflict(Resolution::Current, false),
            Command::MergeAcceptIncoming => self.accept_conflict(Resolution::Incoming, false),
            Command::MergeAcceptBoth => self.accept_conflict(Resolution::Both, false),
            Command::MergeAcceptAllCurrent => self.accept_conflict(Resolution::Current, true),
            Command::MergeAcceptAllIncoming => self.accept_conflict(Resolution::Incoming, true),
            Command::MergeAcceptAllBoth => self.accept_conflict(Resolution::Both, true),
            Command::MergeNext => self.go_to_conflict(true),
            Command::MergePrevious => self.go_to_conflict(false),
            Command::MergeCompare => self.compare_conflicts(),
            Command::GitStage => self.stage_target(),
            Command::GitUnstage => self.unstage_target(),
            Command::GitDiscard => self.discard_target(),
            Command::GitStageAll => self.click_scm(ScmButton::StageAll),
            Command::GitUnstageAll => self.click_scm(ScmButton::UnstageAll),
            Command::GitDiscardAll => self.click_scm(ScmButton::DiscardAll),
            Command::GitStageRanges => self.stage_hunks(None),
            Command::GitUnstageRanges => self.unstage_ranges(),
            Command::GoToDefinition => self.go_to_definition(),
            Command::PeekDefinition => self.peek_definition(),
            Command::ExpandSelection => self.expand_selection(),
            Command::ShrinkSelection => self.shrink_selection(),
            Command::FindReferences => self.find_references(),
            Command::ShowCallHierarchy => self.show_call_hierarchy(),
            Command::RenameSymbol => self.rename_symbol(),
            Command::QuickFix => self.quick_fix(),
            Command::FormatDocument => {
                self.format_document(false);
            }
            Command::TriggerSuggest => self.trigger_suggest(),
            Command::TriggerParameterHints => self.request_signature(),
            Command::ShowHover => self.show_hover_at_cursor(),
            Command::NextProblem => self.go_to_problem(true),
            Command::PreviousProblem => self.go_to_problem(false),
            Command::ToggleProblems => self.toggle_problems(),
            Command::GitRevertRanges => self.revert_hunks(None),
            Command::CloseOtherEditors => self.close_tabs(TabsToClose::Others),
            Command::CloseEditorsToRight => self.close_tabs(TabsToClose::ToTheRight),
            Command::CloseAllEditors => self.close_tabs(TabsToClose::All),
            Command::CloseSavedEditors => self.close_tabs(TabsToClose::Saved),
            Command::CopyPath => self.copy_active_path(false),
            Command::CopyRelativePath => self.copy_active_path(true),
            Command::ReopenClosedEditor => self.reopen_closed_editor(),
            Command::ChangeLanguageMode => self.pick_language(),
            Command::IndentUsingSpaces | Command::IndentUsingTabs => {
                let spaces = command == Command::IndentUsingSpaces;
                if let Some(ed) = self.workspace.active_mut() {
                    ed.set_indent_spaces(spaces);
                }
            }
            Command::ConvertIndentationToSpaces | Command::ConvertIndentationToTabs => {
                let spaces = command == Command::ConvertIndentationToSpaces;
                if let Some(ed) = self.workspace.active_mut() {
                    let lines = ed.convert_indentation(spaces);
                    let noun = if lines == 1 { "line" } else { "lines" };
                    self.message = Some(format!("Converted the indentation of {lines} {noun}"));
                }
            }
            Command::ChangeTabSize => self.pick_tab_size(),
            Command::SearchRefresh => self.start_search(),
            Command::SearchClear => {
                self.search.query = crate::field::Field::new("");
                self.start_search();
            }
            Command::ReplaceInFiles => self.open_replace_in_files(),
            Command::SearchReplace => self.replace_selected(),
            Command::SearchReplaceAll => {
                self.replace_in_files(crate::search::Scope::All);
            }
            Command::SearchCollapseAll => self.search.toggle_all(),
            Command::GitRefresh => {
                self.refresh_git();
                self.graph.reload(&self.git);
            }
            Command::ProblemsGoTo => self.click_problem(self.panel.problem_selected),
            Command::ProblemsCopyMessage => self.copy_problem_message(),
            Command::ExplorerCut => self.copy_entry(true),
            Command::ExplorerCopy => self.copy_entry(false),
            Command::ExplorerPaste => self.paste_entry(),
            Command::ExplorerOpenToSide => self.open_to_side(),
            Command::RevealInExplorer => self.reveal_in_explorer(),
            _ => self.run_edit_command(command),
        }
    }

    /// Commands on the active file's text.
    fn run_edit_command(&mut self, command: Command) {
        // Diffs draw no other carets.
        let carets = self.workspace.active_diff().is_none();
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match command {
            Command::Undo => {
                if ed.undo() {
                    self.tape_flash = TapeFlash::Rewind.start();
                }
            }
            Command::Redo => {
                if ed.redo() {
                    self.tape_flash = TapeFlash::FastForward.start();
                }
            }
            Command::Cut => self.clipboard.copy(ed.cut_carets()),
            Command::Copy => self.clipboard.copy(ed.copy_carets()),
            Command::Paste => {
                if let Some(clip) = self.clipboard.paste() {
                    ed.paste_carets(&clip);
                }
            }
            Command::SelectAll => ed.select_all(),
            Command::Find => self.find.open(ed, false),
            Command::Replace => self.find.open(ed, true),
            Command::FindNext | Command::FindPrevious => {
                if !self.find.visible {
                    self.find.open(ed, false);
                }
                self.find.step(ed, command == Command::FindNext);
            }
            Command::ToggleComment => ed.toggle_comment(),
            Command::GoToBracket => ed.go_to_bracket(),
            Command::AddSelectionToNextFindMatch if carets => {
                ed.add_next_match();
            }
            Command::SelectHighlights if carets => {
                ed.select_all_matches();
            }
            Command::InsertCursorAbove if carets => ed.add_caret_vertical(true),
            Command::InsertCursorBelow if carets => ed.add_caret_vertical(false),
            Command::ColumnSelectUp if carets => ed.column_select_by(-1, 0),
            Command::ColumnSelectDown if carets => ed.column_select_by(1, 0),
            Command::ColumnSelectLeft if carets => ed.column_select_by(0, -1),
            Command::ColumnSelectRight if carets => ed.column_select_by(0, 1),
            Command::ColumnSelectPageUp if carets => {
                let page = ed.viewport_height() as isize;
                ed.column_select_by(-page, 0)
            }
            Command::ColumnSelectPageDown if carets => {
                let page = ed.viewport_height() as isize;
                ed.column_select_by(page, 0)
            }
            Command::DeleteLine => ed.delete_lines(),
            Command::MoveLineUp => ed.move_lines(true),
            Command::MoveLineDown => ed.move_lines(false),
            Command::CopyLineUp => ed.copy_lines(false),
            Command::CopyLineDown => ed.copy_lines(true),
            Command::InsertLineBelow => ed.insert_line(true),
            Command::InsertLineAbove => ed.insert_line(false),
            Command::IndentLine => ed.indent_lines(),
            Command::OutdentLine => ed.outdent(),
            _ => {}
        }
    }
}
