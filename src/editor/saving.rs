//! Saving, reloading and line endings.

use std::path::PathBuf;

use super::{Editor, comment_for, highlighter_for};
use crate::{
    buffer::{Encoding, LineEnding},
    history::Change,
};

impl Editor {
    /// Converts line endings as one undo step.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        let previous = self.buffer.line_ending();
        if previous == ending {
            return;
        }
        // Edits not yet followed are by char of the text before.
        self.sync_folds();
        let removed = self.buffer.contents();
        self.buffer.set_line_ending(ending);
        self.lines_rebroken();
        let inserted = self.buffer.contents();
        let change = Change {
            at: 0,
            removed,
            inserted,
        };
        self.history
            .record_line_endings(change, (previous, ending), self.cursor);
    }

    /// The lines were broken differently: what follows edits by char is
    /// placed again by line, and snippet stops end.
    pub(super) fn lines_rebroken(&mut self) {
        self.snippet = None;
        let bookmarks = std::mem::take(&mut self.bookmarks);
        self.place_bookmarks(bookmarks);
        let breakpoints = std::mem::take(&mut self.breakpoints);
        self.place_breakpoints(breakpoints);
    }

    /// Saves; undo can return here unmodified. Trims whitespace and adds a
    /// final newline first (per settings) as one undo step.
    pub fn save(&mut self) -> std::io::Result<()> {
        self.tidy_for_save();
        self.buffer.save()?;
        self.history.mark_saved();
        Ok(())
    }

    /// Save with Encoding: saves in `encoding`; on failure keeps the previous
    /// one, and the file unmodified if it was.
    pub fn save_with(&mut self, encoding: Encoding) -> std::io::Result<()> {
        let (previous, edited) = (self.buffer.encoding(), self.buffer.is_edited());
        self.buffer.set_encoding(encoding);
        let saved = self.save();
        if saved.is_err() {
            self.buffer.set_encoding(previous);
            self.buffer.set_dirty(edited || !self.history.is_saved());
        }
        saved
    }

    fn tidy_for_save(&mut self) {
        let settings = self.settings();
        let mut edits = Vec::new();
        if settings.trim_trailing_whitespace {
            for line in 0..self.buffer.len_lines() {
                let chars: Vec<char> = self.buffer.line_chars(line).collect();
                let kept = chars
                    .iter()
                    .rposition(|c| !c.is_whitespace())
                    .map_or(0, |i| i + 1);
                if kept < chars.len() {
                    edits.push((line, kept, chars.len() - kept, String::new()));
                }
            }
        }
        let last = self.last_line();
        // The lines after `kept` go: the text then ends with a line break.
        let mut ends_broken = false;
        if settings.trim_final_newlines {
            // Blank lines after the last with text go, the line break before
            // them kept; with trimming, lines of only whitespace are blank.
            let blank = |line: usize| {
                let mut chars = self.buffer.line_chars(line);
                if settings.trim_trailing_whitespace {
                    chars.all(char::is_whitespace)
                } else {
                    chars.next().is_none()
                }
            };
            let kept = (0..=last).rev().find(|&line| !blank(line)).unwrap_or(0);
            if kept + 1 < last {
                edits.retain(|(line, ..)| *line <= kept);
                let from = self.buffer.char_idx(kept + 1, 0);
                let remove = self.buffer.len_chars() - from;
                edits.push((kept + 1, 0, remove, String::new()));
                ends_broken = true;
            }
        }
        if settings.insert_final_newline && !ends_broken {
            let trimmed = edits
                .iter()
                .find(|(line, ..)| *line == last)
                .map_or(0, |(.., n, _)| *n);
            if self.buffer.line_len(last) > trimmed {
                let ending = self.buffer.line_ending().as_str().to_string();
                edits.push((last, self.buffer.line_len(last), 0, ending));
            }
        }
        if !edits.is_empty() {
            self.history.seal();
            self.edit_lines(edits);
            self.history.seal();
        }
    }

    /// Reloads from disk as one undo step, replacing only what differs so
    /// cursor, view and highlighting stay.
    pub fn reload(&mut self) -> std::io::Result<()> {
        self.reload_as(None)
    }

    /// Rereads in `encoding` as one undo step.
    pub fn reopen_with(&mut self, encoding: Encoding) -> std::io::Result<()> {
        self.reload_as(Some(encoding))
    }

    fn reload_as(&mut self, encoding: Option<Encoding>) -> std::io::Result<()> {
        let Some((fresh, disk)) = self.buffer.read_disk(encoding)? else {
            return Ok(());
        };
        let old: Vec<char> = self.buffer.contents().chars().collect();
        let new: Vec<char> = fresh.contents().chars().collect();
        let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let removed: String = old[prefix..old.len() - suffix].iter().collect();
        let inserted: String = new[prefix..new.len() - suffix].iter().collect();
        let before = self.cursor;
        let changed = !removed.is_empty() || !inserted.is_empty();
        if changed {
            self.buffer.remove(prefix..old.len() - suffix);
            self.buffer.insert(prefix, &inserted);
        }
        self.buffer.take_format(&fresh);
        self.buffer.acknowledge_disk(Some(disk));
        // Grown past the limit (a log written to), or back under it: read-only
        // and plain, or editable and highlighted, as opened so.
        if self.buffer.recheck_large() {
            let first_line: String = self.buffer.line_chars(0).collect();
            self.highlighter = highlighter_for(&self.buffer, &first_line);
            self.markers_revision = None;
        }
        self.anchor = None;
        self.cursor.line = self.cursor.line.min(self.last_line());
        self.cursor.col = self.cursor.col.min(self.current_line_len());
        if changed {
            let change = Change {
                at: prefix,
                removed,
                inserted,
            };
            self.history.record_step(vec![change], before, self.cursor);
        }
        self.history.mark_saved();
        self.buffer.set_dirty(false);
        Ok(())
    }

    /// The file was renamed or moved: follow it and re-detect the language.
    pub fn moved_to(&mut self, path: PathBuf) {
        self.buffer.set_path(path);
        self.language = None;
        let first_line: String = self.buffer.line_chars(0).collect();
        self.highlighter = highlighter_for(&self.buffer, &first_line);
        self.comment = comment_for(&self.buffer, &self.highlighter);
        self.markers_revision = None;
    }

    pub fn save_as(&mut self, path: PathBuf) -> std::io::Result<()> {
        let old = self.buffer.path().map(PathBuf::from);
        self.buffer.set_path(path);
        if let Err(err) = self.save() {
            match old {
                Some(old) => self.buffer.set_path(old),
                None => self.buffer.clear_path(),
            }
            return Err(err);
        }
        // Under the same name, a language chosen for it stays.
        if self.buffer.path() == old.as_deref() {
            return Ok(());
        }
        self.language = None;
        let first_line: String = self.buffer.line_chars(0).collect();
        self.highlighter = highlighter_for(&self.buffer, &first_line);
        self.comment = comment_for(&self.buffer, &self.highlighter);
        self.markers_revision = None;
        Ok(())
    }
}
