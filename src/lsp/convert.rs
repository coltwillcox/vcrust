//! Positions and paths as servers count them: columns in negotiated units,
//! file URIs.

use std::{
    ops::Range,
    path::{Path, PathBuf},
};

use serde_json::{Value, json};

use crate::editor::Editor;

/// Column units: UTF-16 unless negotiated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PosEncoding {
    Utf8,
    #[default]
    Utf16,
    Utf32,
}

impl PosEncoding {
    pub(super) fn width(self, c: char) -> usize {
        match self {
            Self::Utf8 => c.len_utf8(),
            Self::Utf16 => c.len_utf16(),
            Self::Utf32 => 1,
        }
    }
}

/// Server column of char `col` in `line`.
pub fn to_lsp_col(line: impl Iterator<Item = char>, col: usize, encoding: PosEncoding) -> usize {
    line.take(col).map(|c| encoding.width(c)).sum()
}

/// Char column of server `character` in `line`, clamped to the end.
pub fn from_lsp_col(
    line: impl Iterator<Item = char>,
    character: usize,
    encoding: PosEncoding,
) -> usize {
    let mut units = 0;
    let mut col = 0;
    for c in line {
        if units >= character {
            break;
        }
        units += encoding.width(c);
        col += 1;
    }
    col
}

/// Server position of `line`, char `col`.
pub fn lsp_position(ed: &Editor, line: usize, col: usize, encoding: PosEncoding) -> Value {
    let character = to_lsp_col(ed.buffer.line_chars(line), col, encoding);
    json!({"line": line, "character": character})
}

/// Line and char column of a server position, clamped to the text.
pub fn char_position(ed: &Editor, position: &Value, encoding: PosEncoding) -> (usize, usize) {
    let line = position["line"].as_u64().unwrap_or(0) as usize;
    let character = position["character"].as_u64().unwrap_or(0) as usize;
    let lines = ed.buffer.len_lines();
    if line >= lines {
        let last = lines.saturating_sub(1);
        return (last, ed.buffer.line_len(last));
    }
    let col = from_lsp_col(ed.buffer.line_chars(line), character, encoding);
    (line, col.min(ed.buffer.line_len(line)))
}

/// A server range as char indexes.
pub fn char_range(ed: &Editor, range: &Value, encoding: PosEncoding) -> Range<usize> {
    let (sl, sc) = char_position(ed, &range["start"], encoding);
    let (el, ec) = char_position(ed, &range["end"], encoding);
    let start = ed.buffer.char_idx(sl, sc);
    let end = ed.buffer.char_idx(el, ec).max(start);
    start..end
}

/// Server text edits as char ranges and new text.
pub fn text_edits(
    ed: &Editor,
    edits: &Value,
    encoding: PosEncoding,
) -> Vec<(Range<usize>, String)> {
    edits
        .as_array()
        .into_iter()
        .flatten()
        .map(|edit| {
            let range = char_range(ed, &edit["range"], encoding);
            let text = edit["newText"].as_str().unwrap_or_default().to_string();
            (range, text)
        })
        .collect()
}

/// `/home/me/a b.rs` to `file:///home/me/a%20b.rs`.
pub fn path_to_uri(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = text
        .strip_prefix(r"\\?\")
        .unwrap_or(&text)
        .replace('\\', "/");
    let mut uri = String::from("file://");
    if !text.starts_with('/') {
        uri.push('/');
    }
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => {
                uri.push(byte as char)
            }
            _ => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// Path of a `file://` URI.
pub fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        // `%` and two hex digits; else a `%` as it is (`%é`, `50%`).
        let hex = |at: usize| bytes.get(at).filter(|b| b.is_ascii_hexdigit());
        if bytes[i] == b'%'
            && hex(i + 1).is_some()
            && hex(i + 2).is_some()
            && let Ok(byte) = u8::from_str_radix(&rest[i + 1..i + 3], 16)
        {
            decoded.push(byte);
            i += 3;
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let text = String::from_utf8(decoded).ok()?;
    // `/C:/x` on Windows.
    let text = match text.as_bytes() {
        [b'/', drive, b':', ..] if cfg!(windows) && drive.is_ascii_alphabetic() => &text[1..],
        _ => &text,
    };
    // Canonical like workspace paths (verbatim `\\?\C:\x` on Windows).
    let path = PathBuf::from(text);
    Some(std::fs::canonicalize(&path).unwrap_or(path))
}
