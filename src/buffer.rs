//! Text storage backed by a rope, plus file I/O.

use std::{
    fs::File,
    io::{self, BufReader, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
};

use ropey::{Rope, RopeSlice};

pub struct Buffer {
    text: Rope,
    path: Option<PathBuf>,
    dirty: bool,
}

impl Buffer {
    pub fn empty() -> Self {
        Self {
            text: Rope::new(),
            path: None,
            dirty: false,
        }
    }

    /// Opens `path`. A file that does not exist yet becomes an empty buffer
    /// that will be created on first save.
    pub fn open(path: &Path) -> io::Result<Self> {
        let text = match File::open(path) {
            Ok(file) => Rope::from_reader(BufReader::new(file))?,
            Err(err) if err.kind() == io::ErrorKind::NotFound => Rope::new(),
            Err(err) => return Err(err),
        };
        Ok(Self {
            text,
            path: Some(path.to_path_buf()),
            dirty: false,
        })
    }

    #[cfg(test)]
    pub fn from_str(text: &str) -> Self {
        Self {
            text: Rope::from_str(text),
            path: None,
            dirty: false,
        }
    }

    pub fn save(&mut self) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("buffer has no file name"))?;
        let mut writer = BufWriter::new(File::create(path)?);
        self.text.write_to(&mut writer)?;
        writer.flush()?;
        self.dirty = false;
        Ok(())
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Short display name for title and status bars.
    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "[untitled]".to_owned())
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Number of lines. A trailing line break counts as starting a new,
    /// empty last line, so this is always at least 1.
    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    /// The line's text including its line break, if any.
    pub fn line(&self, line: usize) -> RopeSlice<'_> {
        self.text.line(line)
    }

    /// Length of a line in chars, excluding its line break.
    pub fn line_len(&self, line: usize) -> usize {
        let slice = self.text.line(line);
        let len = slice.len_chars();
        if len == 0 {
            return 0;
        }
        let last = slice.char(len - 1);
        if last == '\n' && len >= 2 && slice.char(len - 2) == '\r' {
            len - 2
        } else if is_line_break(last) {
            len - 1
        } else {
            len
        }
    }

    /// Absolute char index of a (line, column) position.
    pub fn char_idx(&self, line: usize, col: usize) -> usize {
        self.text.line_to_char(line) + col
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        self.text.insert(char_idx, text);
        self.dirty = true;
    }

    pub fn remove(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.text.remove(range);
        self.dirty = true;
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.text.to_string()
    }
}

/// Line breaks recognized by ropey (with its default `unicode_lines` feature).
fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_len_excludes_line_breaks() {
        let buf = Buffer::from_str("abc\nde\r\nf");
        assert_eq!(buf.len_lines(), 3);
        assert_eq!(buf.line_len(0), 3);
        assert_eq!(buf.line_len(1), 2);
        assert_eq!(buf.line_len(2), 1);
    }

    #[test]
    fn trailing_newline_adds_empty_line() {
        let buf = Buffer::from_str("abc\n");
        assert_eq!(buf.len_lines(), 2);
        assert_eq!(buf.line_len(1), 0);
    }

    #[test]
    fn edits_mark_dirty() {
        let mut buf = Buffer::from_str("abc");
        assert!(!buf.is_dirty());
        buf.remove(1..1);
        assert!(!buf.is_dirty(), "empty removal is not an edit");
        buf.insert(3, "!");
        assert!(buf.is_dirty());
        assert_eq!(buf.text(), "abc!");
    }

    #[test]
    fn open_missing_file_is_empty_and_save_creates_it() {
        let dir = std::env::temp_dir().join(format!("vcrust-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("new.txt");
        let _ = std::fs::remove_file(&path);

        let mut buf = Buffer::open(&path).unwrap();
        assert_eq!(buf.len_lines(), 1);
        buf.insert(0, "hello\n");
        buf.save().unwrap();
        assert!(!buf.is_dirty());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\n");

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
