//! TODO highlights: `TODO`, `FIXME`, `HACK` and `XXX` in comments, found in
//! the workspace's files (gitignore respected, `files.exclude` and binaries
//! skipped) and in open files as they are edited, for the Problems view, the
//! minimap and the scrollbar. The editor colors them from the highlighter's
//! comment scopes; here a line's comment is told by its markers.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{LazyLock, mpsc::Sender},
    thread,
};

use ignore::WalkBuilder;

use crate::{
    events::AppEvent,
    exclude::Exclude,
    language::{self, Comment},
    lsp::{Diagnostic, Severity},
};

/// The tags, as written.
pub const TAGS: [&str; 4] = ["TODO", "FIXME", "HACK", "XXX"];

/// Files bigger than this are not read.
const MAX_FILE_BYTES: u64 = 1 << 20;

/// The workspace scan stops after this many.
const LIMIT: usize = 10_000;

/// The source of their Problems entries.
pub const SOURCE: &str = "todo";

/// Comment markers for a file: its language's, else the common ones.
pub fn markers_for(path: &Path) -> Vec<&'static str> {
    match language::comment(language::language_name(path)) {
        Some(Comment::Line("//")) => vec!["//", "/*", "*"],
        Some(Comment::Line(marker)) => vec![marker],
        Some(Comment::Block(open, _)) => vec![open, "*"],
        None => vec!["//", "/*", "#", "--", ";", "<!--", "%", "*"],
    }
}

/// The tag in `line`'s comment: its char column and which. A tag is a whole
/// word after a comment marker on the line (`*` only at its start, as a
/// block comment's continuation).
pub fn find(line: &str, markers: &[&str]) -> Option<(usize, &'static str)> {
    let comment_from = markers
        .iter()
        .filter_map(|&marker| match marker {
            "*" => line
                .trim_start()
                .starts_with('*')
                .then(|| line.len() - line.trim_start().len()),
            _ => line.find(marker),
        })
        .min()?;
    let bytes = line.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    for (at, _) in line.match_indices(|c: char| c.is_ascii_uppercase()) {
        if at <= comment_from || (at > 0 && word(bytes[at - 1])) {
            continue;
        }
        let Some(tag) = TAGS.iter().find(|tag| line[at..].starts_with(**tag)) else {
            continue;
        };
        if bytes.get(at + tag.len()).is_some_and(|&b| word(b)) {
            continue;
        }
        return Some((line[..at].chars().count(), tag));
    }
    None
}

/// The tags in `text` (a comment's), as whole words: their char starts and
/// lengths.
pub fn words(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    text.match_indices(|c: char| c.is_ascii_uppercase())
        .filter(|&(at, _)| at == 0 || !word(bytes[at - 1]))
        .filter_map(|(at, _)| {
            let tag = TAGS.iter().find(|tag| text[at..].starts_with(**tag))?;
            let whole = !bytes.get(at + tag.len()).is_some_and(|&b| word(b));
            whole.then(|| (text[..at].chars().count(), tag.len()))
        })
        .collect()
}

/// `text`'s tags as Problems entries (information): `TODO: what follows`.
pub fn scan(text: &str, markers: &[&str]) -> Vec<Diagnostic> {
    tagged_lines(text)
        .filter_map(|(number, line)| {
            let (col, tag) = find(line, markers)?;
            let after: String = line.chars().skip(col + tag.chars().count()).collect();
            let rest = after
                .trim_start_matches([':', ' ', '\t'])
                .trim_end()
                .trim_end_matches("*/")
                .trim_end_matches("-->")
                .trim_end();
            let message = match rest.is_empty() {
                true => tag.to_string(),
                false => format!("{tag}: {rest}"),
            };
            Some(Diagnostic {
                start: (number, col),
                end: (number, col + tag.chars().count()),
                severity: Severity::Information,
                message,
                source: SOURCE.into(),
                code: String::new(),
            })
        })
        .collect()
}

/// The lines of `text` holding a tag's letters, with their numbers, breaks
/// left off. Lines break as the buffer breaks them, a lone `\r` too. Only
/// those few lines are split out, the tags found in one pass over the text, as
/// the scan runs on every edit of an open file.
fn tagged_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let bytes = text.as_bytes();
    // After the break at `at`: `\r\n` is one.
    let past = move |at: usize| match bytes[at] {
        b'\r' if bytes.get(at + 1) == Some(&b'\n') => at + 2,
        _ => at + 1,
    };
    // One pass for them all, in text order.
    static ANY_TAG: LazyLock<regex::bytes::Regex> =
        LazyLock::new(|| regex::bytes::Regex::new(&TAGS.join("|")).expect("the tags are literals"));
    // The next line not yet given: its number and first byte. A tag's
    // letters never sit in a break, nor in a multibyte char.
    let (mut number, mut start) = (0, 0);
    ANY_TAG.find_iter(bytes).filter_map(move |hit| {
        let hit = hit.start();
        if hit < start {
            return None;
        }
        while let Some(at) = memchr::memchr2(b'\n', b'\r', &bytes[start..hit]) {
            start = past(start + at);
            number += 1;
        }
        let end = memchr::memchr2(b'\n', b'\r', &bytes[hit..]).map_or(bytes.len(), |at| hit + at);
        let line = (number, &text[start..end]);
        (start, number) = match end < bytes.len() {
            true => (past(end), number + 1),
            false => (end, number),
        };
        Some(line)
    })
}

/// Scans the workspace on a thread; the tags come back as
/// [`AppEvent::Todos`], by file.
pub fn scan_workspace(root: &Path, tx: &Sender<AppEvent>) {
    let root = root.to_path_buf();
    let tx = tx.clone();
    // Read here: tests have per-thread settings.
    let exclude = Exclude::new(&root);
    thread::spawn(move || {
        let found = scan_files(&root, &exclude);
        let _ = tx.send(AppEvent::Todos(found));
    });
}

/// The tags in `root`'s files.
fn scan_files(root: &Path, exclude: &Exclude) -> BTreeMap<PathBuf, Vec<Diagnostic>> {
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .ignore(false)
        .filter_entry({
            let exclude = exclude.clone();
            move |entry| !exclude.excludes(entry.path())
        })
        .build();
    let mut found = BTreeMap::new();
    let mut total = 0;
    for entry in walk.flatten() {
        if total >= LIMIT {
            break;
        }
        let path = entry.path();
        if let Some(tags) = scan_file(path).filter(|tags| !tags.is_empty()) {
            total += tags.len();
            found.insert(path.to_path_buf(), tags);
        }
    }
    found
}

/// A file's tags on disk: `None` if not a readable text file.
pub fn scan_file(path: &Path) -> Option<Vec<Diagnostic>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    Some(scan(&text, &markers_for(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_whole_words_in_comments() {
        let rust = markers_for(Path::new("a.rs"));
        assert_eq!(find("    // TODO: tidy", &rust), Some((7, "TODO")));
        assert_eq!(
            find("let x = 1; // FIXME(ann) now", &rust),
            Some((14, "FIXME"))
        );
        assert_eq!(find(" * HACK around it", &rust), Some((3, "HACK")));
        assert_eq!(find("/* XXX */", &rust), Some((3, "XXX")));
        assert_eq!(find("let TODO = 1;", &rust), None, "not in a comment");
        assert_eq!(find("// TODOS and XXXL", &rust), None, "not whole words");
        assert_eq!(find("// a_TODO", &rust), None);
        assert_eq!(find("# TODO", &rust), None, "Rust has no # comments");
        let python = markers_for(Path::new("a.py"));
        assert_eq!(find("x = 1  # TODO later", &python), Some((9, "TODO")));
        assert_eq!(find("// TODO", &python), None);
        let unknown = markers_for(Path::new("notes.weird"));
        assert_eq!(find("-- HACK", &unknown), Some((3, "HACK")));
    }

    #[test]
    fn a_scan_lists_each_tag_with_what_follows() {
        let tags = scan(
            "fn a() {} // TODO: name it\n/* FIXME */\nlet b; // fine\n// XXX\n",
            &markers_for(Path::new("a.rs")),
        );
        let found: Vec<_> = tags.iter().map(|d| (d.start, d.message.as_str())).collect();
        assert_eq!(
            found,
            [
                ((0, 13), "TODO: name it"),
                ((1, 3), "FIXME"),
                ((3, 3), "XXX")
            ]
        );
        assert!(
            tags.iter()
                .all(|d| d.source == SOURCE && d.severity == Severity::Information)
        );
    }

    #[test]
    fn tagged_lines_are_numbered_as_split_lines_numbers_them() {
        let texts = [
            "",
            "TODO",
            "a\nTODO\n",
            "TODO\r\nb XXX TODO\rc\n\nHACK",
            "\r\n\r\rFIXME\r\n",
            "é TODO ü\n\rXXX",
        ];
        for text in texts {
            let lines = crate::diff::split_lines(text);
            let expected: Vec<_> = lines
                .iter()
                .map(|line| line.trim_end_matches(['\r', '\n']))
                .enumerate()
                .filter(|(_, line)| TAGS.iter().any(|tag| line.contains(tag)))
                .collect();
            assert_eq!(tagged_lines(text).collect::<Vec<_>>(), expected, "{text:?}");
        }
    }

    #[test]
    fn a_scan_counts_lines_as_the_buffer_breaks_them() {
        let tags = scan(
            "a\r// TODO one\r\n// FIXME two\rb\n// XXX\r",
            &markers_for(Path::new("a.rs")),
        );
        let found: Vec<_> = tags.iter().map(|d| (d.start, d.message.as_str())).collect();
        assert_eq!(
            found,
            [
                ((1, 3), "TODO: one"),
                ((2, 3), "FIXME: two"),
                ((4, 3), "XXX")
            ]
        );
    }
}
