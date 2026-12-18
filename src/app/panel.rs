//! The panel: integrated terminals and its mouse.

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
};

use crate::shell::{self};

use std::path::Path;

use super::{App, Focus, PanelButton, PanelView};

impl App {
    /// Sends keys to the shell except workbench ones (panel, quit, Quick Open,
    /// palette, sidebar, groups). Returns whether the shell took it.
    pub(super) fn on_terminal_key(&mut self, key: KeyEvent) -> bool {
        if self.panel.problems || self.panel.console {
            return false;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let workbench = match key.code {
            KeyCode::Char('`' | '~' | ' ' | 'q' | 'p' | 'P' | 'b' | '1' | '2' | '3') => ctrl,
            KeyCode::F(1) => true,
            _ => false,
        };
        if workbench {
            return false;
        }
        let Some(shell) = self.panel.active_mut() else {
            return false;
        };
        let application_cursor = shell.with_screen(|screen| screen.application_cursor());
        if let Some(bytes) = shell::key_bytes(key, application_cursor) {
            shell.write(&bytes);
        }
        true
    }

    /// Shows and focuses the panel (starting a shell if needed); focused, hides
    /// it.
    pub(super) fn toggle_terminal(&mut self) {
        if std::mem::take(&mut self.panel.problems) | std::mem::take(&mut self.panel.console) {
            // From Problems or the Debug Console to the terminal.
            if self.panel.shells.is_empty() {
                self.new_terminal();
            } else {
                self.panel.visible = true;
                self.focus = Focus::Terminal;
            }
        } else if self.panel.visible && self.focus == Focus::Terminal {
            self.panel.visible = false;
            self.focus = Focus::Editor;
        } else if self.panel.shells.is_empty() {
            self.new_terminal();
        } else {
            self.panel.visible = true;
            self.focus = Focus::Terminal;
        }
    }

    /// The panel takes the whole editor area, or its third again. Shows and
    /// focuses it.
    pub(super) fn toggle_maximized_panel(&mut self) {
        if self.panel.visible && self.focus == Focus::Terminal && self.zoomed.is_none() {
            self.panel.maximized = !self.panel.maximized;
            return;
        }
        // Hidden or unfocused: bring it up maximized.
        self.zoomed = None;
        self.panel.maximized = true;
        if self.panel.problems || self.panel.console || !self.panel.shells.is_empty() {
            self.panel.visible = true;
            self.focus = Focus::Terminal;
        } else {
            self.new_terminal();
        }
    }

    /// New shell in the workspace folder.
    pub(super) fn new_terminal(&mut self) {
        let root = self.workspace.root().to_path_buf();
        if self.start_shell(&root) {
            self.focus = Focus::Terminal;
        }
    }

    /// A terminal's rows and columns, as the panel shows them.
    pub(super) fn terminal_size(&self) -> (u16, u16) {
        let screen = self.view.panel_screen;
        if screen.is_empty() {
            // Not drawn yet: compute its size.
            let (_, panel) = crate::layout::split_panel(self.view.areas.editor, self.panel.height);
            panel.map_or((10, 80), |p| (p.height.saturating_sub(1), p.width))
        } else {
            (screen.height, screen.width)
        }
    }

    /// A shell in `dir`, shown in the panel. Returns whether it started.
    pub(super) fn start_shell(&mut self, dir: &Path) -> bool {
        let size = self.terminal_size();
        match self.panel.create(dir, size) {
            Ok(()) => true,
            Err(err) => {
                self.message = Some(format!("Cannot start a shell: {err}"));
                false
            }
        }
    }

    pub(super) fn kill_terminal(&mut self) {
        self.panel.kill_active();
        if !self.panel.visible && self.focus == Focus::Terminal {
            self.focus = Focus::Editor;
        }
    }

    /// Panel clicks and wheel. `None` if not on it.
    pub(super) fn on_panel_mouse(&mut self, mouse: MouseEvent, at: Position) -> Option<bool> {
        if !self.panel.visible || !self.view.panel.contains(at) {
            return None;
        }
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(&(_, view)) = self.view.panel_views.iter().find(|(r, _)| r.contains(at))
                {
                    let console = self.panel.console && !self.panel.problems;
                    match view {
                        PanelView::Problems if !self.panel.problems => self.toggle_problems(),
                        PanelView::Console if !console => self.show_debug_console(),
                        PanelView::Terminal if self.panel.problems || console => {
                            self.toggle_terminal()
                        }
                        _ => self.focus = Focus::Terminal,
                    }
                    return Some(true);
                }
                if let Some(&(_, index)) =
                    self.view.problem_rows.iter().find(|(r, _)| r.contains(at))
                {
                    self.click_problem(index);
                    return Some(true);
                }
                let button = self.view.panel_buttons.iter().find(|(r, _)| r.contains(at));
                let tab = self.view.panel_tabs.iter().find(|(r, _)| r.contains(at));
                match (button.map(|&(_, b)| b), tab.map(|&(_, t)| t)) {
                    (Some(PanelButton::New), _) => self.new_terminal(),
                    (Some(PanelButton::Kill), _) => self.kill_terminal(),
                    (Some(PanelButton::Maximize | PanelButton::Restore), _) => {
                        self.toggle_maximized_panel()
                    }
                    (Some(PanelButton::Close), _) => {
                        self.panel.visible = false;
                        self.focus = Focus::Editor;
                    }
                    (Some(PanelButton::Filter), _) => {
                        self.panel.problem_filtering = true;
                        self.focus = Focus::Terminal;
                    }
                    (Some(PanelButton::Severity(severity)), _) => {
                        self.toggle_problem_severity(severity);
                        self.focus = Focus::Terminal;
                    }
                    (None, Some(tab)) => {
                        self.panel.active = tab;
                        self.focus = Focus::Terminal;
                    }
                    (None, None) => {
                        // The header's free space is its top edge: drag it.
                        self.resizing_panel = at.y == self.view.panel.y;
                        self.focus = Focus::Terminal;
                    }
                }
                Some(true)
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let lines = if mouse.kind == MouseEventKind::ScrollUp {
                    3
                } else {
                    -3
                };
                if !self.panel.problems && self.panel.console {
                    let console = &mut self.debug_console;
                    let most = console.lines.len();
                    console.scroll = console.scroll.saturating_add_signed(lines).min(most);
                } else if self.panel.problems {
                    // The view follows the selection again on the next key.
                    let panel = &mut self.panel;
                    panel.problem_follow = false;
                    panel.problem_scroll = panel.problem_scroll.saturating_add_signed(-lines);
                } else if let Some(shell) = self.panel.active_mut() {
                    shell.scroll(lines);
                }
                Some(true)
            }
            _ => None,
        }
    }
}
