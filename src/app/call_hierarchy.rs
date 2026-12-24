//! Call hierarchy (Shift+Alt+H): a function's callers, or the calls it makes,
//! as a tree in the definition and references peek, a level asked of the
//! server at a time. The code beside shows the selected row's call site.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

use super::{App, Focus, LocationPeek, PeekKind, PeekTarget};
use crate::lsp::{PosEncoding, Request};

/// A function as the server gave it, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct CallItem {
    /// The server's item, sent back as it came (servers keep state in it).
    pub item: Value,
    pub name: String,
    /// LSP `SymbolKind`.
    pub kind: u64,
    /// Its name in its file.
    pub place: PeekTarget,
}

/// A caller, or a function called, and where the calls are.
#[derive(Clone, Debug, PartialEq)]
pub struct CallNode {
    pub item: CallItem,
    /// The calls: in the caller's file (incoming) or the calling function's
    /// (outgoing). At least one.
    pub sites: Vec<PeekTarget>,
    pub expanded: bool,
    pub children: Children,
}

/// A node's own callers or calls, asked when it is first expanded.
#[derive(Clone, Debug, PartialEq)]
pub enum Children {
    Unknown,
    Loading,
    Loaded(Vec<CallNode>),
}

/// A shown row: the path of child indexes to its node, and its depth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallRow {
    pub path: Vec<usize>,
    pub depth: usize,
}

/// The tree under the function asked about, which the title names.
pub struct CallTree {
    pub root: CallItem,
    /// Calls the root makes, else its callers.
    pub outgoing: bool,
    pub children: Children,
    /// Answers for another tree or direction are dropped.
    pub generation: u64,
    /// The selected row's path (empty: none yet).
    pub selected: Vec<usize>,
}

/// A new tree's generation.
fn next_generation() -> u64 {
    static GENERATIONS: AtomicU64 = AtomicU64::new(1);
    GENERATIONS.fetch_add(1, Ordering::Relaxed)
}

impl CallTree {
    fn new(root: CallItem) -> Self {
        Self {
            root,
            outgoing: false,
            children: Children::Loading,
            generation: next_generation(),
            selected: Vec::new(),
        }
    }

    /// The node at `path`; none for the root's (empty) path.
    pub fn node(&self, path: &[usize]) -> Option<&CallNode> {
        let (&last, parent) = path.split_last()?;
        let children = match parent.is_empty() {
            true => &self.children,
            false => &self.node(parent)?.children,
        };
        match children {
            Children::Loaded(nodes) => nodes.get(last),
            _ => None,
        }
    }

    fn node_mut(&mut self, path: &[usize]) -> Option<&mut CallNode> {
        let (&last, parent) = path.split_last()?;
        let children = match parent.is_empty() {
            true => &mut self.children,
            false => &mut self.node_mut(parent)?.children,
        };
        match children {
            Children::Loaded(nodes) => nodes.get_mut(last),
            _ => None,
        }
    }

    /// The children of the node at `path`, the root's for an empty one.
    fn children_mut(&mut self, path: &[usize]) -> Option<&mut Children> {
        match path.is_empty() {
            true => Some(&mut self.children),
            false => self.node_mut(path).map(|node| &mut node.children),
        }
    }

    /// The server's item for the node at `path`, the root's for an empty one.
    fn item(&self, path: &[usize]) -> Option<&CallItem> {
        match path.is_empty() {
            true => Some(&self.root),
            false => self.node(path).map(|node| &node.item),
        }
    }

    /// The rows shown: the root's children, and each expanded node's under it.
    pub fn rows(&self) -> Vec<CallRow> {
        fn walk(children: &Children, path: &mut Vec<usize>, rows: &mut Vec<CallRow>) {
            let Children::Loaded(nodes) = children else {
                return;
            };
            for (i, node) in nodes.iter().enumerate() {
                path.push(i);
                rows.push(CallRow {
                    path: path.clone(),
                    depth: path.len() - 1,
                });
                if node.expanded {
                    walk(&node.children, path, rows);
                }
                path.pop();
            }
        }
        let mut rows = Vec::new();
        walk(&self.children, &mut Vec::new(), &mut rows);
        rows
    }

    /// The selected row's index among [`CallTree::rows`].
    pub fn selected_row(&self, rows: &[CallRow]) -> Option<usize> {
        rows.iter().position(|row| row.path == self.selected)
    }

    /// The selected row's first call, else the root's own name.
    pub fn target(&self) -> &PeekTarget {
        self.node(&self.selected)
            .and_then(|node| node.sites.first())
            .unwrap_or(&self.root.place)
    }

    /// Moves the selection `delta` rows, clamped.
    pub fn select_by(&mut self, delta: isize) {
        let rows = self.rows();
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let at = self.selected_row(&rows).unwrap_or(0);
        self.selected = rows[at.saturating_add_signed(delta).min(last)].path.clone();
    }

    /// Selects shown row `index`.
    pub fn select_row(&mut self, index: usize) {
        if let Some(row) = self.rows().get(index) {
            self.selected = row.path.clone();
        }
    }

    /// Right: expands the selected node (its children to ask for, if not yet
    /// known: returned), or with it open, selects its first child.
    fn expand(&mut self) -> Option<Vec<usize>> {
        let path = self.selected.clone();
        let node = self.node_mut(&path)?;
        if !node.expanded {
            node.expanded = true;
            if node.children == Children::Unknown {
                node.children = Children::Loading;
                return Some(path);
            }
        } else if matches!(&node.children, Children::Loaded(nodes) if !nodes.is_empty()) {
            self.selected.push(0);
        }
        None
    }

    /// Left: collapses the selected node, or closed (or a leaf), selects its
    /// parent.
    fn collapse(&mut self) {
        let path = self.selected.clone();
        let Some(node) = self.node_mut(&path) else {
            return;
        };
        let leaf = matches!(&node.children, Children::Loaded(nodes) if nodes.is_empty());
        if node.expanded && !leaf {
            node.expanded = false;
        } else if path.len() > 1 {
            self.selected.pop();
        }
    }

    /// Opens or closes shown row `index`'s node (its children to ask for, if
    /// not yet known: returned).
    fn toggle_row(&mut self, index: usize) -> Option<Vec<usize>> {
        let path = self.rows().get(index)?.path.clone();
        let node = self.node_mut(&path)?;
        node.expanded = !node.expanded;
        if node.expanded && node.children == Children::Unknown {
            node.children = Children::Loading;
            return Some(path);
        }
        None
    }

    /// The other direction, from the start.
    fn turn(&mut self) {
        self.outgoing = !self.outgoing;
        self.children = Children::Loading;
        self.generation = next_generation();
        self.selected.clear();
    }
}

impl App {
    /// Shift+Alt+H: the callers of the function at the cursor in a peek; with
    /// one open, the other direction.
    pub(super) fn show_call_hierarchy(&mut self) {
        if self
            .location_peek
            .as_ref()
            .is_some_and(|p| p.calls.is_some())
        {
            return self.turn_calls();
        }
        let Some(path) = self.lsp_target("Call Hierarchy", "callHierarchyProvider") else {
            return;
        };
        let Some(params) = self.position_params(&path) else {
            return;
        };
        let line = self.workspace.active().map_or(0, |ed| ed.cursor().line);
        let request = Request::PrepareCallHierarchy {
            path: path.clone(),
            line,
        };
        self.lsp
            .request(&path, "textDocument/prepareCallHierarchy", params, request);
    }

    /// The function at the cursor came: a peek under `line` of `path`, its
    /// callers asked for.
    pub(super) fn call_hierarchy_prepared(
        &mut self,
        path: PathBuf,
        line: usize,
        result: &Value,
        encoding: PosEncoding,
    ) {
        let first = match result {
            Value::Array(items) => items.first(),
            _ => None,
        };
        let mut files = std::collections::HashMap::new();
        let Some(root) = first.and_then(|item| self.call_item(item, &mut files, encoding)) else {
            self.message = Some("No call hierarchy found".into());
            return;
        };
        self.peek = None;
        self.location_peek = Some(LocationPeek {
            path,
            line,
            kind: PeekKind::Calls,
            targets: Vec::new(),
            files,
            selected: 0,
            list_scroll: 0,
            calls: Some(CallTree::new(root)),
        });
        self.focus = Focus::Editor;
        self.request_calls(Vec::new());
    }

    /// Asks for the callers or calls of the node at `path` (the root's for an
    /// empty one), already marked loading.
    fn request_calls(&mut self, node: Vec<usize>) {
        let Some(peek) = &self.location_peek else {
            return;
        };
        let Some(tree) = &peek.calls else {
            return;
        };
        let Some(item) = tree.item(&node) else {
            return;
        };
        let method = match tree.outgoing {
            true => "callHierarchy/outgoingCalls",
            false => "callHierarchy/incomingCalls",
        };
        let params = json!({"item": item.item});
        let request = Request::Calls {
            node: node.clone(),
            outgoing: tree.outgoing,
            generation: tree.generation,
        };
        // Through the peek's file, open with the server that made the items.
        let path = peek.path.clone();
        if !self.lsp.request(&path, method, params, request) {
            self.calls_failed(&node, tree_generation(&self.location_peek));
            self.message = Some("Call Hierarchy: the language server stopped".into());
        }
    }

    /// The callers or calls of the node at `node` came, for the tree of
    /// `generation` in the `outgoing` direction.
    pub(super) fn calls_came(
        &mut self,
        node: Vec<usize>,
        outgoing: bool,
        generation: u64,
        result: &Value,
        encoding: PosEncoding,
    ) {
        let Some(peek) = &mut self.location_peek else {
            return;
        };
        let mut files = std::mem::take(&mut peek.files);
        let calls = self.parse_calls(&node, outgoing, generation, result, &mut files, encoding);
        let Some(peek) = &mut self.location_peek else {
            return;
        };
        peek.files = files;
        let Some(tree) = &mut peek.calls else {
            return;
        };
        let Some(calls) = calls else {
            return;
        };
        let first = node.is_empty() && !calls.is_empty();
        if let Some(children) = tree.children_mut(&node) {
            *children = Children::Loaded(calls);
        }
        if first && tree.selected.is_empty() {
            tree.selected = vec![0];
        }
    }

    /// The calls in `result`, if they are for the open tree; their files
    /// read into `files`.
    fn parse_calls(
        &self,
        node: &[usize],
        outgoing: bool,
        generation: u64,
        result: &Value,
        files: &mut std::collections::HashMap<PathBuf, super::PeekFile>,
        encoding: PosEncoding,
    ) -> Option<Vec<CallNode>> {
        let tree = self.location_peek.as_ref()?.calls.as_ref()?;
        if tree.generation != generation || tree.outgoing != outgoing {
            return None;
        }
        // Outgoing calls are in the calling function's file.
        let caller = tree.item(node)?.place.path.clone();
        let mut calls = Vec::new();
        for call in result.as_array().into_iter().flatten() {
            let item = &call[if outgoing { "to" } else { "from" }];
            let Some(item) = self.call_item(item, files, encoding) else {
                continue;
            };
            let site_path = match outgoing {
                true => caller.clone(),
                false => item.place.path.clone(),
            };
            if !self.load_peek_file(&site_path, files) {
                continue;
            }
            let file = &files[&site_path];
            let sites: Vec<PeekTarget> = call["fromRanges"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|range| self.peek_target(file, &site_path, range, encoding))
                .collect();
            if sites.is_empty() {
                continue;
            }
            calls.push(CallNode {
                item,
                sites,
                expanded: false,
                children: Children::Unknown,
            });
        }
        Some(calls)
    }

    /// A server `CallHierarchyItem`, its file read into `files`.
    fn call_item(
        &self,
        item: &Value,
        files: &mut std::collections::HashMap<PathBuf, super::PeekFile>,
        encoding: PosEncoding,
    ) -> Option<CallItem> {
        let path = crate::lsp::uri_to_path(item["uri"].as_str()?)?;
        if !self.load_peek_file(&path, files) {
            return None;
        }
        let place = self.peek_target(&files[&path], &path, &item["selectionRange"], encoding);
        Some(CallItem {
            item: item.clone(),
            name: item["name"].as_str().unwrap_or_default().to_string(),
            kind: item["kind"].as_u64().unwrap_or(12),
            place,
        })
    }

    /// The server failed to give the calls at `node`: they can be asked again.
    pub(super) fn calls_failed(&mut self, node: &[usize], generation: Option<u64>) {
        let Some(tree) = self
            .location_peek
            .as_mut()
            .and_then(|peek| peek.calls.as_mut())
            .filter(|tree| Some(tree.generation) == generation)
        else {
            return;
        };
        match node.is_empty() {
            true => tree.children = Children::Loaded(Vec::new()),
            false => {
                if let Some(node) = tree.node_mut(node) {
                    node.children = Children::Unknown;
                    node.expanded = false;
                }
            }
        }
    }

    /// The other direction, asked afresh.
    fn turn_calls(&mut self) {
        let Some(peek) = &mut self.location_peek else {
            return;
        };
        let Some(tree) = &mut peek.calls else {
            return;
        };
        tree.turn();
        peek.list_scroll = 0;
        self.request_calls(Vec::new());
    }

    /// Keys in a call hierarchy peek: Up / Down (Home, End, pages) pick, Right
    /// / Left open and close, Enter goes to the call, Shift+Alt+H turns, Esc
    /// closes. Others close it and go on. Returns whether handled.
    pub(super) fn on_call_key(&mut self, key: KeyEvent) -> bool {
        let Some(tree) = self.location_peek.as_mut().and_then(|p| p.calls.as_mut()) else {
            return false;
        };
        let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Esc => self.location_peek = None,
            KeyCode::Enter if plain => self.go_to_peeked(),
            KeyCode::Up if plain => tree.select_by(-1),
            KeyCode::Down if plain => tree.select_by(1),
            KeyCode::PageUp if plain => tree.select_by(-10),
            KeyCode::PageDown if plain => tree.select_by(10),
            KeyCode::Home if plain => tree.select_by(isize::MIN / 2),
            KeyCode::End if plain => tree.select_by(isize::MAX / 2),
            KeyCode::Right if plain => {
                if let Some(node) = tree.expand() {
                    self.request_calls(node);
                }
            }
            KeyCode::Left if plain => tree.collapse(),
            KeyCode::Char('h' | 'H')
                if alt && !ctrl && (shift || key.code == KeyCode::Char('H')) =>
            {
                self.turn_calls()
            }
            _ => {
                self.location_peek = None;
                return false;
            }
        }
        true
    }

    /// A click on a call row's chevron: opens or closes it.
    pub(super) fn toggle_call_row(&mut self, index: usize) {
        let Some(tree) = self.location_peek.as_mut().and_then(|p| p.calls.as_mut()) else {
            return;
        };
        tree.select_row(index);
        if let Some(node) = tree.toggle_row(index) {
            self.request_calls(node);
        }
    }
}

/// The open tree's generation.
fn tree_generation(peek: &Option<LocationPeek>) -> Option<u64> {
    peek.as_ref()?.calls.as_ref().map(|tree| tree.generation)
}

/// Where a call site or item is, for its row: `name:line`.
pub fn place_label(target: &PeekTarget) -> String {
    let name = Path::new(&target.relative)
        .file_name()
        .map_or_else(|| target.relative.clone(), |n| n.to_string_lossy().into());
    format!("{name}:{}", target.line + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(line: usize) -> PeekTarget {
        PeekTarget {
            path: PathBuf::from("/w/a.rs"),
            relative: "a.rs".into(),
            line,
            cols: 0..1,
        }
    }

    fn item(name: &str, line: usize) -> CallItem {
        CallItem {
            item: json!({"name": name}),
            name: name.into(),
            kind: 12,
            place: place(line),
        }
    }

    fn node(name: &str, line: usize, children: Children) -> CallNode {
        CallNode {
            item: item(name, line),
            sites: vec![place(line + 1)],
            expanded: false,
            children,
        }
    }

    /// `main` called by `a` (called by `c`, unasked) and `b` (a leaf).
    fn tree() -> CallTree {
        let mut tree = CallTree::new(item("main", 0));
        let c = node("c", 30, Children::Unknown);
        tree.children = Children::Loaded(vec![
            node("a", 10, Children::Loaded(vec![c])),
            node("b", 20, Children::Loaded(Vec::new())),
        ]);
        tree.selected = vec![0];
        tree
    }

    fn names(tree: &CallTree) -> Vec<String> {
        tree.rows()
            .iter()
            .map(|row| {
                let name = &tree.node(&row.path).unwrap().item.name;
                format!("{}{name}", "  ".repeat(row.depth))
            })
            .collect()
    }

    #[test]
    fn rows_show_expanded_nodes_children_under_them() {
        let mut tree = tree();
        assert_eq!(names(&tree), ["a", "b"]);
        assert_eq!(tree.expand(), None, "a's callers are known");
        assert_eq!(names(&tree), ["a", "  c", "b"]);
        assert_eq!(tree.target().line, 11, "a's call");
        tree.expand();
        assert_eq!(tree.selected, [0, 0], "then into the first child");
        assert_eq!(tree.expand(), Some(vec![0, 0]), "c's to ask for");
        assert_eq!(tree.node(&[0, 0]).unwrap().children, Children::Loading);
        assert_eq!(tree.expand(), None, "asked once");
    }

    #[test]
    fn left_closes_then_goes_to_the_parent() {
        let mut tree = tree();
        tree.expand();
        tree.expand();
        tree.collapse();
        assert_eq!(tree.selected, [0], "c was closed: its parent");
        tree.collapse();
        assert_eq!(names(&tree), ["a", "b"]);
        tree.select_by(1);
        tree.expand();
        tree.collapse();
        assert_eq!(tree.selected, [1], "a leaf at the top stays");
    }

    #[test]
    fn the_selection_moves_over_shown_rows_clamped() {
        let mut tree = tree();
        tree.expand();
        tree.select_by(1);
        assert_eq!(tree.selected, [0, 0]);
        tree.select_by(10);
        assert_eq!(tree.selected, [1]);
        tree.select_by(-10);
        assert_eq!(tree.selected, [0]);
        tree.select_row(2);
        assert_eq!(tree.selected, [1]);
    }

    #[test]
    fn no_row_selected_shows_the_function_itself() {
        let mut tree = tree();
        tree.turn();
        assert!(tree.outgoing);
        assert_eq!(tree.children, Children::Loading);
        assert!(tree.rows().is_empty());
        assert_eq!(tree.target().line, 0);
        tree.select_by(1);
        assert!(tree.selected.is_empty());
    }

    #[test]
    fn a_chevron_click_toggles_and_asks_once() {
        let mut tree = tree();
        assert_eq!(tree.toggle_row(0), None);
        assert_eq!(names(&tree), ["a", "  c", "b"]);
        assert_eq!(tree.toggle_row(1), Some(vec![0, 0]));
        assert_eq!(tree.toggle_row(1), None, "closed again");
        assert_eq!(tree.toggle_row(0), None);
        assert_eq!(names(&tree), ["a", "b"]);
    }
}
