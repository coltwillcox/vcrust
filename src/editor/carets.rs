//! Multiple cursors: carets beside the primary one (the newest, which the view
//! follows). Edits run at each, the last in the text first, as one undo step;
//! carets that meet merge. An edit made otherwise (a line command, a server's)
//! leaves the primary alone.

use super::{Editor, Position, char_class};
use crate::{
    clipboard::Clip,
    history::{Carets, EditKind},
    text,
};

/// Ctrl+Shift+L's most.
const SELECT_ALL_LIMIT: usize = 10_000;

/// A caret besides the primary, with its selection anchor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caret {
    pub cursor: Position,
    pub anchor: Option<Position>,
    /// Visual column kept across vertical moves.
    vcol: usize,
    /// Wrapped vertical moves' screen column.
    x: Option<(usize, Position)>,
}

impl Caret {
    pub fn at(cursor: Position) -> Self {
        Self {
            cursor,
            anchor: None,
            vcol: 0,
            x: None,
        }
    }

    /// At `cursor`, moving up and down at visual column `vcol`.
    pub(super) fn with_vcol(cursor: Position, vcol: usize) -> Self {
        Self {
            vcol,
            ..Self::at(cursor)
        }
    }

    /// Selection, start first; `None` if empty.
    pub fn selection(&self) -> Option<(Position, Position)> {
        let anchor = self.anchor.filter(|&a| a != self.cursor)?;
        Some((anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    fn start(&self) -> Position {
        self.selection().map_or(self.cursor, |(start, _)| start)
    }

    fn end(&self) -> Position {
        self.selection().map_or(self.cursor, |(_, end)| end)
    }
}

/// A caret as char indexes, while the text changes under it.
#[derive(Clone, Copy)]
struct Marks {
    cursor: usize,
    anchor: Option<usize>,
    caret: Caret,
}

impl Editor {
    /// The other carets; none once the text changed without them.
    pub fn carets(&self) -> &[Caret] {
        if self.carets_revision == self.buffer.revision() {
            &self.carets
        } else {
            &[]
        }
    }

    /// Every caret's cursor and anchor, in text order, the primary's index
    /// last. Only the primary when there are no others.
    fn all_carets(&self) -> (Vec<Caret>, usize) {
        let primary = self.primary();
        let mut all = self.carets().to_vec();
        all.push(primary);
        all.sort_by_key(Caret::start);
        let index = all.iter().position(|c| *c == primary).unwrap_or(0);
        (all, index)
    }

    /// Esc: back to the primary caret. Returns whether there were others.
    pub fn collapse_carets(&mut self) -> bool {
        let had = !self.carets().is_empty();
        self.carets.clear();
        had
    }

    fn primary(&self) -> Caret {
        Caret {
            cursor: self.cursor,
            anchor: self.anchor,
            vcol: self.desired_vcol,
            x: self.desired_x,
        }
    }

    fn set_primary(&mut self, caret: Caret) {
        self.cursor = caret.cursor;
        self.anchor = caret.anchor;
        self.desired_vcol = caret.vcol;
        self.desired_x = caret.x;
    }

    /// Makes `carets` the carets, `primary` of them the primary; merges those
    /// that meet.
    pub(super) fn set_carets(&mut self, mut carets: Vec<Caret>, primary: usize) {
        let mut primary = carets[primary];
        carets.sort_by_key(Caret::start);
        let mut merged: Vec<Caret> = Vec::with_capacity(carets.len());
        for caret in carets {
            match merged.last_mut() {
                Some(last) if caret.start() < last.end() || caret.start() == last.start() => {
                    let was_primary = *last == primary || caret == primary;
                    let (start, end) = (last.start(), last.end().max(caret.end()));
                    let keep = if caret == primary { caret } else { *last };
                    *last = if start == end {
                        Caret {
                            anchor: None,
                            ..keep
                        }
                    } else if keep.anchor.is_some_and(|a| a > keep.cursor) {
                        Caret {
                            cursor: start,
                            anchor: Some(end),
                            ..keep
                        }
                    } else {
                        Caret {
                            cursor: end,
                            anchor: Some(start),
                            ..keep
                        }
                    };
                    if was_primary {
                        primary = *last;
                    }
                }
                _ => merged.push(caret),
            }
        }
        let index = merged.iter().position(|c| *c == primary).unwrap_or(0);
        self.set_primary(merged.remove(index));
        self.carets = merged;
        self.carets_revision = self.buffer.revision();
        self.follow_cursor = true;
    }

    /// Runs a move at every caret.
    pub fn each_move(&mut self, mut f: impl FnMut(&mut Self)) {
        if self.carets().is_empty() {
            self.carets.clear();
            return f(self);
        }
        let (all, primary) = self.all_carets();
        let moved = all
            .into_iter()
            .map(|caret| {
                self.set_primary(caret);
                f(self);
                self.primary()
            })
            .collect();
        self.set_carets(moved, primary);
    }

    /// Runs an edit at every caret, the last in the text first, as one undo
    /// step; `f` gets the caret's place in text order.
    pub fn each_edit(&mut self, kind: EditKind, mut f: impl FnMut(&mut Self, usize)) {
        if self.carets().is_empty() {
            self.carets.clear();
            return f(self, 0);
        }
        self.snippet = None;
        let (all, primary) = self.all_carets();
        let before = self.caret_positions(&all, primary);
        let since = self.history.top_id();
        let joinable = !self.history.is_sealed();
        self.history.seal();
        let mut marks: Vec<Marks> = all
            .iter()
            .map(|&caret| Marks {
                cursor: self.idx(caret.cursor),
                anchor: caret.anchor.map(|a| self.idx(a)),
                caret,
            })
            .collect();
        for i in (0..marks.len()).rev() {
            let len = self.buffer.len_chars();
            let at = |idx: usize| self.position_of(idx.min(len));
            let caret = Caret {
                cursor: at(marks[i].cursor),
                anchor: marks[i].anchor.map(at),
                x: None,
                ..marks[i].caret
            };
            self.set_primary(caret);
            f(self, i);
            self.history.seal();
            // Carets after this one move with the text.
            let delta = self.buffer.len_chars() as isize - len as isize;
            let shift = |idx: usize| idx.saturating_add_signed(delta);
            for later in &mut marks[i + 1..] {
                later.cursor = shift(later.cursor);
                later.anchor = later.anchor.map(shift);
            }
            marks[i] = Marks {
                cursor: self.cursor_idx(),
                anchor: self.anchor.map(|a| self.idx(a)),
                caret: self.primary(),
            };
        }
        let len = self.buffer.len_chars();
        let carets: Vec<Caret> = marks
            .iter()
            .map(|m| {
                let at = |idx: usize| self.position_of(idx.min(len));
                let cursor = at(m.cursor);
                Caret {
                    cursor,
                    anchor: m.anchor.map(at),
                    vcol: text::vcol_of(self.buffer.line_chars(cursor.line), cursor.col),
                    x: None,
                }
            })
            .collect();
        let after = self.caret_positions(&carets, primary);
        self.set_carets(carets, primary);
        self.history
            .join_carets(since, kind, joinable, Carets { before, after });
        self.buffer.set_dirty(!self.history.is_saved());
    }

    /// The primary's cursor and the others', for undo.
    fn caret_positions(&self, all: &[Caret], primary: usize) -> (Position, Vec<Position>) {
        let others = all
            .iter()
            .enumerate()
            .filter(|&(i, _)| i != primary)
            .map(|(_, c)| c.cursor)
            .collect();
        (all[primary].cursor, others)
    }

    /// Undo and redo bring back the carets of their step.
    pub(super) fn restore_carets(&mut self, others: Vec<Position>) {
        let clamp = |p: Position| {
            let line = p.line.min(self.last_line());
            Position {
                line,
                col: p.col.min(self.buffer.line_len(line)),
            }
        };
        let mut all: Vec<Caret> = others.into_iter().map(|p| Caret::at(clamp(p))).collect();
        if all.is_empty() {
            self.carets.clear();
            return;
        }
        all.push(self.primary());
        let primary = all.len() - 1;
        self.set_carets(all, primary);
    }

    // ── Adding carets ───────────────────────────────────────────────────

    /// Makes `caret` the primary, the old one another caret.
    fn add_caret(&mut self, caret: Caret) {
        let mut all = self.carets().to_vec();
        all.push(self.primary());
        all.push(caret);
        let primary = all.len() - 1;
        self.set_carets(all, primary);
    }

    /// Ctrl+Alt+Up / Down: a caret on the line above the top one, or below
    /// the bottom one, at the primary's column.
    pub fn add_caret_vertical(&mut self, up: bool) {
        let (all, _) = self.all_carets();
        let edge = if up { all.first() } else { all.last() };
        let Some(&edge) = edge else { return };
        let line = self.step_shown(edge.cursor.line, if up { -1 } else { 1 });
        if line == edge.cursor.line {
            return;
        }
        let vcol = self.desired_vcol;
        let col = text::col_at_vcol(self.buffer.line_chars(line), vcol);
        self.add_caret(Caret {
            vcol,
            ..Caret::at(Position { line, col })
        });
    }

    /// Alt+click: a caret there, or none if one was.
    pub fn toggle_caret_at(&mut self, row: usize, cell: usize) {
        let (mut all, primary) = self.all_carets();
        self.click(row, cell, false);
        let clicked = self.cursor;
        if let Some(i) = all.iter().position(|c| c.cursor == clicked) {
            if all.len() > 1 {
                all.remove(i);
                let primary = if i == primary {
                    all.len() - 1
                } else {
                    primary - usize::from(i < primary)
                };
                self.set_carets(all, primary);
            } else {
                self.set_carets(all, 0);
            }
            return;
        }
        let caret = self.primary();
        all.push(caret);
        let primary = all.len() - 1;
        self.set_carets(all, primary);
    }

    /// The text Ctrl+D and Ctrl+Shift+L look for: the primary's selection, or
    /// the word at it (then whole words only), which becomes the selection.
    fn search_text(&mut self) -> Option<(String, bool)> {
        if let Some(text) = self.selected_text() {
            // Not the same text selected otherwise since.
            let whole_word = self.carets_word.as_ref().is_some_and(|(word, at)| {
                *word == text && (!self.carets().is_empty() || *at == self.selection())
            });
            return Some((text, whole_word));
        }
        let range = self.word_range_at_cursor()?;
        let text = self.buffer.slice(range.clone());
        self.anchor = Some(self.position_of(range.start));
        self.cursor = self.position_of(range.end);
        self.desired_vcol = self.cursor_vcol();
        self.carets_word = Some((text.clone(), self.selection()));
        Some((text, true))
    }

    fn occurrences_of(
        &self,
        text: &str,
        whole_word: bool,
        limit: usize,
    ) -> Vec<std::ops::Range<usize>> {
        if whole_word && text.chars().all(|c| char_class(c) == 0) {
            self.buffer.whole_words(text, limit)
        } else {
            self.buffer.find_all(text, limit)
        }
    }

    /// Ctrl+D: selects the word at the cursor; again, adds the next match of
    /// the selection, wrapping. Returns whether one was added or selected.
    pub fn add_next_match(&mut self) -> bool {
        if self.selection().is_none() {
            let had = !self.carets().is_empty();
            let selected = self.search_text().is_some();
            if had {
                // Each caret's word, as VS Code does.
                self.each_move(|ed| {
                    ed.search_text();
                });
            }
            self.follow_cursor = true;
            return selected;
        }
        let Some((text, whole_word)) = self.search_text() else {
            return false;
        };
        let (all, _) = self.all_carets();
        let taken: Vec<usize> = all.iter().map(|c| self.idx(c.start())).collect();
        let from = self.idx(self.primary().end());
        let found = self.occurrences_of(&text, whole_word, usize::MAX);
        let next = found
            .iter()
            .filter(|r| !taken.contains(&r.start))
            .find(|r| r.start >= from)
            .or_else(|| found.iter().find(|r| !taken.contains(&r.start)));
        let Some(range) = next.cloned() else {
            return false;
        };
        let cursor = self.position_of(range.end);
        self.add_caret(Caret {
            anchor: Some(self.position_of(range.start)),
            vcol: text::vcol_of(self.buffer.line_chars(cursor.line), cursor.col),
            ..Caret::at(cursor)
        });
        if whole_word {
            self.carets_word = Some((text, self.selection()));
        }
        self.center_cursor = true;
        true
    }

    /// Ctrl+Shift+L: a caret at every match of the selection (or the word at
    /// the cursor). Returns the count.
    pub fn select_all_matches(&mut self) -> usize {
        let Some((text, whole_word)) = self.search_text() else {
            return 0;
        };
        let current = self.idx(self.primary().start());
        let carets: Vec<Caret> = self
            .occurrences_of(&text, whole_word, SELECT_ALL_LIMIT)
            .into_iter()
            .map(|range| {
                let cursor = self.position_of(range.end);
                Caret {
                    anchor: Some(self.position_of(range.start)),
                    vcol: text::vcol_of(self.buffer.line_chars(cursor.line), cursor.col),
                    ..Caret::at(cursor)
                }
            })
            .collect();
        if carets.is_empty() {
            return 0;
        }
        let primary = carets
            .iter()
            .position(|c| self.idx(c.start()) >= current)
            .unwrap_or(0);
        let count = carets.len();
        self.set_carets(carets, primary);
        count
    }

    // ── Clipboard ───────────────────────────────────────────────────────

    /// Ctrl+C at every caret: the selections a line each, or, with none, the
    /// carets' lines.
    pub fn copy_carets(&self) -> Clip {
        if self.carets().is_empty() {
            return self.copy();
        }
        let (all, _) = self.all_carets();
        let ending = self.buffer.line_ending().as_str();
        let selections: Vec<String> = all
            .iter()
            .filter_map(Caret::selection)
            .map(|(start, end)| self.buffer.slice(self.idx(start)..self.idx(end)))
            .collect();
        if !selections.is_empty() {
            return Clip {
                text: selections.join(ending),
                linewise: false,
            };
        }
        let mut lines: Vec<usize> = all.iter().map(|c| c.cursor.line).collect();
        lines.dedup();
        let mut text = String::new();
        for line in lines {
            text.extend(self.buffer.line_chars(line));
            text.push_str(ending);
        }
        Clip {
            text,
            linewise: true,
        }
    }

    /// Ctrl+X at every caret.
    pub fn cut_carets(&mut self) -> Clip {
        if self.carets().is_empty() {
            return self.cut();
        }
        let clip = self.copy_carets();
        if clip.linewise {
            // A line each.
            let (mut all, primary) = self.all_carets();
            let line = all[primary].cursor.line;
            all.dedup_by_key(|c| c.cursor.line);
            let primary = all.iter().position(|c| c.cursor.line == line).unwrap_or(0);
            self.set_carets(all, primary);
            self.each_edit(EditKind::Other, |ed, _| {
                ed.cut();
            });
        } else {
            self.each_edit(EditKind::Other, |ed, _| {
                ed.replace_selection(EditKind::Other, "");
            });
        }
        clip
    }

    /// Ctrl+V at every caret: a line each when the clip has a line per caret,
    /// else all of it at each.
    pub fn paste_carets(&mut self, clip: &Clip) {
        if self.carets().is_empty() {
            return self.paste(clip);
        }
        let count = self.carets().len() + 1;
        let lf = clip.text.replace("\r\n", "\n").replace('\r', "\n");
        let lines: Vec<&str> = lf.strip_suffix('\n').unwrap_or(&lf).split('\n').collect();
        if lines.len() == count {
            self.each_edit(EditKind::Other, |ed, i| {
                ed.paste(&Clip {
                    text: lines[i].into(),
                    linewise: false,
                });
            });
        } else {
            self.each_edit(EditKind::Other, |ed, _| ed.paste(clip));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn editor(text: &str) -> Editor {
        Editor::new(Buffer::from_str(text))
    }

    fn pos(line: usize, col: usize) -> Position {
        Position { line, col }
    }

    fn type_text(ed: &mut Editor, text: &str) {
        for c in text.chars() {
            ed.each_edit(EditKind::Typing, |ed, _| ed.insert_char(c));
        }
    }

    #[test]
    fn carets_above_and_below_type_together_and_undo_as_one() {
        let mut ed = editor("ab\ncd\nef\n");
        ed.go_to(0, 1);
        ed.add_caret_vertical(false);
        ed.add_caret_vertical(false);
        assert_eq!(ed.carets().len(), 2);
        assert_eq!(ed.cursor(), pos(2, 1), "the newest is the primary");
        type_text(&mut ed, "xy");
        assert_eq!(ed.buffer.text(), "axyb\ncxyd\nexyf\n");
        ed.each_edit(EditKind::Backspace, |ed, _| ed.backspace());
        assert_eq!(ed.buffer.text(), "axb\ncxd\nexf\n");

        // Typing is one step, Backspace another; each brings the carets back.
        assert!(ed.undo());
        assert_eq!(ed.buffer.text(), "axyb\ncxyd\nexyf\n");
        assert!(ed.undo());
        assert_eq!(ed.buffer.text(), "ab\ncd\nef\n");
        assert_eq!(ed.carets().len(), 2);
        assert!(ed.redo());
        assert_eq!(ed.buffer.text(), "axyb\ncxyd\nexyf\n");
        assert_eq!(ed.carets().len(), 2);
        assert_eq!(ed.cursor(), pos(2, 3));

        // Moves go at each; Esc leaves the primary.
        ed.each_move(|ed| ed.motion(false, Editor::move_home));
        let cols: Vec<usize> = ed.carets().iter().map(|c| c.cursor.col).collect();
        assert_eq!(cols, [0, 0]);
        assert!(ed.collapse_carets());
        assert!(!ed.collapse_carets());
        assert_eq!(ed.cursor(), pos(2, 0));
    }

    #[test]
    fn ctrl_d_selects_the_word_then_its_next_whole_matches_wrapping() {
        let mut ed = editor("foo bar foobar foo\nfoo\n");
        ed.go_to(0, 16);
        assert!(ed.add_next_match());
        assert_eq!(ed.selected_text().as_deref(), Some("foo"));
        assert!(ed.carets().is_empty());
        // `foobar` is not a whole word match; wraps to the start after line 2.
        assert!(ed.add_next_match());
        assert_eq!(ed.cursor(), pos(1, 3));
        assert!(ed.add_next_match());
        assert_eq!(ed.cursor(), pos(0, 3));
        assert!(!ed.add_next_match(), "every match taken");
        assert_eq!(ed.carets().len(), 2);
        type_text(&mut ed, "baz");
        assert_eq!(ed.buffer.text(), "baz bar foobar baz\nbaz\n");
        assert!(ed.undo());
        assert_eq!(ed.buffer.text(), "foo bar foobar foo\nfoo\n");
    }

    #[test]
    fn ctrl_shift_l_selects_every_match_of_the_selection() {
        let mut ed = editor("a.b a.b\na.b\n");
        ed.select_range(0..3);
        assert_eq!(ed.select_all_matches(), 3);
        assert_eq!(ed.cursor(), pos(0, 3), "the primary stays where it was");
        ed.each_edit(EditKind::Typing, |ed, _| ed.insert_char('x'));
        assert_eq!(ed.buffer.text(), "x x\nx\n");
    }

    #[test]
    fn copy_and_paste_go_a_line_per_caret() {
        let mut ed = editor("one\ntwo\n");
        ed.go_to(0, 0);
        ed.add_caret_vertical(false);
        ed.each_move(|ed| ed.motion(true, Editor::move_end));
        let clip = ed.copy_carets();
        assert_eq!(clip.text, "one\ntwo");
        assert!(!clip.linewise);
        let cut = ed.cut_carets();
        assert_eq!(cut, clip);
        assert_eq!(ed.buffer.text(), "\n\n");
        ed.paste_carets(&Clip {
            text: "1\n2\n".into(),
            linewise: false,
        });
        assert_eq!(ed.buffer.text(), "1\n2\n");
        // Not a line each: all of it at each.
        ed.paste_carets(&Clip {
            text: "ab".into(),
            linewise: false,
        });
        assert_eq!(ed.buffer.text(), "1ab\n2ab\n");
    }

    #[test]
    fn carets_that_meet_merge_and_other_edits_drop_them() {
        let mut ed = editor("abc\n");
        ed.go_to(0, 3);
        ed.add_caret(Caret::at(pos(0, 2)));
        ed.each_edit(EditKind::Backspace, |ed, _| ed.backspace());
        assert_eq!(ed.buffer.text(), "a\n");
        assert!(ed.carets().is_empty(), "both at column 1: one");
        assert_eq!(ed.cursor(), pos(0, 1));

        // Shift+Right runs one selection into the next: they join.
        let mut ed = editor("abcd\n");
        ed.go_to(0, 0);
        ed.add_caret(Caret::at(pos(0, 1)));
        ed.each_move(|ed| ed.motion(true, Editor::move_right));
        assert_eq!(ed.carets().len(), 1, "a and b only touch");
        ed.each_move(|ed| ed.motion(true, Editor::move_right));
        assert!(ed.carets().is_empty());
        assert_eq!(ed.selected_text().as_deref(), Some("abc"));

        let mut ed = editor("ab\ncd\n");
        ed.go_to(0, 1);
        ed.add_caret_vertical(false);
        ed.delete_lines();
        assert!(ed.carets().is_empty());
    }

    #[test]
    fn alt_click_adds_and_removes_carets() {
        let mut ed = editor("abc\ndef\n");
        ed.prepare_view(20, 5);
        ed.go_to(0, 0);
        ed.toggle_caret_at(1, 2);
        assert_eq!(ed.cursor(), pos(1, 2));
        let others: Vec<Position> = ed.carets().iter().map(|c| c.cursor).collect();
        assert_eq!(others, [pos(0, 0)]);
        ed.toggle_caret_at(0, 0);
        assert!(ed.carets().is_empty());
        assert_eq!(ed.cursor(), pos(1, 2));
    }
}
