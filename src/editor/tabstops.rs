//! A snippet being filled in, as VS Code's snippet mode: Tab goes from one
//! tab stop to the next (Shift+Tab back), each stop's placeholder selected
//! to type over; what is typed in a stop shows in its mirrors; the last
//! Tab, or leaving the stop, ends it.

use std::ops::Range;

use super::{Editor, Position};
use crate::{buffer::Edit, history::Change, snippet::Snippet};

pub(super) struct Session {
    /// In Tab's order, the end (`$0`) last: each stop's places, as char
    /// indexes of the buffer, and its choices.
    stops: Vec<(Vec<Range<usize>>, Vec<String>)>,
    current: usize,
}

impl Editor {
    /// The snippet was inserted at char `at`: the cursor goes to its first
    /// tab stop, the placeholder selected; with stops before the end, Tab
    /// goes on to the next.
    pub fn start_snippet(&mut self, at: usize, snippet: &Snippet) {
        // The insertion's own edits are done with.
        self.sync_folds();
        let stops: Vec<(Vec<Range<usize>>, Vec<String>)> = snippet
            .stops
            .iter()
            .map(|stop| {
                let ranges = stop
                    .ranges
                    .iter()
                    .map(|r| at + r.start..at + r.end)
                    .collect();
                (ranges, stop.choices.clone())
            })
            .collect();
        if stops.is_empty() {
            return;
        }
        self.snippet = Some(Session { stops, current: 0 });
        self.select_stop();
    }

    /// `snippet` as it goes in at char `at`: indented as that line, with
    /// the file's indentation and line breaks.
    pub fn fit_snippet(&self, snippet: &Snippet, at: usize) -> Snippet {
        let line = self.position_of(at).line;
        let indent: String = self
            .buffer
            .line_chars(line)
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        let newline = self.buffer.line_ending().as_str();
        snippet.fitted(&indent, &self.indent_unit(), newline)
    }

    /// The language's comment markers.
    pub fn comment_markers(&self) -> Option<crate::language::Comment> {
        self.comment
    }

    /// Replaces `range` (char indexes) with the snippet, as one step of
    /// undo, and starts filling it in.
    pub fn insert_snippet(&mut self, range: Range<usize>, snippet: &Snippet) {
        let fitted = self.fit_snippet(snippet, range.start);
        let at = range.start;
        self.replace_ranges(vec![(range, fitted.text.clone())]);
        self.start_snippet(at, &fitted);
    }

    /// The cursor on the current stop, its placeholder selected; the end
    /// ends the snippet.
    fn select_stop(&mut self) {
        let Some(session) = &self.snippet else {
            return;
        };
        let last = session.current + 1 == session.stops.len();
        let range = session.stops[session.current].0[0].clone();
        if range.is_empty() {
            let p = self.position_of(range.start);
            self.place(p);
            self.follow_cursor = true;
        } else {
            self.select_range(range);
        }
        if last {
            self.snippet = None;
        }
    }

    /// Whether a snippet is being filled in.
    pub fn in_snippet(&self) -> bool {
        self.snippet.is_some()
    }

    /// The current stop's choices, if it offers some, with where it is.
    pub fn snippet_choices(&self) -> Option<(Position, Vec<String>)> {
        let session = self.snippet.as_ref()?;
        let (ranges, choices) = &session.stops[session.current];
        (!choices.is_empty()).then(|| (self.position_of(ranges[0].start), choices.clone()))
    }

    /// Tab (or Shift+Tab): the next (or previous) stop. Returns whether a
    /// snippet was being filled in.
    pub fn next_stop(&mut self, forward: bool) -> bool {
        self.sync_folds();
        let Some(session) = &mut self.snippet else {
            return false;
        };
        session.current = if forward {
            (session.current + 1).min(session.stops.len() - 1)
        } else {
            session.current.saturating_sub(1)
        };
        self.select_stop();
        true
    }

    /// Esc: the snippet is left as it is.
    pub fn end_snippet(&mut self) {
        self.snippet = None;
    }

    /// Moves the stops with the edits made since they were last moved: a
    /// stop grows with what is typed in it (the current one also at its
    /// edges).
    pub(super) fn follow_edits(&mut self, edits: &[Edit]) {
        let Some(session) = &mut self.snippet else {
            return;
        };
        for edit in edits {
            for (i, (ranges, _)) in session.stops.iter_mut().enumerate() {
                for range in ranges {
                    *range = moved(range.clone(), edit, i == session.current);
                }
            }
        }
    }

    /// After a key: what was typed in the current stop is copied to its
    /// mirrors (as part of the same step of undo); a cursor gone from the
    /// stop ends the snippet.
    pub fn after_snippet_edit(&mut self) {
        self.sync_folds();
        let Some(session) = &self.snippet else {
            return;
        };
        let ranges = session.stops[session.current].0.clone();
        let text = self.buffer.slice(ranges[0].clone());
        let mut mirrors: Vec<Range<usize>> = ranges[1..]
            .iter()
            .filter(|r| self.buffer.slice((*r).clone()) != text)
            .cloned()
            .collect();
        if !mirrors.is_empty() {
            mirrors.sort_by_key(|r| std::cmp::Reverse(r.start));
            let mut cursor = self.cursor_idx();
            let mut anchor = self.anchor.map(|a| self.idx(a));
            let inserted = text.chars().count();
            let mut changes = Vec::new();
            for range in mirrors {
                let removed = self.buffer.slice(range.clone());
                self.buffer.remove(range.clone());
                self.buffer.insert(range.start, &text);
                for at in std::iter::once(&mut cursor).chain(anchor.as_mut()) {
                    if *at >= range.end {
                        *at = *at - range.len() + inserted;
                    }
                }
                changes.push(Change {
                    at: range.start,
                    removed,
                    inserted: text.clone(),
                });
            }
            self.cursor = self.position_of(cursor);
            self.anchor = anchor.map(|a| self.position_of(a));
            self.history.extend_last(changes, self.cursor);
            self.sync_folds();
        }
        let Some(session) = &self.snippet else {
            return;
        };
        let stop = session.stops[session.current].0[0].clone();
        let inside = |p: Position| (stop.start..=stop.end).contains(&self.idx(p));
        if !inside(self.cursor) || self.anchor.is_some_and(|a| !inside(a)) {
            self.snippet = None;
        }
    }
}

/// `range` after `edit`. A removal pulls what follows back; an insertion
/// inside the range grows it, and so does one at its edges when it is the
/// current stop's (`grows`); after it, it moves along.
fn moved(range: Range<usize>, edit: &Edit, grows: bool) -> Range<usize> {
    let Range { mut start, mut end } = range;
    if edit.removed > 0 {
        let gone = edit.at..edit.at + edit.removed;
        let pull = |p: usize| {
            if p <= gone.start {
                p
            } else if p >= gone.end {
                p - edit.removed
            } else {
                gone.start
            }
        };
        (start, end) = (pull(start), pull(end));
    }
    if edit.added > 0 {
        let at = edit.at;
        let (s, e) = (start, end);
        if grows {
            start = if s > at { s + edit.added } else { s };
            end = if e >= at { e + edit.added } else { e };
        } else {
            start = if s >= at { s + edit.added } else { s };
            end = if e > at || s >= at { e + edit.added } else { e };
        }
    }
    start..end
}

#[cfg(test)]
mod tests {
    use crate::{buffer::Buffer, editor::Editor, snippet};

    fn insert(ed: &mut Editor, source: &str) {
        let parsed = snippet::parse(source);
        let at = ed.cursor_index();
        ed.replace_ranges(vec![(at..at, parsed.text.clone())]);
        ed.start_snippet(at, &parsed);
    }

    #[test]
    fn tab_goes_from_stop_to_stop_and_mirrors_follow() {
        let mut ed = Editor::new(Buffer::from_str("x\n"));
        ed.prepare_view(40, 10);
        insert(&mut ed, "for ${1:i} in ${2:list} { $1 }$0");
        assert_eq!(ed.buffer.text(), "for i in list { i }x\n");
        assert_eq!(ed.selected_text().as_deref(), Some("i"));
        for c in "item".chars() {
            ed.insert_char(c);
            ed.after_snippet_edit();
        }
        assert_eq!(ed.buffer.text(), "for item in list { item }x\n");
        assert!(ed.next_stop(true));
        assert_eq!(ed.selected_text().as_deref(), Some("list"));
        assert!(ed.next_stop(false));
        assert_eq!(ed.selected_text().as_deref(), Some("item"));
        assert!(ed.next_stop(true));
        assert!(ed.next_stop(true));
        // The end: the cursor there, the snippet done.
        assert_eq!(ed.cursor().col, 25);
        assert!(!ed.in_snippet());
        // One undo takes the typing and its mirror.
        ed.undo();
        assert_eq!(ed.buffer.text(), "for i in list { i }x\n");
    }

    #[test]
    fn leaving_the_stop_ends_the_snippet() {
        let mut ed = Editor::new(Buffer::from_str("\n"));
        ed.prepare_view(40, 10);
        insert(&mut ed, "f(${1:a}, ${2:b})");
        assert!(ed.in_snippet());
        ed.move_doc_end();
        ed.after_snippet_edit();
        assert!(!ed.in_snippet());
        assert!(!ed.next_stop(true));
    }
}
