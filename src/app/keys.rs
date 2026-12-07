//! Keys: whatever takes every key first (Quick Open, the prompt, the
//! terminal, the user's keybindings, a chord), then the workbench's keys,
//! then the focused part's.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, key_changes_text};
use crate::{diff::DiffKind, editor::Editor, icons::Activity};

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
        if self.focus == Focus::Editor && self.on_find_key(key) {
            return;
        }
        match self.focus {
            Focus::Terminal if self.panel.problems => self.on_problems_key(key),
            Focus::Terminal => {}
            Focus::Sidebar => match self.sidebar_view {
                Activity::Search => self.on_search_key(key),
                Activity::SourceControl => self.on_scm_key(key),
                Activity::Explorer => self.on_explorer_key(key),
                Activity::Outline => self.on_outline_key(key),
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

    /// The open menu's keys: the arrows, Home and End go through its
    /// items, Enter or Space runs one, Esc closes it. Others do nothing.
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

    /// Help: About's keys: the arrows and Tab go between its buttons,
    /// Enter or Space presses one, Esc closes it. Others do nothing.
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

    /// A button of Help: About: Copy puts what it says on the clipboard;
    /// either closes it, as VS Code's.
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

    /// The language features' keys in the editor: F12 to the definition,
    /// Shift+F12 to the references, F2 renames, Ctrl+. shows the code
    /// actions, Shift+Alt+F formats, F8 / Shift+F8 go through the problems.
    fn on_language_key(&mut self, key: KeyEvent) -> bool {
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::F(12) if shift => self.find_references(),
            KeyCode::F(12) => self.go_to_definition(),
            KeyCode::F(2) if !shift && !alt && !ctrl => self.rename_symbol(),
            // Ctrl+. (kitty's keyboard protocol tells it from a plain `.`).
            KeyCode::Char('.') if ctrl && !alt => self.quick_fix(),
            // Alt+F8 / Shift+Alt+F8: the next / previous merge conflict.
            KeyCode::F(8) if alt => self.go_to_conflict(!shift),
            KeyCode::F(8) => self.go_to_problem(!shift),
            // Ctrl+Shift+[ and Ctrl+Shift+] (kitty: legacy terminals send
            // Ctrl+[ as Esc).
            KeyCode::Char('[' | '{') if ctrl && (shift || key.code == KeyCode::Char('{')) => {
                self.run_command(crate::commands::Command::Fold)
            }
            KeyCode::Char(']' | '}') if ctrl && (shift || key.code == KeyCode::Char('}')) => {
                self.run_command(crate::commands::Command::Unfold)
            }
            KeyCode::Char('f' | 'F') if shift && alt && !ctrl => {
                self.format_document(false);
            }
            _ => return false,
        }
        true
    }

    /// Keys that work in every part. Returns whether the key was one.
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
            // Ctrl+K starts a chord, as in VS Code: Ctrl+K S saves all.
            // (Ctrl+Shift+K, which legacy terminals send as Ctrl+K, deletes
            // lines; there it is Ctrl+K K.)
            KeyCode::Char('k') if ctrl && !shift => {
                self.chord = true;
                self.message =
                    Some("(Ctrl+K) was pressed. Waiting for second key of chord...".into());
            }
            KeyCode::Char('q') if ctrl => self.quit(quit_armed),
            // Not in the terminal panel, whose shell searches its history.
            KeyCode::Char('r') if ctrl && !alt && self.focus != Focus::Terminal => {
                self.pick_recent_folder()
            }
            KeyCode::Char('z' | 'Z') if alt && !ctrl => {
                self.run_command(crate::commands::Command::ToggleWordWrap)
            }
            // Alt+F5 / Shift+Alt+F5: the next / previous change.
            KeyCode::F(5) if alt && self.focus == Focus::Editor => self.go_to_change(!shift),
            // Shift+F10 / the Menu key: the editor's menu, under the cursor.
            KeyCode::F(10) | KeyCode::Menu
                if self.focus == Focus::Editor
                    && (shift || key.code == KeyCode::Menu)
                    && let Some(cell) = self.view.cursor_cell =>
            {
                self.menu = Some(crate::menu::Menu::editor((cell.x, cell.y + 1)));
            }
            // Ctrl+Shift+` (kitty) starts another shell; Ctrl+` (sent as
            // Ctrl+Space by legacy terminals) shows or hides the panel.
            KeyCode::Char('`' | '~') if ctrl && shift => self.new_terminal(),
            KeyCode::Char('`' | ' ') if ctrl => self.toggle_terminal(),
            // Ctrl+Shift+S needs the kitty protocol; Ctrl+Alt+S works
            // everywhere.
            KeyCode::Char('s' | 'S') if ctrl && (alt || shift) => self.open_save_as(),
            KeyCode::Char('s') if ctrl => self.save(),
            // The command palette; legacy terminals send Ctrl+Shift+P as
            // Ctrl+P, where `>` typed in Quick Open (or F1) gets there.
            KeyCode::Char('p' | 'P') if ctrl && shift => self.open_quick(">"),
            KeyCode::F(1) => self.open_quick(">"),
            // VS Code's Ctrl+, (kitty): the Settings editor.
            KeyCode::Char(',') if ctrl => self.open_settings_editor(),
            KeyCode::Char('f' | 'F') if ctrl && shift => self.open_search(),
            KeyCode::Char('p') if ctrl && !alt => self.open_quick(""),
            KeyCode::Char('g') if ctrl && !alt && !shift => self.open_quick(":"),
            KeyCode::Char('n') if ctrl => {
                self.workspace.new_untitled();
                self.focus = Focus::Editor;
            }
            KeyCode::Char('b') if ctrl => self.toggle_sidebar(),
            KeyCode::Left | KeyCode::Right if alt && !ctrl && !shift => {
                self.navigate(key.code == KeyCode::Right);
            }
            // Ctrl+Shift+E is VS Code's "show explorer".
            KeyCode::Char('0') if ctrl => self.show_explorer(),
            KeyCode::Char('e' | 'E') if ctrl && shift => self.show_explorer(),
            // VS Code's "show source control" (needs the kitty protocol).
            KeyCode::Char('g' | 'G') if ctrl && shift => self.show_view(Activity::SourceControl),
            KeyCode::Char('o' | 'O') if ctrl && shift => self.go_to_symbol(),
            // VS Code's Problems (needs the kitty protocol, or the palette).
            KeyCode::Char('m' | 'M') if ctrl && shift => self.toggle_problems(),
            // Ctrl+1..3 focus that group (Ctrl+2 and Ctrl+3: kitty, as legacy
            // terminals send them as Ctrl+Space and Esc); one past the last
            // splits, as VS Code does.
            KeyCode::Char(c @ '1'..='3') if ctrl => self.focus_group(c as usize - '1' as usize),
            // Ctrl+\ (kitty: legacy terminals send it as Ctrl+4, the key
            // to go to the bracket there).
            KeyCode::Char('\\') if ctrl && !shift => self.split(false),
            KeyCode::Char('w') if ctrl => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, close_armed);
                }
            }
            // Ctrl+Tab and Ctrl+Shift+Tab need the kitty keyboard protocol;
            // Ctrl+PgUp/PgDn work everywhere.
            KeyCode::PageUp | KeyCode::BackTab if ctrl => {
                self.workspace.cycle(-1);
                self.reveal_active();
            }
            KeyCode::PageDown | KeyCode::Tab if ctrl => {
                self.workspace.cycle(1);
                self.reveal_active();
            }
            // Alt+1..8 go to that tab, Alt+9 to the last one.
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

    /// The explorer's tree, and its file operations.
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
            // Shift+F10 / the Menu key: the selected entry's menu.
            KeyCode::F(10) | KeyCode::Menu
                if key.modifiers.contains(KeyModifiers::SHIFT) || key.code == KeyCode::Menu =>
            {
                if let Some(index) = ex.selected_index() {
                    let list = self.view.sidebar_list;
                    let row = index.saturating_sub(ex.scroll()) as u16;
                    self.open_explorer_menu((list.x + 2, list.y + row + 1));
                }
            }
            // Enter opens and moves to the editor; Space opens and stays in
            // the tree.
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(path) = ex.activate() {
                    self.open_file_preview(path, key.code == KeyCode::Enter);
                }
            }
            _ => {}
        }
    }

    /// The editor: the peek and a staged diff take their keys first; the
    /// rest edit the text or move the cursor.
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
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            // Ctrl+Shift+Z needs the kitty protocol; Ctrl+Y works everywhere.
            KeyCode::Char('z' | 'Z') if ctrl && shift => {
                ed.redo();
            }
            KeyCode::Char('z') if ctrl => {
                ed.undo();
            }
            KeyCode::Char('y') if ctrl => {
                ed.redo();
            }
            KeyCode::Char('a') if ctrl => ed.select_all(),
            KeyCode::Up if alt && shift => ed.copy_lines(false),
            KeyCode::Down if alt && shift => ed.copy_lines(true),
            KeyCode::Up if alt => ed.move_lines(true),
            KeyCode::Down if alt => ed.move_lines(false),
            // Ctrl+Shift+K (Ctrl+K K in legacy terminals). Legacy terminals
            // send Ctrl+/ as Ctrl+7 (the same byte as Ctrl+_).
            KeyCode::Char('k' | 'K') if ctrl => ed.delete_lines(),
            KeyCode::Char('/' | '7') if ctrl => ed.toggle_comment(),
            // Ctrl+Shift+\; legacy terminals send Ctrl+\ (with or without
            // Shift) as the byte Ctrl+4 sends too.
            KeyCode::Char('\\' | '|') if ctrl && shift => ed.go_to_bracket(),
            KeyCode::Char('4') if ctrl => ed.go_to_bracket(),
            // Ctrl+Enter needs the kitty protocol; others send Enter.
            KeyCode::Enter if ctrl => ed.insert_line(!shift),
            // Legacy terminals send Ctrl+Backspace as Ctrl+H; macOS habit is
            // Option+Backspace.
            KeyCode::Backspace if ctrl || alt => ed.delete_word_left(),
            KeyCode::Char('h') if ctrl => ed.delete_word_left(),
            KeyCode::Delete if ctrl => ed.delete_word_right(),
            KeyCode::Left if ctrl => ed.motion(shift, Editor::move_word_left),
            KeyCode::Right if ctrl => ed.motion(shift, Editor::move_word_right),
            KeyCode::Char('c') if ctrl => self.clipboard.copy(ed.copy()),
            KeyCode::Char('x') if ctrl => self.clipboard.copy(ed.cut()),
            KeyCode::Char('v') if ctrl => {
                if let Some(clip) = self.clipboard.paste() {
                    ed.paste(&clip);
                }
            }
            KeyCode::Char(c) if !ctrl && !alt => ed.insert_char(c),
            KeyCode::Enter => ed.insert_newline(),
            KeyCode::Tab => ed.indent(),
            KeyCode::BackTab => ed.outdent(),
            KeyCode::Backspace => ed.backspace(),
            KeyCode::Delete => ed.delete(),
            KeyCode::Esc => ed.clear_selection(),
            // Shift extends the selection with every move.
            KeyCode::Left => ed.left(shift),
            KeyCode::Right => ed.right(shift),
            KeyCode::Up => ed.motion(shift, Editor::move_up),
            KeyCode::Down => ed.motion(shift, Editor::move_down),
            KeyCode::Home if ctrl => ed.motion(shift, Editor::move_doc_start),
            KeyCode::End if ctrl => ed.motion(shift, Editor::move_doc_end),
            KeyCode::Home => ed.motion(shift, Editor::move_home),
            KeyCode::End => ed.motion(shift, Editor::move_end),
            KeyCode::PageUp => ed.motion(shift, Editor::page_up),
            KeyCode::PageDown => ed.motion(shift, Editor::page_down),
            _ => {}
        }
    }
}
