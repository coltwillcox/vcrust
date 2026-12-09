//! Inlay hints, as VS Code's: the language server's types and parameter
//! names, faded, between the text (`editor.inlayHints.enabled`). They are
//! asked for each time a shown file changes; till the new ones come, the
//! old stay where the lines did not move, but not on the cursor's line,
//! which is being edited.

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

/// A file's hints, of a revision of it with `lines` lines.
pub struct FileHints {
    revision: u64,
    lines: usize,
    hints: Vec<InlayHint>,
    /// The server said they changed: shown till new ones come, but asked
    /// for again.
    stale: bool,
}

/// The hints to show in `ed`: all of them, or (`Some(line)`) all but that
/// line's, while newer ones are on their way.
pub fn hints_for<'a>(
    hints: &'a HashMap<PathBuf, FileHints>,
    ed: &Editor,
) -> Option<(&'a [InlayHint], Option<usize>)> {
    if !crate::settings::current().inlay_hints {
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
    /// Asks for the hints of `path` if its are not of `revision`.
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

    /// The hints came (`None`: the server would not give them, kept as
    /// none not to ask again until the file changes).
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
            // Old: asked again with the next sync.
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

    /// The server's hints changed (it has loaded the project, say): the
    /// shown files' are asked for again, those asked for already too, as
    /// their answers may be of before.
    pub(super) fn inlay_hints_changed(&mut self) {
        for hints in self.inlay_hints.values_mut() {
            hints.stale = true;
        }
        self.lsp.cancel(|r| matches!(r, Request::InlayHints { .. }));
        self.refresh_symbols();
    }
}
