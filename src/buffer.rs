//! Rope-backed text storage and file I/O.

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

/// Larger files open read-only without highlighting, git markers or minimap.
pub const LARGE_FILE: usize = 5 << 20;

/// Global revision numbers, so a revision identifies a buffer and its state.
fn next_revision() -> u64 {
    static REVISIONS: AtomicU64 = AtomicU64::new(1);
    REVISIONS.fetch_add(1, Ordering::Relaxed)
}

/// The line break Enter inserts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnding {
    Lf,
    Crlf,
}

impl LineEnding {
    /// For files without line breaks: the platform's.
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

    /// For new files: `files.eol`, else [`Self::NATIVE`].
    pub fn for_new_files() -> Self {
        match crate::settings::current().eol.as_str() {
            "\n" => Self::Lf,
            "\r\n" => Self::Crlf,
            _ => Self::NATIVE,
        }
    }

    /// The first line break's kind, else [`Self::for_new_files`].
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
        Self::for_new_files()
    }
}

/// A file encoding. UTF-16 is written with a BOM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// Byte value is the char.
    Latin1,
    Windows1252,
}

impl Encoding {
    pub const ALL: [Self; 6] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Latin1,
        Self::Windows1252,
    ];

    /// Status bar label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "ISO 8859-1",
            Self::Windows1252 => "Windows 1252",
        }
    }

    /// Encoding picker name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 with BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Latin1 => "Western (ISO 8859-1)",
            Self::Windows1252 => "Western (Windows 1252)",
        }
    }

    /// `files.encoding`'s name for it.
    pub fn setting(self) -> &'static str {
        match self {
            Self::Utf8 => "utf8",
            Self::Utf8Bom => "utf8bom",
            Self::Utf16Le => "utf16le",
            Self::Utf16Be => "utf16be",
            Self::Latin1 => "iso88591",
            Self::Windows1252 => "windows1252",
        }
    }

    /// For new files: `files.encoding` (UTF-8 if unknown).
    pub fn for_new_files() -> Self {
        let name = crate::settings::current().encoding.clone();
        Self::ALL
            .into_iter()
            .find(|e| e.setting() == name)
            .unwrap_or(Self::Utf8)
    }

    /// Detects encoding: BOM, else UTF-16 if every other byte is zero, else
    /// UTF-8 if valid, else ISO 8859-1 if `files.encoding` says so, else
    /// Windows 1252.
    pub fn detect(bytes: &[u8]) -> Self {
        match bytes {
            [0xEF, 0xBB, 0xBF, ..] => return Self::Utf8Bom,
            [0xFF, 0xFE, ..] => return Self::Utf16Le,
            [0xFE, 0xFF, ..] => return Self::Utf16Be,
            _ => {}
        }
        let pairs = bytes.len() / 2;
        if pairs > 0 && bytes.contains(&0) {
            let zeros = |odd: usize| {
                bytes
                    .iter()
                    .skip(odd)
                    .step_by(2)
                    .filter(|&&b| b == 0)
                    .count()
            };
            if zeros(1) * 10 >= pairs * 9 {
                return Self::Utf16Le;
            }
            if zeros(0) * 10 >= pairs * 9 {
                return Self::Utf16Be;
            }
        }
        if std::str::from_utf8(bytes).is_ok() {
            return Self::Utf8;
        }
        match Self::for_new_files() {
            Self::Latin1 => Self::Latin1,
            _ => Self::Windows1252,
        }
    }

    /// Decodes, dropping the BOM; invalid bytes become `U+FFFD`.
    pub fn decode(self, bytes: &[u8]) -> String {
        let strip = |bom: &[u8]| bytes.strip_prefix(bom).unwrap_or(bytes);
        let decode = |encoding: &'static encoding_rs::Encoding, bytes: &[u8]| {
            encoding.decode_without_bom_handling(bytes).0.into_owned()
        };
        match self {
            Self::Utf8 | Self::Utf8Bom => {
                String::from_utf8_lossy(strip(&[0xEF, 0xBB, 0xBF])).into_owned()
            }
            Self::Utf16Le => decode(encoding_rs::UTF_16LE, strip(&[0xFF, 0xFE])),
            Self::Utf16Be => decode(encoding_rs::UTF_16BE, strip(&[0xFE, 0xFF])),
            Self::Latin1 => bytes.iter().map(|&b| b as char).collect(),
            Self::Windows1252 => decode(encoding_rs::WINDOWS_1252, bytes),
        }
    }

    /// Encodes `text`; fails, naming the char, if one isn't representable.
    pub fn encode(self, text: &str) -> io::Result<Vec<u8>> {
        let unmappable = |c: char| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{} has no {c:?} (U+{:04X})", self.label(), c as u32),
            )
        };
        Ok(match self {
            Self::Utf8 => text.as_bytes().to_vec(),
            Self::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
            Self::Utf16Le => [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            Self::Utf16Be => [0xFE, 0xFF]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
            Self::Latin1 => text
                .chars()
                .map(|c| u8::try_from(c as u32).map_err(|_| unmappable(c)))
                .collect::<io::Result<_>>()?,
            Self::Windows1252 => {
                let (bytes, _, errors) = encoding_rs::WINDOWS_1252.encode(text);
                if errors {
                    let bad = text
                        .chars()
                        .find(|c| encoding_rs::WINDOWS_1252.encode(&c.to_string()).2)
                        .unwrap_or('?');
                    return Err(unmappable(bad));
                }
                bytes.into_owned()
            }
        })
    }
}

/// The file on disk vs. what the buffer last saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskState {
    Same,
    /// Written by another program; the new fingerprint.
    Changed(u64),
    Deleted,
}

/// Reads a file in `encoding` or the detected one, with its fingerprint; `None`
/// if missing.
fn read(path: &Path, encoding: Option<Encoding>) -> io::Result<Option<(Rope, Encoding, u64)>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err),
    };
    let disk = fingerprint([bytes.as_slice()]);
    let encoding = encoding.unwrap_or_else(|| Encoding::detect(&bytes));
    let text = encoding.decode(&bytes);
    Ok(Some((Rope::from_str(&text), encoding, disk)))
}

/// Fingerprint of a file's bytes, in pieces.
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
    /// Fingerprint as last read, written or acknowledged, to spot foreign
    /// writes (`None`: no file yet).
    disk: Option<u64>,
    /// The file was deleted.
    deleted: bool,
    /// `Untitled-N` number, without a path.
    untitled: usize,
    dirty: bool,
    line_ending: LineEnding,
    encoding: Encoding,
    /// Changes with every edit; see [`next_revision`].
    revision: u64,
    /// Over [`LARGE_FILE`]: read-only.
    large: bool,
    /// Lines changed since [`Buffer::take_changed`]: the first, and how many
    /// at the end are untouched.
    changed: Option<(usize, usize)>,
    /// Edits since [`Buffer::take_edits`], for folds and snippet stops; `None`
    /// if too many.
    edits: Option<Vec<Edit>>,
}

impl Buffer {
    /// Opens `path`; a missing file becomes an empty buffer, created on save.
    pub fn open(path: &Path) -> io::Result<Self> {
        let (text, encoding, disk) = match read(path, None)? {
            Some((text, encoding, disk)) => (text, encoding, Some(disk)),
            None => (Rope::new(), Encoding::for_new_files(), None),
        };
        let mut buffer = Self::from_rope(text);
        buffer.encoding = encoding;
        buffer.large = buffer.text.len_bytes() > LARGE_FILE;
        buffer.path = Some(path.to_path_buf());
        buffer.disk = disk;
        Ok(buffer)
    }

    /// Compares the file on disk with what the buffer last saw.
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
            // Unreadable now: wait for the next change.
            Err(_) => DiskState::Same,
        }
    }

    /// Accepts the disk state without loading it.
    pub fn acknowledge_disk(&mut self, disk: Option<u64>) {
        self.deleted = disk.is_none() && self.disk.is_some();
        self.disk = disk;
    }

    /// Reads the file now, in `encoding` or the detected one: text,
    /// fingerprint, encoding and line endings.
    pub fn read_disk(&self, encoding: Option<Encoding>) -> io::Result<Option<(Self, u64)>> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        // Never guess Latin-1: keep it on reload.
        let encoding = encoding.or((self.encoding == Encoding::Latin1).then_some(Encoding::Latin1));
        Ok(read(path, encoding)?.map(|(text, encoding, disk)| {
            let mut buffer = Self::from_rope(text);
            buffer.encoding = encoding;
            (buffer, disk)
        }))
    }

    /// Save with Encoding: the next save uses `encoding`.
    pub fn set_encoding(&mut self, encoding: Encoding) {
        if self.encoding != encoding {
            self.encoding = encoding;
            self.dirty = true;
            self.revision = next_revision();
        }
    }

    /// Copies `other`'s encoding and line endings.
    pub fn take_format(&mut self, other: &Buffer) {
        self.encoding = other.encoding;
        self.line_ending = other.line_ending;
    }

    pub fn is_deleted(&self) -> bool {
        self.deleted
    }

    fn from_rope(mut text: Rope) -> Self {
        // Strip the BOM; save writes it back.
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
            changed: None,
            edits: Some(Vec::new()),
            large: false,
        }
    }

    /// A new `Untitled-<number>` file.
    pub fn untitled(number: usize) -> Self {
        let mut buffer = Self::from_rope(Rope::new());
        buffer.encoding = Encoding::for_new_files();
        buffer.untitled = number;
        buffer
    }

    /// `Untitled-N` number, without a path.
    pub fn untitled_number(&self) -> Option<usize> {
        self.path.is_none().then_some(self.untitled)
    }

    pub fn clear_path(&mut self) {
        self.path = None;
    }

    /// Sets the save path (Save As).
    pub fn set_path(&mut self, path: PathBuf) {
        self.path = Some(path);
    }

    /// A buffer of `text` without a file.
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
        // Encode first, so unrepresentable chars fail before touching the file.
        let bytes = match self.encoding {
            Encoding::Utf8 => None,
            encoding => Some(encoding.encode(&self.text.to_string())?),
        };
        let mut writer = BufWriter::new(File::create(path)?);
        match &bytes {
            Some(bytes) => writer.write_all(bytes)?,
            None => self.text.write_to(&mut writer)?,
        }
        writer.flush()?;
        self.disk = Some(match &bytes {
            Some(bytes) => fingerprint([bytes.as_slice()]),
            None => fingerprint(self.text.chunks().map(str::as_bytes)),
        });
        self.deleted = false;
        self.dirty = false;
        Ok(())
    }

    /// Chars in `range`.
    pub fn slice(&self, range: Range<usize>) -> String {
        self.text.slice(range).to_string()
    }

    /// Undo can return to the saved state.
    pub fn set_dirty(&mut self, dirty: bool) {
        self.dirty = dirty;
    }

    /// Sets the line ending for new lines without converting (undo restores
    /// text itself).
    pub fn set_line_ending_kind(&mut self, ending: LineEnding) {
        self.line_ending = ending;
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Whole text, line breaks included.
    pub fn contents(&self) -> String {
        self.text.to_string()
    }

    pub fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// Converts all line breaks to `ending`. Positions stay valid.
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

    /// Opened over [`LARGE_FILE`]: view only.
    pub fn is_large(&self) -> bool {
        self.large
    }

    pub fn name(&self) -> String {
        self.path
            .as_deref()
            .and_then(Path::file_name)
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| format!("Untitled-{}", self.untitled))
    }

    /// Unsaved edits (unlike [`Buffer::is_dirty`], ignoring deletion).
    pub fn is_edited(&self) -> bool {
        self.dirty
    }

    /// Unsaved edits, or the file was deleted.
    pub fn is_dirty(&self) -> bool {
        self.dirty || self.deleted
    }

    /// The text, to share with another thread: clones are cheap and don't
    /// change with later edits.
    pub fn rope(&self) -> &Rope {
        &self.text
    }

    /// Line count, at least 1 (a trailing break starts an empty line).
    pub fn len_lines(&self) -> usize {
        self.text.len_lines()
    }

    /// The line's chars, without its break.
    pub fn line_chars(&self, line: usize) -> impl Iterator<Item = char> + '_ {
        self.text.line(line).chars().take(self.line_len(line))
    }

    /// Lines starting with one of `firsts`, numbered, as their first `take`
    /// chars (with the break, if that short): one pass, for scans of a whole
    /// file where few lines match.
    pub fn lines_starting_with<'a>(
        &'a self,
        firsts: &'a [char],
        take: usize,
    ) -> impl Iterator<Item = (usize, String)> + 'a {
        self.text.lines().enumerate().filter_map(move |(i, line)| {
            let first = line.chars().next()?;
            firsts
                .contains(&first)
                .then(|| (i, line.chars().take(take).collect()))
        })
    }

    /// Char ranges where `word` appears as a whole word, at most `limit`.
    pub fn whole_words(&self, word: &str, limit: usize) -> Vec<Range<usize>> {
        self.whole_words_in(word, 0..self.len_lines(), limit)
    }

    /// [`Buffer::whole_words`] in `lines` alone.
    pub fn whole_words_in(
        &self,
        word: &str,
        lines: Range<usize>,
        limit: usize,
    ) -> Vec<Range<usize>> {
        let line_start = |line: usize| match line < self.len_lines() {
            true => self.text.line_to_char(line),
            false => self.len_chars(),
        };
        let (from, to) = (line_start(lines.start), line_start(lines.end));
        if from >= to {
            return Vec::new();
        }
        let word: Vec<char> = word.chars().collect();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut found = Vec::new();
        let (mut start, mut run) = (0, Vec::new());
        let chars = self.text.slice(from..to).chars();
        for (i, c) in (from..).zip(chars.chain(std::iter::once(' '))) {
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

    /// Char ranges where `needle` appears, case and all, at most `limit`.
    pub fn find_all(&self, needle: &str, limit: usize) -> Vec<Range<usize>> {
        let len = needle.chars().count();
        if len == 0 {
            return Vec::new();
        }
        let text = self.text.to_string();
        let (mut chars, mut from) = (0, 0);
        text.match_indices(needle)
            .take(limit)
            .map(|(byte, _)| {
                chars += text[from..byte].chars().count();
                from = byte;
                chars..chars + len
            })
            .collect()
    }

    pub fn len_chars(&self) -> usize {
        self.text.len_chars()
    }

    /// Line length in chars, without its break.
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

    /// (line, column) of a char index.
    pub fn line_col(&self, char_idx: usize) -> (usize, usize) {
        let line = self.text.char_to_line(char_idx);
        (line, char_idx - self.text.line_to_char(line))
    }

    /// Whether `needle` is anywhere in the text: a fast check before slower
    /// scans.
    pub fn contains(&self, needle: &str) -> bool {
        let needle = needle.as_bytes();
        let finder = memchr::memmem::Finder::new(needle);
        let keep = needle.len().saturating_sub(1);
        // The previous chunks' last bytes, for a match across chunks.
        let mut tail: Vec<u8> = Vec::new();
        for chunk in self.text.chunks() {
            let bytes = chunk.as_bytes();
            if finder.find(bytes).is_some() {
                return true;
            }
            tail.extend_from_slice(&bytes[..bytes.len().min(keep)]);
            if finder.find(&tail).is_some() {
                return true;
            }
            tail.truncate(tail.len() - bytes.len().min(keep));
            tail.extend_from_slice(bytes);
            let cut = tail.len().saturating_sub(keep);
            tail.drain(..cut);
        }
        false
    }

    /// The char at `char_idx`.
    pub fn char_at(&self, char_idx: usize) -> char {
        self.text.char(char_idx)
    }

    /// Char index of (line, column).
    pub fn char_idx(&self, line: usize, col: usize) -> usize {
        self.text.line_to_char(line) + col
    }

    /// Takes the lines changed since the last call: the first, and how many
    /// lines at the end no edit touched (counted from the end, so edits above
    /// leave them right).
    pub fn take_changed(&mut self) -> Option<(usize, usize)> {
        self.changed.take()
    }

    /// The first line changed since [`Buffer::take_changed`] last took it.
    pub fn changed_from(&self) -> Option<usize> {
        self.changed.map(|(from, _)| from)
    }

    /// Takes edits since the last call, oldest first; `None` if too many
    /// (dependents should restart).
    pub fn take_edits(&mut self) -> Option<Vec<Edit>> {
        self.edits.replace(Vec::new())
    }

    fn log_edit(&mut self, edit: Edit) {
        if let Some(edits) = &mut self.edits {
            if edits.len() >= MAX_EDITS {
                self.edits = None;
            } else {
                edits.push(edit);
            }
        }
    }

    /// Notes an edit of lines `first..=last`, as they are after it.
    fn mark_changed(&mut self, first: usize, last: usize) {
        let tail = self.text.len_lines() - 1 - last;
        self.changed = Some(match self.changed {
            Some((from, untouched)) => (from.min(first), untouched.min(tail)),
            None => (first, tail),
        });
    }

    pub fn insert(&mut self, char_idx: usize, text: &str) {
        let line = self.text.char_to_line(char_idx);
        let before = (self.text.len_lines(), self.text.len_chars());
        self.text.insert(char_idx, text);
        let added_lines = self.text.len_lines() - before.0;
        // A break after a `\r` joins them as `\r\n`: the line before changes.
        self.mark_changed(line.saturating_sub(1), line + added_lines);
        self.log_edit(Edit {
            at: char_idx,
            removed: 0,
            added: self.text.len_chars() - before.1,
            line,
            removed_lines: 0,
            added_lines: self.text.len_lines() - before.0,
        });
        self.dirty = true;
        self.revision = next_revision();
    }

    pub fn remove(&mut self, range: Range<usize>) {
        if range.is_empty() {
            return;
        }
        let line = self.text.char_to_line(range.start);
        let removed_lines = self.text.char_to_line(range.end) - line;
        let (at, removed) = (range.start, range.len());
        self.text.remove(range);
        // Removing between `\r` and `\n` joins them: the line before changes.
        self.mark_changed(
            line.saturating_sub(1),
            (line + 1).min(self.text.len_lines() - 1),
        );
        self.log_edit(Edit {
            at,
            removed,
            added: 0,
            line,
            removed_lines,
            added_lines: 0,
        });
        self.dirty = true;
        self.revision = next_revision();
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.text.to_string()
    }
}

/// Max edits kept for [`Buffer::take_edits`].
const MAX_EDITS: usize = 10_000;

/// At char `at`, `removed` chars replaced by `added`; from `line`,
/// `removed_lines` breaks replaced by `added_lines`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub at: usize,
    pub removed: usize,
    pub added: usize,
    pub line: usize,
    pub removed_lines: usize,
    pub added_lines: usize,
}

/// Line breaks as ropey's `cr_lines` and language servers count them.
fn is_line_break(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_finds_text_across_the_ropes_chunks() {
        let filler = "abc déf\n".repeat(400);
        assert!(!Buffer::from_str(&filler).contains("<<<<<<<"));
        assert!(!Buffer::from_str("<<<<<<").contains("<<<<<<<"), "one short");
        // Every place, so some straddle chunk boundaries.
        for at in (0..filler.len()).filter(|&i| filler.is_char_boundary(i)) {
            let text = format!("{}<<<<<<<{}", &filler[..at], &filler[at..]);
            assert!(Buffer::from_str(&text).contains("<<<<<<<"), "at {at}");
        }
    }

    #[test]
    fn large_files_open_read_only() {
        let dir = std::env::temp_dir().join(format!("vcrust-large-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (small, large) = (dir.join("small.rs"), dir.join("large.rs"));
        std::fs::write(&small, "fn main() {}\n").unwrap();
        std::fs::write(&large, "fn main() {}\n".repeat(LARGE_FILE / 13 + 1)).unwrap();
        assert!(!Buffer::open(&small).unwrap().is_large());
        let buf = Buffer::open(&large).unwrap();
        assert!(buf.is_large());
        let ed = crate::editor::Editor::new(buf);
        assert_eq!(ed.highlighter().syntax_name(), None, "not highlighted");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn encodings_read_and_write_back() {
        let text = "café ünïcode\n";
        for encoding in Encoding::ALL {
            let bytes = encoding.encode(text).unwrap();
            assert_eq!(
                Encoding::detect(&bytes) == encoding,
                encoding != Encoding::Latin1
            );
            assert_eq!(encoding.decode(&bytes), text, "{encoding:?}");
        }
        assert_eq!(Encoding::detect("plain".as_bytes()), Encoding::Utf8);
        let without_bom: Vec<u8> = "ab".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(Encoding::detect(&without_bom), Encoding::Utf16Le);
        assert_eq!(
            Encoding::detect(&[0x63, 0x61, 0x66, 0xE9]),
            Encoding::Windows1252
        );
        assert_eq!(Encoding::Windows1252.decode(&[0x80]), "€");
        assert_eq!(Encoding::Latin1.decode(&[0x80]), "\u{80}");
        let err = Encoding::Latin1.encode("€").unwrap_err();
        assert!(err.to_string().contains("U+20AC"), "{err}");
        assert!(Encoding::Windows1252.encode("€").is_ok());
        assert!(Encoding::Windows1252.encode("ж").is_err());
    }

    #[test]
    fn line_len_excludes_line_breaks() {
        let buf = Buffer::from_str("abc\nde\r\nf");
        assert_eq!(buf.len_lines(), 3);
        assert_eq!(buf.line_len(0), 3);
        assert_eq!(buf.line_len(1), 2);
        assert_eq!(buf.line_len(2), 1);
    }

    #[test]
    fn only_line_feeds_and_returns_break_lines() {
        // Counted as language servers, git and search do.
        let buf = Buffer::from_str("a\u{0C}b\u{2028}c\u{85}d\u{0B}e\nf\rg");
        assert_eq!(buf.len_lines(), 3);
        assert_eq!(buf.line_len(0), 9);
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

        std::fs::write(&path, [0xff, 0xfe, b'h', 0x00]).unwrap();
        let buf = Buffer::open(&path).unwrap();
        assert_eq!(
            (buf.encoding(), buf.text()),
            (Encoding::Utf16Le, "h".into())
        );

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
        let (fresh, fresh_disk) = buf.read_disk(None).unwrap().unwrap();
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

    #[test]
    fn new_files_take_files_eol() {
        let with = |eol: &str| {
            crate::settings::apply(crate::settings::Settings {
                eol: eol.into(),
                ..Default::default()
            });
            let endings = (
                Buffer::untitled(1).line_ending(),
                Buffer::from_str("a").line_ending(),
                Buffer::from_str("a\nb").line_ending(),
            );
            crate::settings::apply(crate::settings::Settings::default());
            endings
        };
        use LineEnding::{Crlf, Lf};
        assert_eq!(with("\r\n"), (Crlf, Crlf, Lf), "a file's own kept");
        assert_eq!(with("\n"), (Lf, Lf, Lf));
        let native = LineEnding::NATIVE;
        assert_eq!(with("auto"), (native, native, Lf));
    }

    #[test]
    fn new_files_take_files_encoding() {
        crate::settings::apply(crate::settings::Settings {
            encoding: "utf16le".into(),
            ..Default::default()
        });
        assert_eq!(Buffer::untitled(1).encoding(), Encoding::Utf16Le);
        let missing = std::env::temp_dir().join("vcrust-no-such-file-for-encoding.txt");
        assert_eq!(
            Buffer::open(&missing).unwrap().encoding(),
            Encoding::Utf16Le
        );
        assert_eq!(Encoding::detect(b"plain"), Encoding::Utf8, "detected first");
        assert_eq!(Encoding::detect(b"caf\xe9"), Encoding::Windows1252);
        crate::settings::apply(crate::settings::Settings {
            encoding: "iso88591".into(),
            ..Default::default()
        });
        assert_eq!(Encoding::detect(b"caf\xe9"), Encoding::Latin1);
        crate::settings::apply(crate::settings::Settings::default());
        assert_eq!(Buffer::untitled(1).encoding(), Encoding::Utf8);
    }
}
