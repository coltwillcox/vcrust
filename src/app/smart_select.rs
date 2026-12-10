//! Expand / Shrink Selection (Shift+Alt+Right / Left), with the server's
//! selection ranges asked where an expansion starts.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{App, Focus};
use crate::{
    editor::Position,
    lsp::{self, PosEncoding, Request},
};

impl App {
    /// Shift+Alt+Right: the next larger region around the selection.
    pub(super) fn expand_selection(&mut self) {
        self.focus = Focus::Editor;
        self.request_selection_ranges();
        if let Some(ed) = self.workspace.active_mut() {
            ed.expand_selection();
        }
    }

    /// Shift+Alt+Left: the selection before the last expansion.
    pub(super) fn shrink_selection(&mut self) {
        self.focus = Focus::Editor;
        if let Some(ed) = self.workspace.active_mut() {
            ed.shrink_selection();
        }
    }

    /// Asks the server for selection ranges where the expansion starts,
    /// unless they've come for this revision or are on their way.
    fn request_selection_ranges(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some(path) = ed.buffer.path().map(Path::to_path_buf) else {
            return;
        };
        let origin = ed.expand_origin();
        let revision = ed.buffer.revision();
        if !ed.wants_server_selection(origin)
            || !self.lsp.has_server(&path)
            || self
                .lsp
                .capability(&path, "selectionRangeProvider")
                .is_none()
            || self.lsp.waiting(|r| {
                matches!(r, Request::SelectionRange { path: p, revision: v, origin: o }
                    if *p == path && *v == revision && *o == origin)
            })
        {
            return;
        }
        let encoding = self.lsp.encoding(&path);
        let params = json!({
            "textDocument": {"uri": lsp::path_to_uri(&path)},
            "positions": [lsp::lsp_position(ed, origin.line, origin.col, encoding)],
        });
        let request = Request::SelectionRange {
            path: path.clone(),
            revision,
            origin,
        };
        self.lsp
            .request(&path, "textDocument/selectionRange", params, request);
    }

    /// Selection ranges came (`None`: refused, so not asked again till an
    /// edit): the first position's chain, innermost first, kept on the
    /// editor.
    pub(super) fn selection_ranges_came(
        &mut self,
        path: PathBuf,
        revision: u64,
        origin: Position,
        result: Option<&Value>,
        encoding: PosEncoding,
    ) {
        let Some(index) = self.doc_index(&path) else {
            return;
        };
        let ed = &mut self.workspace.docs_mut()[index];
        if ed.buffer.revision() != revision {
            return;
        }
        let mut ranges = Vec::new();
        let mut node = result.and_then(|r| r.get(0));
        while let Some(range) = node.filter(|n| n.is_object()) {
            ranges.push(lsp::char_range(ed, &range["range"], encoding));
            node = range.get("parent");
        }
        ed.set_server_selection(revision, origin, ranges);
    }
}
