//! Quick Open and the Command Palette: opening, previewing and accepting.

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
};

use crate::{
    git::Op,
    quick::{self, Mode, QuickOpen, Target},
};

use super::{App, Focus, edit_field};

impl App {
    /// Ctrl+P (Ctrl+G opens with `:`).
    pub(super) fn open_quick(&mut self, text: &str) {
        self.prompt = None;
        let mut quick = QuickOpen::new(
            self.workspace.root(),
            text,
            self.recent.clone(),
            self.recent_commands.clone(),
        );
        if let Some(items) = self.symbol_items() {
            quick.set_symbols(items);
        }
        self.quick = Some(quick);
        self.ask_workspace_symbols();
    }

    /// Ctrl+O: browses for a file, from the active one's folder.
    pub(super) fn browse_for_file(&mut self) {
        let root = self.workspace.root();
        let folder = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path()?.parent())
            .filter(|folder| folder.is_dir())
            .unwrap_or(root);
        self.quick = Some(QuickOpen::browse(root, folder, false));
        self.prompt = None;
    }

    /// Ctrl+K Ctrl+O: browses for a folder, from beside the open one.
    pub(super) fn browse_for_folder(&mut self) {
        let root = self.workspace.root();
        let folder = root.parent().unwrap_or(root);
        self.quick = Some(QuickOpen::browse(root, folder, true));
        self.prompt = None;
    }

    /// Enter on a browsed row: into a folder, or opens the file or folder.
    /// Stays open until something opens, so a folder left with unsaved changes
    /// can be confirmed there.
    fn accept_browsed(&mut self, mut quick: QuickOpen) {
        match quick.selected_item().map(|item| item.target.clone()) {
            Some(Target::File(path)) => return self.open_file(path, true),
            Some(Target::Directory(folder)) => quick.enter(&folder),
            Some(Target::Folder(folder)) => {
                // Canonical, as `main` opens one and sessions are kept.
                match std::fs::canonicalize(&folder) {
                    Ok(folder) => self.open_folder(folder),
                    Err(err) => {
                        self.message = Some(format!("Cannot open {}: {err}", folder.display()));
                    }
                }
                // Leaving, or asking about unsaved changes.
                if self.should_quit || self.prompt.is_some() {
                    return;
                }
            }
            _ => {}
        }
        self.quick = Some(quick);
    }

    /// Closes Quick Open, restoring a previewed view.
    fn close_quick(&mut self) {
        if let Some(state) = self.quick.take().and_then(|quick| quick.preview)
            && let Some(ed) = self.workspace.active_mut()
        {
            ed.restore_view(state);
        }
    }

    /// Line mode: previews the typed line.
    pub(super) fn preview_line(&mut self) {
        let Some(quick) = &mut self.quick else {
            return;
        };
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if quick.mode() != Mode::Line {
            if let Some(state) = quick.preview.take() {
                ed.restore_view(state);
            }
            return;
        }
        match quick.target_line(ed.buffer.len_lines()) {
            Some((line, col)) => {
                quick.preview.get_or_insert(ed.view_state());
                ed.go_to(line, col.unwrap_or(0));
            }
            None => {
                if let Some(state) = quick.preview.take() {
                    ed.restore_view(state);
                }
            }
        }
    }

    /// Typing filters, Up / Down (or Ctrl+P) select, Enter opens, Esc closes.
    pub(super) fn on_quick_key(&mut self, key: KeyEvent) {
        let Some(quick) = &mut self.quick else {
            return;
        };
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let page = quick::SHOWN as isize;
        match key.code {
            KeyCode::Esc => self.close_quick(),
            KeyCode::Char('q') if ctrl => self.close_quick(),
            KeyCode::Up => quick.move_selection(-1),
            KeyCode::Down => quick.move_selection(1),
            KeyCode::Char('p') if ctrl => quick.move_selection(1),
            KeyCode::PageUp => quick.move_selection(-page),
            KeyCode::PageDown => quick.move_selection(page),
            KeyCode::Enter => self.accept_quick(),
            KeyCode::Tab if quick.mode() == Mode::Browse => quick.complete_path(),
            // The keybindings list: the command's ID, for keybindings.json.
            KeyCode::Char('c') if ctrl && quick.mode() == Mode::Keys => {
                if let Some(command) = quick.selected_command() {
                    self.clipboard.copy(crate::clipboard::Clip {
                        text: command.id().into(),
                        linewise: false,
                    });
                    self.message = Some(format!("Copied command ID {}", command.id()));
                }
            }
            _ => {
                if edit_field(&mut quick.field, key) {
                    quick.update();
                    self.preview_line();
                    self.ask_workspace_symbols();
                }
            }
        }
    }

    /// Opens the selection, at the typed line if any; in line mode, stays.
    fn accept_quick(&mut self) {
        let Some(quick) = self.quick.take() else {
            return;
        };
        if quick.mode() == Mode::Line {
            if quick.preview.is_some() {
                self.focus = Focus::Editor;
            }
            return;
        }
        if quick.mode() == Mode::Browse {
            return self.accept_browsed(quick);
        }
        let Some(item) = quick.selected_item() else {
            // Still naming a new branch: keep the picker.
            if quick.mode() == Mode::Branches {
                self.quick = Some(quick);
            }
            return;
        };
        let path = match &item.target {
            Target::Command(command) => {
                let command = *command;
                self.recent_commands.retain(|&c| c != command);
                self.recent_commands.insert(0, command);
                self.recent_commands.truncate(20);
                return self.run_command(command);
            }
            Target::Branch { name, remote } => {
                let (name, remote) = (name.clone(), *remote);
                return self.run_git(Op::Checkout { name, remote });
            }
            Target::NewBranch(name) if name.is_empty() => {
                // Nothing typed: ask for the name.
                let create = QuickOpen::branches(self.workspace.root(), Vec::new(), true);
                self.quick = Some(create);
                return;
            }
            Target::NewBranch(name) => {
                let at = self.branch_start.take().map(|id| id.to_string());
                return self.run_git(Op::CreateBranch {
                    name: name.clone(),
                    at,
                });
            }
            Target::Location { path, line, col } => {
                let (path, line, col) = (path.clone(), *line, *col);
                self.open_file(path.clone(), true);
                if let Some(ed) = self.workspace.active_mut()
                    && ed.buffer.path() == Some(path.as_path())
                {
                    ed.go_to(line, col);
                }
                return;
            }
            Target::ServerLocation {
                path,
                line,
                character,
                encoding,
            } => {
                let (path, line, character, encoding) =
                    (path.clone(), *line, *character, *encoding);
                self.open_file(path.clone(), true);
                if let Some(ed) = self.workspace.active_mut()
                    && ed.buffer.path() == Some(path.as_path())
                {
                    let line = line.min(ed.buffer.len_lines().saturating_sub(1));
                    let col =
                        crate::lsp::from_lsp_col(ed.buffer.line_chars(line), character, encoding);
                    ed.go_to(line, col);
                }
                return;
            }
            Target::CodeLens { path, index } => {
                let (path, index) = (path.clone(), *index);
                return self.run_code_lens(&path, index);
            }
            Target::CommitFile {
                commit,
                path,
                old_path,
            } => {
                let (commit, path, old_path) = (*commit, path.clone(), old_path.clone());
                return self.open_commit_path(commit, &path, old_path.as_deref(), true);
            }
            &Target::Stash { index, action } => return self.stash_action(index, action),
            Target::Snippet(body) => {
                let body = body.clone();
                self.focus = Focus::Editor;
                return self.insert_snippet(&body);
            }
            &Target::Theme(index) => return self.keep_theme(index),
            &Target::Launch(index) => return self.launch_chosen(index),
            &Target::Artifact(index) => return self.artifact_chosen(index),
            &Target::Language(language) => {
                self.focus = Focus::Editor;
                if let Some(ed) = self.workspace.active_mut() {
                    ed.set_language(language);
                }
                return;
            }
            &Target::TabSize(size) => {
                self.set_setting("editor.tabSize", Some(size.into()));
                return;
            }
            // Only browsed, above.
            Target::Directory(_) => return,
            Target::Folder(folder) => return self.open_folder(folder.clone()),
            Target::Notification(text) => return self.copy_notification(text.clone()),
            Target::File(path) => path.clone(),
        };
        self.open_file(path, true);
        if let Some((line, col)) = quick.line()
            && let Some(ed) = self.workspace.active_mut()
        {
            ed.go_to(line - 1, col.map_or(0, |c| c - 1));
        }
    }

    /// Click opens a result, outside closes; wheel scrolls.
    pub(super) fn on_quick_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let list = self.view.quick_list;
        let Some(quick) = &mut self.quick else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if list.contains(at) => {
                let row = quick.scroll + (at.y - list.y) as usize;
                if row < quick.items.len() {
                    quick.selected = row;
                    self.accept_quick();
                }
                true
            }
            MouseEventKind::Down(_) => {
                self.close_quick();
                true
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if list.contains(at) => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                quick.scroll_wheel(delta, list.height as usize);
                true
            }
            _ => false,
        }
    }
}
