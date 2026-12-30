//! Key dispatch: overlays first (Quick Open, prompt, terminal, user bindings,
//! chords), then workbench keys, then the focused part.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, TapeFlash, key_changes_text};
use crate::{
    commands::Command, diff::DiffKind, editor::Editor, history::EditKind, icons::Activity,
    quick::QuickOpen,
};

impl App {
    pub(super) fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        self.hover = None;
        if self.quick.is_some() {
            return self.on_quick_key(key);
        }
        if self.prompt.is_some() {
            return self.on_prompt_key(key);
        }
        if self.menu.is_some() {
            return self.on_menu_key(key);
        }
        if self.about.is_some() {
            return self.on_about_key(key);
        }
        if !self.chord && self.zen_escape(&key) {
            return;
        }
        if self.location_peek.is_some()
            && self.focus == Focus::Editor
            && self.on_location_peek_key(key)
        {
            return;
        }
        if self.focus == Focus::Terminal && self.on_terminal_key(key) {
            return;
        }
        if self.on_user_key(key) {
            self.chord = false;
            return;
        }
        if std::mem::take(&mut self.chord) {
            return self.on_chord_key(key);
        }
        let quit_armed = std::mem::take(&mut self.quit_armed);
        let close_armed = self.close_armed.take();
        if self.on_workbench_key(key, quit_armed, close_armed) {
            return;
        }
        if self.focus == Focus::Editor && self.workspace.settings_active() {
            return self.on_settings_key(key);
        }
        if self.focus == Focus::Editor && self.workspace.markdown_active() {
            return self.on_markdown_key(key);
        }
        if self.focus == Focus::Editor && self.on_find_key(key) {
            return;
        }
        match self.focus {
            Focus::Terminal if self.panel.problems => self.on_problems_key(key),
            Focus::Terminal if self.panel.console => self.on_console_key(key),
            Focus::Terminal => {}
            Focus::Sidebar => match self.sidebar_view {
                Activity::Search => self.on_search_key(key),
                Activity::SourceControl => self.on_scm_key(key),
                Activity::Explorer => self.on_explorer_key(key),
                Activity::Outline => self.on_outline_key(key),
                Activity::Bookmarks => self.on_bookmarks_key(key),
                Activity::Run => self.on_run_key(key),
            },
            Focus::Editor => {
                if self.on_popup_key(key) || self.on_snippet_key(key) || self.on_language_key(key) {
                    return;
                }
                self.on_editor_key(key);
                self.after_editor_key(key);
            }
        }
    }

    /// Menu: arrows, Home, End move; Enter or Space runs; Esc closes.
    fn on_menu_key(&mut self, key: KeyEvent) {
        let Some(menu) = &mut self.menu else {
            return;
        };
        match key.code {
            KeyCode::Down => menu.step(true),
            KeyCode::Up => menu.step(false),
            KeyCode::Home | KeyCode::PageUp => menu.select_end(true),
            KeyCode::End | KeyCode::PageDown => menu.select_end(false),
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(action) = menu.chosen_action() {
                    self.menu = None;
                    self.run_code_action(action);
                } else if let Some(action) = menu.chosen_tape_action() {
                    self.menu = None;
                    self.tape_action(action);
                } else if let Some(command) = menu.chosen() {
                    self.menu = None;
                    self.run_command(command);
                }
            }
            KeyCode::Esc => self.menu = None,
            _ => {}
        }
    }

    /// About: arrows and Tab move; Enter or Space presses; Esc closes.
    fn on_about_key(&mut self, key: KeyEvent) {
        let Some(about) = &mut self.about else {
            return;
        };
        match key.code {
            KeyCode::Right | KeyCode::Tab => about.step(true),
            KeyCode::Left | KeyCode::BackTab => about.step(false),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let button = about.button;
                self.press_about(button);
            }
            KeyCode::Esc => self.about = None,
            _ => {}
        }
    }

    /// Copy copies the text; both buttons close.
    pub(super) fn press_about(&mut self, button: usize) {
        let Some(about) = self.about.take() else {
            return;
        };
        if crate::about::BUTTONS[button] == "Copy" {
            self.clipboard.copy(crate::clipboard::Clip {
                text: about.text(),
                linewise: false,
            });
            self.message = Some("About: copied to the clipboard".into());
        }
    }

    /// Language keys: F12, Shift+F12, Shift+Alt+H, F2, Ctrl+., Shift+Alt+F, F8 /
    /// Shift+F8.
    fn on_language_key(&mut self, key: KeyEvent) -> bool {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::F(12) if shift => self.find_references(),
            // Shift+Alt+H: terminals send `H` with Alt, kitty `h` with both.
            KeyCode::Char('h' | 'H')
                if alt && !ctrl && (shift || key.code == KeyCode::Char('H')) =>
            {
                self.show_call_hierarchy()
            }
            KeyCode::F(12) if alt => self.peek_definition(),
            KeyCode::F(12) => self.go_to_definition(),
            KeyCode::F(2) if !shift && !alt && !ctrl => self.rename_symbol(),
            // Distinct from `.` with the kitty protocol.
            KeyCode::Char('.') if ctrl && !alt => self.quick_fix(),
            // Next / previous merge conflict.
            KeyCode::F(8) if alt => self.go_to_conflict(!shift),
            KeyCode::F(8) => self.go_to_problem(!shift),
            // Ctrl+Shift+[ / ] (kitty only: legacy sends Ctrl+[ as Esc).
            KeyCode::Char('[' | '{') if ctrl && (shift || key.code == KeyCode::Char('{')) => {
                self.run_command(crate::commands::Command::Fold)
            }
            KeyCode::Char(']' | '}') if ctrl && (shift || key.code == KeyCode::Char('}')) => {
                self.run_command(crate::commands::Command::Unfold)
            }
            // Ctrl+Alt+[ / ], where kitty keeps Ctrl+Shift+[ / ].
            KeyCode::Char('[') if ctrl && alt => self.run_command(crate::commands::Command::Fold),
            KeyCode::Char(']') if ctrl && alt => self.run_command(crate::commands::Command::Unfold),
            KeyCode::Char('f' | 'F') if shift && alt && !ctrl => {
                self.format_document(false);
            }
            KeyCode::Right if shift && alt && !ctrl => self.expand_selection(),
            KeyCode::Left if shift && alt && !ctrl => self.shrink_selection(),
            _ => return false,
        }
        true
    }

    /// Global keys. Returns whether handled.
    fn on_workbench_key(
        &mut self,
        key: KeyEvent,
        quit_armed: bool,
        close_armed: Option<usize>,
    ) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            // Ctrl+K starts a chord. Legacy terminals send Ctrl+Shift+K as
            // Ctrl+K; use Ctrl+K K there. Ctrl+Alt+K deletes lines.
            KeyCode::Char('k') if ctrl && !shift && !alt => {
                self.chord = true;
                self.message =
                    Some("(Ctrl+K) was pressed. Waiting for second key of chord...".into());
            }
            KeyCode::Char('q') if ctrl => self.quit(quit_armed),
            // Not in the terminal (shell history search).
            KeyCode::Char('r') if ctrl && !alt && self.focus != Focus::Terminal => {
                self.pick_recent_folder()
            }
            KeyCode::Char('z' | 'Z') if alt && !ctrl => {
                self.run_command(crate::commands::Command::ToggleWordWrap)
            }
            // Restart, as VS Code's (Ctrl+K F5 where kitty keeps it).
            KeyCode::F(5) if ctrl && shift && !alt && self.debug_key_ok() => {
                self.restart_debugging()
            }
            // Next / previous change.
            KeyCode::F(5) if alt && self.focus == Focus::Editor => self.go_to_change(!shift),
            // The debugger's, as VS Code's; in a shell only while debugging
            // (htop and mc want them).
            KeyCode::F(5 | 11) | KeyCode::F(6 | 10)
                if !ctrl
                    && !alt
                    && (!shift || matches!(key.code, KeyCode::F(5 | 11)))
                    && self.debug_key_ok() =>
            {
                match (key.code, shift) {
                    (KeyCode::F(5), false) => self.start_debugging(),
                    (KeyCode::F(5), true) => self.stop_debugging(),
                    (KeyCode::F(6), false) => self.pause_debugging(),
                    (KeyCode::F(10), false) => self.debug_step(crate::dap::Step::Over),
                    (KeyCode::F(11), false) => self.debug_step(crate::dap::Step::Into),
                    (KeyCode::F(11), true) => self.debug_step(crate::dap::Step::Out),
                    _ => return false,
                }
            }
            // Shift+F10 / Menu: editor menu at the cursor.
            KeyCode::F(10) | KeyCode::Menu
                if self.focus == Focus::Editor
                    && (shift || key.code == KeyCode::Menu)
                    && let Some(cell) = self.view.cursor_cell =>
            {
                self.menu = Some(crate::menu::Menu::editor((cell.x, cell.y + 1)));
            }
            // Ctrl+Shift+` (kitty; Ctrl+Alt+` where kitty keeps it) adds a
            // shell; Ctrl+` (legacy: Ctrl+Space) toggles the panel.
            KeyCode::Char('`' | '~') if ctrl && (shift || alt) => self.new_terminal(),
            KeyCode::Char('`') if ctrl => self.toggle_terminal(),
            // Only legacy terminals mean Ctrl+` by it; with kitty's protocol
            // it's Ctrl+Space, for the editor's suggestions and signature.
            KeyCode::Char(' ') if ctrl && !self.keyboard_enhanced => self.toggle_terminal(),
            // Ctrl+Shift+S needs kitty; Ctrl+Alt+S works anywhere.
            KeyCode::Char('s' | 'S') if ctrl && (alt || shift) => self.open_save_as(),
            KeyCode::Char('s') if ctrl => self.save(),
            // Legacy terminals send Ctrl+Shift+P as Ctrl+P; type `>` or press
            // F1 there.
            // Ctrl+Alt+P where kitty keeps Ctrl+Shift+P (F1 works too).
            KeyCode::Char('p' | 'P') if ctrl && (shift || alt) => self.open_quick(">"),
            KeyCode::F(1) => self.open_quick(">"),
            // Ctrl+, (kitty).
            KeyCode::Char(',') if ctrl => self.open_settings_editor(),
            KeyCode::Char('f' | 'F') if ctrl && shift => self.open_search(),
            // Ctrl+Shift+H needs kitty with its scrollback shortcut unmapped
            // (legacy terminals send it as Ctrl+H); Ctrl+Alt+H works in kitty.
            KeyCode::Char('h' | 'H') if ctrl && (shift || alt) => self.open_replace_in_files(),
            KeyCode::Char('p') if ctrl && !alt => self.open_quick(""),
            KeyCode::Char('g') if ctrl && !alt && !shift => self.open_quick(":"),
            KeyCode::Char('o') if ctrl && !alt && !shift => self.browse_for_file(),
            KeyCode::Char('n') if ctrl => {
                self.workspace.new_untitled();
                self.focus = Focus::Editor;
            }
            KeyCode::Char('b') if ctrl && !alt => self.toggle_sidebar(),
            // Bookmarks, as VS Code's Bookmarks extension, Ctrl+Alt+B
            // toggling (Ctrl+Alt+K deletes lines here).
            KeyCode::Char('b' | 'B') if ctrl && alt && self.focus == Focus::Editor => {
                self.toggle_bookmark()
            }
            KeyCode::F(9) if !ctrl && !alt && !shift && self.focus == Focus::Editor => {
                self.toggle_breakpoint()
            }
            KeyCode::Char('l' | 'L') if ctrl && alt && self.focus == Focus::Editor => {
                self.jump_to_bookmark(true)
            }
            KeyCode::Char('j' | 'J') if ctrl && alt && self.focus == Focus::Editor => {
                self.jump_to_bookmark(false)
            }
            KeyCode::Left | KeyCode::Right if alt && !ctrl && !shift => {
                self.navigate(key.code == KeyCode::Right);
            }
            // Ctrl+Alt+Right / Left: the tab into the next / previous group.
            KeyCode::Right if ctrl && alt && !shift && self.focus == Focus::Editor => {
                self.run_command(crate::commands::Command::MoveEditorToNextGroup)
            }
            KeyCode::Left if ctrl && alt && !shift && self.focus == Focus::Editor => {
                self.run_command(crate::commands::Command::MoveEditorToPreviousGroup)
            }
            // Ctrl+Shift+E.
            KeyCode::Char('0') if ctrl => self.show_explorer(),
            KeyCode::Char('e' | 'E') if ctrl && (shift || alt) => self.show_explorer(),
            // Ctrl+Shift needs kitty, with its own unmapped; Ctrl+Alt is kept
            // free by kitty.
            KeyCode::Char('g' | 'G') if ctrl && (shift || alt) => {
                self.show_view(Activity::SourceControl)
            }
            KeyCode::Char('d' | 'D') if ctrl && (shift || alt) => self.show_view(Activity::Run),
            KeyCode::Char('o' | 'O') if ctrl && (shift || alt) => self.go_to_symbol(),
            // VS Code's Ctrl+T; Ctrl+T itself reopens a closed editor here,
            // as kitty keeps Ctrl+Shift+T.
            KeyCode::Char('t' | 'T') if ctrl && alt => self.open_quick("#"),
            // Needs kitty, or use the palette.
            KeyCode::Char('m' | 'M') if ctrl && shift => self.toggle_problems(),
            // Ctrl+1..3 focus a group (2 and 3 need kitty); one past the last
            // splits.
            // Ctrl+Shift+1 in the Search view replaces.
            KeyCode::Char('1')
                if ctrl
                    && shift
                    && self.focus == Focus::Sidebar
                    && self.sidebar_view == Activity::Search
                    && self.search.replacing =>
            {
                return false;
            }
            KeyCode::Char(c @ '1'..='3') if ctrl => self.focus_group(c as usize - '1' as usize),
            // Ctrl+\ (kitty; legacy sends Ctrl+4, go to bracket).
            KeyCode::Char('\\') if ctrl && !shift => self.split(false),
            // Ctrl+Shift+T; legacy terminals send it as Ctrl+T, and kitty
            // keeps it for its own tabs, so Ctrl+T too.
            KeyCode::Char('t' | 'T') if ctrl && !alt => self.reopen_closed_editor(),
            KeyCode::Char('w') if ctrl => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, close_armed);
                }
            }
            // Ctrl+Tab needs kitty; Ctrl+PgUp/PgDn work anywhere.
            KeyCode::PageUp | KeyCode::BackTab if ctrl => {
                self.workspace.cycle(-1);
                self.reveal_active();
            }
            KeyCode::PageDown | KeyCode::Tab if ctrl => {
                self.workspace.cycle(1);
                self.reveal_active();
            }
            // Alt+1..8: that tab; Alt+9: the last.
            KeyCode::Char(c @ '1'..='9') if alt => {
                let count = self.workspace.tab_count();
                let index = match c {
                    '9' => count.saturating_sub(1),
                    _ => c as usize - '1' as usize,
                };
                self.workspace.activate(index);
                self.reveal_active();
            }
            _ => return false,
        }
        true
    }

    /// Explorer navigation and file operations.
    fn on_explorer_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let ex = &mut self.explorer;
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Up => ex.move_selection(-1),
            KeyCode::Down => ex.move_selection(1),
            KeyCode::PageUp => ex.page(-1),
            KeyCode::PageDown => ex.page(1),
            KeyCode::Home => ex.select_first(),
            KeyCode::End => ex.select_last(),
            KeyCode::Right => ex.expand_or_enter(),
            KeyCode::Left => ex.collapse_or_leave(),
            KeyCode::F(2) => self.open_rename(),
            KeyCode::Delete => self.ask_delete(),
            KeyCode::Char('c') if ctrl => self.copy_entry(false),
            KeyCode::Char('x') if ctrl => self.copy_entry(true),
            KeyCode::Char('v') if ctrl => self.paste_entry(),
            KeyCode::Char('z') if ctrl => self.undo_file_op(),
            KeyCode::Enter if ctrl => self.open_to_side(),
            // Shift+F10 / Menu: the entry's menu.
            KeyCode::F(10) | KeyCode::Menu
                if key.modifiers.contains(KeyModifiers::SHIFT) || key.code == KeyCode::Menu =>
            {
                if let Some(index) = ex.selected_index() {
                    let list = self.view.sidebar_list;
                    let row = index.saturating_sub(ex.scroll()) as u16;
                    self.open_explorer_menu((list.x + 2, list.y + row + 1));
                }
            }
            // Enter opens and focuses the editor; Space opens and stays.
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(path) = ex.activate() {
                    self.open_file_preview(path, key.code == KeyCode::Enter);
                }
            }
            _ => {}
        }
    }

    /// Editor keys; the peek and staged diffs go first.
    fn on_editor_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc && self.peek.take().is_some() {
            return;
        }
        if self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            return self.on_staged_diff_key(key);
        }
        if key_changes_text(key) && self.refuse_read_only() {
            return;
        }
        // Diffs draw no other carets.
        let carets = self.workspace.active_diff().is_none();
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        // ◀◀ REW or ▶▶ FF in the badge.
        let mut flash = None;
        match key.code {
            // Ctrl+Shift+Z needs kitty; Ctrl+Y works anywhere.
            KeyCode::Char('z' | 'Z') if ctrl && shift => {
                flash = ed.redo().then_some(TapeFlash::FastForward);
            }
            KeyCode::Char('z') if ctrl => {
                flash = ed.undo().then_some(TapeFlash::Rewind);
            }
            KeyCode::Char('y') if ctrl => {
                flash = ed.redo().then_some(TapeFlash::FastForward);
            }
            KeyCode::Char('a') if ctrl => ed.select_all(),
            // Ctrl+Alt+V: terminals keep VS Code's Ctrl+Shift+V for their paste.
            KeyCode::Char('v' | 'V') if ctrl && alt => {
                self.run_command(crate::commands::Command::MarkdownPreview)
            }
            // Column selection, as VS Code's. Without a box, Left / Right
            // select by word, as kitty keeps Ctrl+Shift+Left / Right.
            KeyCode::Up if carets && ctrl && shift && alt => ed.column_select_by(-1, 0),
            KeyCode::Down if carets && ctrl && shift && alt => ed.column_select_by(1, 0),
            KeyCode::Left if carets && ctrl && shift && alt && ed.has_column_box() => {
                ed.column_select_by(0, -1)
            }
            KeyCode::Right if carets && ctrl && shift && alt && ed.has_column_box() => {
                ed.column_select_by(0, 1)
            }
            KeyCode::PageUp if carets && ctrl && shift && alt => {
                let page = ed.viewport_height() as isize;
                ed.column_select_by(-page, 0);
            }
            KeyCode::PageDown if carets && ctrl && shift && alt => {
                let page = ed.viewport_height() as isize;
                ed.column_select_by(page, 0);
            }
            // Multiple cursors. Ctrl+Shift+Up / Down as VS Code on Linux, where
            // the desktop often takes Ctrl+Alt+arrows.
            KeyCode::Up if carets && ctrl && (alt || shift) => ed.add_caret_vertical(true),
            KeyCode::Down if carets && ctrl && (alt || shift) => ed.add_caret_vertical(false),
            KeyCode::Char('d') if carets && ctrl && !alt && !shift => {
                ed.add_next_match();
            }
            KeyCode::Char('l' | 'L')
                if carets && ctrl && !alt && (shift || key.code == KeyCode::Char('L')) =>
            {
                ed.select_all_matches();
            }
            // VS Code's Change All Occurrences, where kitty keeps Ctrl+Shift+L.
            KeyCode::F(2) if carets && ctrl && !alt && !shift => {
                ed.select_all_matches();
            }
            KeyCode::Up if alt && shift => ed.copy_lines(false),
            KeyCode::Down if alt && shift => ed.copy_lines(true),
            KeyCode::Up if alt => ed.move_lines(true),
            KeyCode::Down if alt => ed.move_lines(false),
            // Ctrl+Shift+K, or Ctrl+Alt+K where kitty keeps it (legacy:
            // Ctrl+K K). Legacy sends Ctrl+/ as Ctrl+7.
            KeyCode::Char('k' | 'K') if ctrl => ed.delete_lines(),
            KeyCode::Char('/' | '7') if ctrl => ed.toggle_comment(),
            // Ctrl+Shift+\ (legacy: Ctrl+4's byte).
            KeyCode::Char('\\' | '|') if ctrl && shift => ed.go_to_bracket(),
            KeyCode::Char('4') if ctrl => ed.go_to_bracket(),
            // Needs kitty.
            // Above with Shift, or Alt (kitty keeps Ctrl+Shift+Enter).
            KeyCode::Enter if ctrl => ed.insert_line(!shift && !alt),
            // Legacy sends Ctrl+Backspace as Ctrl+H; Alt+Backspace for macOS.
            // Edits and moves below run at every caret.
            KeyCode::Backspace if ctrl || alt => {
                ed.each_edit(EditKind::Backspace, |ed, _| ed.delete_word_left())
            }
            KeyCode::Char('h') if ctrl => {
                ed.each_edit(EditKind::Backspace, |ed, _| ed.delete_word_left())
            }
            KeyCode::Delete if ctrl => {
                ed.each_edit(EditKind::Delete, |ed, _| ed.delete_word_right())
            }
            KeyCode::Left if ctrl => ed.each_move(|ed| ed.motion(shift, Editor::move_word_left)),
            KeyCode::Right if ctrl => ed.each_move(|ed| ed.motion(shift, Editor::move_word_right)),
            KeyCode::Char('c') if ctrl => self.clipboard.copy(ed.copy_carets()),
            KeyCode::Char('x') if ctrl => self.clipboard.copy(ed.cut_carets()),
            KeyCode::Char('v') if ctrl => {
                if let Some(clip) = self.clipboard.paste() {
                    ed.paste_carets(&clip);
                }
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                ed.each_edit(EditKind::Typing, |ed, _| ed.insert_char(c))
            }
            KeyCode::Enter => ed.each_edit(EditKind::Other, |ed, _| ed.insert_newline()),
            KeyCode::Tab => ed.each_edit(EditKind::Other, |ed, _| ed.indent()),
            KeyCode::BackTab => ed.each_edit(EditKind::Other, |ed, _| ed.outdent()),
            KeyCode::Backspace => ed.each_edit(EditKind::Backspace, |ed, _| ed.backspace()),
            KeyCode::Delete => ed.each_edit(EditKind::Delete, |ed, _| ed.delete()),
            // The other carets go first, then the selection.
            KeyCode::Esc => {
                if !ed.collapse_carets() {
                    ed.clear_selection();
                }
            }
            // Shift extends the selection.
            KeyCode::Left => ed.each_move(|ed| ed.left(shift)),
            KeyCode::Right => ed.each_move(|ed| ed.right(shift)),
            KeyCode::Up => ed.each_move(|ed| ed.motion(shift, Editor::move_up)),
            KeyCode::Down => ed.each_move(|ed| ed.motion(shift, Editor::move_down)),
            KeyCode::Home if ctrl => {
                ed.each_move(|ed| ed.motion(shift, Editor::move_doc_start));
                flash = Some(TapeFlash::Rewind);
            }
            KeyCode::End if ctrl => {
                ed.each_move(|ed| ed.motion(shift, Editor::move_doc_end));
                flash = Some(TapeFlash::FastForward);
            }
            KeyCode::Home => ed.each_move(|ed| ed.motion(shift, Editor::move_home)),
            KeyCode::End => ed.each_move(|ed| ed.motion(shift, Editor::move_end)),
            KeyCode::PageUp => ed.each_move(|ed| ed.motion(shift, Editor::page_up)),
            KeyCode::PageDown => ed.each_move(|ed| ed.motion(shift, Editor::page_down)),
            _ => {}
        }
        if let Some(flash) = flash {
            self.tape_flash = flash.start();
        }
    }

    /// After Ctrl+K: S saves all, K deletes lines, Esc cancels.
    fn on_chord_key(&mut self, key: KeyEvent) {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            // Stage, revert or unstage the selected changes.
            KeyCode::Char('s' | 'S') if ctrl && alt && self.focus == Focus::Editor => {
                self.stage_hunks(None)
            }
            KeyCode::Char('r' | 'R') if ctrl && self.focus == Focus::Editor => {
                self.revert_hunks(None)
            }
            KeyCode::Char('n' | 'N') if ctrl && self.focus == Focus::Editor => {
                self.unstage_ranges()
            }
            // Toggle fold, fold all, unfold all (legacy sends Ctrl+0 as 0).
            KeyCode::Char('l' | 'L') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::ToggleFold)
            }
            KeyCode::Char('0') if self.focus == Focus::Editor => self.run_command(Command::FoldAll),
            KeyCode::Char('j' | 'J') if ctrl && self.focus == Focus::Editor => {
                self.run_command(Command::UnfoldAll)
            }
            // Hover at the cursor.
            KeyCode::Char('i' | 'I') if ctrl && self.focus == Focus::Editor => {
                self.show_hover_at_cursor()
            }
            KeyCode::Char('s' | 'S') if ctrl => {
                self.quick = Some(QuickOpen::keyboard_shortcuts(self.workspace.root()));
            }
            KeyCode::Char('t' | 'T') if ctrl => self.run_command(Command::SelectTheme),
            KeyCode::Char('o' | 'O') if ctrl => self.run_command(Command::OpenFolder),
            // Restart debugging, where kitty keeps Ctrl+Shift+F5.
            KeyCode::F(5) if !alt => self.run_command(Command::RestartDebugging),
            KeyCode::Char('v' | 'V') if !ctrl => self.run_command(Command::MarkdownPreviewToSide),
            KeyCode::Char('z' | 'Z') if plain => self.run_command(Command::ToggleZenMode),
            // Stash; with Shift (kitty), pop; Alt+Z pops where kitty keeps
            // Ctrl+Shift+Z.
            KeyCode::Char('z' | 'Z') if alt && !ctrl => self.run_command(Command::GitStashPop),
            KeyCode::Char('z' | 'Z')
                if ctrl
                    && (key.modifiers.contains(KeyModifiers::SHIFT)
                        || key.code == KeyCode::Char('Z')) =>
            {
                self.run_command(Command::GitStashPop)
            }
            KeyCode::Char('z') if ctrl => self.run_command(Command::GitStash),
            // File history.
            KeyCode::Char('h' | 'H') if ctrl => self.run_command(Command::GitViewFileHistory),
            // Minimap (kitty; legacy Ctrl+M is Enter), blame.
            KeyCode::Char('m' | 'M') if ctrl => self.run_command(Command::ToggleMinimap),
            KeyCode::Char('b' | 'B') if ctrl => self.run_command(Command::ToggleBlame),
            // File changes.
            KeyCode::Char('d' | 'D') if ctrl => self.run_command(Command::OpenChanges),
            // Compare conflicts.
            KeyCode::Char('c' | 'C')
                if ctrl
                    && !key.modifiers.contains(KeyModifiers::SHIFT)
                    && self.focus == Focus::Editor =>
            {
                self.run_command(Command::MergeCompare)
            }
            // Commit (kitty).
            KeyCode::Enter if ctrl => self.run_command(Command::GitCommit),
            // Pull, push.
            KeyCode::Down if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPull)
            }
            KeyCode::Up if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::GitPush)
            }
            KeyCode::Char('s' | 'S') if plain => self.save_all(),
            KeyCode::Char('w' | 'W') if plain => self.run_command(Command::CloseAllEditors),
            // Find in Files, where kitty keeps Ctrl+Shift+F.
            KeyCode::Char('f' | 'F') if plain => self.run_command(Command::FindInFiles),
            KeyCode::Char('u' | 'U') if plain => self.run_command(Command::CloseSavedEditors),
            // Copy Relative Path: Shift+P, or VS Code's Ctrl+Shift+C where
            // it arrives (kitty's own copy takes it unless unmapped).
            KeyCode::Char('P') if !ctrl && !alt => self.run_command(Command::CopyRelativePath),
            KeyCode::Char('p') if plain && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::CopyRelativePath)
            }
            KeyCode::Char('c' | 'C')
                if ctrl && !alt && key.modifiers.contains(KeyModifiers::SHIFT) =>
            {
                self.run_command(Command::CopyRelativePath)
            }
            KeyCode::Char('p' | 'P') if plain => self.run_command(Command::CopyPath),
            // Zoom the group (Shift; VS Code's Ctrl+K Ctrl+M is the minimap).
            KeyCode::Char('M') if !ctrl && !alt => {
                self.run_command(Command::ToggleMaximizeEditorGroup)
            }
            KeyCode::Char('m') if plain && key.modifiers.contains(KeyModifiers::SHIFT) => {
                self.run_command(Command::ToggleMaximizeEditorGroup)
            }
            KeyCode::Char('m' | 'M') if plain => self.run_command(Command::ChangeLanguageMode),
            // Accept current, incoming or both.
            KeyCode::Char('c' | 'C') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptCurrent)
            }
            KeyCode::Char('i' | 'I') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptIncoming)
            }
            KeyCode::Char('b' | 'B') if plain && self.focus == Focus::Editor => {
                self.run_command(Command::MergeAcceptBoth)
            }
            KeyCode::Enter if plain => self.run_command(Command::KeepEditor),
            // Split down; legacy sends Ctrl+\ as Ctrl+4.
            KeyCode::Char('\\' | '4') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.split(true)
            }
            KeyCode::Char('k' | 'K') if plain => {
                if self.focus == Focus::Editor
                    && let Some(ed) = self.workspace.active_mut()
                {
                    ed.delete_lines();
                }
            }
            KeyCode::Esc => {}
            // Lone modifiers (kitty) don't end the chord.
            KeyCode::Modifier(_) => self.chord = true,
            code => {
                let name = match code {
                    KeyCode::Char(c) => c.to_uppercase().to_string(),
                    other => other.to_string(),
                };
                self.message = Some(format!(
                    "The key combination (Ctrl+K, {name}) is not a command"
                ));
            }
        }
    }
}
