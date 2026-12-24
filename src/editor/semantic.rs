//! The language server's semantic tokens over the grammar's highlighting
//! (`editor.semanticHighlighting.enabled`): kept by line, and moved with
//! edits until new ones come, a line an edit touches losing its own.

use std::{borrow::Cow, sync::Arc};

use super::Editor;
use crate::{
    buffer::Edit,
    lsp::{Legend, SemanticToken},
    syntax::{self, Run},
};

/// A revision's tokens and the legend naming their types.
pub struct Semantic {
    /// The revision they were for (they move with edits since).
    pub revision: u64,
    /// The server reported a change: still shown, but asked again.
    pub stale: bool,
    legend: Arc<Legend>,
    lines: Vec<Vec<SemanticToken>>,
}

impl Editor {
    /// The revision the semantic tokens came for, unless asked again.
    pub fn semantic_revision(&self) -> Option<u64> {
        self.semantic
            .as_ref()
            .filter(|semantic| !semantic.stale)
            .map(|semantic| semantic.revision)
    }

    /// New tokens for `revision`, the current one.
    pub fn set_semantic_tokens(
        &mut self,
        revision: u64,
        legend: Arc<Legend>,
        lines: Vec<Vec<SemanticToken>>,
    ) {
        // Edits before are in the tokens already.
        self.sync_folds();
        self.semantic = Some(Semantic {
            revision,
            stale: false,
            legend,
            lines,
        });
    }

    /// The server's tokens changed: shown until new ones come.
    pub fn semantic_tokens_stale(&mut self) {
        if let Some(semantic) = &mut self.semantic {
            semantic.stale = true;
        }
    }

    pub fn clear_semantic_tokens(&mut self) {
        self.semantic = None;
    }

    /// Moves the tokens with `edits`: the lines each touches lose theirs, the
    /// lines below move. `None` (too many to follow): all go.
    pub(super) fn follow_semantic_edits(&mut self, edits: Option<&[Edit]>) {
        let Some(semantic) = &mut self.semantic else {
            return;
        };
        let Some(edits) = edits else {
            self.semantic = None;
            return;
        };
        for edit in edits {
            let lines = &mut semantic.lines;
            let from = edit.line.min(lines.len());
            let to = (edit.line + edit.removed_lines + 1).min(lines.len());
            lines.splice(
                from..to,
                std::iter::repeat_n(Vec::new(), edit.added_lines + 1),
            );
        }
        semantic.lines.resize(self.buffer.len_lines(), Vec::new());
    }

    /// Line `line`'s highlighting: the grammar's runs, with the semantic
    /// tokens over them (unless turned off).
    pub fn line_runs(&self, line: usize) -> Cow<'_, [Run]> {
        let runs = self.highlighter.line(line).unwrap_or_default();
        let Some(semantic) = &self.semantic else {
            return Cow::Borrowed(runs);
        };
        let tokens = semantic.lines.get(line).map_or(&[][..], Vec::as_slice);
        if tokens.is_empty() || !crate::settings::current().semantic_highlighting {
            return Cow::Borrowed(runs);
        }
        let styled: Vec<_> = tokens
            .iter()
            .filter_map(|token| {
                syntax::semantic_style(&semantic.legend, token.kind, token.modifiers)
                    .map(|style| (token.cols.clone(), style))
            })
            .collect();
        if styled.is_empty() {
            return Cow::Borrowed(runs);
        }
        Cow::Owned(syntax::overlay(runs, &styled))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn token(cols: std::ops::Range<usize>) -> SemanticToken {
        SemanticToken {
            cols,
            kind: 0,
            modifiers: 0,
        }
    }

    /// Lines with tokens, by their first token's start.
    fn marked(ed: &Editor) -> Vec<Option<usize>> {
        let semantic = ed.semantic.as_ref().unwrap();
        semantic
            .lines
            .iter()
            .map(|line| line.first().map(|t| t.cols.start))
            .collect()
    }

    fn editor() -> Editor {
        let mut ed = Editor::new(Buffer::from_str("a\nbb\nccc\nd\n"));
        let lines = (0..5).map(|i| if i < 4 { vec![token(i..i + 1)] } else { vec![] });
        ed.set_semantic_tokens(ed.buffer.revision(), Arc::default(), lines.collect());
        ed
    }

    #[test]
    fn an_edit_drops_its_lines_tokens_and_moves_those_below() {
        let mut ed = editor();
        ed.go_to(1, 1);
        ed.insert_char('x');
        ed.prepare_view(80, 24);
        assert_eq!(marked(&ed), [Some(0), None, Some(2), Some(3), None]);
        ed.go_to(0, 1);
        ed.insert_newline();
        ed.prepare_view(80, 24);
        assert_eq!(marked(&ed), [None, None, None, Some(2), Some(3), None]);
        ed.go_to(3, 0);
        ed.backspace();
        ed.prepare_view(80, 24);
        assert_eq!(marked(&ed), [None, None, None, Some(3), None], "joined");
    }

    #[test]
    fn a_reload_or_new_text_drops_them_all() {
        let mut ed = editor();
        ed.follow_semantic_edits(None);
        assert!(ed.semantic.is_none());
    }

    #[test]
    fn stale_tokens_show_but_ask_again() {
        let mut ed = editor();
        let revision = ed.buffer.revision();
        assert_eq!(ed.semantic_revision(), Some(revision));
        ed.semantic_tokens_stale();
        assert_eq!(ed.semantic_revision(), None);
        assert!(ed.semantic.is_some());
        ed.clear_semantic_tokens();
        assert!(ed.semantic.is_none());
    }
}
