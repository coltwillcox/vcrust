//! Merge conflicts, as VS Code's merge-conflict extension finds them: a
//! `<<<<<<<` line, the current change, an optional `|||||||` line with
//! the common base (diff3), a `=======` line, the incoming change, and a
//! `>>>>>>>` line. Each can be resolved by keeping either side or both.

use std::ops::Range;

use super::Editor;

/// A conflict's marker lines; between them, its sides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Conflict {
    /// The `<<<<<<<` line.
    pub start: usize,
    /// The `|||||||` line, when git wrote the base (`merge.conflictStyle
    /// diff3`).
    pub base: Option<usize>,
    /// The `=======` line.
    pub separator: usize,
    /// The `>>>>>>>` line.
    pub end: usize,
}

impl Conflict {
    /// The lines of the current change (ours: `HEAD`).
    pub fn current(&self) -> Range<usize> {
        self.start + 1..self.base.unwrap_or(self.separator)
    }

    /// The lines of the common base, if written.
    pub fn base_lines(&self) -> Range<usize> {
        self.base.map_or(0..0, |base| base + 1..self.separator)
    }

    /// The lines of the incoming change (theirs).
    pub fn incoming(&self) -> Range<usize> {
        self.separator + 1..self.end
    }

    /// Whether `line` is one of its lines, markers included.
    pub fn contains(&self, line: usize) -> bool {
        (self.start..=self.end).contains(&line)
    }
}

/// Which side a conflict keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    Current,
    Incoming,
    Both,
}

/// What a conflict's action over it does, as VS Code's CodeLens offers
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAction {
    Accept(Resolution),
    Compare,
}

/// Whether `line` is a marker: seven of `c`, then the end or a space (for
/// `=======`, nothing after it).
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

/// The conflicts of `lines`, in order; an unfinished one is none.
pub fn find(lines: impl Iterator<Item = String>) -> Vec<Conflict> {
    let mut found = Vec::new();
    let mut open: Option<(usize, Option<usize>, Option<usize>)> = None;
    for (i, line) in lines.enumerate() {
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
    /// The document's conflicts (none in a large file).
    pub fn conflicts(&self) -> Vec<Conflict> {
        if self.buffer.is_large() {
            return Vec::new();
        }
        // A marker is told by its first chars: seven, then a space or the
        // line's end (`\r\n` included).
        let lines =
            (0..self.buffer.len_lines()).map(|l| self.buffer.line_chars(l).take(9).collect());
        find(lines)
    }

    /// The conflict `line` is in.
    pub fn conflict_at(&self, line: usize) -> Option<Conflict> {
        self.conflicts().into_iter().find(|c| c.contains(line))
    }

    /// The text of lines `lines`, line breaks and all.
    fn lines_text(&self, lines: Range<usize>) -> String {
        if lines.is_empty() {
            return String::new();
        }
        let from = self.buffer.char_idx(lines.start, 0);
        let to = self.line_start_or_end(lines.end);
        self.buffer.slice(from..to)
    }

    /// Where `line` starts; past the last line, the end of the text.
    fn line_start_or_end(&self, line: usize) -> usize {
        if line >= self.buffer.len_lines() {
            self.buffer.len_chars()
        } else {
            self.buffer.char_idx(line, 0)
        }
    }

    /// What `conflict` becomes under `resolution`.
    fn resolved(&self, conflict: &Conflict, resolution: Resolution) -> String {
        match resolution {
            Resolution::Current => self.lines_text(conflict.current()),
            Resolution::Incoming => self.lines_text(conflict.incoming()),
            Resolution::Both => {
                self.lines_text(conflict.current()) + &self.lines_text(conflict.incoming())
            }
        }
    }

    /// The edit resolving `conflict`: its lines, markers and all, as the
    /// side kept.
    fn resolution_edit(
        &self,
        conflict: &Conflict,
        resolution: Resolution,
    ) -> (Range<usize>, String) {
        let from = self.buffer.char_idx(conflict.start, 0);
        let to = self.line_start_or_end(conflict.end + 1);
        (from..to, self.resolved(conflict, resolution))
    }

    /// Resolves the conflict `at_line` is in, as one undo step. Whether
    /// there was one.
    pub fn resolve_conflict(&mut self, at_line: usize, resolution: Resolution) -> bool {
        let Some(conflict) = self.conflict_at(at_line) else {
            return false;
        };
        let edit = self.resolution_edit(&conflict, resolution);
        self.replace_ranges(vec![edit]);
        true
    }

    /// Resolves every conflict alike, as one undo step. How many there
    /// were.
    pub fn resolve_all_conflicts(&mut self, resolution: Resolution) -> usize {
        let conflicts = self.conflicts();
        let edits: Vec<_> = conflicts
            .iter()
            .map(|c| self.resolution_edit(c, resolution))
            .collect();
        self.replace_ranges(edits);
        conflicts.len()
    }

    /// The whole text with every conflict resolved alike: the sides of
    /// Compare Changes.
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

        // Not markers: too few, more after `=======`, unfinished.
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

        // At the end of the file, without a last line break.
        let mut ed = editor("<<<<<<< a\nx\n=======\ny\n>>>>>>> b");
        ed.resolve_conflict(0, Resolution::Both);
        assert_eq!(ed.buffer.contents(), "x\ny\n");
    }
}
