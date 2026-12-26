//! Code actions: a lightbulb where the server has some, and Ctrl+. to pick one
//! (quick fixes first, preferred on top). Edits are one undo step per open file
//! (closed files change on disk); then the command runs.

use serde_json::{Value, json};

use super::App;
use crate::{
    lsp::{self, CodeActionSpot, Diagnostic, PosEncoding, Request, Severity},
    menu::{Entry, Menu},
};

/// How long the cursor rests before the lightbulb's actions are asked for, as
/// VS Code waits: moving on (a held arrow key) asks nothing, nor draws a
/// second frame for each answer.
const LIGHTBULB_DELAY: std::time::Duration = std::time::Duration::from_millis(250);

/// Actions at the lightbulb's spot.
pub struct LineActions {
    spot: CodeActionSpot,
    count: usize,
}

/// A menu entry: title, action, file and encoding.
#[derive(Clone)]
pub struct ActionChoice {
    pub title: String,
    action: Value,
    path: std::path::PathBuf,
    encoding: PosEncoding,
}

/// Menu group: quick fixes (preferred first), refactors, source, the rest.
fn group_of(action: &Value) -> (u8, bool) {
    let kind = action["kind"].as_str().unwrap_or_default();
    let group = match kind.split('.').next().unwrap_or_default() {
        "quickfix" => 0,
        "refactor" => 1,
        "source" => 2,
        _ => 3,
    };
    (group, !action["isPreferred"].as_bool().unwrap_or_default())
}

/// A diagnostic in LSP form.
fn lsp_diagnostic(ed: &crate::editor::Editor, d: &Diagnostic, encoding: PosEncoding) -> Value {
    let severity = match d.severity {
        Severity::Error => 1,
        Severity::Warning => 2,
        Severity::Information => 3,
        Severity::Hint => 4,
    };
    json!({
        "range": {
            "start": lsp::lsp_position(ed, d.start.0, d.start.1, encoding),
            "end": lsp::lsp_position(ed, d.end.0, d.end.1, encoding),
        },
        "severity": severity,
        "message": d.message,
        "source": d.source,
        "code": d.code,
    })
}

impl App {
    /// The cursor's spot, if the file has a server.
    fn code_action_spot(&self) -> Option<CodeActionSpot> {
        let ed = self.workspace.active()?;
        let path = ed.buffer.path()?.to_path_buf();
        if ed.buffer.is_large() || self.lsp.capability(&path, "codeActionProvider").is_none() {
            return None;
        }
        let cursor = ed.cursor();
        let anchor = ed.selection().map(|(start, end)| {
            let other = if (start.line, start.col) == (cursor.line, cursor.col) {
                end
            } else {
                start
            };
            (other.line, other.col)
        });
        Some(CodeActionSpot {
            path,
            revision: ed.buffer.revision(),
            line: cursor.line,
            col: cursor.col,
            anchor,
        })
    }

    /// Follows the cursor for the lightbulb: a move leaving the line hides
    /// it, and its actions are asked for once the cursor rests there; again
    /// when the diagnostics there change (a check's, coming seconds after
    /// the text), as the quick fixes come for them.
    pub(super) fn track_code_actions(&mut self) {
        let spot = self.code_action_spot();
        let context = spot
            .as_ref()
            .map(|spot| self.spot_diagnostics(spot))
            .unwrap_or_default();
        if spot == self.code_action_asked && context == self.code_action_context {
            return;
        }
        self.code_action_context = context;
        // Keep the lightbulb while line and text are unchanged.
        let same_line = |a: &CodeActionSpot, b: &CodeActionSpot| {
            a.path == b.path && a.line == b.line && a.revision == b.revision
        };
        if let (Some(shown), Some(spot)) = (&self.line_actions, &spot)
            && !same_line(&shown.spot, spot)
        {
            self.line_actions = None;
        }
        if spot.is_none() {
            self.line_actions = None;
        }
        self.code_action_asked = spot.clone();
        self.lsp
            .cancel(|r| matches!(r, Request::CodeActions { pick: false, .. }));
        self.code_action_due = spot.map(|spot| (spot, std::time::Instant::now()));
    }

    /// Time until the resting cursor's actions are asked for.
    pub(super) fn code_action_wait(&self) -> Option<std::time::Duration> {
        let (_, since) = self.code_action_due.as_ref()?;
        Some(LIGHTBULB_DELAY.saturating_sub(since.elapsed()))
    }

    /// Asks for the lightbulb's actions where the cursor rests.
    pub(super) fn ask_code_actions(&mut self) {
        if let Some((spot, _)) = self.code_action_due.take() {
            self.request_code_actions(spot, false);
        }
    }

    /// Whether the lightbulb shows.
    pub fn lightbulb_shown(&self) -> bool {
        let (Some(shown), Some(spot)) = (&self.line_actions, self.code_action_spot()) else {
            return false;
        };
        shown.count > 0
            && shown.spot.path == spot.path
            && shown.spot.line == spot.line
            && shown.spot.revision == spot.revision
    }

    /// The diagnostics touching `spot`'s range, which its actions are asked
    /// with.
    fn spot_diagnostics(&self, spot: &CodeActionSpot) -> Vec<Diagnostic> {
        let here = (spot.line, spot.col);
        let there = spot.anchor.unwrap_or(here);
        let (start, end) = (here.min(there), here.max(there));
        self.lsp
            .diagnostics(&spot.path)
            .iter()
            .filter(|d| d.start <= end && d.end >= start)
            .cloned()
            .collect()
    }

    fn request_code_actions(&mut self, spot: CodeActionSpot, pick: bool) {
        let Some(index) = self.doc_index(&spot.path) else {
            return;
        };
        let ed = &self.workspace.docs()[index];
        let encoding = self.lsp.encoding(&spot.path);
        let here = (spot.line, spot.col);
        let there = spot.anchor.unwrap_or(here);
        let (start, end) = (here.min(there), here.max(there));
        let diagnostics: Vec<Value> = self
            .spot_diagnostics(&spot)
            .iter()
            .map(|d| lsp_diagnostic(ed, d, encoding))
            .collect();
        let params = json!({
            "textDocument": {"uri": lsp::path_to_uri(&spot.path)},
            "range": {
                "start": lsp::lsp_position(ed, start.0, start.1, encoding),
                "end": lsp::lsp_position(ed, end.0, end.1, encoding),
            },
            // Invoked (1) or automatic (2).
            "context": {"diagnostics": diagnostics, "triggerKind": if pick { 1 } else { 2 }},
        });
        let path = spot.path.clone();
        let request = Request::CodeActions { spot, pick };
        self.lsp
            .request(&path, "textDocument/codeAction", params, request);
    }

    /// Ctrl+.: requests actions to pick from.
    pub(super) fn quick_fix(&mut self) {
        if self.lsp_target("Quick Fix", "codeActionProvider").is_none() {
            return;
        }
        let Some(spot) = self.code_action_spot() else {
            return;
        };
        self.lsp
            .cancel(|r| matches!(r, Request::CodeActions { pick: true, .. }));
        self.request_code_actions(spot, true);
    }

    /// Actions arrived, for the lightbulb or the menu (if the cursor stayed).
    pub(super) fn code_actions_came(
        &mut self,
        spot: CodeActionSpot,
        pick: bool,
        result: &Value,
        encoding: PosEncoding,
    ) {
        let mut actions: Vec<Value> = result
            .as_array()
            .into_iter()
            .flatten()
            .filter(|action| action.get("disabled").is_none())
            .filter(|action| action["title"].is_string())
            .cloned()
            .collect();
        actions.sort_by_key(group_of);
        if !pick {
            if self.code_action_asked.as_ref() == Some(&spot) {
                self.line_actions = Some(LineActions {
                    spot,
                    count: actions.len(),
                });
            }
            return;
        }
        if self.code_action_spot().as_ref() != Some(&spot) {
            return;
        }
        if actions.is_empty() {
            self.message = Some("No code actions available".into());
            return;
        }
        let mut entries = Vec::new();
        let mut last_group = None;
        self.code_action_choices = actions
            .into_iter()
            .enumerate()
            .map(|(i, action)| {
                let group = group_of(&action).0;
                if last_group.is_some_and(|g| g != group) {
                    entries.push(Entry::Separator);
                }
                last_group = Some(group);
                entries.push(Entry::Action(i));
                ActionChoice {
                    title: action["title"].as_str().unwrap_or_default().to_owned(),
                    action,
                    path: spot.path.clone(),
                    encoding,
                }
            })
            .collect();
        let at = self
            .view
            .cursor_cell
            .map_or((self.view.editor_text.x, self.view.editor_text.y), |c| {
                (c.x, c.y + 1)
            });
        self.menu = Some(Menu {
            entries,
            selected: Some(0),
            anchor: Some(at),
        });
    }

    /// Runs the picked action: edit, then command.
    pub(super) fn run_code_action(&mut self, index: usize) {
        let Some(choice) = self.code_action_choices.get(index).cloned() else {
            return;
        };
        self.focus = super::Focus::Editor;
        let action = &choice.action;
        let mut failed = None;
        if action["edit"].is_object() {
            let outcome = self.apply_workspace_edit(&action["edit"], choice.encoding);
            if !outcome.errors.is_empty() {
                failed = Some(outcome.errors.join(", "));
            }
        }
        // An action is a command or carries one.
        let command = if action["command"].is_string() {
            Some(action.clone())
        } else {
            action.get("command").filter(|c| c.is_object()).cloned()
        };
        if let Some(command) = command {
            let params = json!({
                "command": command["command"],
                "arguments": command.get("arguments").cloned().unwrap_or(json!([])),
            });
            let request = Request::ExecuteCommand {
                title: choice.title.clone(),
            };
            self.lsp
                .request(&choice.path, "workspace/executeCommand", params, request);
        }
        self.line_actions = None;
        self.code_action_asked = None;
        self.message = Some(match failed {
            Some(errors) => format!("{}: failed in {errors}", choice.title),
            None => choice.title,
        });
    }

    /// A server-requested edit, applied like a code action's.
    pub(super) fn server_edit(&mut self, edit: &Value, label: &str, encoding: PosEncoding) {
        let outcome = self.apply_workspace_edit(edit, encoding);
        if !outcome.errors.is_empty() {
            self.message = Some(format!("Edit failed in {}", outcome.errors.join(", ")));
        } else if !label.is_empty() {
            self.message = Some(label.to_owned());
        }
        self.line_actions = None;
        self.code_action_asked = None;
    }
}
