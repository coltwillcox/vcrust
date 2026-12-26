//! Inlay hints (`editor.inlayHints.enabled`), requested whenever a visible file
//! changes. Until new ones arrive, old ones stay on unmoved lines, except the
//! cursor's.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use super::App;
use crate::{
    editor::Editor,
    lsp::{self, InlayHint, PosEncoding, Request},
};

/// A file's hints, for a revision with `lines` lines.
pub struct FileHints {
    revision: u64,
    lines: usize,
    hints: Vec<InlayHint>,
    /// The server reported a change: still shown, but re-requested.
    stale: bool,
}

/// A file's colors from the server, for a revision with `lines` lines.
pub struct FileColors {
    revision: u64,
    lines: usize,
    swatches: Vec<InlayHint>,
}

/// The server's color swatches to show in `ed`: for its revision, or while
/// newer ones are pending, if no line came or went.
pub fn colors_for<'a>(colors: &'a HashMap<PathBuf, FileColors>, ed: &Editor) -> &'a [InlayHint] {
    let file = ed.buffer.path().and_then(|path| colors.get(path));
    match file {
        Some(file)
            if file.revision == ed.buffer.revision() || file.lines == ed.buffer.len_lines() =>
        {
            &file.swatches
        }
        _ => &[],
    }
}

/// Hints to show in `ed`; `Some(line)` hides that line's while newer ones are
/// pending.
pub fn hints_for<'a>(
    hints: &'a HashMap<PathBuf, FileHints>,
    ed: &Editor,
) -> Option<(&'a [InlayHint], Option<usize>)> {
    if !ed.settings().inlay_hints {
        return None;
    }
    let file = hints.get(ed.buffer.path()?)?;
    if file.revision == ed.buffer.revision() {
        Some((&file.hints, None))
    } else if file.lines == ed.buffer.len_lines() {
        Some((&file.hints, Some(ed.cursor().line)))
    } else {
        None
    }
}

impl App {
    /// Requests hints for `path` unless they match `revision`.
    pub(super) fn refresh_inlay_hints(&mut self, path: &Path, revision: u64) {
        if !crate::settings::current().inlay_hints
            || self
                .inlay_hints
                .get(path)
                .is_some_and(|h| h.revision == revision && !h.stale)
            || !self.lsp.has_server(path)
            || self.lsp.capability(path, "inlayHintProvider").is_none()
            || self
                .lsp
                .waiting(|r| matches!(r, Request::InlayHints { path: p, .. } if p == path))
        {
            return;
        }
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let ed = &self.workspace.docs()[index];
        let last = ed.buffer.len_lines().saturating_sub(1);
        let encoding = self.lsp.encoding(path);
        let params = json!({
            "textDocument": {"uri": lsp::path_to_uri(path)},
            "range": {
                "start": {"line": 0, "character": 0},
                "end": lsp::lsp_position(ed, last, ed.buffer.line_len(last), encoding),
            },
        });
        let request = Request::InlayHints {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/inlayHint", params, request);
    }

    /// Requests the server's colors for `path` unless they match `revision`.
    pub(super) fn refresh_document_colors(&mut self, path: &Path, revision: u64) {
        if !crate::settings::current().color_decorators
            || self
                .document_colors
                .get(path)
                .is_some_and(|c| c.revision == revision)
            || !self.lsp.has_server(path)
            || self.lsp.capability(path, "colorProvider").is_none()
            || self
                .lsp
                .waiting(|r| matches!(r, Request::DocumentColor { path: p, .. } if p == path))
        {
            return;
        }
        let params = json!({"textDocument": {"uri": lsp::path_to_uri(path)}});
        let request = Request::DocumentColor {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/documentColor", params, request);
    }

    /// Colors arrived (`None`: refused, kept as none till an edit).
    pub(super) fn document_colors_came(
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
        if ed.buffer.revision() != revision {
            return;
        }
        let swatches = result.map_or_else(Vec::new, |r| lsp::document_colors_of(ed, r, encoding));
        let lines = ed.buffer.len_lines();
        self.document_colors.insert(
            path,
            FileColors {
                revision,
                lines,
                swatches,
            },
        );
    }

    /// Hints arrived. `None` (refused) is stored as empty so we don't ask again
    /// until an edit.
    pub(super) fn inlay_hints_came(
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
        if ed.buffer.revision() != revision {
            // Outdated: the next sync asks again.
            return;
        }
        let hints = result.map_or_else(Vec::new, |r| lsp::inlay_hints_of(ed, r, encoding));
        let lines = ed.buffer.len_lines();
        self.inlay_hints.insert(
            path,
            FileHints {
                revision,
                lines,
                hints,
                stale: false,
            },
        );
    }

    /// The server's hints changed (e.g. after loading the project): re-request
    /// all, including pending requests, which may be stale.
    pub(super) fn inlay_hints_changed(&mut self) {
        self.prepared_language.clear();
        for hints in self.inlay_hints.values_mut() {
            hints.stale = true;
        }
        self.lsp.cancel(|r| matches!(r, Request::InlayHints { .. }));
        self.refresh_symbols();
    }
}
