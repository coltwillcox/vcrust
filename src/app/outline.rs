//! Document symbols, from the language server: kept for each open file,
//! asked for again when it changes. They make the Outline view, the
//! breadcrumbs past the file and Go to Symbol (`Ctrl+Shift+O`, `@`).

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent};
use serde_json::{Value, json};

use super::{App, Focus};
use crate::{
    lsp::{self, PosEncoding, Request},
    quick::{Item, Target},
    symbols::{self, Symbol},
};

/// A file's symbols, and the revision they are of.
pub struct DocSymbols {
    pub revision: u64,
    pub list: Vec<Symbol>,
}

/// The Outline view's selection and scroll, and its two choices, as VS
/// Code's: whether it follows the cursor, and how it sorts.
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

/// How the Outline sorts each level of the tree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutlineSort {
    /// As the file has them.
    #[default]
    Position,
    /// By name, case aside.
    Name,
    /// By kind (VS Code's "Category"), then name.
    Category,
}

impl OutlineSort {
    pub const ALL: [Self; 3] = [Self::Position, Self::Name, Self::Category];

    /// As the session keeps it, and VS Code names it.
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

    /// The next, as the header's button goes through them.
    pub fn next(self) -> Self {
        Self::ALL[(Self::ALL.iter().position(|&s| s == self).unwrap_or(0) + 1) % 3]
    }
}

impl App {
    /// Asks for the symbols of each shown file whose symbols are out of
    /// date, one request at a time each; forgets closed files'.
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
        for (path, revision) in &shown {
            self.refresh_folding(path, *revision);
            self.refresh_inlay_hints(path, *revision);
        }
        for (path, revision) in shown {
            if self
                .symbols
                .get(&path)
                .is_some_and(|s| s.revision == revision)
                || !self.lsp.has_server(&path)
                || self
                    .lsp
                    .capability(&path, "documentSymbolProvider")
                    .is_none()
                || self
                    .lsp
                    .waiting(|r| matches!(r, Request::Symbols { path: p, .. } if *p == path))
            {
                continue;
            }
            let params = json!({"textDocument": {"uri": lsp::path_to_uri(&path)}});
            let request = Request::Symbols {
                path: path.clone(),
                revision,
            };
            self.lsp
                .request(&path, "textDocument/documentSymbol", params, request);
        }
    }

    /// Asks for the folding ranges of `path` if its editor's are not of
    /// `revision`.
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

    /// The folding ranges came (`None`: not given): the lines each starts
    /// and ends on, kept by the editor.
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

    /// The symbols came (`None`: the server would not give them, which
    /// is kept as none, not to ask again until the file changes).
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

    /// The symbols known for `path`.
    pub fn doc_symbols(&self, path: &Path) -> Option<&[Symbol]> {
        self.symbols.get(path).map(|s| s.list.as_slice())
    }

    /// The active file's symbols as Quick Open's items: `None` while they
    /// are to come, none without a server.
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

    /// Ctrl+Shift+O: Quick Open with `@`, the active file's symbols.
    pub(super) fn go_to_symbol(&mut self) {
        self.open_quick("@");
    }

    /// The Outline view's rows: the active file's symbols, depth first,
    /// each level sorted as chosen.
    pub fn outline_rows(&self) -> Vec<(usize, &Symbol)> {
        let sort = self.outline.sort;
        self.active_path()
            .and_then(|path| self.doc_symbols(&path))
            .map(|symbols| symbols::flatten_sorted(symbols, |a, b| compare_symbols(sort, a, b)))
            .unwrap_or_default()
    }

    /// Outline: Follow Cursor, on or off.
    pub(super) fn toggle_outline_follow(&mut self) {
        self.outline.follow_cursor = !self.outline.follow_cursor;
    }

    /// Outline: Sort By, the selection kept on its symbol.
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

    /// The row of the innermost symbol at the active cursor, which the
    /// Outline follows.
    pub fn outline_cursor_row(&self) -> Option<usize> {
        let ed = self.workspace.active()?;
        let cursor = ed.cursor();
        let symbols = self.doc_symbols(ed.buffer.path()?)?;
        let innermost = *symbols::path_at(symbols, (cursor.line, cursor.col)).last()?;
        self.outline_rows()
            .iter()
            .position(|(_, symbol)| std::ptr::eq(*symbol, innermost))
    }

    /// The Outline's keys: Up / Down choose, Enter goes to the symbol
    /// (Space: and stays), Esc goes back to the editor.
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

    /// A click on an Outline row: selected, and the cursor on its symbol.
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

    /// A click on a symbol of `group`'s breadcrumbs: that group, the cursor
    /// on the symbol.
    pub(super) fn click_symbol_crumb(&mut self, group: usize, at: (usize, usize)) {
        self.workspace.focus_group(group);
        self.focus = Focus::Editor;
        if let Some(ed) = self.workspace.active_mut() {
            ed.go_to(at.0, at.1);
        }
    }
}

/// Two symbols of a level, in `sort`'s order.
fn compare_symbols(sort: OutlineSort, a: &Symbol, b: &Symbol) -> std::cmp::Ordering {
    let by_name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
    match sort {
        OutlineSort::Position => a.start.cmp(&b.start),
        OutlineSort::Name => by_name().then(a.start.cmp(&b.start)),
        OutlineSort::Category => a.kind.cmp(&b.kind).then_with(by_name),
    }
}

/// A symbol's kind, and its detail (a signature, a type) when it has one.
fn symbol_description(symbol: &Symbol) -> String {
    let kind = symbols::kind_name(symbol.kind);
    match symbol.detail.lines().next() {
        Some(detail) if !detail.is_empty() => format!("{kind}  {detail}"),
        _ => kind.to_string(),
    }
}
