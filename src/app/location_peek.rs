//! Peek Definition (Alt+F12) and References (Shift+F12): the targets in a box
//! under the line, as the change peek is, instead of jumping or listing. Up /
//! Down pick a target, Enter goes there, Esc closes.

use std::{
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
    time::Instant,
};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::Value;

use super::{App, Focus};
use crate::{
    buffer::Buffer,
    lsp::{self, PosEncoding},
    syntax::{Highlighter, Run},
};

/// What the peek shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekKind {
    Definition,
    References,
}

impl PeekKind {
    pub fn title(self, count: usize) -> &'static str {
        match (self, count) {
            (Self::Definition, 1) => "Definition",
            (Self::Definition, _) => "Definitions",
            (Self::References, 1) => "Reference",
            (Self::References, _) => "References",
        }
    }
}

/// A target: a file's line and the symbol's chars on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeekTarget {
    pub path: PathBuf,
    /// Relative to the workspace.
    pub relative: String,
    pub line: usize,
    pub cols: Range<usize>,
}

/// A target file's text, highlighted as far as shown.
pub struct PeekFile {
    pub buffer: Buffer,
    highlighter: Highlighter,
}

impl PeekFile {
    fn open(path: &Path, buffer: Buffer) -> Self {
        let first: String = buffer.line_chars(0).collect();
        Self {
            highlighter: Highlighter::new(Some(path), &first),
            buffer,
        }
    }

    /// Highlights up to `end` until `deadline`; whether done.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }

    pub fn runs(&self, line: usize) -> Option<&[Run]> {
        self.highlighter.line(line)
    }

    /// The line's text, without its break.
    pub fn line(&self, line: usize) -> String {
        if line < self.buffer.len_lines() {
            self.buffer.line_chars(line).collect()
        } else {
            String::new()
        }
    }
}

/// The open peek, under `line` of `path`.
pub struct LocationPeek {
    pub path: PathBuf,
    pub line: usize,
    pub kind: PeekKind,
    pub targets: Vec<PeekTarget>,
    pub files: HashMap<PathBuf, PeekFile>,
    pub selected: usize,
    /// First target row shown in the list.
    pub list_scroll: usize,
}

impl LocationPeek {
    pub fn target(&self) -> &PeekTarget {
        &self.targets[self.selected]
    }

    /// Moves the selection, clamped.
    fn select(&mut self, delta: isize) {
        let last = self.targets.len() - 1;
        self.selected = self.selected.saturating_add_signed(delta).min(last);
    }
}

/// Peek parts the mouse hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekHit {
    /// A target in the list.
    Row(usize),
    /// The code: goes to the target.
    Code,
    Previous,
    Next,
    Close,
}

impl App {
    /// The servers' targets came: peeks them under the line asked from.
    pub(super) fn peek_locations(
        &mut self,
        kind: PeekKind,
        path: PathBuf,
        line: usize,
        result: &Value,
        encoding: PosEncoding,
    ) {
        let ranges = ranges_of(result);
        if ranges.is_empty() {
            self.message = Some(match kind {
                PeekKind::Definition => "No definition found".into(),
                PeekKind::References => "No references found".into(),
            });
            return;
        }
        let root = self.workspace.root().to_path_buf();
        let mut files: HashMap<PathBuf, PeekFile> = HashMap::new();
        let mut targets = Vec::new();
        for (target, range) in ranges {
            if !files.contains_key(&target) {
                let buffer = match self.doc_index(&target) {
                    Some(index) => {
                        Buffer::from_str(&self.workspace.docs()[index].buffer.contents())
                    }
                    None => match Buffer::open(&target) {
                        Ok(buffer) => buffer,
                        Err(_) => continue,
                    },
                };
                files.insert(target.clone(), PeekFile::open(&target, buffer));
            }
            let file = &files[&target];
            let at = |position: &Value| {
                let line = position["line"].as_u64().unwrap_or(0) as usize;
                let character = position["character"].as_u64().unwrap_or(0) as usize;
                let col = lsp::from_lsp_col(file.line(line).chars(), character, encoding);
                (line, col)
            };
            let (start_line, start) = at(&range["start"]);
            let (end_line, end) = at(&range["end"]);
            // A range over lines marks to the end of the first.
            let end = if end_line == start_line {
                end.max(start)
            } else {
                file.line(start_line).chars().count()
            };
            let relative = target
                .strip_prefix(&root)
                .unwrap_or(&target)
                .display()
                .to_string();
            targets.push(PeekTarget {
                path: target,
                relative,
                line: start_line,
                cols: start..end,
            });
        }
        if targets.is_empty() {
            self.message = Some("The targets could not be read".into());
            return;
        }
        // The one asked from first, as VS Code selects it.
        let selected = targets
            .iter()
            .position(|t| t.path == path && t.line == line)
            .filter(|_| kind == PeekKind::References)
            .unwrap_or(0);
        self.peek = None;
        self.location_peek = Some(LocationPeek {
            path,
            line,
            kind,
            targets,
            files,
            selected,
            list_scroll: 0,
        });
        self.focus = Focus::Editor;
    }

    /// Keys while the peek shows: Up / Down (Home, End, pages) pick, Enter
    /// goes, Esc closes. Others close it and go on. Returns whether handled.
    pub(super) fn on_location_peek_key(&mut self, key: KeyEvent) -> bool {
        let Some(peek) = &mut self.location_peek else {
            return false;
        };
        let plain = key.modifiers.difference(KeyModifiers::SHIFT).is_empty();
        match key.code {
            KeyCode::Esc => self.location_peek = None,
            KeyCode::Enter if plain => self.go_to_peeked(),
            KeyCode::Up if plain => peek.select(-1),
            KeyCode::Down if plain => peek.select(1),
            KeyCode::PageUp if plain => peek.select(-10),
            KeyCode::PageDown if plain => peek.select(10),
            KeyCode::Home if plain => peek.select(isize::MIN / 2),
            KeyCode::End if plain => peek.select(isize::MAX / 2),
            _ => {
                self.location_peek = None;
                return false;
            }
        }
        true
    }

    /// Opens the selected target at its symbol and closes the peek.
    pub(super) fn go_to_peeked(&mut self) {
        let Some(peek) = self.location_peek.take() else {
            return;
        };
        let target = peek.target().clone();
        self.open_file(target.path.clone(), true);
        if let Some(ed) = self.workspace.active_mut()
            && ed.buffer.path() == Some(target.path.as_path())
        {
            let line = target.line.min(ed.buffer.len_lines() - 1);
            let start = ed
                .buffer
                .char_idx(line, target.cols.start.min(ed.buffer.line_len(line)));
            let end = ed
                .buffer
                .char_idx(line, target.cols.end.min(ed.buffer.line_len(line)));
            ed.select_range(start..end);
        }
    }

    /// A click on the peek.
    pub(super) fn press_location_peek(&mut self, hit: PeekHit, double: bool) {
        let Some(peek) = &mut self.location_peek else {
            return;
        };
        self.focus = Focus::Editor;
        match hit {
            PeekHit::Row(index) => {
                peek.selected = index.min(peek.targets.len() - 1);
                if double {
                    self.go_to_peeked();
                }
            }
            PeekHit::Code => self.go_to_peeked(),
            PeekHit::Previous => peek.select(-1),
            PeekHit::Next => peek.select(1),
            PeekHit::Close => self.location_peek = None,
        }
    }
}

/// The paths and ranges of `Location`s or `LocationLink`s.
fn ranges_of(result: &Value) -> Vec<(PathBuf, Value)> {
    let list = match result {
        Value::Array(list) => list.clone(),
        Value::Object(_) => vec![result.clone()],
        _ => Vec::new(),
    };
    list.iter()
        .filter_map(|location| {
            let (uri, range) = match location.get("targetUri") {
                Some(uri) => (uri, &location["targetSelectionRange"]),
                None => (&location["uri"], &location["range"]),
            };
            let path = lsp::uri_to_path(uri.as_str()?)?;
            Some((path, range.clone()))
        })
        .collect()
}
