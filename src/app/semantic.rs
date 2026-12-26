//! Semantic highlighting (`editor.semanticHighlighting.enabled`): the
//! language server's tokens for each shown file, asked whenever it changes,
//! as inlay hints are.

use std::{path::Path, sync::Arc};

use serde_json::{Value, json};

use super::App;
use crate::lsp::{self, Legend, PosEncoding, Request};

impl App {
    /// Asks for `path`'s tokens unless they match `revision`. Turned off,
    /// drops them.
    pub(super) fn refresh_semantic_tokens(&mut self, path: &Path, revision: u64) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        if !crate::settings::current().semantic_highlighting {
            self.workspace.docs_mut()[index].clear_semantic_tokens();
            return;
        }
        let ed = &self.workspace.docs()[index];
        let full = self
            .lsp
            .capability(path, "semanticTokensProvider")
            .is_some_and(|provider| match &provider["full"] {
                // Starting: not known yet, asked (and queued).
                Value::Null => provider == &Value::Bool(true),
                full => full != &Value::Bool(false),
            });
        if ed.semantic_revision() == Some(revision)
            || ed.buffer.is_large()
            || !self.lsp.has_server(path)
            || !full
            || self
                .lsp
                .waiting(|r| matches!(r, Request::SemanticTokens { path: p, .. } if p == path))
        {
            return;
        }
        let params = json!({"textDocument": {"uri": lsp::path_to_uri(path)}});
        let request = Request::SemanticTokens {
            path: path.to_path_buf(),
            revision,
        };
        self.lsp
            .request(path, "textDocument/semanticTokens/full", params, request);
    }

    /// Tokens arrived for `revision`. `None` (refused) is kept as none, so
    /// they aren't asked again until an edit; outdated ones are dropped, the
    /// next sync asking again.
    pub(super) fn semantic_tokens_came(
        &mut self,
        path: &Path,
        revision: u64,
        result: Option<&Value>,
        encoding: PosEncoding,
    ) {
        let Some(index) = self.doc_index(path) else {
            return;
        };
        let legend = self
            .lsp
            .capability(path, "semanticTokensProvider")
            .map(Legend::of)
            .unwrap_or_default();
        let ed = &self.workspace.docs()[index];
        if ed.buffer.revision() != revision {
            return;
        }
        let lines = match result {
            Some(result) => lsp::semantic_tokens_of(ed, result, encoding),
            None => Vec::new(),
        };
        self.workspace.docs_mut()[index].set_semantic_tokens(revision, Arc::new(legend), lines);
    }

    /// The server's tokens changed (e.g. after loading the project): asked
    /// again for every file, including those pending, which may be stale.
    pub(super) fn semantic_tokens_changed(&mut self) {
        self.prepared_language.clear();
        for ed in self.workspace.docs_mut() {
            ed.semantic_tokens_stale();
        }
        self.lsp
            .cancel(|r| matches!(r, Request::SemanticTokens { .. }));
        self.refresh_symbols();
    }
}
