//! The Run and Debug view's values: the chosen frame's scopes and variables,
//! and watch expressions (kept per folder in the session), each a tree
//! fetched as it opens. What stays open is kept by key across stops, and a
//! value that differs from the last stop's is marked.

use super::{App, Focus, PromptAction, RunRow, RunSection, edit_field};
use crate::{clipboard::Clip, dap::State, prompt::Prompt};

/// Joins a key's parts: a scope's (`s`, the frame's function, the scope's
/// name) or a watch's (`w`, its expression), then each variable's name.
const SEP: char = '\u{1f}';

impl App {
    /// The chosen frame's scopes, each with its variables when open.
    pub(super) fn variable_rows(&self, rows: &mut Vec<RunRow>) {
        if self.dap.state() != Some(State::Stopped) {
            rows.push(RunRow::Note("Not paused".into()));
            return;
        }
        let Some(scopes) = self.dap.scopes() else {
            rows.push(RunRow::Note("Loading…".into()));
            return;
        };
        let function = self.chosen_function();
        for scope in scopes {
            let key = format!("s{SEP}{function}{SEP}{}", scope.name);
            let open = self.value_open(&key);
            rows.push(RunRow::Value {
                key: key.clone(),
                depth: 0,
                name: scope.name.clone(),
                value: String::new(),
                kind: None,
                reference: scope.reference,
            });
            if open {
                self.push_children(rows, &key, scope.reference, 1);
            }
        }
    }

    /// The watch expressions, each with its children when open.
    pub(super) fn watch_rows(&self, rows: &mut Vec<RunRow>) {
        if self.run_view.watches.is_empty() {
            rows.push(RunRow::Note("None yet: Insert adds an expression".into()));
        }
        for (i, expression) in self.run_view.watches.iter().enumerate() {
            rows.push(RunRow::Watch(i));
            let key = format!("w{SEP}{expression}");
            if let Some(Ok(value)) = self.dap.evaluated(expression)
                && value.reference != 0
                && self.value_open(&key)
            {
                self.push_children(rows, &key, value.reference, 1);
            }
        }
    }

    fn push_children(&self, rows: &mut Vec<RunRow>, parent: &str, reference: i64, depth: usize) {
        let Some(variables) = self.dap.variables(reference) else {
            let indent = "  ".repeat(depth);
            rows.push(RunRow::Note(format!("{indent}Loading…")));
            return;
        };
        for v in variables {
            let key = format!("{parent}{SEP}{}", v.name);
            rows.push(RunRow::Value {
                key: key.clone(),
                depth,
                name: v.name.clone(),
                value: v.value.clone(),
                kind: v.kind.clone(),
                reference: v.reference,
            });
            if v.reference != 0 && self.value_open(&key) {
                self.push_children(rows, &key, v.reference, depth + 1);
            }
        }
    }

    /// The chosen frame's function: scopes are kept open by it.
    fn chosen_function(&self) -> String {
        self.dap
            .selected_frame()
            .and_then(|i| self.dap.frames().get(i))
            .map(|f| f.name.clone())
            .unwrap_or_default()
    }

    /// A scope opens by itself if it is the first that is quick to fetch;
    /// nothing else does.
    fn value_open_by_default(&self, key: &str) -> bool {
        let mut parts = key.split(SEP);
        if parts.next() != Some("s") {
            return false;
        }
        let (Some(_), Some(scope), None) = (parts.next(), parts.next(), parts.next()) else {
            return false;
        };
        let first = self
            .dap
            .scopes()
            .and_then(|scopes| scopes.iter().find(|s| !s.expensive));
        first.is_some_and(|s| s.name == scope)
    }

    pub fn value_open(&self, key: &str) -> bool {
        self.value_open_by_default(key) != self.run_view.toggled.contains(key)
    }

    pub(super) fn toggle_value(&mut self, key: &str) {
        if !self.run_view.toggled.remove(key) {
            self.run_view.toggled.insert(key.to_string());
        }
    }

    /// Whether the value differs from the last stop's.
    pub fn value_changed(&self, key: &str, value: &str) -> bool {
        self.run_view
            .before
            .get(key)
            .is_some_and(|before| before != value)
    }

    /// Before drawing, while debugging: what is open and not yet fetched
    /// asked for, and the values shown noted, to mark the next stop's that
    /// differ.
    pub(super) fn fetch_values(&mut self) {
        if self.dap.state() != Some(State::Stopped) {
            return;
        }
        for expression in self.run_view.watches.clone() {
            if self.dap.evaluated(&expression).is_none() {
                self.dap.want_evaluation(&expression);
            }
        }
        for row in self.run_rows() {
            match row {
                RunRow::Value {
                    key,
                    value,
                    reference,
                    depth,
                    ..
                } => {
                    if reference != 0
                        && self.value_open(&key)
                        && self.dap.variables(reference).is_none()
                    {
                        self.dap.want_variables(reference);
                    }
                    if depth > 0 {
                        self.run_view.seen.insert(key, value);
                    }
                }
                RunRow::Watch(i) => {
                    let expression = &self.run_view.watches[i];
                    let key = format!("w{SEP}{expression}");
                    if let Some(Ok(value)) = self.dap.evaluated(expression).cloned() {
                        if value.reference != 0
                            && self.value_open(&key)
                            && self.dap.variables(value.reference).is_none()
                        {
                            self.dap.want_variables(value.reference);
                        }
                        self.run_view.seen.insert(key, value.value);
                    }
                }
                _ => {}
            }
        }
    }

    /// A new stop: the values shown at the last are what this one's are
    /// compared with.
    pub(super) fn values_stopped(&mut self) {
        self.run_view.before = std::mem::take(&mut self.run_view.seen);
    }

    /// The watch expression's key, for its children's.
    pub fn watch_key(&self, index: usize) -> Option<String> {
        let expression = self.run_view.watches.get(index)?;
        Some(format!("w{SEP}{expression}"))
    }

    /// The selected row, if it is one of the view's and the view is shown.
    fn selected_run_row_here(&self) -> Option<RunRow> {
        let rows = self.run_rows();
        rows.get(self.run_view.selected.min(rows.len().saturating_sub(1)))
            .cloned()
    }

    /// Debug: Add Watch Expression (Insert in the view): asks for it.
    pub(super) fn add_watch_expression(&mut self) {
        self.prompt = Some(Prompt::new("Expression to watch (Enter)", String::new()));
        self.prompt_action = PromptAction::Watch(None);
    }

    /// Debug: Add to Watch: a variable's name in the view, else the
    /// editor's selection or the word at its cursor.
    pub(super) fn add_to_watch(&mut self) {
        let from_view =
            self.focus == Focus::Sidebar && self.sidebar_view == crate::icons::Activity::Run;
        let expression = match self.selected_run_row_here() {
            Some(RunRow::Value { name, depth, .. }) if from_view && depth > 0 => Some(name),
            _ => self.workspace.active().and_then(|ed| {
                ed.selected_text().or_else(|| {
                    ed.word_range_at_cursor()
                        .map(|range| ed.buffer.slice(range))
                })
            }),
        };
        match expression
            .map(|e| e.trim().to_string())
            .filter(|e| !e.is_empty())
        {
            Some(expression) => self.add_watch(expression),
            None => self.add_watch_expression(),
        }
    }

    fn add_watch(&mut self, expression: String) {
        if !self.run_view.watches.contains(&expression) {
            self.run_view.watches.push(expression);
        }
        self.run_view.folded.retain(|&s| s != RunSection::Watch);
    }

    /// The watch selected in the view, or says so.
    fn selected_watch(&mut self) -> Option<usize> {
        match self.selected_run_row_here() {
            Some(RunRow::Watch(i)) => Some(i),
            _ => {
                self.message = Some("Select a watch expression in Run and Debug".into());
                None
            }
        }
    }

    /// Debug: Edit Watch Expression (F2 in the view).
    pub(super) fn edit_watch_expression(&mut self) {
        let Some(index) = self.selected_watch() else {
            return;
        };
        let text = self.run_view.watches[index].clone();
        self.prompt = Some(Prompt::new(
            "Expression to watch (Enter; empty removes it)",
            text,
        ));
        self.prompt_action = PromptAction::Watch(Some(index));
    }

    /// Debug: Remove Expression (Delete in the view).
    pub(super) fn remove_watch_expression(&mut self) {
        if let Some(index) = self.selected_watch() {
            self.run_view.watches.remove(index);
        }
    }

    /// Debug: Remove All Expressions.
    pub(super) fn remove_all_watch_expressions(&mut self) {
        self.run_view.watches.clear();
    }

    /// Enter adds (or changes) the expression; Esc leaves it.
    pub(super) fn on_watch_key(
        &mut self,
        key: ratatui::crossterm::event::KeyEvent,
        index: Option<usize>,
    ) {
        use ratatui::crossterm::event::KeyCode;
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.prompt = None,
            KeyCode::Enter => {
                let text = prompt.field.text.trim().to_string();
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                match (index, text.is_empty()) {
                    (None, true) => {}
                    (None, false) => self.add_watch(text),
                    (Some(i), true) if i < self.run_view.watches.len() => {
                        self.run_view.watches.remove(i);
                    }
                    (Some(i), false) if i < self.run_view.watches.len() => {
                        self.run_view.watches[i] = text;
                    }
                    _ => {}
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {}
            _ => {
                edit_field(&mut prompt.field, key);
            }
        }
    }

    /// Debug: Copy Value (Ctrl+C in the view): the selected variable's or
    /// watch's.
    pub(super) fn copy_value(&mut self) {
        let value = match self.selected_run_row_here() {
            Some(RunRow::Value { value, depth, .. }) if depth > 0 => Some(value),
            Some(RunRow::Watch(i)) => {
                let expression = &self.run_view.watches[i];
                match self.dap.evaluated(expression) {
                    Some(Ok(v)) => Some(v.value.clone()),
                    _ => None,
                }
            }
            _ => None,
        };
        let Some(value) = value else {
            self.message = Some("Select a variable or a watch in Run and Debug".into());
            return;
        };
        self.clipboard.copy(Clip {
            text: value.clone(),
            linewise: false,
        });
        self.message = Some(format!("Copied {value}"));
    }

    /// What resting on a value's row says.
    pub(super) fn value_tip(&self, row: &RunRow) -> Option<Vec<String>> {
        Some(match row {
            RunRow::Value {
                name,
                value,
                kind,
                depth,
                ..
            } => {
                if *depth == 0 {
                    return None;
                }
                let mut tip = vec![format!("{name}: {value}")];
                if let Some(kind) = kind {
                    tip.push(kind.clone());
                }
                tip
            }
            &RunRow::Watch(i) => {
                let expression = self.run_view.watches.get(i)?;
                let mut tip = vec![expression.clone()];
                match self.dap.evaluated(expression) {
                    Some(Ok(v)) => {
                        tip.push(v.value.clone());
                        tip.extend(v.kind.clone());
                    }
                    Some(Err(why)) => tip.push(why.clone()),
                    None => tip.push("Evaluated when paused".into()),
                }
                tip.push("F2 edits it, Delete removes it".into());
                tip
            }
            _ => return None,
        })
    }
}
