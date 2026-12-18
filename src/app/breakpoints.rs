//! Breakpoints across files: set with F9 or a click left of the line
//! numbers, edited from that cell's right-click menu (condition, hit count,
//! log message, on or off), kept per file while it is closed and in the
//! session. Debug: Check Debug Adapter starts the adapter they will go to and
//! says what kinds it takes.

use std::path::{Path, PathBuf};

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent},
    layout::Position,
};

use super::{App, PromptAction, edit_field};
use crate::{
    dap::Update,
    editor::{Breakpoint, BreakpointField},
    prompt::Prompt,
};

impl App {
    /// Open files get their saved breakpoints once; after that the files are
    /// what counts, copied here for when they close and for the session.
    pub(super) fn sync_breakpoints(&mut self) {
        for ed in self.workspace.docs_mut() {
            let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
                continue;
            };
            if !ed.breakpoints_restored() {
                let saved = self.breakpoints.get(&path).cloned().unwrap_or_default();
                ed.set_breakpoints(saved);
            } else if ed.breakpoints().is_empty() {
                self.breakpoints.remove(&path);
            } else {
                self.breakpoints.insert(path, ed.breakpoints().to_vec());
            }
        }
    }

    /// F9.
    pub(super) fn toggle_breakpoint(&mut self) {
        self.sync_breakpoints();
        if let Some(ed) = self.workspace.active_mut() {
            ed.toggle_breakpoint();
        }
        self.sync_breakpoints();
    }

    /// A press in the cell left of a line's number: its breakpoint, or none.
    pub(super) fn press_breakpoint(&mut self, at: Position) -> bool {
        let Some(line) = self.breakpoint_cell_line(at) else {
            return false;
        };
        self.sync_breakpoints();
        if let Some(ed) = self.workspace.active_mut() {
            ed.toggle_breakpoint_at(line);
        }
        self.sync_breakpoints();
        true
    }

    /// A right press there: the cursor to its line, and the breakpoint menu.
    pub(super) fn right_press_breakpoint(&mut self, at: Position) -> bool {
        self.focus_group_at(at);
        let Some(line) = self.breakpoint_cell_line(at) else {
            return false;
        };
        self.focus = super::Focus::Editor;
        self.sync_breakpoints();
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        ed.go_to(line, 0);
        let menu = crate::menu::Menu::breakpoint((at.x, at.y + 1), ed.breakpoint_at(line));
        self.menu = Some(menu);
        true
    }

    /// The line whose breakpoint cell (the gutter's first column) `at` is
    /// on, in the focused group's file (not a diff).
    pub(super) fn breakpoint_cell_line(&self, at: Position) -> Option<usize> {
        let group = self.workspace.focused_group();
        let hit = self.view.groups.get(group)?;
        let (body, text) = (hit.body, hit.text);
        if text.is_empty()
            || at.x != body.x
            || !(text.y..text.bottom()).contains(&at.y)
            || self.view.diff_hits.iter().any(|h| h.group == group)
            // The lightbulb, when shown, takes its line's cell.
            || self.view.lightbulb.is_some_and(|bulb| bulb.contains(at))
        {
            return None;
        }
        let ed = self.workspace.active()?;
        ed.buffer.path()?;
        ed.line_on_row((at.y - text.y) as usize)
    }

    /// The breakpoint cell's tip: what is set there, and what a click does.
    pub(super) fn breakpoint_tip(&self, line: usize) -> String {
        let Some(b) = self
            .workspace
            .active()
            .and_then(|ed| ed.breakpoint_at(line))
        else {
            return "Click to add a breakpoint (F9); right click for more".into();
        };
        let mut parts = vec![match (b.is_logpoint(), b.enabled) {
            (true, true) => "Logpoint".to_string(),
            (true, false) => "Logpoint (disabled)".into(),
            (false, true) => "Breakpoint".into(),
            (false, false) => "Breakpoint (disabled)".into(),
        }];
        if !b.condition.is_empty() {
            parts.push(format!("when {}", b.condition));
        }
        if !b.hit_condition.is_empty() {
            parts.push(format!("at hit {}", b.hit_condition));
        }
        if b.is_logpoint() {
            parts.push(format!("logs \"{}\"", b.log_message));
        }
        format!("{}: click removes, right click edits", parts.join(", "))
    }

    /// Asks for `field` of the cursor line's breakpoint (made if missing).
    pub(super) fn edit_breakpoint(&mut self, field: BreakpointField) {
        self.sync_breakpoints();
        let Some(ed) = self.workspace.active() else {
            return;
        };
        if ed.buffer.path().is_none() {
            self.message = Some("Breakpoints are for saved files".into());
            return;
        }
        let line = ed.cursor().line;
        let current = ed.breakpoint_at(line);
        let (title, text) = match field {
            BreakpointField::Condition => (
                "Break when expression is true",
                current.map(|b| b.condition.clone()),
            ),
            BreakpointField::HitCount => (
                "Break when hit count is met (5, >= 5, % 2)",
                current.map(|b| b.hit_condition.clone()),
            ),
            BreakpointField::LogMessage => (
                "Message to log when hit, {expressions} filled in",
                current.map(|b| b.log_message.clone()),
            ),
        };
        let title = format!("Line {}: {title} (Enter; empty clears)", line + 1);
        self.prompt = Some(Prompt::new(title, text.unwrap_or_default()));
        self.prompt_action = PromptAction::Breakpoint { line, field };
    }

    /// Enter sets the field; Esc leaves it.
    pub(super) fn on_breakpoint_key(&mut self, key: KeyEvent, line: usize, field: BreakpointField) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Enter => {
                let text = prompt.field.text.clone();
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                if let Some(ed) = self.workspace.active_mut() {
                    ed.set_breakpoint_field(line, field, &text);
                }
                self.sync_breakpoints();
            }
            KeyCode::Tab | KeyCode::BackTab => {}
            _ => {
                edit_field(&mut prompt.field, key);
            }
        }
    }

    /// Debug: Enable or Disable Breakpoint, at the cursor.
    pub(super) fn toggle_breakpoint_enabled(&mut self) {
        self.sync_breakpoints();
        let changed = self
            .workspace
            .active_mut()
            .is_some_and(|ed| ed.toggle_breakpoints_enabled());
        if !changed {
            self.message = Some("No breakpoint on this line: F9 sets one".into());
        }
        self.sync_breakpoints();
    }

    /// Debug: Enable All / Disable All Breakpoints, closed files' too.
    pub(super) fn enable_all_breakpoints(&mut self, on: bool) {
        self.sync_breakpoints();
        for ed in self.workspace.docs_mut() {
            ed.enable_all_breakpoints(on);
        }
        for b in self.breakpoints.values_mut().flatten() {
            b.enabled = on;
        }
        self.sync_breakpoints();
    }

    /// Debug: Remove All Breakpoints.
    pub(super) fn remove_all_breakpoints(&mut self) {
        self.breakpoints.clear();
        for ed in self.workspace.docs_mut() {
            ed.set_breakpoints(Vec::new());
        }
    }

    /// Breakpoints follow renamed and moved files, and go with deleted ones.
    pub(super) fn follow_breakpoints(&mut self, follow: impl Fn(&Path) -> Option<PathBuf>) {
        let all = std::mem::take(&mut self.breakpoints);
        for (path, breakpoints) in all {
            if let Some(path) = follow(&path) {
                let mut list: Vec<Breakpoint> = self.breakpoints.remove(&path).unwrap_or_default();
                list.extend(breakpoints);
                list.sort_by_key(|b| b.line);
                list.dedup_by_key(|b| b.line);
                self.breakpoints.insert(path, list);
            }
        }
    }

    /// Debug: Check Debug Adapter.
    pub(super) fn check_debug_adapter(&mut self) {
        self.message = Some(match self.dap.check() {
            Ok(name) => format!("Starting {name}…"),
            Err(why) => why,
        });
    }

    /// What came of the check.
    pub(super) fn on_dap_updates(&mut self, updates: Vec<Update>) -> bool {
        let shown = !updates.is_empty();
        for update in updates {
            self.message = Some(match update {
                Update::Checked {
                    name,
                    path,
                    banner,
                    capabilities,
                } => {
                    let others: Vec<String> = self
                        .dap
                        .found()
                        .into_iter()
                        .map(|f| f.config.name)
                        .filter(|other| *other != name)
                        .collect();
                    let what = banner.unwrap_or_else(|| path.display().to_string());
                    let mut text =
                        format!("{name} ({what}) is ready: {}", capabilities.breakpoints());
                    if !others.is_empty() {
                        text.push_str(&format!("; also found {}", others.join(", ")));
                    }
                    text
                }
                Update::Failed { why, .. } => why,
            });
        }
        shown
    }
}
