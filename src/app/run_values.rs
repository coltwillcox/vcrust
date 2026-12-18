//! The Run and Debug view's values: the chosen frame's scopes and variables,
//! and watch expressions (kept per folder in the session), each a tree
//! fetched as it opens. What stays open is kept by key across stops, and a
//! value that differs from the last stop's is marked.

use super::{App, Focus, PromptAction, RunRow, RunSection, edit_field};
use crate::{
    clipboard::Clip,
    dap::{Children, State, Variable},
    prompt::Prompt,
};

/// Joins a key's parts: a scope's (`s`, the frame's function, the scope's
/// name) or a watch's (`w`, its expression), then each variable's name.
const SEP: char = '\u{1f}';

/// An array's elements are shown in pages of this many, pages of pages
/// past its square, as VS Code's.
pub const PAGE: usize = 100;

/// The children a hover shows: a long array's first few alone.
fn hover_children(value: &Variable) -> Children {
    match value.indexed > PAGE {
        true => Children::Indexed(0, HOVER_FIELDS),
        false => Children::All,
    }
}

/// The size of the pages `count` elements go in: no more than [`PAGE`] of
/// them.
fn page_size(count: usize) -> usize {
    let mut size = PAGE;
    while count.div_ceil(size) > PAGE {
        size *= PAGE;
    }
    size
}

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
                page: false,
                parent: 0,
            });
            if open {
                self.push_children(rows, &key, scope.reference, 0, 0, 1);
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
                self.push_children(rows, &key, value.reference, value.indexed, value.named, 1);
            }
        }
    }

    /// `reference`'s children under `parent`: more than [`PAGE`] by index
    /// (as the adapter counts them, `indexed`) go in pages fetched as they
    /// open, its named ones first; more than that fetched at once (an
    /// adapter that does not count them) go in pages too.
    fn push_children(
        &self,
        rows: &mut Vec<RunRow>,
        parent: &str,
        reference: i64,
        indexed: usize,
        named: usize,
        depth: usize,
    ) {
        if indexed > PAGE {
            if named > 0 {
                self.push_set(rows, parent, reference, Children::Named, depth);
            }
            self.push_pages(rows, parent, reference, (0, indexed), None, depth);
            return;
        }
        match self.dap.variables(reference) {
            Some(list) if list.len() > PAGE => {
                self.push_pages(rows, parent, reference, (0, list.len()), Some(list), depth)
            }
            _ => self.push_set(rows, parent, reference, Children::All, depth),
        }
    }

    /// Those children, each with its own when open; or Loading.
    fn push_set(
        &self,
        rows: &mut Vec<RunRow>,
        parent: &str,
        reference: i64,
        children: Children,
        depth: usize,
    ) {
        match self.dap.children(reference, children) {
            Some(list) => self.push_values(rows, parent, reference, list, depth),
            None => rows.push(RunRow::Loading {
                depth,
                reference,
                children,
            }),
        }
    }

    fn push_values(
        &self,
        rows: &mut Vec<RunRow>,
        parent: &str,
        container: i64,
        list: &[Variable],
        depth: usize,
    ) {
        for v in list {
            let key = format!("{parent}{SEP}{}", v.name);
            rows.push(RunRow::Value {
                key: key.clone(),
                depth,
                name: v.name.clone(),
                value: v.value.clone(),
                kind: v.kind.clone(),
                reference: v.reference,
                page: false,
                parent: container,
            });
            if v.reference != 0 && self.value_open(&key) {
                self.push_children(rows, &key, v.reference, v.indexed, v.named, depth + 1);
            }
        }
    }

    /// Elements `start` to `start + count` of `reference`'s: in pages while
    /// more than [`PAGE`], each opening to its own; then the elements,
    /// fetched (or from `list`, fetched whole).
    fn push_pages(
        &self,
        rows: &mut Vec<RunRow>,
        parent: &str,
        reference: i64,
        (start, count): (usize, usize),
        list: Option<&[Variable]>,
        depth: usize,
    ) {
        if count <= PAGE {
            match list {
                Some(list) => {
                    let end = (start + count).min(list.len());
                    let page = &list[start.min(end)..end];
                    self.push_values(rows, parent, reference, page, depth);
                }
                None => {
                    let children = Children::Indexed(start, count);
                    self.push_set(rows, parent, reference, children, depth);
                }
            }
            return;
        }
        let size = page_size(count);
        for from in (start..start + count).step_by(size) {
            let to = (from + size).min(start + count) - 1;
            let name = format!("[{from}..{to}]");
            let key = format!("{parent}{SEP}{name}");
            let open = self.value_open(&key);
            rows.push(RunRow::Value {
                key: key.clone(),
                depth,
                name,
                value: String::new(),
                kind: None,
                reference,
                page: true,
                parent: reference,
            });
            if open {
                let within = (from, to + 1 - from);
                self.push_pages(rows, &key, reference, within, list, depth + 1);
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
                    depth,
                    page: false,
                    ..
                } => {
                    if depth > 0 {
                        self.run_view.seen.insert(key, value);
                    }
                }
                // What is shown open, fetched.
                RunRow::Loading {
                    reference,
                    children,
                    ..
                } => self.dap.want_children(reference, children),
                RunRow::Watch(i) => {
                    let expression = &self.run_view.watches[i];
                    let key = format!("w{SEP}{expression}");
                    if let Some(Ok(value)) = self.dap.evaluated(expression).cloned() {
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
            Some(RunRow::Value {
                name,
                depth,
                page: false,
                ..
            }) if from_view && depth > 0 => Some(name),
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

    /// Debug: Set Value (F2 on a variable): a prompt with its value, set
    /// by the adapter; a watch's set as an expression, where the adapter can.
    pub(super) fn set_value(&mut self) {
        if self.dap.state() != Some(State::Stopped) {
            self.message = Some("Values are set while paused".into());
            return;
        }
        let (target, name, value) = match self.selected_run_row_here() {
            Some(RunRow::Value {
                name,
                value,
                parent,
                depth,
                page: false,
                ..
            }) if depth > 0 && parent != 0 => {
                let target = crate::dap::SetTarget::Variable {
                    parent,
                    name: name.clone(),
                };
                (target, name, value)
            }
            Some(RunRow::Watch(i)) => {
                let expression = self.run_view.watches[i].clone();
                let value = match self.dap.evaluated(&expression) {
                    Some(Ok(v)) => v.value.clone(),
                    _ => String::new(),
                };
                (
                    crate::dap::SetTarget::Watch(expression.clone()),
                    expression,
                    value,
                )
            }
            _ => {
                self.message = Some("Select a variable or a watch in Run and Debug".into());
                return;
            }
        };
        if let Err(why) = self.dap.can_set(&target) {
            self.message = Some(why);
            return;
        }
        let mut prompt = Prompt::new(format!("Set Value: {name} (Enter)"), "");
        prompt.field.set_selected(value);
        self.prompt = Some(prompt);
        self.prompt_action = PromptAction::SetValue(target);
    }

    /// Enter sets the value typed; Esc leaves it.
    pub(super) fn on_set_value_key(
        &mut self,
        key: ratatui::crossterm::event::KeyEvent,
        target: crate::dap::SetTarget,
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
                if !text.is_empty()
                    && let Err(why) = self.dap.set_value(target, &text)
                {
                    self.message = Some(why);
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {}
            _ => {
                edit_field(&mut prompt.field, key);
            }
        }
    }

    /// The adapter set a value (all are fetched again), or why not.
    pub(super) fn value_set(&mut self, name: String, result: Result<String, String>) {
        self.message = Some(match result {
            Ok(value) => format!("{name} = {value}"),
            Err(why) => format!("Could not set {name}: {why}"),
        });
    }

    /// Debug: Copy Value (Ctrl+C in the view): the selected variable's or
    /// watch's.
    pub(super) fn copy_value(&mut self) {
        let value = match self.selected_run_row_here() {
            Some(RunRow::Value {
                value,
                depth,
                page: false,
                ..
            }) if depth > 0 => Some(value),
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
                name, page: true, ..
            } => {
                let (from, to) = name.trim_matches(['[', ']']).split_once("..")?;
                vec![
                    format!("Elements {from} to {to}"),
                    "Fetched as they open: Enter or a click".into(),
                ]
            }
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

/// While paused, the expression under the mouse and its value, shown at the
/// top of the hover: `shown` lines there are its.
pub struct DebugHover {
    target: (std::path::PathBuf, usize, usize),
    expression: String,
    value: Option<crate::dap::Variable>,
    shown: usize,
}

/// The fields shown under a hovered value.
const HOVER_FIELDS: usize = 12;

impl App {
    /// Hovering at `line`, `col` of `path` while paused: the expression
    /// there (a name, with the fields it is reached through: `point.y`) is
    /// evaluated, its value shown when it comes.
    pub(super) fn request_debug_hover(&mut self, path: &std::path::Path, line: usize, col: usize) {
        self.debug_hover = None;
        if self.dap.state() != Some(State::Stopped) {
            return;
        }
        let Some(ed) = self
            .workspace
            .docs()
            .iter()
            .find(|ed| ed.buffer.path() == Some(path))
        else {
            return;
        };
        let chars: Vec<char> = ed.buffer.line_chars(line).collect();
        let Some(expression) = hover_expression(&chars, col) else {
            return;
        };
        if self.dap.evaluate_hover(&expression) {
            self.debug_hover = Some(DebugHover {
                target: (path.to_path_buf(), line, col),
                expression,
                value: None,
                shown: 0,
            });
        }
    }

    /// The hovered expression's value came: shown if the mouse stayed.
    pub(super) fn debug_hovered(
        &mut self,
        expression: String,
        value: Result<crate::dap::Variable, String>,
    ) {
        let Some(hover) = &mut self.debug_hover else {
            return;
        };
        if hover.expression != expression {
            return;
        }
        match value {
            Ok(value) => {
                let (reference, children) = (value.reference, hover_children(&value));
                hover.value = Some(value);
                self.dap.want_children(reference, children);
                self.refresh_debug_hover();
            }
            // Not a value (a keyword, a type...): nothing shown.
            Err(_) => self.debug_hover = None,
        }
    }

    /// The hover's first lines, the value's, written again (its fields may
    /// have come).
    pub(super) fn refresh_debug_hover(&mut self) {
        let Some(debug) = &self.debug_hover else {
            return;
        };
        let Some(value) = &debug.value else {
            return;
        };
        let Some(hover) = &mut self.hover else {
            return;
        };
        let (path, line, col) = debug.target.clone();
        if hover.target != (super::HoverTarget::Text { path, line, col }) {
            self.debug_hover = None;
            return;
        }
        let mut lines = vec![format!("{}: {}", debug.expression, value.value)];
        lines.extend(value.kind.clone());
        if let Some(fields) = self.dap.children(value.reference, hover_children(value)) {
            for v in fields.iter().take(HOVER_FIELDS) {
                lines.push(format!("  {}: {}", v.name, v.value));
            }
            // A long array's count, as the adapter says.
            let total = match value.indexed > PAGE {
                true => value.indexed,
                false => fields.len(),
            };
            if total > HOVER_FIELDS {
                lines.push(format!(
                    "  … {} more in Run and Debug",
                    total - HOVER_FIELDS
                ));
            }
        }
        let shown = debug.shown;
        let rest: Vec<String> = hover.lines.drain(shown.min(hover.lines.len())..).collect();
        hover.lines = lines;
        if !rest.is_empty() {
            hover.lines.push(String::new());
        }
        let count = hover.lines.len();
        hover
            .lines
            .extend(rest.into_iter().skip_while(String::is_empty));
        if let Some(debug) = &mut self.debug_hover {
            debug.shown = count;
        }
    }
}

/// The expression at `col`: the word there, with the `a.` and `a::` it is
/// reached through; none on a number or off a word.
fn hover_expression(chars: &[char], col: usize) -> Option<String> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    if !chars.get(col).is_some_and(|&c| word(c)) {
        return None;
    }
    let mut end = col;
    while end < chars.len() && word(chars[end]) {
        end += 1;
    }
    let mut start = col;
    loop {
        while start > 0 && word(chars[start - 1]) {
            start -= 1;
        }
        match chars[..start] {
            [.., c, '.'] if word(c) => start -= 1,
            [.., c, ':', ':'] if word(c) => start -= 2,
            _ => break,
        }
    }
    let expression: String = chars[start..end].iter().collect();
    let last = expression.rsplit(['.', ':']).next().unwrap_or_default();
    (!last.chars().all(|c| c.is_ascii_digit())).then_some(expression)
}

#[cfg(test)]
mod tests {
    use super::{hover_expression, page_size};

    #[test]
    fn pages_hold_a_hundred_or_a_hundred_pages() {
        assert_eq!(page_size(101), 100);
        assert_eq!(page_size(10_000), 100);
        assert_eq!(page_size(10_001), 10_000);
        assert_eq!(page_size(1_000_000), 10_000);
        assert_eq!(page_size(1_000_001), 1_000_000);
    }

    #[test]
    fn the_hovered_expression_takes_the_fields_before_it() {
        let at = |text: &str, col| hover_expression(&text.chars().collect::<Vec<_>>(), col);
        let line = "    let d = self.point.y + 10 * std::f64::MAX;";
        assert_eq!(at(line, 8).as_deref(), Some("d"));
        assert_eq!(at(line, 13).as_deref(), Some("self"));
        assert_eq!(at(line, 18).as_deref(), Some("self.point"));
        assert_eq!(at(line, 23).as_deref(), Some("self.point.y"));
        assert_eq!(at(line, 27), None, "a number");
        assert_eq!(at(line, 9), None, "off a word");
        assert_eq!(at(line, 43).as_deref(), Some("std::f64::MAX"));
        assert_eq!(at("x.0", 2), None);
    }
}
