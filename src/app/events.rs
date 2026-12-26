//! Events from the terminal, the file watchers and the workers.

use super::*;

impl App {
    /// Returns whether to redraw.
    pub(super) fn handle(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        // Messages that come on their own are news; replies to input less so.
        let background = !matches!(event, AppEvent::Input(_));
        let result = self.handle_event(event);
        self.note_message(background);
        result
    }

    fn handle_event(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        let redraw = match event {
            // Modifiers alone (while the mouse rests on a link): Ctrl shows
            // the link to Ctrl+click.
            AppEvent::Input(Event::Key(KeyEvent {
                code: KeyCode::Modifier(modifier),
                kind,
                ..
            })) => {
                use ratatui::crossterm::event::ModifierKeyCode::{LeftControl, RightControl};
                if !matches!(modifier, LeftControl | RightControl)
                    || !crate::settings::current().link_underline
                {
                    return Ok(false);
                }
                let link = (kind != KeyEventKind::Release)
                    .then(|| self.mouse_at.and_then(|at| self.link_rect_at(at)))
                    .flatten();
                std::mem::replace(&mut self.link_hover, link) != link
            }
            // Windows also reports releases: handle presses and repeats.
            AppEvent::Input(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                // Typing: keys as text again.
                crate::terminal::report_all_keys(false);
                self.on_key(caps_locked(key));
                true
            }
            AppEvent::Input(Event::Mouse(mouse)) => self.on_mouse(mouse),
            AppEvent::Input(Event::Resize(..)) => true,
            // Bracketed paste: one undo step.
            AppEvent::Input(Event::Paste(text)) if let Some(quick) = &mut self.quick => {
                quick.field.insert(&text);
                quick.update();
                self.preview_line();
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.search_input_focused() => {
                self.search_insert(&text);
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.scm_input_focused() => {
                let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
                self.scm.message.insert(&line);
                true
            }
            AppEvent::Input(Event::Paste(text)) if let Some(prompt) = &mut self.prompt => {
                prompt.field.insert(&text);
                prompt.edited();
                true
            }
            AppEvent::Input(Event::Paste(text)) if self.focus == Focus::Terminal => {
                if let Some(shell) = self.panel.active_mut() {
                    shell.paste(&text);
                }
                true
            }
            AppEvent::Input(Event::Paste(text))
                if self.focus == Focus::Editor && self.find.visible && self.find.focused =>
            {
                self.find_insert(&text);
                true
            }
            AppEvent::Input(Event::Paste(_))
                if self.focus == Focus::Editor && self.refuse_read_only() =>
            {
                true
            }
            AppEvent::Input(Event::Paste(text)) => match self.workspace.active_mut() {
                Some(ed) if self.focus == Focus::Editor => {
                    // At every caret, as Ctrl+V.
                    ed.paste_carets(&Clip {
                        text,
                        linewise: false,
                    });
                    true
                }
                _ => false,
            },
            // Recheck git on focus; the badge pauses and plays.
            AppEvent::Input(Event::FocusGained) => {
                self.window_focused = true;
                self.refresh_git();
                crate::settings::current().pause_badge
            }
            AppEvent::Input(Event::FocusLost) => {
                self.window_focused = false;
                // Typing elsewhere returns as text.
                crate::terminal::report_all_keys(false);
                self.link_hover = None;
                if self.auto_save == AutoSave::OnWindowChange {
                    self.auto_save_all();
                }
                self.auto_save == AutoSave::OnWindowChange || crate::settings::current().pause_badge
            }
            AppEvent::Input(_) => false,
            AppEvent::InputFailed(err) => return Err(err.into()),
            AppEvent::FilesChanged(paths) => {
                self.refresh_git();
                self.todos_changed_on_disk(&paths);
                let docs = self.check_disk(&paths);
                self.explorer.files_changed(&paths) | docs
            }
            AppEvent::Search(event) => {
                self.search.on_event(event);
                true
            }
            AppEvent::Todos(found) => self.todos_scanned(found),
            AppEvent::CargoBuilt(built) => self.cargo_built(*built),
            AppEvent::Dap(generation, incoming) => {
                let updates = self.dap.on_message(generation, incoming);
                self.on_dap_updates(updates)
            }
            AppEvent::Blame { file, line, result } => {
                let inline = match &result {
                    Ok(commit) => self.blamed_line(&file, line, commit.clone()),
                    Err(_) => false,
                };
                self.blamed(file, line, result) | inline
            }
            AppEvent::ShellOutput => {
                for shell in &self.panel.shells {
                    shell.seen();
                }
                self.panel.visible
            }
            AppEvent::ShellExited(id) => {
                self.panel.exited(id);
                if !self.panel.visible && self.focus == Focus::Terminal {
                    self.focus = Focus::Editor;
                }
                true
            }
            AppEvent::Lsp(server, incoming) => self.on_lsp(server, incoming),
            AppEvent::GitOp(done) => {
                self.git_op_done(done);
                true
            }
            AppEvent::History { generation, result } => match result {
                Ok(page) => self.graph.take(generation, page),
                Err(err) => {
                    self.graph.failed(generation);
                    self.message = Some(format!("Git history failed: {err}"));
                    true
                }
            },
            AppEvent::GitStatus(result) => {
                if let Some(error) = self.git.finished(result) {
                    self.message = Some(error);
                }
                self.apply_git_snapshot();
                true
            }
        };
        self.workspace.keep_edited();
        self.track_recent();
        self.check_settings();
        self.preview_theme();
        // Quick Open's line preview isn't a move until accepted.
        if self.quick.is_none() {
            let here = self.location();
            self.navigation.track(here);
        }
        let saved = self.auto_save_on_focus_change();
        self.track_unsaved();
        self.sync_watches();
        let asked = self.ask_next_conflict() || saved;
        if let Some(error) = self.explorer.take_error() {
            self.message = Some(error);
            return Ok(true);
        }
        Ok(redraw || asked)
    }
}
