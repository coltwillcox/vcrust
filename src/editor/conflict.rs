//! Merge conflicts: `<<<<<<<`, current, optional `|||||||` base (diff3),
//! `=======`, incoming, `>>>>>>>`. Resolved by keeping either side or both.

use std::ops::Range;

use super::Editor;

/// Marker line numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The `<<<<<<<` line.
    pub start: usize,
    /// Present with `merge.conflictStyle diff3`.
    pub base: Option<usize>,
    /// The `=======` line.
    pub separator: usize,
    /// The `>>>>>>>` line.
    pub end: usize,
}

impl Conflict {
    /// Current change lines (`HEAD`).
    pub fn current(&self) -> Range<usize> {
        self.start + 1..self.base.unwrap_or(self.separator)
    }

    /// Base lines, if written.
    pub fn base_lines(&self) -> Range<usize> {
        self.base.map_or(0..0, |base| base + 1..self.separator)
    }

    /// Incoming change lines.
    pub fn incoming(&self) -> Range<usize> {
        self.separator + 1..self.end
    }

    /// Whether `line` is in it, markers included.
    pub fn contains(&self, line: usize) -> bool {
        (self.start..=self.end).contains(&line)
    }
}

/// Side to keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Current,
    Incoming,
    Both,
}

/// A conflict's CodeLens actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAction {
    Accept(Resolution),
    Compare,
}

/// Seven `c`s, then the end or a space (`=======` must end there).
fn is_marker(line: &str, c: char) -> bool {
    let line = line.trim_end_matches(['\n', '\r']);
    let Some(rest) = line.strip_prefix(&c.to_string().repeat(7)) else {
        return false;
    };
    if c == '=' {
        rest.is_empty()
    } else {
        rest.is_empty() || rest.starts_with(' ')
    }
}

/// The chars marker lines start with.
const MARKER_FIRSTS: [char; 4] = ['<', '|', '=', '>'];

/// Conflicts in numbered `lines`; unterminated ones are dropped. Other lines
/// change nothing, so only those starting with a marker char need be given.
pub fn find(lines: impl Iterator<Item = (usize, String)>) -> Vec<Conflict> {
    let mut found = Vec::new();
    let mut open: Option<(usize, Option<usize>, Option<usize>)> = None;
    for (i, line) in lines {
        if is_marker(&line, '<') {
            open = Some((i, None, None));
        } else if let Some((start, base, separator)) = &mut open {
            if separator.is_none() && base.is_none() && is_marker(&line, '|') {
                *base = Some(i);
            } else if separator.is_none() && is_marker(&line, '=') {
                *separator = Some(i);
            } else if let Some(separator) = *separator
                && is_marker(&line, '>')
            {
                found.push(Conflict {
                    start: *start,
                    base: *base,
                    separator,
                    end: i,
                });
                open = None;
            }
        }
    }
    found
}

impl Editor {
    /// The document's conflicts (none for large files). Found once per
    /// revision: each frame asks, for the editor and the status bar.
    pub fn conflicts(&self) -> Vec<Conflict> {
        if self.buffer.is_large() {
            return Vec::new();
        }
        let revision = self.buffer.revision();
        let mut cache = self.conflicts_cache.borrow_mut();
        match &*cache {
            Some((at, conflicts)) if *at == revision => conflicts.clone(),
            _ => {
                // None without an opening marker, as in almost every file;
                // else check markers by their first chars.
                let conflicts = match self.buffer.contains("<<<<<<<") {
                    true => find(self.buffer.lines_starting_with(&MARKER_FIRSTS, 9)),
                    false => Vec::new(),
                };
                *cache = Some((revision, conflicts.clone()));
                conflicts
            }
        }
    }

    /// The conflict containing `line`.
    pub fn conflict_at(&self, line: usize) -> Option<Conflict> {
        self.conflicts().into_iter().find(|c| c.contains(line))
    }

    /// Text of `lines`, with line breaks.
    fn lines_text(&self, lines: Range<usize>) -> String {
        if lines.is_empty() {
            return String::new();
        }
        let from = self.buffer.char_idx(lines.start, 0);
        let to = self.line_start_or_end(lines.end);
        self.buffer.slice(from..to)
    }

    /// Start of `line`; past the last line, the end.
    fn line_start_or_end(&self, line: usize) -> usize {
        if line >= self.buffer.len_lines() {
            self.buffer.len_chars()
        } else {
            self.buffer.char_idx(line, 0)
        }
    }

    /// `conflict`'s text under `resolution`.
    fn resolved(&self, conflict: &Conflict, resolution: Resolution) -> String {
        match resolution {
            Resolution::Current => self.lines_text(conflict.current()),
            Resolution::Incoming => self.lines_text(conflict.incoming()),
            Resolution::Both => {
                self.lines_text(conflict.current()) + &self.lines_text(conflict.incoming())
            }
        }
    }

    /// Edit replacing `conflict`, markers included, with the kept side.
    fn resolution_edit(
        &self,
        conflict: &Conflict,
        resolution: Resolution,
    ) -> (Range<usize>, String) {
        let from = self.buffer.char_idx(conflict.start, 0);
        let to = self.line_start_or_end(conflict.end + 1);
        (from..to, self.resolved(conflict, resolution))
    }

    /// Resolves the conflict at `at_line` as one undo step. Returns whether
    /// there was one.
    pub fn resolve_conflict(&mut self, at_line: usize, resolution: Resolution) -> bool {
        let Some(conflict) = self.conflict_at(at_line) else {
            return false;
        };
        let edit = self.resolution_edit(&conflict, resolution);
        self.replace_ranges(vec![edit]);
        true
    }

    /// Resolves all conflicts as one undo step. Returns how many.
    pub fn resolve_all_conflicts(&mut self, resolution: Resolution) -> usize {
        let conflicts = self.conflicts();
        let edits: Vec<_> = conflicts
            .iter()
            .map(|c| self.resolution_edit(c, resolution))
            .collect();
        self.replace_ranges(edits);
        conflicts.len()
    }

    /// Text with all conflicts resolved alike, for Compare Changes.
    pub fn text_resolved(&self, resolution: Resolution) -> String {
        let mut text = String::new();
        let mut line = 0;
        for conflict in self.conflicts() {
            text += &self.lines_text(line..conflict.start);
            text += &self.resolved(&conflict, resolution);
            line = conflict.end + 1;
        }
        text + &self.lines_text(line..self.buffer.len_lines())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;

    const TEXT: &str = "a\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\nb\n";

    fn editor(text: &str) -> Editor {
        Editor::new(Buffer::from_str(text))
    }

    #[test]
    fn conflicts_follow_edits_and_crlf() {
        let mut ed = editor(TEXT);
        assert_eq!(ed.conflicts().len(), 1);
        assert_eq!(ed.conflicts().len(), 1, "the same from the cache");
        // Breaking the `=======` marker ends the conflict.
        let at = ed.buffer.char_idx(3, 0);
        ed.buffer.insert(at, "x");
        assert!(ed.conflicts().is_empty());
        ed.buffer.remove(at..at + 1);
        assert_eq!(ed.conflicts()[0].separator, 3);

        let crlf = TEXT.replace('\n', "\r\n");
        assert_eq!(editor(&crlf).conflicts(), editor(TEXT).conflicts());
    }

    #[test]
    fn conflicts_are_found_with_or_without_a_base() {
        let conflicts = editor(TEXT).conflicts();
        assert_eq!(
            conflicts,
            [Conflict {
                start: 1,
                base: None,
                separator: 3,
                end: 5
            }]
        );
        assert_eq!(conflicts[0].current(), 2..3);
        assert_eq!(conflicts[0].incoming(), 4..5);

        let diff3 = "<<<<<<< ours\nx\n||||||| base\nw\n=======\ny\n>>>>>>> theirs\n";
        let conflict = editor(diff3).conflicts()[0];
        assert_eq!(conflict.base, Some(2));
        assert_eq!(conflict.current(), 1..2);
        assert_eq!(conflict.base_lines(), 3..4);
        assert_eq!(conflict.incoming(), 5..6);

        // Not markers: too short, text after `=======`, unterminated.
        assert!(
            editor("<<<<<< a\n=======\n>>>>>>> b\n")
                .conflicts()
                .is_empty()
        );
        assert!(
            editor("<<<<<<< a\n======= x\n>>>>>>> b\n")
                .conflicts()
                .is_empty()
        );
        assert!(editor("<<<<<<< a\nx\n=======\n").conflicts().is_empty());
    }

    #[test]
    fn a_conflict_resolves_to_a_side_or_both_in_one_undo_step() {
        for (resolution, expected) in [
            (Resolution::Current, "a\nours\nb\n"),
            (Resolution::Incoming, "a\ntheirs\nb\n"),
            (Resolution::Both, "a\nours\ntheirs\nb\n"),
        ] {
            let mut ed = editor(TEXT);
            assert!(!ed.resolve_conflict(0, resolution), "not in one");
            assert!(ed.resolve_conflict(3, resolution));
            assert_eq!(ed.buffer.contents(), expected);
            ed.undo();
            assert_eq!(ed.buffer.contents(), TEXT);
        }
        let mut ed = editor("a\n");
        assert!(!ed.resolve_conflict(0, Resolution::Current));
    }

    #[test]
    fn all_conflicts_resolve_and_compare_whole() {
        let text = format!("{TEXT}{TEXT}");
        let mut ed = editor(&text);
        assert_eq!(
            ed.text_resolved(Resolution::Current),
            "a\nours\nb\na\nours\nb\n"
        );
        assert_eq!(
            ed.text_resolved(Resolution::Incoming),
            "a\ntheirs\nb\na\ntheirs\nb\n"
        );
        assert_eq!(ed.resolve_all_conflicts(Resolution::Incoming), 2);
        assert_eq!(ed.buffer.contents(), "a\ntheirs\nb\na\ntheirs\nb\n");

        // At end of file without a trailing newline.
        let mut ed = editor("<<<<<<< a\nx\n=======\ny\n>>>>>>> b");
        ed.resolve_conflict(0, Resolution::Both);
        assert_eq!(ed.buffer.contents(), "x\ny\n");
    }
}
