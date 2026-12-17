//! Code lenses (`editor.codeLens`): a language server's actions over a line,
//! as `▶ Run` over `main` or `2 implementations` over a trait, on a row of
//! their own above it. They follow edits until new ones arrive.

use serde_json::Value;

use super::Editor;
use crate::buffer::Edit;

/// A lens over `line`.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeLens {
    pub line: usize,
    /// Where on the line the server put it: lenses keep their resolved
    /// title across new sets by it.
    pub character: usize,
    /// Its title, once resolved.
    pub title: Option<String>,
    /// Its command (`title`, `command`, `arguments`), once resolved.
    pub command: Option<Value>,
    /// As the server sent it, to resolve.
    pub raw: Value,
}

impl CodeLens {
    /// A server's lens; its title without U+FE0E (text presentation, which
    /// some terminals draw wide) and the padding around it.
    pub fn from_server(raw: Value) -> Option<Self> {
        let start = &raw["range"]["start"];
        let line = start["line"].as_u64()? as usize;
        let character = start["character"].as_u64().unwrap_or(0) as usize;
        let mut lens = Self {
            line,
            character,
            title: None,
            command: None,
            raw,
        };
        lens.take_command();
        Some(lens)
    }

    /// Takes the title and command from `raw`, if it has them.
    fn take_command(&mut self) {
        let Some(command) = self.raw.get("command").filter(|c| c.is_object()) else {
            return;
        };
        let title = command["title"].as_str().unwrap_or_default();
        self.title = Some(title.replace('\u{fe0e}', "").trim().to_string());
        self.command = Some(command.clone());
    }

    /// The server's answer to resolving it.
    pub fn resolved(&mut self, raw: Value) {
        self.raw = raw;
        self.take_command();
    }
}

impl Editor {
    /// Lenses, by line.
    pub fn code_lenses(&self) -> &[CodeLens] {
        &self.code_lenses
    }

    /// A new set from the server, for the buffer's `revision`: titles already
    /// shown stay while the new ones resolve, so the row doesn't flicker.
    pub fn set_code_lenses(&mut self, revision: Option<u64>, mut lenses: Vec<CodeLens>) {
        for lens in lenses.iter_mut().filter(|lens| lens.title.is_none()) {
            if let Some(old) = self
                .code_lenses
                .iter()
                .find(|old| (old.line, old.character) == (lens.line, lens.character))
            {
                lens.title.clone_from(&old.title);
            }
        }
        lenses.sort_by_key(|lens| (lens.line, lens.character));
        self.code_lenses = lenses;
        self.code_lens_revision = revision;
        self.code_lens_generation += 1;
        self.lens_lines_changed();
    }

    /// The revision the lenses were asked for (`None`: none asked).
    pub fn code_lens_revision(&self) -> Option<u64> {
        self.code_lens_revision
    }

    /// Changes with each new set, so late resolves are dropped.
    pub fn code_lens_generation(&self) -> u64 {
        self.code_lens_generation
    }

    /// Lens `index` of set `generation`, resolved by the server.
    pub fn resolve_code_lens(&mut self, generation: u64, index: usize, raw: Value) {
        if generation != self.code_lens_generation {
            return;
        }
        if let Some(lens) = self.code_lenses.get_mut(index) {
            lens.resolved(raw);
        }
    }

    /// Whether `line` has a lens row above it.
    pub(super) fn has_lens(&self, line: usize) -> bool {
        self.lens_lines.binary_search(&line).is_ok()
    }

    fn lens_lines_changed(&mut self) {
        let last = self.last_line();
        self.code_lenses.retain(|lens| lens.line <= last);
        self.lens_lines = self.code_lenses.iter().map(|lens| lens.line).collect();
        self.lens_lines.dedup();
    }

    /// Moves lenses with lines added or removed above them, or at their line's
    /// start (a line opened above, or the line deleted whole); a lens whose
    /// line went goes too. `None` (the buffer was replaced): all go.
    pub(super) fn follow_lens_edits(&mut self, edits: Option<&[Edit]>) {
        if self.code_lenses.is_empty() {
            return;
        }
        let Some(edits) = edits else {
            self.code_lenses.clear();
            self.lens_lines.clear();
            return;
        };
        for edit in edits {
            let delta = edit.added_lines as isize - edit.removed_lines as isize;
            if delta == 0 && edit.removed_lines == 0 {
                continue;
            }
            // Lines before the edit are as they were.
            let at_start = edit.line < self.buffer.len_lines()
                && edit.at == self.buffer.char_idx(edit.line, 0);
            self.code_lenses.retain_mut(|lens| {
                if lens.line < edit.line || (lens.line == edit.line && !at_start) {
                    true
                } else if lens.line == edit.line && edit.removed_lines == 0 {
                    // Lines opened above it.
                    lens.line += edit.added_lines;
                    true
                } else if lens.line <= edit.line + edit.removed_lines {
                    false
                } else {
                    lens.line = lens.line.saturating_add_signed(delta);
                    true
                }
            });
        }
        self.lens_lines_changed();
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::CodeLens;
    use crate::{buffer::Buffer, editor::Editor};

    fn lens(line: usize, title: Option<&str>) -> CodeLens {
        let mut raw = json!({"range": {"start": {"line": line, "character": 0}}});
        if let Some(title) = title {
            raw["command"] = json!({"title": title, "command": "x"});
        }
        CodeLens::from_server(raw).unwrap()
    }

    fn editor(text: &str, wrap: bool) -> Editor {
        let mut ed = Editor::new(Buffer::from_str(text));
        if wrap {
            ed.set_wrap(Some(usize::MAX));
        }
        ed.set_code_lenses(Some(0), vec![lens(1, Some("\u{25b6}\u{fe0e} Run "))]);
        ed.prepare_view(20, 10);
        ed
    }

    fn rows(ed: &Editor) -> Vec<(usize, bool)> {
        ed.view_rows().iter().map(|r| (r.line, r.lens)).collect()
    }

    #[test]
    fn a_line_with_lenses_has_their_row_above_it() {
        let ed = editor("a\nfn main() {}\nb\n", false);
        assert_eq!(ed.code_lenses()[0].title.as_deref(), Some("\u{25b6} Run"));
        assert_eq!(
            rows(&ed),
            [(0, false), (1, true), (1, false), (2, false), (3, false)]
        );
        // Its text is on the row below; the lens row holds no position.
        assert_eq!(ed.cell_of(1, 0), Some((2, 0)));
        assert_eq!(ed.char_at(1, 0), None);
        assert_eq!(ed.line_on_row(1), None);
        assert_eq!(ed.row_of(1), Some(2));
    }

    #[test]
    fn moves_and_clicks_skip_the_lens_row() {
        for wrap in [false, true] {
            let mut ed = editor("a\nfn main() {}\nb\n", wrap);
            ed.move_down();
            assert_eq!(ed.cursor().line, 1, "wrap {wrap}");
            ed.move_up();
            assert_eq!(ed.cursor().line, 0, "wrap {wrap}");
            // A click on the lens row: the line's start.
            ed.click(1, 5, false);
            assert_eq!((ed.cursor().line, ed.cursor().col), (1, 0), "wrap {wrap}");
        }
        // At the top: the lens row above line 0 is passed over.
        let mut ed = Editor::new(Buffer::from_str("fn main() {}\nb\n"));
        ed.set_wrap(Some(usize::MAX));
        ed.set_code_lenses(Some(0), vec![lens(0, Some("Run"))]);
        ed.prepare_view(20, 10);
        ed.go_to(1, 0);
        ed.move_up();
        ed.move_up();
        assert_eq!(ed.cursor().line, 0);
        ed.prepare_view(20, 10);
        assert_eq!(rows(&ed)[0], (0, true), "scrolled to show it");
    }

    #[test]
    fn lenses_follow_lines_added_and_removed_above() {
        let mut ed = editor("a\nfn main() {}\nb\n", false);
        ed.go_to(0, 1);
        ed.insert_newline();
        ed.prepare_view(20, 10);
        assert_eq!(ed.code_lenses()[0].line, 2);
        assert!(rows(&ed).contains(&(2, true)));
        // Its line deleted: gone.
        ed.go_to(2, 0);
        ed.delete_lines();
        ed.prepare_view(20, 10);
        assert!(ed.code_lenses().is_empty(), "{:?}", ed.code_lenses());
        assert!(!rows(&ed).iter().any(|r| r.1));
    }

    #[test]
    fn a_new_set_keeps_shown_titles_while_resolving() {
        let mut ed = editor("a\nfn main() {}\n", false);
        let generation = ed.code_lens_generation();
        ed.set_code_lenses(Some(1), vec![lens(1, None)]);
        assert_eq!(ed.code_lenses()[0].title.as_deref(), Some("\u{25b6} Run"));
        assert!(ed.code_lenses()[0].command.is_none());
        // A resolve for the old set is dropped.
        ed.resolve_code_lens(generation, 0, json!({"command": {"title": "old"}}));
        assert_eq!(ed.code_lenses()[0].title.as_deref(), Some("\u{25b6} Run"));
        let generation = ed.code_lens_generation();
        ed.resolve_code_lens(
            generation,
            0,
            json!({"command": {"title": "1 implementation", "command": "x"}}),
        );
        assert_eq!(
            ed.code_lenses()[0].title.as_deref(),
            Some("1 implementation")
        );
    }
}
