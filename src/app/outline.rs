//! Document symbols per open file, refreshed on change, for the Outline,
//! breadcrumbs and Go to Symbol.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};

use super::{App, Focus};
use crate::{
    lsp::{self, PosEncoding, Request},
    quick::{Item, Target},
    symbols::{self, Symbol},
};

/// A file's symbols and their revision.
pub struct DocSymbols {
    pub revision: u64,
    pub list: Vec<Symbol>,
}

/// Outline selection, scroll, follow-cursor and sort.
pub struct Outline {
    pub selected: usize,
    pub scroll: usize,
    pub follow_cursor: bool,
    pub sort: OutlineSort,
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            selected: 0,
            scroll: 0,
            follow_cursor: true,
            sort: OutlineSort::Position,
        }
    }
}

/// Outline sort order per level.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutlineSort {
    /// File order.
    #[default]
    Position,
    /// Case-insensitive name.
    Name,
    /// Kind, then name.
    Category,
}

impl OutlineSort {
    pub const ALL: [Self; 3] = [Self::Position, Self::Name, Self::Category];

    /// Session and display name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::Name => "name",
            Self::Category => "category",
        }
    }

    pub fn from_name(name: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|sort| sort.name() == name)
            .unwrap_or_default()
    }

    /// Cycles, as the header button does.
    pub fn next(self) -> Self {
        Self::ALL[(Self::ALL.iter().position(|&s| s == self).unwrap_or(0) + 1) % 3]
    }
}

impl App {
    /// Requests outdated symbols of visible files, one request per file at a
    /// time; drops closed files'.
    pub(super) fn refresh_symbols(&mut self) {
        let shown: Vec<(PathBuf, u64)> = (0..self.workspace.group_count())
            .filter_map(|group| self.workspace.group_editor(group))
            .filter_map(|ed| Some((ed.buffer.path()?.to_path_buf(), ed.buffer.revision())))
            .collect();
        self.symbols.retain(|path, _| {
            self.workspace
                .docs()
                .iter()
                .any(|ed| ed.buffer.path() == Some(path))
        });
        self.inlay_hints.retain(|path, _| {
            self.workspace
                .docs()
                .iter()
                .any(|ed| ed.buffer.path() == Some(path))
        });
        self.document_colors.retain(|path, _| {
            self.workspace
                .docs()
                .iter()
                .any(|ed| ed.buffer.path() == Some(path))
        });
        for (path, revision) in shown {
            self.refresh_language(&path, revision);
        }
    }

    /// Asks the language server for what drawing `path` takes, unless known
    /// for `revision` or asked: folding ranges, inlay hints, semantic
    /// tokens, code lenses, colors and symbols.
    pub(super) fn refresh_language(&mut self, path: &Path, revision: u64) {
        self.refresh_folding(path, revision);
        self.refresh_inlay_hints(path, revision);
        self.refresh_semantic_tokens(path, revision);
        self.refresh_code_lens(path, revision);
        self.refresh_document_colors(path, revision);
        if self
            .symbols
            .get(path)
            .is_some_and(|s| s.revision == revision)
            || !self.lsp.has_server(path)
            || self
                .lsp
                .capability(path, "documentSymbolProvider")
                .is_none()
            || self
                .lsp
                .waiting(|r| matches!(r, Request::Symbols { path: p, .. } if p == path))
        {
            return;
        }
        let params = json!({"textDocument": {"uri": lsp::path_to_uri(path)}});
        let request = Request::Symbols {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/documentSymbol", params, request);
    }

    /// Requests folding ranges for `path` unless they match `revision`.
    fn refresh_folding(&mut self, path: &Path, revision: u64) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        if self.workspace.docs()[index].fold_ranges_revision() == Some(revision)
            || !self.lsp.has_server(path)
            || self.lsp.capability(path, "foldingRangeProvider").is_none()
            || self
                .lsp
                .waiting(|r| matches!(r, Request::Folding { path: p, .. } if p == path))
        {
            return;
        }
        let params = json!({"textDocument": {"uri": lsp::path_to_uri(path)}});
        let request = Request::Folding {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/foldingRange", params, request);
    }

    /// Folding ranges arrived (`None`: refused); stored on the editor.
    pub(super) fn folding_came(&mut self, path: &Path, revision: u64, result: Option<&Value>) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ranges = result
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|range| {
                let start = range["startLine"].as_u64()? as usize;
                let end = range["endLine"].as_u64()? as usize;
                (end > start).then_some((start, end))
            })
            .collect();
        self.workspace.docs_mut()[index].set_fold_ranges(revision, ranges);
    }

    /// Symbols arrived. `None` (refused) is stored so we don't ask again until
    /// an edit.
    pub(super) fn symbols_came(
        &mut self,
        path: PathBuf,
        revision: u64,
        result: Option<&Value>,
        encoding: PosEncoding,
    ) {
        let Some(index) = self.doc_index(&path) else {
            return;
        };
        let ed = &self.workspace.docs()[index];
        let list = result
            .map(|result| symbols::parse(result, ed, encoding))
            .unwrap_or_default();
        self.symbols
            .insert(path.clone(), DocSymbols { revision, list });
        if self.active_path().as_deref() == Some(path.as_path()) {
            let items = self.symbol_items();
            if let Some(quick) = &mut self.quick
                && let Some(items) = items
            {
                quick.set_symbols(items);
            }
        }
    }

    fn active_path(&self) -> Option<PathBuf> {
        Some(self.workspace.active()?.buffer.path()?.to_path_buf())
    }

    /// Known symbols for `path`.
    pub fn doc_symbols(&self, path: &Path) -> Option<&[Symbol]> {
        self.symbols.get(path).map(|s| s.list.as_slice())
    }

    /// Active file's symbols as Quick Open items: `None` while pending, empty
    /// without a server.
    pub(super) fn symbol_items(&self) -> Option<Vec<Item>> {
        let Some(path) = self.active_path() else {
            return Some(Vec::new());
        };
        let Some(symbols) = self.doc_symbols(&path) else {
            return (!self.lsp.has_server(&path)).then(Vec::new);
        };
        let items = symbols::flatten(symbols)
            .into_iter()
            .map(|(_, symbol)| Item {
                label: symbol.name.clone(),
                label_hits: Vec::new(),
                description: symbol_description(symbol),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::Location {
                    path: path.clone(),
                    line: symbol.at.0,
                    col: symbol.at.1,
                },
            })
            .collect();
        Some(items)
    }

    /// `#` in Quick Open: asks the servers for the typed query, unless asked
    /// already; earlier questions are cancelled. Nothing typed asks nothing.
    pub(super) fn ask_workspace_symbols(&mut self) {
        let Some(quick) = &self.quick else {
            return;
        };
        let Some(query) = quick.workspace_query() else {
            return;
        };
        if quick.asked_query() == Some(query) {
            return;
        }
        let query = query.to_string();
        self.lsp
            .cancel(|r| matches!(r, Request::WorkspaceSymbols { .. }));
        let asked = match query.is_empty() {
            true => 0,
            false => {
                self.sync_lsp();
                let params = json!({"query": query});
                self.lsp.request_all(
                    "workspaceSymbolProvider",
                    "workspace/symbol",
                    params,
                    || Request::WorkspaceSymbols {
                        query: query.clone(),
                    },
                )
            }
        };
        if let Some(quick) = &mut self.quick {
            quick.ask_workspace_symbols(&query, asked);
        }
    }

    /// A server's `workspace/symbol` answer (`None`: refused) for `query`.
    pub(super) fn workspace_symbols_came(
        &mut self,
        query: &str,
        result: Option<&Value>,
        encoding: PosEncoding,
    ) {
        let root = self.workspace.root().to_path_buf();
        let items = result
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|symbol| workspace_symbol_item(symbol, &root, encoding))
            .collect();
        if let Some(quick) = &mut self.quick {
            quick.add_workspace_symbols(query, items);
        }
    }

    /// Ctrl+Shift+O: Quick Open with `@`.
    pub(super) fn go_to_symbol(&mut self) {
        self.open_quick("@");
    }

    /// Outline rows: depth-first, each level sorted.
    pub fn outline_rows(&self) -> Vec<(usize, &Symbol)> {
        let sort = self.outline.sort;
        self.active_path()
            .and_then(|path| self.doc_symbols(&path))
            .map(|symbols| symbols::flatten_sorted(symbols, |a, b| compare_symbols(sort, a, b)))
            .unwrap_or_default()
    }

    /// Toggles Follow Cursor.
    pub(super) fn toggle_outline_follow(&mut self) {
        self.outline.follow_cursor = !self.outline.follow_cursor;
    }

    /// Sets the sort, keeping the selected symbol.
    pub(super) fn sort_outline(&mut self, sort: OutlineSort) {
        let at = self
            .outline_rows()
            .get(self.outline.selected)
            .map(|(_, symbol)| symbol.at);
        self.outline.sort = sort;
        if let Some(row) =
            at.and_then(|at| self.outline_rows().iter().position(|(_, s)| s.at == at))
        {
            self.outline.selected = row;
        }
    }

    /// Row of the innermost symbol at the cursor.
    pub fn outline_cursor_row(&self) -> Option<usize> {
        let ed = self.workspace.active()?;
        let cursor = ed.cursor();
        let symbols = self.doc_symbols(ed.buffer.path()?)?;
        let innermost = *symbols::path_at(symbols, (cursor.line, cursor.col)).last()?;
        self.outline_rows()
            .iter()
            .position(|(_, symbol)| std::ptr::eq(*symbol, innermost))
    }

    /// Up / Down select, Enter goes (Space keeps focus), Esc returns.
    pub(super) fn on_outline_key(&mut self, key: KeyEvent) {
        let last = self.outline_rows().len().saturating_sub(1);
        let selected = self.outline.selected.min(last);
        self.outline.selected = match key.code {
            KeyCode::Up => selected.saturating_sub(1),
            KeyCode::Down => (selected + 1).min(last),
            KeyCode::PageUp => selected.saturating_sub(10),
            KeyCode::PageDown => (selected + 10).min(last),
            KeyCode::Home => 0,
            KeyCode::End => last,
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.open_outline_row(selected);
                if key.code == KeyCode::Enter {
                    self.focus = Focus::Editor;
                }
                selected
            }
            KeyCode::Esc => {
                self.focus = Focus::Editor;
                selected
            }
            _ => selected,
        };
    }

    /// Click: select and go to the symbol.
    pub(super) fn click_outline(&mut self, row: usize) {
        let row = self.outline.scroll + row;
        if row < self.outline_rows().len() {
            self.outline.selected = row;
            self.open_outline_row(row);
        }
    }

    fn open_outline_row(&mut self, row: usize) {
        let Some(at) = self.outline_rows().get(row).map(|(_, s)| s.at) else {
            return;
        };
        if let Some(ed) = self.workspace.active_mut() {
            ed.go_to(at.0, at.1);
        }
    }

    /// Click on a breadcrumb symbol: focus `group` and go there.
    pub(super) fn click_symbol_crumb(&mut self, group: usize, at: (usize, usize)) {
        self.workspace.focus_group(group);
        self.focus = Focus::Editor;
        if let Some(ed) = self.workspace.active_mut() {
            ed.go_to(at.0, at.1);
        }
    }
}

/// Orders two sibling symbols by `sort`.
fn compare_symbols(sort: OutlineSort, a: &Symbol, b: &Symbol) -> std::cmp::Ordering {
    let by_name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
    match sort {
        OutlineSort::Position => a.start.cmp(&b.start),
        OutlineSort::Name => by_name().then(a.start.cmp(&b.start)),
        OutlineSort::Category => a.kind.cmp(&b.kind).then_with(by_name),
    }
}

/// Kind, plus detail if any.
fn symbol_description(symbol: &Symbol) -> String {
    let kind = symbols::kind_name(symbol.kind);
    match symbol.detail.lines().next() {
        Some(detail) if !detail.is_empty() => format!("{kind}  {detail}"),
        _ => kind.to_string(),
    }
}

/// A `SymbolInformation` or `WorkspaceSymbol` as a row: its name, then its
/// kind, container and file (relative to `root`). One without a range (to
/// be resolved) opens at the file's top.
fn workspace_symbol_item(symbol: &Value, root: &Path, encoding: PosEncoding) -> Option<Item> {
    let name = symbol["name"].as_str()?;
    let location = &symbol["location"];
    let path = lsp::uri_to_path(location["uri"].as_str()?)?;
    let start = &location["range"]["start"];
    let line = start["line"].as_u64().unwrap_or(0) as usize;
    let character = start["character"].as_u64().unwrap_or(0) as usize;
    let relative = path
        .strip_prefix(root)
        .unwrap_or(&path)
        .display()
        .to_string();
    let kind = symbols::kind_name(symbol["kind"].as_u64().unwrap_or(13));
    let container = symbol["containerName"].as_str().unwrap_or_default();
    let description = [kind, container, &relative]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ");
    Some(Item {
        label: name.to_string(),
        label_hits: Vec::new(),
        description,
        description_hits: Vec::new(),
        key: String::new(),
        target: Target::ServerLocation {
            path,
            line,
            character,
            encoding,
        },
    })
}
