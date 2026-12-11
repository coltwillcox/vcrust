//! Language features: diagnostics, hovers, definition (F12, peeked with
//! Alt+F12), references (Shift+F12), rename (F2), completion, signature help
//! and formatting.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Position,
};
use serde_json::{Value, json};

use super::{App, Focus, Hover, HoverTarget, PeekKind, PromptAction};
use crate::{
    buffer::Buffer,
    editor::Editor,
    lsp::{self, Diagnostic, Incoming, PosEncoding, Request, Severity, Update},
    prompt::Prompt,
    quick::{self, Item, QuickOpen, Target},
    snippet,
};

/// Max wait for format-on-save.
const FORMAT_TIMEOUT: Duration = Duration::from_millis(1500);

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

/// A save awaiting formatting.
pub struct PendingSave {
    path: PathBuf,
    deadline: Instant,
}

impl App {
    /// Sends document changes. Runs before drawing and each request.
    pub(super) fn sync_lsp(&mut self) {
        self.lsp.sync(self.workspace.docs());
        self.refresh_symbols();
    }

    /// A server message. Returns whether to redraw.
    pub(super) fn on_lsp(&mut self, server: usize, incoming: Incoming) -> bool {
        let updates = self.lsp.on_message(server, incoming, self.workspace.docs());
        let mut redraw = false;
        for update in updates {
            redraw = true;
            match update {
                Update::Diagnostics | Update::Progress => {}
                Update::InlayHintsRefresh => self.inlay_hints_changed(),
                Update::Message(text) => self.message = Some(text),
                Update::ApplyEdit {
                    edit,
                    label,
                    encoding,
                } => self.server_edit(&edit, &label, encoding),
                Update::Response {
                    request,
                    result: Err(err),
                    ..
                } => {
                    if let Request::Symbols { path, revision } = &request {
                        self.symbols_came(path.clone(), *revision, None, PosEncoding::default());
                    }
                    if let Request::Folding { path, revision } = &request {
                        self.folding_came(path, *revision, None);
                    }
                    if let Request::DocumentColor { path, revision } = &request {
                        self.document_colors_came(
                            path.clone(),
                            *revision,
                            None,
                            PosEncoding::default(),
                        );
                    }
                    if let Request::SelectionRange {
                        path,
                        revision,
                        origin,
                    } = &request
                    {
                        self.selection_ranges_came(
                            path.clone(),
                            *revision,
                            *origin,
                            None,
                            PosEncoding::default(),
                        );
                    }
                    if let Request::InlayHints { path, revision } = &request {
                        self.inlay_hints_came(
                            path.clone(),
                            *revision,
                            None,
                            PosEncoding::default(),
                        );
                    }
                    // Save even if formatting fails.
                    if let Request::Format {
                        path, save: true, ..
                    } = &request
                    {
                        self.finish_save(path.clone());
                    }
                    // Hover and completion errors (often "content modified")
                    // are noise.
                    if matches!(
                        request,
                        Request::Definition { .. }
                            | Request::References { .. }
                            | Request::Rename { .. }
                            | Request::Format { .. }
                            | Request::CodeActions { pick: true, .. }
                            | Request::ExecuteCommand { .. }
                    ) {
                        self.message = Some(format!("Language server: {err}"));
                    }
                }
                Update::Response {
                    request,
                    result: Ok(result),
                    encoding,
                } => self.on_response(request, result, encoding),
            }
        }
        redraw
    }

    fn on_response(&mut self, request: Request, result: Value, encoding: PosEncoding) {
        match request {
            Request::Hover { path, line, col } => self.hovered(&path, line, col, &result),
            Request::Definition {
                path,
                line,
                peek: true,
            } => self.peek_locations(PeekKind::Definition, path, line, &result, encoding),
            Request::Definition { .. } => {
                let locations = locations_of(&result);
                match locations.as_slice() {
                    [] => self.message = Some("No definition found".into()),
                    [(path, position)] => self.go_to_location(path, position, encoding),
                    _ => self.pick_location("Definitions", locations, encoding),
                }
            }
            Request::References { path, line } => {
                self.peek_locations(PeekKind::References, path, line, &result, encoding)
            }
            Request::Rename {
                path,
                name,
                revision,
            } => {
                // Edited meanwhile: the edits would be misplaced.
                let changed = self
                    .doc_index(&path)
                    .is_some_and(|i| self.workspace.docs()[i].buffer.revision() != revision);
                if changed {
                    self.message =
                        Some("Rename: the file changed meanwhile, nothing was renamed".into());
                } else {
                    self.apply_rename(&result, encoding, &name);
                }
            }
            Request::CodeActions { spot, pick } => {
                self.code_actions_came(spot, pick, &result, encoding)
            }
            Request::ExecuteCommand { .. } => {}
            Request::InlayHints { path, revision } => {
                self.inlay_hints_came(path, revision, Some(&result), encoding)
            }
            Request::Completion { path, line, col } => {
                self.completed(path, line, col, &result, encoding)
            }
            Request::SignatureHelp { path } => self.signature_came(path, &result, encoding),
            Request::Symbols { path, revision } => {
                self.symbols_came(path, revision, Some(&result), encoding)
            }
            Request::Folding { path, revision } => {
                self.folding_came(&path, revision, Some(&result))
            }
            Request::SelectionRange {
                path,
                revision,
                origin,
            } => self.selection_ranges_came(path, revision, origin, Some(&result), encoding),
            Request::DocumentColor { path, revision } => {
                self.document_colors_came(path, revision, Some(&result), encoding)
            }
            Request::Format {
                path,
                revision,
                save,
            } => {
                if let Some(index) = self.doc_index(&path) {
                    let ed = &mut self.workspace.docs_mut()[index];
                    if ed.buffer.revision() == revision {
                        let edits = lsp::text_edits(ed, &result, encoding);
                        ed.replace_ranges(edits);
                    }
                }
                if save {
                    self.finish_save(path);
                }
            }
        }
    }

    /// The active document's path, if its server supports `capability`.
    pub(super) fn lsp_target(&mut self, feature: &str, capability: &str) -> Option<PathBuf> {
        self.sync_lsp();
        let ed = self.workspace.active()?;
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            self.message = Some(format!("{feature}: save the file first"));
            return None;
        };
        if !self.lsp.has_server(&path) {
            let language = crate::language::language_name(&path);
            self.message = Some(format!("{feature}: no language server for {language}"));
            return None;
        }
        if self.lsp.capability(&path, capability).is_none() {
            let name = self.lsp.server_name(&path).unwrap_or("The language server");
            self.message = Some(format!("{feature}: {name} does not offer it"));
            return None;
        }
        Some(path)
    }

    /// Position params at the active cursor.
    fn position_params(&self, path: &Path) -> Option<Value> {
        let ed = self.workspace.active()?;
        let cursor = ed.cursor();
        let encoding = self.lsp.encoding(path);
        Some(json!({
            "textDocument": {"uri": lsp::path_to_uri(path)},
            "position": lsp::lsp_position(ed, cursor.line, cursor.col, encoding),
        }))
    }

    /// F12: go to definition.
    pub(super) fn go_to_definition(&mut self) {
        self.request_definition(false);
    }

    /// Alt+F12: the definition in a peek.
    pub(super) fn peek_definition(&mut self) {
        self.request_definition(true);
    }

    fn request_definition(&mut self, peek: bool) {
        let feature = if peek {
            "Peek Definition"
        } else {
            "Go to Definition"
        };
        let Some(path) = self.lsp_target(feature, "definitionProvider") else {
            return;
        };
        let Some(params) = self.position_params(&path) else {
            return;
        };
        let line = self.cursor_line();
        let request = Request::Definition {
            path: path.clone(),
            line,
            peek,
        };
        self.lsp
            .request(&path, "textDocument/definition", params, request);
    }

    /// The active cursor's line.
    fn cursor_line(&self) -> usize {
        self.workspace.active().map_or(0, |ed| ed.cursor().line)
    }

    /// Shift+F12: the references in a peek.
    pub(super) fn find_references(&mut self) {
        let Some(path) = self.lsp_target("Find References", "referencesProvider") else {
            return;
        };
        let Some(mut params) = self.position_params(&path) else {
            return;
        };
        params["context"] = json!({"includeDeclaration": true});
        let line = self.cursor_line();
        let request = Request::References {
            path: path.clone(),
            line,
        };
        self.lsp
            .request(&path, "textDocument/references", params, request);
    }

    /// Opens `path` at a server `position`.
    fn go_to_location(&mut self, path: &Path, position: &Value, encoding: PosEncoding) {
        self.open_file(path.to_path_buf(), true);
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path)
        {
            let (line, col) = lsp::char_position(ed, position, encoding);
            ed.go_to(line, col);
        }
    }

    /// Several targets: a picker showing each line.
    fn pick_location(
        &mut self,
        title: &str,
        locations: Vec<(PathBuf, Value)>,
        encoding: PosEncoding,
    ) {
        let root = self.workspace.root().to_path_buf();
        let items = locations
            .into_iter()
            .map(|(path, position)| {
                let line = position["line"].as_u64().unwrap_or(0) as usize;
                let character = position["character"].as_u64().unwrap_or(0) as usize;
                let text = self.line_text(&path, line).unwrap_or_default();
                let col = lsp::from_lsp_col(text.chars(), character, encoding);
                let relative = path.strip_prefix(&root).unwrap_or(&path);
                Item {
                    label: text.trim().to_string(),
                    label_hits: Vec::new(),
                    description: format!("{}:{}", relative.display(), line + 1),
                    description_hits: Vec::new(),
                    key: String::new(),
                    target: Target::Location { path, line, col },
                }
            })
            .collect();
        self.quick = Some(QuickOpen::list(&root, title, items));
    }

    /// `path`'s line from its open document, else disk.
    fn line_text(&self, path: &Path, line: usize) -> Option<String> {
        if let Some(index) = self.doc_index(path) {
            let ed = &self.workspace.docs()[index];
            return (line < ed.buffer.len_lines()).then(|| ed.buffer.line_chars(line).collect());
        }
        let text = std::fs::read_to_string(path).ok()?;
        text.lines().nth(line).map(str::to_owned)
    }

    /// F2: asks for the new name.
    pub(super) fn rename_symbol(&mut self) {
        let Some(path) = self.lsp_target("Rename Symbol", "renameProvider") else {
            return;
        };
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let word = ed
            .word_range_at_cursor()
            .map(|range| ed.buffer.slice(range))
            .unwrap_or_default();
        if word.is_empty() {
            self.message = Some("Rename Symbol: put the cursor on a symbol".into());
            return;
        }
        let cursor = ed.cursor();
        self.prompt = Some(Prompt::new(format!("Rename '{word}' to"), word));
        self.prompt_action = PromptAction::RenameSymbol {
            path,
            line: cursor.line,
            col: cursor.col,
        };
    }

    /// Enter in the rename prompt.
    pub(super) fn on_rename_symbol_key(
        &mut self,
        key: KeyEvent,
        path: PathBuf,
        line: usize,
        col: usize,
    ) -> bool {
        match key.code {
            KeyCode::Enter => {}
            KeyCode::Tab | KeyCode::BackTab => return true,
            _ => return false,
        }
        let name = self
            .prompt
            .as_ref()
            .map(|p| p.field.text.trim().to_string())
            .unwrap_or_default();
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if name.is_empty() {
            return true;
        }
        self.sync_lsp();
        let Some(index) = self.doc_index(&path) else {
            return true;
        };
        let encoding = self.lsp.encoding(&path);
        let ed = &self.workspace.docs()[index];
        let params = json!({
            "textDocument": {"uri": lsp::path_to_uri(&path)},
            "position": lsp::lsp_position(ed, line, col, encoding),
            "newName": name,
        });
        let request = Request::Rename {
            path: path.clone(),
            name,
            revision: ed.buffer.revision(),
        };
        self.lsp
            .request(&path, "textDocument/rename", params, request);
        true
    }

    /// Applies a rename. Returns a summary.
    fn apply_rename(&mut self, edit: &Value, encoding: PosEncoding, name: &str) {
        let outcome = self.apply_workspace_edit(edit, encoding);
        self.message = Some(if outcome.files == 0 {
            "Rename: nothing to change".into()
        } else if !outcome.errors.is_empty() {
            format!("Rename failed in {}", outcome.errors.join(", "))
        } else if outcome.skipped > 0 {
            format!(
                "Renamed to '{name}'; {} file operations were left out",
                outcome.skipped
            )
        } else {
            match outcome.files {
                1 => format!("Renamed to '{name}'"),
                n => format!("Renamed to '{name}' in {n} files"),
            }
        });
    }

    /// Applies a workspace edit: open files as one undo step each, others on
    /// disk.
    pub(super) fn apply_workspace_edit(
        &mut self,
        edit: &Value,
        encoding: PosEncoding,
    ) -> EditOutcome {
        let mut files: Vec<(PathBuf, Value)> = Vec::new();
        if let Some(changes) = edit["changes"].as_object() {
            for (uri, edits) in changes {
                if let Some(path) = lsp::uri_to_path(uri) {
                    files.push((path, edits.clone()));
                }
            }
        }
        let mut skipped = 0;
        for change in edit["documentChanges"].as_array().into_iter().flatten() {
            match change["textDocument"]["uri"]
                .as_str()
                .and_then(lsp::uri_to_path)
            {
                Some(path) => files.push((path, change["edits"].clone())),
                // File create, rename and delete operations are unsupported.
                None => skipped += 1,
            }
        }
        if files.is_empty() {
            return EditOutcome {
                files: 0,
                skipped,
                errors: Vec::new(),
            };
        }
        let mut errors = Vec::new();
        let count = files.len();
        for (path, edits) in files {
            match self.doc_index(&path) {
                Some(index) => {
                    let ed = &mut self.workspace.docs_mut()[index];
                    let edits = lsp::text_edits(ed, &edits, encoding);
                    ed.replace_ranges(edits);
                }
                // Written as edited: unopened files aren't tidied on save.
                None => {
                    let result = Buffer::open(&path).and_then(|buffer| {
                        let mut ed = Editor::new(buffer);
                        let edits = lsp::text_edits(&ed, &edits, encoding);
                        ed.replace_ranges(edits);
                        ed.buffer.save()
                    });
                    if let Err(err) = result {
                        errors.push(format!("{}: {err}", path.display()));
                    }
                }
            }
        }
        self.refresh_git();
        EditOutcome {
            files: count,
            skipped,
            errors,
        }
    }

    // ── Hover ───────────────────────────────────────────────────────────

    /// Document position at screen cell `at`.
    pub(super) fn text_at(&mut self, at: Position) -> Option<(PathBuf, usize, usize)> {
        let at = self.view.unshift(at);
        let (group, hit) = self
            .view
            .groups
            .iter()
            .enumerate()
            .find(|(_, g)| g.text.contains(at))
            .map(|(i, g)| (i, *g))?;
        self.workspace
            .with_group(group, |ed| {
                // Past the line end hits nothing.
                let p = ed.char_at((at.y - hit.text.y) as usize, (at.x - hit.text.x) as usize)?;
                Some((ed.buffer.path()?.to_path_buf(), p.line, p.col))
            })
            .flatten()
    }

    /// Hover lines: diagnostics, then the server's hover (requested now).
    pub(super) fn text_hover_lines(&mut self, path: &Path, line: usize, col: usize) -> Vec<String> {
        let mut lines = Vec::new();
        for d in self.lsp.diagnostics(path) {
            if covers(d, line, col) {
                lines.extend(diagnostic_lines(d));
            }
        }
        self.sync_lsp();
        if self.lsp.capability(path, "hoverProvider").is_some()
            && let Some(index) = self.doc_index(path)
        {
            let encoding = self.lsp.encoding(path);
            let ed = &self.workspace.docs()[index];
            let params = json!({
                "textDocument": {"uri": lsp::path_to_uri(path)},
                "position": lsp::lsp_position(ed, line, col, encoding),
            });
            let request = Request::Hover {
                path: path.to_path_buf(),
                line,
                col,
            };
            self.lsp.cancel(|r| matches!(r, Request::Hover { .. }));
            self.lsp
                .request(path, "textDocument/hover", params, request);
        }
        lines
    }

    /// Ctrl+K Ctrl+I: hover at the cursor.
    pub(super) fn show_hover_at_cursor(&mut self) {
        let group = self.workspace.focused_group();
        let Some(hit) = self.view.groups.get(group).copied() else {
            return;
        };
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        let cursor = ed.cursor();
        let (row, cell) = ed
            .cell_of(cursor.line, ed.cursor_vcol())
            .unwrap_or_default();
        let at = Position::new(hit.text.x + cell as u16, hit.text.y + row as u16);
        let lines = self.text_hover_lines(&path, cursor.line, cursor.col);
        self.hover = Some(Hover {
            target: HoverTarget::Text {
                path,
                line: cursor.line,
                col: cursor.col,
            },
            at,
            since: Instant::now(),
            shown: true,
            lines,
        });
    }

    /// Hover arrived: shown below diagnostics if the mouse stayed.
    fn hovered(&mut self, path: &Path, line: usize, col: usize, result: &Value) {
        let Some(hover) = &mut self.hover else {
            return;
        };
        let target = HoverTarget::Text {
            path: path.to_path_buf(),
            line,
            col,
        };
        if hover.target != target {
            return;
        }
        let text = markup_text(&result["contents"]);
        if text.trim().is_empty() {
            return;
        }
        if !hover.lines.is_empty() {
            hover.lines.push(String::new());
        }
        hover.lines.extend(wrap_lines(&text, 80, 20));
    }

    // ── Completion ──────────────────────────────────────────────────────

    /// Popup keys, before the editor's: Up / Down / PageUp / PageDown select,
    /// Enter or Tab accept, Esc closes. Returns whether handled.
    pub(super) fn on_popup_key(&mut self, key: KeyEvent) -> bool {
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
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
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
    fn completed(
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

    fn signature_came(&mut self, path: PathBuf, result: &Value, _encoding: PosEncoding) {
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

    // ── Formatting ──────────────────────────────────────────────────────

    /// Shift+Alt+F: formats the active document.
    pub(super) fn format_document(&mut self, save: bool) -> bool {
        let Some(path) = (if save {
            // Format-on-save stays quiet.
            self.sync_lsp();
            self.workspace
                .active()
                .and_then(|ed| ed.buffer.path())
                .map(Path::to_path_buf)
                .filter(|path| {
                    self.lsp
                        .capability(path, "documentFormattingProvider")
                        .is_some()
                })
        } else {
            self.lsp_target("Format Document", "documentFormattingProvider")
        }) else {
            return false;
        };
        let Some(ed) = self.workspace.active() else {
            return false;
        };
        let settings = ed.settings();
        let params = json!({
            "textDocument": {"uri": lsp::path_to_uri(&path)},
            "options": {
                "tabSize": settings.tab_size,
                "insertSpaces": ed.indents_with_spaces(),
                "trimTrailingWhitespace": settings.trim_trailing_whitespace,
                "insertFinalNewline": settings.insert_final_newline,
                "trimFinalNewlines": settings.trim_final_newlines,
            },
        });
        let request = Request::Format {
            path: path.clone(),
            revision: ed.buffer.revision(),
            save,
        };
        self.lsp
            .request(&path, "textDocument/formatting", params, request)
    }

    /// Ctrl+S with `editor.formatOnSave`: formats then saves, or saves as is on
    /// timeout. Returns whether the save waits.
    pub(super) fn format_before_save(&mut self) -> bool {
        let format_on_save = self
            .workspace
            .active()
            .is_some_and(|ed| ed.settings().format_on_save);
        if !format_on_save || self.pending_save.is_some() {
            return false;
        }
        let Some(path) = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path())
            .map(Path::to_path_buf)
        else {
            return false;
        };
        if !self.format_document(true) {
            return false;
        }
        self.pending_save = Some(PendingSave {
            path,
            deadline: Instant::now() + FORMAT_TIMEOUT,
        });
        true
    }

    /// Time left for formatting.
    pub(super) fn save_wait(&self) -> Option<Duration> {
        let pending = self.pending_save.as_ref()?;
        Some(pending.deadline.saturating_duration_since(Instant::now()))
    }

    /// Formatting timed out: save as is.
    pub(super) fn save_timed_out(&mut self) {
        if let Some(pending) = self.pending_save.take() {
            self.lsp
                .cancel(|r| matches!(r, Request::Format { save: true, .. }));
            self.save_doc(&pending.path);
        }
    }

    fn finish_save(&mut self, path: PathBuf) {
        if self.pending_save.as_ref().is_some_and(|p| p.path == path) {
            self.pending_save = None;
            self.save_doc(&path);
        }
    }

    // ── Problems ────────────────────────────────────────────────────────

    /// F8 / Shift+F8: next or previous problem in the file, wrapping, shown in
    /// a hover.
    pub(super) fn go_to_problem(&mut self, forward: bool) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        let here = (ed.cursor().line, ed.cursor().col);
        let problems = self.lsp.diagnostics(&path);
        let next = if forward {
            problems
                .iter()
                .find(|d| d.start > here)
                .or_else(|| problems.first())
        } else {
            problems
                .iter()
                .rev()
                .find(|d| d.start < here)
                .or_else(|| problems.last())
        };
        let Some(problem) = next.cloned() else {
            self.message = Some("No problems in this file".into());
            return;
        };
        if let Some(ed) = self.workspace.active_mut() {
            ed.go_to(problem.start.0, problem.start.1);
        }
        let index = problems.iter().position(|d| *d == problem).unwrap_or(0);
        self.message = Some(format!(
            "{} {} of {}: {}",
            severity_label(problem.severity),
            index + 1,
            problems.len(),
            problem.message.lines().next().unwrap_or_default()
        ));
    }

    /// Opens a problem's file at it.
    pub(super) fn open_problem(&mut self, path: &Path, diagnostic: &Diagnostic) {
        self.open_file(path.to_path_buf(), true);
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(path)
        {
            ed.go_to(diagnostic.start.0, diagnostic.start.1);
        }
        self.focus = Focus::Editor;
    }
}

/// Whether `d` covers the char at `line`, `col` (empty ones: the next char).
fn covers(d: &Diagnostic, line: usize, col: usize) -> bool {
    let at = (line, col);
    let end = if d.end == d.start {
        (d.end.0, d.end.1 + 1)
    } else {
        d.end
    };
    d.start <= at && at < end
}

/// `error[E0308]: mismatched types (rustc)`.
pub(super) fn diagnostic_lines(d: &Diagnostic) -> Vec<String> {
    let mut first = severity_label(d.severity).to_lowercase();
    if !d.code.is_empty() {
        first.push_str(&format!("[{}]", d.code));
    }
    let mut lines: Vec<String> = Vec::new();
    for (i, line) in d.message.lines().enumerate() {
        if i == 0 {
            let source = if d.source.is_empty() {
                String::new()
            } else {
                format!(" ({})", d.source)
            };
            lines.push(format!("{first}: {line}{source}"));
        } else {
            lines.push(line.to_string());
        }
    }
    wrap_lines(&lines.join("\n"), 80, 12)
}

pub fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
        Severity::Information => "Info",
        Severity::Hint => "Hint",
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

/// Paths and positions from `Location`, `Location[]` or `LocationLink[]`.
fn locations_of(result: &Value) -> Vec<(PathBuf, Value)> {
    let list = match result {
        Value::Array(list) => list.clone(),
        Value::Object(_) => vec![result.clone()],
        _ => Vec::new(),
    };
    list.iter()
        .filter_map(|location| {
            let (uri, range) = match location.get("targetUri") {
                Some(uri) => (uri, &location["targetSelectionRange"]),
                None => (&location["uri"], &location["range"]),
            };
            let path = lsp::uri_to_path(uri.as_str()?)?;
            Some((path, range["start"].clone()))
        })
        .collect()
}

/// Text of `MarkupContent`, `MarkedString` or a list, without code fences.
pub fn markup_text(contents: &Value) -> String {
    let text = match contents {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(markup_text)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(_) => contents["value"].as_str().unwrap_or_default().to_string(),
        _ => String::new(),
    };
    let mut lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim_start().starts_with("```"))
        .map(|line| line.trim_end())
        .collect();
    // Horizontal rules become blank lines.
    for line in &mut lines {
        if *line == "---" {
            *line = "";
        }
    }
    let mut joined = lines.join("\n");
    while joined.contains("\n\n\n") {
        joined = joined.replace("\n\n\n", "\n\n");
    }
    joined.trim().to_string()
}

/// Wraps `text` at `width`, at most `max` lines (ellipsis if cut).
pub fn wrap_lines(text: &str, width: usize, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut current = String::new();
        for word in line.split(' ') {
            if !current.is_empty() && current.chars().count() + 1 + word.chars().count() > width {
                out.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        out.push(current);
    }
    if out.len() > max {
        out.truncate(max);
        if let Some(last) = out.last_mut() {
            last.push_str(" ...");
        }
    }
    out
}

/// A workspace edit's result: changed files, skipped operations, failures.
pub(super) struct EditOutcome {
    pub files: usize,
    pub skipped: usize,
    pub errors: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_markdown_becomes_plain_lines() {
        let contents = json!({
            "kind": "markdown",
            "value": "```rust\nfn main()\n```\n\n---\n\nThe entry point.",
        });
        assert_eq!(markup_text(&contents), "fn main()\n\nThe entry point.");
        assert_eq!(wrap_lines("a b c d", 3, 9), ["a b", "c d"]);
        assert_eq!(wrap_lines("1\n2\n3", 9, 2), ["1", "2 ..."]);
    }
}
