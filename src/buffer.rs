//! Text storage backed by a rope, plus file I/O.

use std::{
    fs::{self, File},
    hash::Hasher,
    io::{self, BufWriter, Write},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use ropey::Rope;

const BOM: char = '\u{FEFF}';

/// Revisions are numbered across all buffers, so one names a buffer as well
/// as its state: what is derived from a text (matches, highlights) is kept
/// with the revision it is for.
fn next_revision() -> u64 {
    static REVISIONS: AtomicU64 = AtomicU64::new(1);
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

/// The line break that Enter inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    /// For files without line breaks yet: the platform's own, like VS Code's
    /// default `files.eol: auto`.
    pub const NATIVE: Self = if cfg!(windows) { Self::Crlf } else { Self::Lf };

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lf => "\n",
            Self::Crlf => "\r\n",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lf => "LF",
            Self::Crlf => "CRLF",
        }
    }

    /// The ending of the first line break, or [`Self::NATIVE`] if none.
    fn detect(text: &Rope) -> Self {
        let mut previous = None;
        for c in text.chars() {
            if c == '\n' {
                return if previous == Some('\r') {
                    Self::Crlf
                } else {
                    Self::Lf
                };
            }
            previous = Some(c);
        }
        Self::NATIVE
    }
}

/// Only UTF-8 is supported; a byte order mark is kept if the file had one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
}

impl Encoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
        }
    }
}

/// The file on disk against what a buffer last knew of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    /// Written by another program; the new fingerprint.
    Changed(u64),
    Deleted,
}

/// Reads a file as UTF-8, with its fingerprint; `None` if it does not exist.
fn read(path: &Path) -> io::Result<Option<(Rope, u64)>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let disk = fingerprint([bytes.as_slice()]);
    let text = String::from_utf8(bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "not UTF-8 (other encodings are not supported yet)",
        )
    })?;
    Ok(Some((Rope::from_str(&text), disk)))
}

/// A fingerprint of a file's bytes, given in any number of pieces.
fn fingerprint<'a>(pieces: impl IntoIterator<Item = &'a [u8]>) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    let mut len = 0;
    for piece in pieces {
        hasher.write(piece);
        len += piece.len();
    }
    hasher.write_usize(len);
    hasher.finish()
}

pub struct Buffer {
    text: Rope,
    path: Option<PathBuf>,
    /// A fingerprint of the file as last read, written or acknowledged, to
    /// tell other programs' writes from ours (`None`: no file yet).
    disk: Option<u64>,
    /// Set when the file was deleted from under the buffer.
    deleted: bool,
    /// Without a path: the number in its name, `Untitled-1`.
    untitled: usize,
    dirty: bool,
    line_ending: LineEnding,
    encoding: Encoding,
    /// Changes with every edit, so derived data (like git line markers)
    /// knows when to recompute; see [`next_revision`].
    revision: u64,
    /// The first line changed since [`Buffer::take_changed_from`] was last
    /// called (syntax highlighting restarts there).
    changed_from: Option<usize>,
}

impl Buffer {
    /// Opens `path`. A file that does not exist yet becomes an empty buffer
    /// that will be created on first save.
    pub fn open(path: &Path) -> io::Result<Self> {
        let (text, disk) = match read(path)? {
            Some((text, disk)) => (text, Some(disk)),
            None => (Rope::new(), None),
        };
        let mut buffer = Self::from_rope(text);
        buffer.path = Some(path.to_path_buf());
        buffer.disk = disk;
        Ok(buffer)
    }

    /// How the file on disk compares with what the buffer last knew of it.
    pub fn disk_state(&self) -> DiskState {
        let Some(path) = &self.path else {
            return DiskState::Same;
        };
        match fs::read(path) {
            Ok(bytes) => {
                let disk = fingerprint([bytes.as_slice()]);
                if self.disk == Some(disk) {
                    DiskState::Same
                } else {
                    DiskState::Changed(disk)
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if self.disk.is_some() {
                    DiskState::Deleted
                } else {
                    DiskState::Same
                }
            }
            // Unreadable for now (being written, permissions): wait for the
            // next change.
            Err(_) => DiskState::Same,
        }
    }

    /// Takes the file as it is on disk now as known, without loading it
    /// (the buffer's own text is kept over it).
    pub fn acknowledge_disk(&mut self, disk: Option<u64>) {
        self.deleted = disk.is_none() && self.disk.is_some();
        self.disk = disk;
    }

    /// The file's text as on disk now, its fingerprint, and its byte order
    /// mark and line endings.
    pub fn read_disk(&self) -> io::Result<Option<(Self, u64)>> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        Ok(read(path)?.map(|(text, disk)| (Self::from_rope(text), disk)))
    }

    /// Takes the encoding and line endings of `other`, as read from disk.
    pub fn take_format(&mut self, other: &Buffer) {
        self.encoding = other.encoding;
        self.line_ending = other.line_ending;
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted
    }

    fn from_rope(mut text: Rope) -> Self {
        // The byte order mark is not part of the text; save writes it back.
        let encoding = if text.len_chars() > 0 && text.char(0) == BOM {
            text.remove(0..1);
            Encoding::Utf8Bom
        } else {
            Encoding::Utf8
        };
        Self {
            line_ending: LineEnding::detect(&text),
            encoding,
            text,
            path: None,
            disk: None,
            deleted: false,
            untitled: 0,
            dirty: false,
            revision: next_revision(),
            changed_from: None,
        }
    }

    /// A new file without a name yet, `Untitled-<number>`.
    pub fn untitled(number: usize) -> Self {
        let mut buffer = Self::from_rope(Rope::new());
        buffer.untitled = number;
        buffer
    }

    /// Without a path: the number in its name.
    pub fn untitled_number(&self) -> Option<usize> {
        self.path.is_none().then_some(self.untitled)
    }

    pub fn clear_path(&mut self) {
        self.path = None;
    }

    /// Gives the buffer a new file to save to (Save As).
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    #[cfg(test)]
    pub fn from_str(text: &str) -> Self {
        Self::from_rope(Rope::from_str(text))
    }

    pub fn save(&mut self) -> io::Result<()> {
        let path = self
            .path
            .as_ref()
            .ok_or_else(|| io::Error::other("buffer has no file name"))?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let mut writer = BufWriter::new(File::create(path)?);
        let bom = if self.encoding == Encoding::Utf8Bom {
            BOM.encode_utf8(&mut [0; 4]).to_string()
        } else {
            String::new()
        };
        writer.write_all(bom.as_bytes())?;
        self.text.write_to(&mut writer)?;
        writer.flush()?;
        self.disk = Some(fingerprint(
            std::iter::once(bom.as_bytes()).chain(self.text.chunks().map(str::as_bytes)),
        ));
        self.deleted = false;
        self.dirty = false;
        Ok(())
    }

    /// The chars in `range`, as a string.
    pub fn slice(&self, range: Range<usize>) -> String {
        self.text.slice(range).to_string()
    }

    /// Undo can bring a document back to how it was saved.
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Sets the line ending new lines get, converting nothing (undo puts the
    /// converted text back itself).
    pub fn set_line_ending_kind(&mut self, ending: LineEnding) {
        self.line_ending = ending;
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The whole text, line breaks included.
    pub fn contents(&self) -> String {
        self.text.to_string()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Converts every line break to `ending` (VS Code's "Change End of Line
    /// Sequence"). Line and column positions stay valid.
    pub fn set_line_ending(&mut self, ending: LineEnding) {
        if ending == self.line_ending {
            return;
        }
        let lf = self.text.to_string().replace("\r\n", "\n");
        let converted = match ending {
            LineEnding::Lf => lf,
            LineEnding::Crlf => lf.replace('\n', "\r\n"),
        };
        if converted.len() != self.text.len_bytes() {
            self.text = Rope::from_str(&converted);
            self.dirty = true;
            self.revision = next_revision();
        }
        self.line_ending = ending;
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
            .unwrap_or_else(|| format!("Untitled-{}", self.untitled))
    }

    /// Edits not saved yet (unlike [`Buffer::is_dirty`], not counting a
    /// deleted file).
    pub fn is_edited(&self) -> bool {
        self.dirty
    }

    /// Unsaved changes; a file deleted from under the buffer counts too.
    pub fn is_dirty(&self) -> bool {
        self.dirty || self.deleted
    }

    /// Number of lines. A trailing line break counts as starting a new,
    /// empty last line, so this is always at least 1.
    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    /// The line's chars, excluding its line break.
    pub fn line_chars(&self, line: usize) -> impl Iterator<Item = char> + '_ {
        self.text.line(line).chars().take(self.line_len(line))
    }

    /// Where `word` stands as a whole word (no word char, letters, digits or
    /// `_`, runs on past either end), as char ranges; at most `limit`.
    pub fn whole_words(&self, word: &str, limit: usize) -> Vec<Range<usize>> {
        let word: Vec<char> = word.chars().collect();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut found = Vec::new();
        let (mut start, mut run) = (0, Vec::new());
        for (i, c) in self.text.chars().chain(std::iter::once(' ')).enumerate() {
            if is_word(c) {
                if run.is_empty() {
                    start = i;
                }
                run.push(c);
                continue;
            }
            if run == word {
                found.push(start..i);
                if found.len() >= limit {
                    break;
                }
            }
            run.clear();
        }
        found
    }

    pub fn len_chars(&self) -> usize {
        self.text.len_chars()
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

    /// The (line, column) of an absolute char index.
    pub fn line_col(&self, char_idx: usize) -> (usize, usize) {
        let line = self.text.char_to_line(char_idx);
        (line, char_idx - self.text.line_to_char(line))
    }

    /// Absolute char index of a (line, column) position.
    pub fn char_idx(&self, line: usize, col: usize) -> usize {
        self.text.line_to_char(line) + col
    }

    /// Returns and clears the first line changed by edits since the last call.
    pub fn take_changed_from(&mut self) -> Option<usize> {
        self.changed_from.take()
    }

    fn mark_changed(&mut self, char_idx: usize) {
        let line = self.text.char_to_line(char_idx);
        self.changed_from = Some(self.changed_from.map_or(line, |l| l.min(line)));
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        self.mark_changed(char_idx);
        self.text.insert(char_idx, text);
        self.dirty = true;
        self.revision = next_revision();
    }

    pub fn remove(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        self.mark_changed(range.start);
        self.text.remove(range);
        self.dirty = true;
        self.revision = next_revision();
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

    #[test]
    fn detects_line_endings() {
        assert_eq!(Buffer::from_str("a\r\nb\n").line_ending(), LineEnding::Crlf);
        assert_eq!(Buffer::from_str("a\nb\r\n").line_ending(), LineEnding::Lf);
        assert_eq!(
            Buffer::from_str("no break").line_ending(),
            LineEnding::NATIVE
        );
    }

    #[test]
    fn converts_line_endings() {
        let mut buf = Buffer::from_str("a\nb\r\nc");
        buf.set_line_ending(LineEnding::Crlf);
        assert_eq!(buf.text(), "a\r\nb\r\nc");
        assert!(buf.is_dirty());
        buf.set_line_ending(LineEnding::Lf);
        assert_eq!(buf.text(), "a\nb\nc");
        assert_eq!(buf.len_lines(), 3);
    }

    #[test]
    fn keeps_byte_order_mark() {
        let dir = std::env::temp_dir().join(format!("vcrust-bom-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bom.txt");
        std::fs::write(&path, "\u{FEFF}hi\n").unwrap();

        let mut buf = Buffer::open(&path).unwrap();
        assert_eq!(buf.encoding(), Encoding::Utf8Bom);
        assert_eq!(buf.text(), "hi\n", "the mark is not editable text");
        buf.insert(2, "!");
        buf.save().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "\u{FEFF}hi!\n");

        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        let err = Buffer::open(&path).err().unwrap();
        assert!(err.to_string().contains("not UTF-8"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn tells_other_writes_from_its_own() {
        let dir = std::env::temp_dir().join(format!("vcrust-disk-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.txt");
        fs::write(&path, "\u{FEFF}one\r\n").unwrap();
        let mut buf = Buffer::open(&path).unwrap();
        assert_eq!(buf.disk_state(), DiskState::Same);
        buf.insert(0, "x");
        buf.save().unwrap();
        assert_eq!(
            buf.disk_state(),
            DiskState::Same,
            "its own save, pieces and all"
        );

        fs::write(&path, "two\n").unwrap();
        let DiskState::Changed(disk) = buf.disk_state() else {
            panic!("another write");
        };
        let (fresh, fresh_disk) = buf.read_disk().unwrap().unwrap();
        assert_eq!((fresh.text().as_str(), fresh_disk), ("two\n", disk));
        buf.acknowledge_disk(Some(disk));
        assert_eq!(buf.disk_state(), DiskState::Same);

        fs::remove_file(&path).unwrap();
        assert_eq!(buf.disk_state(), DiskState::Deleted);
        buf.acknowledge_disk(None);
        assert!(
            buf.is_deleted() && buf.is_dirty(),
            "deleted counts as unsaved"
        );
        buf.save().unwrap();
        assert!(!buf.is_deleted() && !buf.is_dirty());
        fs::remove_dir_all(&dir).unwrap();
    }
}
