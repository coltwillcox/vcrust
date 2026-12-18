//! Column (box) selection: a rectangle of the text, from one corner to the
//! other in visual columns, as a caret per line, each selecting its part.
//! Lines too short to reach the box get a caret at their end, as VS Code's.
//! Ctrl+Shift+Alt+Up / Down / PageUp / PageDown grow it from the cursor, and
//! Left / Right then widen it; Shift+Alt+drag from the cursor to the mouse,
//! a middle-button drag from where it was pressed.

use super::{Editor, Position, carets::Caret};
use crate::text;

/// The box: corners as (line, visual column), and the primary caret it made
/// and the text's revision, to tell whether the carets are still its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ColumnBox {
    anchor: (usize, usize),
    active: (usize, usize),
    made: (Position, Option<Position>, usize, u64),
}

impl Editor {
    /// The box still in place: no move, edit or caret since it was made.
    fn current_box(&self) -> Option<ColumnBox> {
        let made = (
            self.cursor,
            self.anchor,
            self.carets().len(),
            self.buffer.revision(),
        );
        self.column_box.filter(|b| b.made == made)
    }

    /// A column selection is in place.
    pub fn has_column_box(&self) -> bool {
        self.current_box().is_some()
    }

    /// `at`'s visual column.
    fn vcol_of(&self, at: Position) -> usize {
        text::vcol_of(self.buffer.line_chars(at.line), at.col)
    }

    /// The box's corner where a new one starts: the cursor, or the
    /// selection's anchor.
    fn box_start(&self) -> (usize, usize) {
        let from = self.anchor.unwrap_or(self.cursor);
        (from.line, self.vcol_of(from))
    }

    /// Ctrl+Shift+Alt+arrows / PageUp / PageDown: the box's moving corner
    /// `lines` down (up if negative), `columns` right (left), from the cursor
    /// if no box is in place. Right goes no further than the widest line in
    /// the box.
    pub fn column_select_by(&mut self, lines: isize, columns: isize) {
        self.sync_folds();
        let (anchor, active) = match self.current_box() {
            Some(b) => (b.anchor, b.active),
            None => {
                let at = (self.cursor.line, self.vcol_of(self.cursor));
                (at, at)
            }
        };
        let line = self.step_shown(active.0, lines);
        let range = anchor.0.min(line)..=anchor.0.max(line);
        let widest = range
            .map(|l| text::vcol_of(self.buffer.line_chars(l), self.buffer.line_len(l)))
            .max()
            .unwrap_or(0);
        let vcol = match columns >= 0 {
            true => (active.1 + columns as usize).min(widest.max(active.1)),
            false => active.1.saturating_sub(columns.unsigned_abs()),
        };
        self.make_box(anchor, (line, vcol));
    }

    /// A box to the view's `row`, `cell` (past a line's end too): from where
    /// it is if `start` is false, else from the cursor (Shift+Alt) or, with
    /// `here`, from that cell (a middle-button press).
    pub fn column_select_at(&mut self, row: usize, cell: usize, start: bool, here: bool) {
        self.sync_folds();
        let Some(point) = self.box_point(row, cell) else {
            return;
        };
        let anchor = match (start, self.current_box()) {
            (false, Some(b)) => b.anchor,
            _ if here => point,
            _ => self.box_start(),
        };
        self.placed_by_mouse = true;
        self.make_box(anchor, point);
    }

    /// The line and visual column at a view cell; below the text, the last
    /// row's; on a code lens's row, its line's.
    fn box_point(&self, row: usize, cell: usize) -> Option<(usize, usize)> {
        let r = self.view_rows().get(row).or(self.view_rows().last())?;
        let vcol = (r.vcol + cell + self.scroll_vcol).saturating_sub(r.x);
        Some((r.line.min(self.last_line()), vcol))
    }

    /// Carets for the box from `anchor` to `active`: one per shown line, the
    /// primary on `active`'s.
    fn make_box(&mut self, anchor: (usize, usize), active: (usize, usize)) {
        let (top, bottom) = (anchor.0.min(active.0), anchor.0.max(active.0));
        let mut carets = Vec::new();
        let mut primary = 0;
        let mut line = Some(self.shown_line(top));
        while let Some(at) = line.filter(|&l| l <= bottom) {
            let col = |vcol| text::col_at_vcol(self.buffer.line_chars(at), vcol);
            let (from, to) = (col(anchor.1), col(active.1));
            let cursor = Position { line: at, col: to };
            if at == self.shown_line(active.0) {
                primary = carets.len();
            }
            let mut caret = Caret::with_vcol(cursor, active.1);
            caret.anchor = (from != to).then_some(Position {
                line: at,
                col: from,
            });
            carets.push(caret);
            line = self.next_shown(at);
        }
        if carets.is_empty() {
            return;
        }
        self.set_carets(carets, primary);
        self.column_box = Some(ColumnBox {
            anchor,
            active,
            made: (
                self.cursor,
                self.anchor,
                self.carets().len(),
                self.buffer.revision(),
            ),
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, editor::Editor};

    fn editor(text: &str) -> Editor {
        let mut ed = Editor::new(Buffer::from_str(text));
        ed.prepare_view(40, 10);
        ed
    }

    /// Each caret's (line, selected text), top first.
    fn boxes(ed: &Editor) -> Vec<(usize, String)> {
        let mut all: Vec<_> = ed
            .carets()
            .iter()
            .map(|c| (c.cursor, c.anchor))
            .chain([(ed.cursor(), ed.anchor)])
            .collect();
        all.sort();
        all.into_iter()
            .map(|(cursor, anchor)| {
                let (a, b) = match anchor {
                    Some(a) => (a.min(cursor), a.max(cursor)),
                    None => (cursor, cursor),
                };
                let line: String = ed.buffer.line_chars(cursor.line).collect();
                let text: String = line.chars().skip(a.col).take(b.col - a.col).collect();
                (cursor.line, text)
            })
            .collect()
    }

    #[test]
    fn keys_grow_a_box_from_the_cursor() {
        let mut ed = editor("abcdef\nab\nabcdef\nabcdef\n");
        ed.go_to(0, 2);
        ed.column_select_by(1, 0);
        ed.column_select_by(1, 0);
        ed.column_select_by(0, 2);
        // A short line: a caret at its end.
        assert_eq!(
            boxes(&ed),
            [(0, "cd".into()), (1, "".into()), (2, "cd".into())]
        );
        assert_eq!(
            (ed.cursor().line, ed.cursor().col),
            (2, 4),
            "the moving corner"
        );
        assert_eq!(ed.carets()[1].cursor.col, 2, "the short line's end");
        // Back up and left past the start: the box turns.
        ed.column_select_by(-2, 0);
        ed.column_select_by(0, -3);
        assert_eq!(boxes(&ed), [(0, "b".into())]);
        // Typing goes at each.
        ed.column_select_by(1, 0);
        ed.each_edit(crate::history::EditKind::Typing, |ed, _| {
            ed.insert_char('X')
        });
        let text = ed.buffer.contents();
        assert!(text.starts_with("aXcdef\naX\n"), "{text}");
    }

    #[test]
    fn right_stops_at_the_widest_line_and_a_move_ends_the_box() {
        let mut ed = editor("abc\nabcde\n");
        ed.column_select_by(1, 0);
        ed.column_select_by(0, 9);
        assert_eq!(boxes(&ed), [(0, "abc".into()), (1, "abcde".into())]);
        // A plain move: no box; the next starts from the cursor.
        ed.move_left();
        ed.column_select_by(-1, 0);
        assert_eq!(ed.carets().len(), 1);
    }

    #[test]
    fn the_mouse_draws_a_box_past_line_ends_through_tabs() {
        let mut ed = editor("\tab\nabcdefghijk\nx\n");
        ed.go_to(1, 1);
        // Shift+Alt+click: from the cursor.
        ed.column_select_at(2, 6, true, false);
        assert_eq!(boxes(&ed), [(1, "bcdef".into()), (2, "".into())]);
        // Middle-button press at row 0, cell 5 (the tab takes four, `a` the
        // fifth), dragged on: past line 0's end, its rest.
        ed.column_select_at(0, 5, true, true);
        ed.column_select_at(1, 7, false, false);
        assert_eq!(boxes(&ed), [(0, "b".into()), (1, "fg".into())]);
    }
}
