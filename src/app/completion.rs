//! Completion (Ctrl+Space and as you type) and signature help.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use super::{App, lsp::markup_text};
use crate::{
    editor::Editor,
    lsp::{self, PosEncoding, Request},
    quick, snippet,
};

/// Max visible suggestions.
pub const COMPLETION_ROWS: usize = 10;

/// Completion popup for the word at `line`, `col`.
pub struct Completion {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    items: Vec<CompletionItem>,
    /// Matching items, best first.
    pub shown: Vec<usize>,
    pub selected: usize,
    pub scroll: usize,
    /// Partial list: re-request while typing.
    incomplete: bool,
    encoding: PosEncoding,
}

/// A suggestion.
pub struct CompletionItem {
    pub label: String,
    pub detail: String,
    /// LSP `CompletionItemKind`.
    pub kind: u64,
    filter: String,
    sort: String,
    raw: Value,
}

impl CompletionItem {
    /// A local suggestion (user snippet, choice): `label` inserts `text`, as a
    /// snippet if `snippet`.
    pub(super) fn own(label: &str, text: &str, detail: &str, snippet: bool) -> Self {
        let kind = if snippet { 15 } else { 12 };
        Self {
            label: label.to_string(),
            detail: detail.to_string(),
            kind,
            filter: label.to_string(),
            sort: label.to_string(),
            raw: json!({
                "label": label,
                "insertText": text,
                "insertTextFormat": if snippet { 2 } else { 1 },
            }),
        }
    }
}

impl CompletionItem {
    /// Sorted by `sort` instead of the label.
    pub(super) fn sorted_as(mut self, sort: String) -> Self {
        self.sort = sort;
        self
    }
}

impl Completion {
    /// A popup of local items for the word at `col`; `None` if none match.
    pub(super) fn own(
        path: PathBuf,
        line: usize,
        col: usize,
        items: Vec<CompletionItem>,
        typed: &str,
    ) -> Option<Self> {
        let mut completion = Self {
            path,
            line,
            col,
            items,
            shown: Vec::new(),
            selected: 0,
            scroll: 0,
            incomplete: false,
            encoding: PosEncoding::default(),
        };
        completion.filter(typed);
        (!completion.shown.is_empty()).then_some(completion)
    }

    pub fn item(&self, shown: usize) -> Option<&CompletionItem> {
        self.items.get(*self.shown.get(shown)?)
    }

    /// Keeps items matching `typed`, best first (server order if empty).
    fn filter(&mut self, typed: &str) {
        let mut scored: Vec<(i64, usize)> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                if typed.is_empty() {
                    return Some((0, i));
                }
                let (score, _) = quick::score_path(typed, &item.filter)?;
                Some((score, i))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| self.items[a.1].sort.cmp(&self.items[b.1].sort))
        });
        self.shown = scored.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
        self.scroll = 0;
    }

    fn move_selection(&mut self, delta: isize) {
        let len = self.shown.len();
        if len == 0 {
            return;
        }
        self.selected = if delta.abs() == 1 {
            (self.selected as isize + delta).rem_euclid(len as isize) as usize
        } else {
            self.selected.saturating_add_signed(delta).min(len - 1)
        };
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + COMPLETION_ROWS {
            self.scroll = self.selected + 1 - COMPLETION_ROWS;
        }
    }
}

/// Signature popup: signature and active parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureHelp {
    pub path: PathBuf,
    pub label: String,
    /// Char range in the label.
    pub active: Option<std::ops::Range<usize>>,
    /// First documentation paragraph.
    pub documentation: String,
}

impl App {
    // ── Completion ──────────────────────────────────────────────────────

    /// Popup keys, before the editor's: Up / Down / PageUp / PageDown select,
    /// Enter or Tab accept, Esc closes. Returns whether handled.
    pub(super) fn on_popup_key(&mut self, key: KeyEvent) -> bool {
        // Another file's popups (left by a command or a click) take no keys.
        let here = self.workspace.active().and_then(|ed| ed.buffer.path());
        if self
            .completion
            .as_ref()
            .is_some_and(|c| here != Some(c.path.as_path()))
        {
            self.completion = None;
        }
        if self
            .signature
            .as_ref()
            .is_some_and(|s| here != Some(s.path.as_path()))
        {
            self.signature = None;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
        if let Some(completion) = &mut self.completion {
            match key.code {
                KeyCode::Up if plain => completion.move_selection(-1),
                KeyCode::Down if plain => completion.move_selection(1),
                KeyCode::PageUp => completion.move_selection(-(COMPLETION_ROWS as isize)),
                KeyCode::PageDown => completion.move_selection(COMPLETION_ROWS as isize),
                KeyCode::Enter | KeyCode::Tab if plain => self.accept_completion(),
                KeyCode::Esc => self.completion = None,
                _ => return false,
            }
            return true;
        }
        if self.signature.is_some() && key.code == KeyCode::Esc {
            self.signature = None;
            return true;
        }
        // Ctrl+Space (legacy: Ctrl+`) suggests; Ctrl+Shift+Space (or
        // Ctrl+Alt+Space, where kitty keeps that) shows the signature.
        if ctrl && key.code == KeyCode::Char(' ') && self.keyboard_enhanced {
            if key
                .modifiers
                .intersects(KeyModifiers::SHIFT | KeyModifiers::ALT)
            {
                self.request_signature();
            } else {
                self.trigger_suggest();
            }
            return true;
        }
        false
    }

    /// After an editor key: words and trigger characters request suggestions,
    /// the popup follows typing, `(` and `,` request the signature.
    pub(super) fn after_editor_key(&mut self, key: KeyEvent) {
        let typed = match key.code {
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                Some(c)
            }
            _ => None,
        };
        let edited = typed.is_some() || matches!(key.code, KeyCode::Backspace | KeyCode::Delete);
        // Snippet mirrors follow typing.
        if let Some(ed) = self.workspace.active_mut() {
            ed.after_snippet_edit();
        }
        let Some(ed) = self.workspace.active() else {
            self.completion = None;
            self.signature = None;
            return;
        };
        // An untitled file: no server, and no popup of another file's.
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            self.completion = None;
            self.signature = None;
            return;
        };
        let cursor = ed.cursor();
        let word_start = word_start(ed);
        let completion_triggers = self.lsp.trigger_characters(&path, "completionProvider");
        let signature_triggers = self.lsp.trigger_characters(&path, "signatureHelpProvider");
        let is_trigger = |c: char, list: &[String]| list.iter().any(|t| t.starts_with(c));

        // Filter the popup by the word; close it when the cursor leaves the
        // word or another key is pressed.
        if let Some(completion) = &self.completion {
            let inside = completion.path == path
                && completion.line == cursor.line
                && cursor.col >= completion.col
                && word_start <= completion.col;
            let other_key = !edited && !matches!(key.code, KeyCode::Left | KeyCode::Right);
            if !inside || other_key {
                self.completion = None;
            }
            if let Some(completion) = &mut self.completion {
                let typed_word: String = ed
                    .buffer
                    .line_chars(cursor.line)
                    .skip(completion.col)
                    .take(cursor.col - completion.col)
                    .collect();
                if completion.incomplete && edited {
                    let col = completion.col;
                    self.request_completion(&path, cursor.line, col, None);
                } else {
                    completion.filter(&typed_word);
                    if completion.shown.is_empty() {
                        self.completion = None;
                    }
                }
            }
        }
        if let Some(c) = typed {
            if is_trigger(c, &completion_triggers) {
                self.request_completion(&path, cursor.line, cursor.col, Some(c));
            } else if self.completion.is_none()
                && is_word_char(c)
                && self
                    .workspace
                    .active()
                    .is_some_and(|ed| ed.settings().quick_suggestions)
            {
                self.request_completion(&path, cursor.line, word_start, None);
            }
            if is_trigger(c, &signature_triggers) {
                self.request_signature();
            } else if self.signature.is_some() {
                // Retrigger while typing arguments; the server says when the
                // call ends.
                self.request_signature();
            }
        } else if edited && self.signature.is_some() {
            self.request_signature();
        } else if !edited
            && self.signature.is_some()
            && !matches!(key.code, KeyCode::Left | KeyCode::Right)
        {
            self.signature = None;
        }
    }

    /// Ctrl+Space: suggestions at the cursor.
    pub(super) fn trigger_suggest(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        let line = ed.cursor().line;
        let col = word_start(ed);
        self.request_completion(&path, line, col, None);
    }

    fn request_completion(&mut self, path: &Path, line: usize, col: usize, trigger: Option<char>) {
        self.sync_lsp();
        if !self.lsp.has_server(path) || self.lsp.capability(path, "completionProvider").is_none() {
            // Without a server: user snippets only.
            if trigger.is_none() {
                self.suggest_user_snippets(path, line, col);
            }
            return;
        }
        let Some(params) = self.position_params(path) else {
            return;
        };
        let mut params = params;
        params["context"] = match trigger {
            Some(c) => json!({"triggerKind": 2, "triggerCharacter": c.to_string()}),
            None => json!({"triggerKind": 1}),
        };
        self.lsp.cancel(|r| matches!(r, Request::Completion { .. }));
        let request = Request::Completion {
            path: path.to_path_buf(),
            line,
            col,
        };
        self.lsp
            .request(path, "textDocument/completion", params, request);
    }

    /// Suggestions arrived: shown if the cursor is still in the word.
    pub(super) fn completed(
        &mut self,
        path: PathBuf,
        line: usize,
        col: usize,
        result: &Value,
        encoding: PosEncoding,
    ) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let cursor = ed.cursor();
        if ed.buffer.path() != Some(&path) || cursor.line != line || cursor.col < col {
            return;
        }
        let (list, incomplete) = match result {
            Value::Array(items) => (items.clone(), false),
            Value::Object(_) => (
                result["items"].as_array().cloned().unwrap_or_default(),
                result["isIncomplete"].as_bool().unwrap_or(false),
            ),
            _ => (Vec::new(), false),
        };
        let mut items: Vec<CompletionItem> = list
            .into_iter()
            .map(|raw| {
                // clangd prefixes some with a space or bullet.
                let label = raw["label"].as_str().unwrap_or_default();
                let label = label.trim_start_matches([' ', '•']).to_string();
                CompletionItem {
                    detail: raw["detail"]
                        .as_str()
                        .or_else(|| raw["labelDetails"]["description"].as_str())
                        .unwrap_or_default()
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                    kind: raw["kind"].as_u64().unwrap_or(1),
                    filter: raw["filterText"].as_str().unwrap_or(&label).to_string(),
                    sort: raw["sortText"].as_str().unwrap_or(&label).to_string(),
                    label,
                    raw,
                }
            })
            .collect();
        items.extend(self.user_snippet_items(&path));
        let typed: String = ed
            .buffer
            .line_chars(line)
            .skip(col)
            .take(cursor.col - col)
            .collect();
        let mut completion = Completion {
            path,
            line,
            col,
            items,
            shown: Vec::new(),
            selected: 0,
            scroll: 0,
            incomplete,
            encoding,
        };
        completion.filter(&typed);
        self.completion = (!completion.shown.is_empty()).then_some(completion);
    }

    /// Accepts a suggestion: replaces the word (snippets start stops) and
    /// applies extra edits (imports).
    pub(super) fn accept_completion(&mut self) {
        let Some(completion) = self.completion.take() else {
            return;
        };
        let Some(item) = completion.item(completion.selected) else {
            return;
        };
        let raw = item.raw.clone();
        let label = item.label.clone();
        let encoding = completion.encoding;
        let context = self.snippet_context(raw["insertText"].as_str().unwrap_or_default());
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let cursor_idx = ed.cursor_index();
        let (start, text) = match raw.get("textEdit") {
            Some(edit) => {
                let range = &edit
                    .get("range")
                    .or_else(|| edit.get("replace"))
                    .cloned()
                    .unwrap_or(Value::Null);
                let start = lsp::char_range(ed, range, encoding).start;
                let text = edit["newText"].as_str().unwrap_or(&label).to_string();
                (start.min(cursor_idx), text)
            }
            None => {
                let start = ed.buffer.char_idx(completion.line, completion.col);
                let text = raw["insertText"].as_str().unwrap_or(&label).to_string();
                (start.min(cursor_idx), text)
            }
        };
        let is_snippet = raw["insertTextFormat"].as_u64() == Some(2);
        let mut edits = lsp::text_edits(ed, &raw["additionalTextEdits"], encoding);
        edits.retain(|(range, _)| range.end <= start || range.start >= cursor_idx);
        let shift: isize = edits
            .iter()
            .filter(|(range, _)| range.end <= start)
            .map(|(range, text)| text.chars().count() as isize - range.len() as isize)
            .sum();
        if is_snippet {
            let parsed = snippet::parse_with(&text, &|name| snippet::variable(name, &context));
            let parsed = ed.fit_snippet(&parsed, start);
            edits.push((start..cursor_idx, parsed.text.clone()));
            ed.replace_ranges(edits);
            let at = start.saturating_add_signed(shift);
            ed.start_snippet(at, &parsed);
            self.show_snippet_choices();
        } else {
            edits.push((start..cursor_idx, text));
            ed.replace_ranges(edits);
        }
        // Function completions request parameter hints.
        if raw["command"]["command"].as_str() == Some("editor.action.triggerParameterHints") {
            self.request_signature();
        }
    }

    // ── Signature help ──────────────────────────────────────────────────

    pub(super) fn request_signature(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        self.sync_lsp();
        if self
            .lsp
            .capability(&path, "signatureHelpProvider")
            .is_none()
        {
            return;
        }
        let Some(params) = self.position_params(&path) else {
            return;
        };
        self.lsp
            .cancel(|r| matches!(r, Request::SignatureHelp { .. }));
        let request = Request::SignatureHelp { path: path.clone() };
        self.lsp
            .request(&path, "textDocument/signatureHelp", params, request);
    }

    pub(super) fn signature_came(&mut self, path: PathBuf, result: &Value, _encoding: PosEncoding) {
        let signatures = result["signatures"].as_array().cloned().unwrap_or_default();
        let active = result["activeSignature"].as_u64().unwrap_or(0) as usize;
        let Some(signature) = signatures.get(active).or_else(|| signatures.first()) else {
            self.signature = None;
            return;
        };
        let label = signature["label"].as_str().unwrap_or_default().to_string();
        let parameter = signature["activeParameter"]
            .as_u64()
            .or_else(|| result["activeParameter"].as_u64())
            .unwrap_or(0) as usize;
        let active = signature["parameters"]
            .as_array()
            .and_then(|params| params.get(parameter))
            .and_then(|param| match &param["label"] {
                // UTF-16 offsets into the label.
                Value::Array(range) => {
                    let start = range.first()?.as_u64()? as usize;
                    let end = range.get(1)?.as_u64()? as usize;
                    let start = lsp::from_lsp_col(label.chars(), start, PosEncoding::Utf16);
                    let end = lsp::from_lsp_col(label.chars(), end, PosEncoding::Utf16);
                    Some(start..end)
                }
                Value::String(text) => {
                    let at = label.find(text.as_str())?;
                    let start = label[..at].chars().count();
                    Some(start..start + text.chars().count())
                }
                _ => None,
            });
        let documentation = markup_text(&signature["documentation"])
            .split("\n\n")
            .next()
            .unwrap_or_default()
            .replace('\n', " ");
        self.signature = Some(SignatureHelp {
            path,
            label,
            active,
            documentation,
        });
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Start of the word before the cursor.
fn word_start(ed: &Editor) -> usize {
    let cursor = ed.cursor();
    let chars: Vec<char> = ed.buffer.line_chars(cursor.line).take(cursor.col).collect();
    let mut col = chars.len();
    while col > 0 && is_word_char(chars[col - 1]) {
        col -= 1;
    }
    col
}
