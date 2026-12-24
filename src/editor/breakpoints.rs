//! Breakpoints: lines to stop on (F9 or a click left of the line numbers),
//! a red dot in the gutter, the minimap and the scrollbar. Each may have a
//! condition, a hit count or a log message (a logpoint), and may be turned
//! off. They follow edits as bookmarks do; the app keeps them per file and in
//! the session.

use serde::{Deserialize, Serialize};

use super::{Editor, bookmarks::moved_span};
use crate::buffer::Edit;

/// A breakpoint on a line.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Breakpoint {
    pub line: usize,
    /// Stops only when this expression is true.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub condition: String,
    /// Stops only at this hit (`5`, `>= 5`, `% 2`), as the adapter reads it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub hit_condition: String,
    /// Logs this (`{expressions}` filled in) rather than stopping.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub log_message: String,
    /// Off: kept, not set in the program.
    #[serde(skip_serializing_if = "is_true", default = "yes")]
    pub enabled: bool,
}

fn yes() -> bool {
    true
}

fn is_true(on: &bool) -> bool {
    *on
}

impl Breakpoint {
    pub fn at(line: usize) -> Self {
        Self {
            line,
            enabled: true,
            ..Self::default()
        }
    }

    pub fn is_logpoint(&self) -> bool {
        !self.log_message.is_empty()
    }

    /// Stops only sometimes: a condition or a hit count.
    pub fn is_conditional(&self) -> bool {
        !self.condition.is_empty() || !self.hit_condition.is_empty()
    }
}

/// Which of a breakpoint's texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakpointField {
    Condition,
    HitCount,
    LogMessage,
}

impl Editor {
    /// The breakpoints, by line.
    pub fn breakpoints(&self) -> &[Breakpoint] {
        &self.breakpoints
    }

    /// The breakpoint on `line`.
    pub fn breakpoint_at(&self, line: usize) -> Option<&Breakpoint> {
        self.breakpoints
            .binary_search_by_key(&line, |b| b.line)
            .ok()
            .map(|i| &self.breakpoints[i])
    }

    /// Whether the app has given it the file's saved breakpoints yet.
    pub fn breakpoints_restored(&self) -> bool {
        self.breakpoints_restored
    }

    /// Sets the breakpoints (a restored file's), within the text.
    pub fn set_breakpoints(&mut self, breakpoints: Vec<Breakpoint>) {
        // Edits not yet followed would move them again.
        self.sync_folds();
        self.breakpoints_restored = true;
        self.place_breakpoints(breakpoints);
    }

    /// `breakpoints` within the text, by line, one a line (the first), and
    /// their spans.
    pub(super) fn place_breakpoints(&mut self, mut breakpoints: Vec<Breakpoint>) {
        let last = self.last_line();
        breakpoints.retain(|b| b.line <= last);
        breakpoints.sort_by_key(|b| b.line);
        breakpoints.dedup_by_key(|b| b.line);
        self.breakpoint_spans = breakpoints
            .iter()
            .map(|b| {
                let start = self.buffer.char_idx(b.line, 0);
                (start, start + self.buffer.line_len(b.line))
            })
            .collect();
        self.breakpoints = breakpoints;
    }

    /// F9: a breakpoint on each caret's line; if all have one, they go.
    pub fn toggle_breakpoint(&mut self) {
        let lines = self.caret_lines();
        self.sync_folds();
        let mut all = self.breakpoints.clone();
        if lines.iter().all(|&line| self.breakpoint_at(line).is_some()) {
            all.retain(|b| !lines.contains(&b.line));
        } else {
            all.extend(
                lines
                    .iter()
                    .filter(|&&line| self.breakpoint_at(line).is_none())
                    .map(|&line| Breakpoint::at(line)),
            );
        }
        self.place_breakpoints(all);
    }

    /// A click left of `line`'s number: its breakpoint, or none.
    pub fn toggle_breakpoint_at(&mut self, line: usize) {
        self.sync_folds();
        let mut all = self.breakpoints.clone();
        match all.iter().position(|b| b.line == line) {
            Some(at) => {
                all.remove(at);
            }
            None => all.push(Breakpoint::at(line)),
        }
        self.place_breakpoints(all);
    }

    /// Sets `field` of `line`'s breakpoint, made if there is none. An empty
    /// text clears it.
    pub fn set_breakpoint_field(&mut self, line: usize, field: BreakpointField, text: &str) {
        self.sync_folds();
        let mut all = self.breakpoints.clone();
        let at = match all.iter().position(|b| b.line == line) {
            Some(at) => at,
            None => {
                all.push(Breakpoint::at(line));
                all.len() - 1
            }
        };
        let text = text.trim().to_string();
        match field {
            BreakpointField::Condition => all[at].condition = text,
            BreakpointField::HitCount => all[at].hit_condition = text,
            BreakpointField::LogMessage => all[at].log_message = text,
        }
        self.place_breakpoints(all);
    }

    /// Turns each caret's line's breakpoint off, or on if all are off.
    pub fn toggle_breakpoints_enabled(&mut self) -> bool {
        let lines = self.caret_lines();
        let on = !self
            .breakpoints
            .iter()
            .filter(|b| lines.contains(&b.line))
            .any(|b| b.enabled);
        let mut changed = false;
        for b in self
            .breakpoints
            .iter_mut()
            .filter(|b| lines.contains(&b.line))
        {
            b.enabled = on;
            changed = true;
        }
        changed
    }

    /// Turns every breakpoint on or off.
    pub fn enable_all_breakpoints(&mut self, on: bool) {
        for b in &mut self.breakpoints {
            b.enabled = on;
        }
    }

    /// The carets' lines, in order, each once.
    fn caret_lines(&self) -> Vec<usize> {
        let mut lines: Vec<usize> = self
            .carets()
            .iter()
            .map(|caret| caret.cursor.line)
            .chain([self.cursor.line])
            .collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// Moves breakpoints with the edits, as bookmarks move: a line that
    /// went takes its breakpoint; one joined to the line above moves onto it
    /// (where one there already stays). `None` (the buffer was replaced):
    /// kept where they are, within the text.
    pub(super) fn follow_breakpoint_edits(&mut self, edits: Option<&[Edit]>) {
        if self.breakpoints.is_empty() {
            return;
        }
        let Some(edits) = edits else {
            let all = std::mem::take(&mut self.breakpoints);
            return self.place_breakpoints(all);
        };
        let mut spans: Vec<Option<(usize, usize)>> = std::mem::take(&mut self.breakpoint_spans)
            .into_iter()
            .map(Some)
            .collect();
        // The text's end, before each edit: a line ending there has no break.
        let mut len = self.buffer.len_chars();
        for edit in edits.iter().rev() {
            len = len + edit.removed - edit.added;
        }
        for edit in edits {
            for slot in &mut spans {
                if let Some(span) = slot
                    && moved_span(span, edit, len)
                {
                    *slot = None;
                }
            }
            len = len - edit.removed + edit.added;
        }
        let end = self.buffer.len_chars();
        let all = std::mem::take(&mut self.breakpoints)
            .into_iter()
            .zip(spans)
            .filter_map(|(mut b, span)| {
                b.line = self.buffer.line_col(span?.0.min(end)).0;
                Some(b)
            })
            .collect();
        self.place_breakpoints(all);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    fn editor() -> Editor {
        let mut ed = Editor::new(Buffer::from_str("a\nb\nc\nd\n"));
        ed.prepare_view(20, 10);
        ed
    }

    fn lines(ed: &Editor) -> Vec<usize> {
        ed.breakpoints().iter().map(|b| b.line).collect()
    }

    #[test]
    fn f9_sets_and_clears_each_carets_line() {
        let mut ed = editor();
        ed.go_to(2, 0);
        ed.toggle_breakpoint();
        assert_eq!(lines(&ed), [2]);
        ed.go_to(1, 0);
        ed.add_caret_vertical(false);
        ed.toggle_breakpoint();
        assert_eq!(lines(&ed), [1, 2], "the missing one added");
        ed.toggle_breakpoint();
        assert!(lines(&ed).is_empty(), "both had one: both go");
        ed.toggle_breakpoint_at(3);
        ed.toggle_breakpoint_at(0);
        assert_eq!(lines(&ed), [0, 3]);
        ed.toggle_breakpoint_at(3);
        assert_eq!(lines(&ed), [0]);
    }

    #[test]
    fn fields_and_enablement_stay_with_the_breakpoint() {
        let mut ed = editor();
        ed.set_breakpoint_field(1, BreakpointField::Condition, " x > 2 ");
        ed.set_breakpoint_field(1, BreakpointField::HitCount, "3");
        ed.set_breakpoint_field(3, BreakpointField::LogMessage, "x is {x}");
        let b = ed.breakpoint_at(1).unwrap();
        assert_eq!(
            (b.condition.as_str(), b.hit_condition.as_str()),
            ("x > 2", "3")
        );
        assert!(b.is_conditional() && !b.is_logpoint());
        assert!(ed.breakpoint_at(3).unwrap().is_logpoint());
        ed.set_breakpoint_field(1, BreakpointField::Condition, "");
        assert!(
            ed.breakpoint_at(1).unwrap().is_conditional(),
            "the hit count"
        );

        // Off and on at the cursor; all at once.
        ed.go_to(3, 0);
        assert!(ed.toggle_breakpoints_enabled());
        assert!(!ed.breakpoint_at(3).unwrap().enabled);
        ed.toggle_breakpoints_enabled();
        assert!(ed.breakpoint_at(3).unwrap().enabled);
        ed.go_to(2, 0);
        assert!(!ed.toggle_breakpoints_enabled(), "none there");
        ed.enable_all_breakpoints(false);
        assert!(ed.breakpoints().iter().all(|b| !b.enabled));

        // Lines added above move it, fields and all.
        ed.go_to(0, 0);
        ed.insert_newline();
        ed.prepare_view(20, 10);
        assert_eq!(lines(&ed), [2, 4]);
        let b = ed.breakpoint_at(2).unwrap();
        assert_eq!(b.hit_condition, "3");
        assert!(!b.enabled);
    }

    #[test]
    fn breakpoints_follow_lines_deleted_and_joined() {
        let view = |ed: &mut Editor| ed.prepare_view(20, 10);
        let mut ed = editor();
        ed.set_breakpoints(vec![Breakpoint::at(1), Breakpoint::at(2)]);
        // Its line deleted: gone; the one below moves up.
        ed.go_to(1, 0);
        ed.delete_lines();
        view(&mut ed);
        assert_eq!(lines(&ed), [1]);
        // A line joined to one with a breakpoint: one stays, the first.
        let mut ed = editor();
        let mut logged = Breakpoint::at(2);
        logged.log_message = "here".into();
        ed.set_breakpoints(vec![Breakpoint::at(1), logged]);
        ed.go_to(1, 1);
        ed.delete();
        view(&mut ed);
        assert_eq!(lines(&ed), [1]);
        assert!(!ed.breakpoint_at(1).unwrap().is_logpoint());
        // Past the end after a reload: dropped.
        ed.set_breakpoints(vec![Breakpoint::at(1), Breakpoint::at(99)]);
        assert_eq!(lines(&ed), [1]);
    }

    #[test]
    fn the_session_form_leaves_defaults_out() {
        let mut b = Breakpoint::at(4);
        assert_eq!(serde_json::to_string(&b).unwrap(), r#"{"line":4}"#);
        b.enabled = false;
        let back: Breakpoint = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back, b);
        let old: Breakpoint = serde_json::from_str(r#"{"line":2}"#).unwrap();
        assert!(old.enabled, "on unless saved off");
    }
}
