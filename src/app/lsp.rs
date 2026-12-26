//! Language features: diagnostics, hovers, definition (F12, peeked with
//! Alt+F12), references (Shift+F12), rename (F2), completion, signature help
//! and formatting.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent},
    layout::Position,
};
use serde_json::{Value, json};

use super::{App, Focus, Hover, HoverTarget, PeekKind, PromptAction};
use crate::{
    buffer::Buffer,
    editor::Editor,
    lsp::{self, Diagnostic, Incoming, PosEncoding, Request, Severity, Update},
    prompt::Prompt,
    quick::{Item, QuickOpen, Target},
};

/// Max wait for format-on-save.
const FORMAT_TIMEOUT: Duration = Duration::from_millis(1500);

/// A save awaiting formatting.
pub struct PendingSave {
    path: PathBuf,
    deadline: Instant,
}

impl App {
    /// Sends document changes. Runs before drawing and each request.
    pub(super) fn sync_lsp(&mut self) {
        self.follow_diagnostic_edits();
        self.lsp.sync(self.workspace.docs());
        self.refresh_symbols();
        self.sync_bookmarks();
        self.sync_breakpoints();
        self.sync_todos();
    }

    /// Moves each file's diagnostics with its edits since last time. Before a
    /// server's message too, so those it sends fit the text as it is.
    fn follow_diagnostic_edits(&mut self) {
        for ed in self.workspace.docs_mut() {
            let edits = ed.take_followed_edits();
            if let (Some(path), Some(edits)) = (ed.buffer.path(), edits)
                && !edits.is_empty()
            {
                self.lsp.follow_edits(path, &edits);
            }
        }
    }

    /// A server message. Returns whether to redraw.
    pub(super) fn on_lsp(&mut self, server: usize, incoming: Incoming) -> bool {
        self.follow_diagnostic_edits();
        let updates = self.lsp.on_message(server, incoming, self.workspace.docs());
        let mut redraw = false;
        for update in updates {
            redraw = true;
            match update {
                Update::Diagnostics | Update::Progress => {}
                Update::InlayHintsRefresh => self.inlay_hints_changed(),
                Update::SemanticTokensRefresh => self.semantic_tokens_changed(),
                Update::CodeLensRefresh => self.code_lenses_changed(),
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
                    if let Request::CodeLens { path, revision } = &request {
                        self.code_lens_came(path, *revision, None);
                    }
                    if let Request::WorkspaceSymbols { query } = &request {
                        self.workspace_symbols_came(query, None, PosEncoding::default());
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
                    if let Request::SemanticTokens { path, revision } = &request {
                        self.semantic_tokens_came(path, *revision, None, PosEncoding::default());
                    }
                    if let Request::InlayHints { path, revision } = &request {
                        self.inlay_hints_came(
                            path.clone(),
                            *revision,
                            None,
                            PosEncoding::default(),
                        );
                    }
                    if let Request::Calls {
                        node, generation, ..
                    } = &request
                    {
                        self.calls_failed(node, Some(*generation));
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
                            | Request::PrepareCallHierarchy { .. }
                            | Request::Calls { .. }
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
            Request::PrepareCallHierarchy { path, line } => {
                self.call_hierarchy_prepared(path, line, &result, encoding)
            }
            Request::Calls {
                node,
                outgoing,
                generation,
            } => self.calls_came(node, outgoing, generation, &result, encoding),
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
            Request::SemanticTokens { path, revision } => {
                self.semantic_tokens_came(&path, revision, Some(&result), encoding)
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
            Request::WorkspaceSymbols { query } => {
                self.workspace_symbols_came(&query, Some(&result), encoding)
            }
            Request::CodeLens { path, revision } => {
                self.code_lens_came(&path, revision, Some(&result))
            }
            Request::CodeLensResolve {
                path,
                generation,
                index,
            } => self.code_lens_resolved(&path, generation, index, Some(&result)),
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
    pub(super) fn position_params(&self, path: &Path) -> Option<Value> {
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
    pub(super) fn line_text(&self, path: &Path, line: usize) -> Option<String> {
        if let Some(index) = self.doc_index(path) {
            let ed = &self.workspace.docs()[index];
            return (line < ed.buffer.len_lines()).then(|| ed.buffer.line_chars(line).collect());
        }
        let text = std::fs::read_to_string(path).ok()?;
        crate::diff::unbroken_lines(&text)
            .nth(line)
            .map(str::to_owned)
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
        // `documentChanges` wins over `changes`, the same edits, when a server
        // sends both.
        if !edit["documentChanges"].is_array()
            && let Some(changes) = edit["changes"].as_object()
        {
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
        // Paused: the value there, above them, when it comes.
        self.request_debug_hover(path, line, col);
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
