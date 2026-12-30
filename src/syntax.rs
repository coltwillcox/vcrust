//! Syntax highlighting: Sublime grammars (syntect, plus bat's via two-face, and
//! our own for Blood) on
//! a pure-Rust regex engine, themed token colors, and bracket pair colors. Lazy
//! and incremental: only as far as the view needs, with checkpointed states;
//! edits restart from the changed line. A short way ahead is highlighted on the
//! spot; further (a jump deep into a big file) a worker thread highlights a
//! snapshot and the lines come in as it goes, the editor staying responsive.

use std::{
    path::Path,
    str::FromStr,
    sync::{
        Arc, LazyLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use ratatui::style::{Color, Modifier, Style};
use syntect::{
    highlighting::{
        self, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
    },
    parsing::{
        ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxDefinition, SyntaxReference, SyntaxSet,
        SyntaxSetBuilder,
    },
};

use ropey::Rope;

use crate::{
    buffer::Buffer,
    theme::{self, PALETTES, Palette},
};

mod line;
mod semantic;
#[cfg(test)]
mod tests;
mod tokens;
mod worker;

use line::*;
pub use semantic::{overlay, semantic_style};
use tokens::*;
use worker::*;

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
/// Grammars of our own, apart: adding to bat's would link them all again.
static OWN_SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(|| {
    let blood = include_str!("syntax/blood.sublime-syntax");
    let mut own = SyntaxSetBuilder::new();
    own.add(SyntaxDefinition::load_from_str(blood, true, None).expect("a valid grammar"));
    own.build()
});
/// Token colors per palette, in syntect's form.
static THEMES: LazyLock<Vec<Theme>> =
    LazyLock::new(|| theme::PALETTES.iter().map(|p| token_theme(p)).collect());
static STYLERS: LazyLock<Vec<highlighting::Highlighter<'static>>> =
    LazyLock::new(|| THEMES.iter().map(highlighting::Highlighter::new).collect());
static SCOPES: LazyLock<[Scope; 2]> = LazyLock::new(|| {
    [
        Scope::new("string").unwrap(),
        Scope::new("comment").unwrap(),
    ]
});

/// Longer lines are not highlighted (`editor.maxTokenizationLineLength`).
const MAX_LINE_CHARS: usize = 20_000;

/// Checkpoint interval: edits re-highlight from the prior checkpoint.
const CHECKPOINT_LINES: usize = 16;

/// Lines ahead of the last highlighted one done on the spot; further, a
/// worker does them.
const SYNC_LINES: usize = 200;

/// A worker sends what it has after this many lines or this long.
const BATCH_LINES: usize = 256;
const BATCH_TIME: Duration = Duration::from_millis(10);

/// Workers running.
static WORKERS: AtomicUsize = AtomicUsize::new(0);
/// Batches sent by workers, ever.
static BATCHES: AtomicU64 = AtomicU64::new(0);

/// Whether a worker is highlighting.
pub fn busy() -> bool {
    WORKERS.load(Ordering::Relaxed) > 0
}

/// Counts workers' batches: a change means lines to show.
pub fn progress() -> u64 {
    BATCHES.load(Ordering::Relaxed)
}

/// A run of chars in one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub len: usize,
    pub style: Style,
}

/// Which set a grammar is of: its parser needs the same.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grammars {
    Bundled,
    Own,
}

impl Grammars {
    fn set(self) -> &'static SyntaxSet {
        match self {
            Self::Bundled => &SYNTAXES,
            Self::Own => &OWN_SYNTAXES,
        }
    }

    /// The first grammar `find` finds, ours first.
    fn find(
        find: impl Fn(&'static SyntaxSet) -> Option<&'static SyntaxReference>,
    ) -> Option<(Self, &'static SyntaxReference)> {
        [Self::Own, Self::Bundled]
            .into_iter()
            .find_map(|grammars| Some((grammars, find(grammars.set())?)))
            .filter(|(_, syntax)| syntax.name != "Plain Text")
    }
}

/// Parser state at a line start.
#[derive(Clone, PartialEq, Eq)]
struct LineState {
    grammars: Grammars,
    parse: ParseState,
    scopes: ScopeStack,
    /// Open brackets, for pair colors.
    depth: usize,
}

impl LineState {
    /// At the start of a text in `syntax`, of `grammars`.
    fn start(grammars: Grammars, syntax: &SyntaxReference) -> Self {
        Self {
            grammars,
            parse: ParseState::new(syntax),
            scopes: ScopeStack::new(),
            depth: 0,
        }
    }
}

/// What was highlighted below an edit, kept until highlighting from the edit
/// meets it again: when the parser's state at one of its checkpoints is as
/// before, the rest is as before too, moved by the lines added or removed.
struct Stale {
    /// Where its lines started.
    from: usize,
    /// Lines added (negative: removed) by the edit.
    shift: isize,
    /// The first line, in the new text, the edit left alone.
    untouched: usize,
    lines: Vec<Vec<Run>>,
    brackets: Vec<Vec<usize>>,
    /// Checkpoints in lines the edit left alone, at their old lines.
    checkpoints: Vec<(usize, LineState)>,
    /// State after its last line.
    next: Option<LineState>,
}

pub struct Highlighter {
    syntax: Option<&'static SyntaxReference>,
    /// States at line starts, line 0 first, about every [`CHECKPOINT_LINES`]
    /// lines of those highlighted.
    checkpoints: Vec<(usize, LineState)>,
    /// State at the first unhighlighted line.
    next: Option<LineState>,
    lines: Vec<Vec<Run>>,
    /// Per line, columns of code brackets (not in strings or comments), for
    /// matching.
    brackets: Vec<Vec<usize>>,
    /// Palette used; a theme change restyles.
    palette: usize,
    /// `vcrust.todoHighlights` when styled; a change restyles.
    todos: bool,
    /// The worker highlighting further, if any.
    job: Option<Job>,
    /// Lines below the last edit, highlighted before it.
    stale: Option<Stale>,
    /// Lines in the text last highlighted, to tell what an edit added.
    text_lines: usize,
    /// Lines highlighted on this thread, ever: tests check how few an edit
    /// takes.
    #[cfg(test)]
    parsed: usize,
}

impl Highlighter {
    /// Picks the grammar by file name, extension, then first line (`#!/bin/sh`,
    /// `<?xml`). None: no highlighting.
    pub fn new(path: Option<&Path>, first_line: &str) -> Self {
        let name = path.and_then(Path::file_name).and_then(|n| n.to_str());
        let extension = path.and_then(Path::extension).and_then(|e| e.to_str());
        let found = Grammars::find(|syntaxes| {
            name.and_then(|n| syntaxes.find_syntax_by_extension(n))
                .or_else(|| extension.and_then(|e| syntaxes.find_syntax_by_extension(e)))
                .or_else(|| {
                    extension.and_then(|e| syntaxes.find_syntax_by_extension(&e.to_lowercase()))
                })
                .or_else(|| syntaxes.find_syntax_by_first_line(first_line))
        });
        let start = found.map(|(grammars, syntax)| LineState::start(grammars, syntax));
        let syntax = found.map(|(_, syntax)| syntax);
        Self {
            syntax,
            checkpoints: start.clone().map(|state| (0, state)).into_iter().collect(),
            next: start,
            lines: Vec::new(),
            brackets: Vec::new(),
            palette: theme::index(),
            todos: crate::settings::current().todo_highlights,
            job: None,
            stale: None,
            text_lines: 0,
            #[cfg(test)]
            parsed: 0,
        }
    }

    /// Highlights `code` in the language a code fence names (`rust`, `sh`,
    /// `json`): runs per line. `None` without a grammar for it.
    pub fn code(language: &str, code: &str) -> Option<Vec<Vec<Run>>> {
        let token = language.split([' ', ',', '{']).next().unwrap_or_default();
        let (grammars, syntax) = Grammars::find(|syntaxes| syntaxes.find_syntax_by_token(token))?;
        let start = LineState::start(grammars, syntax);
        let mut highlighter = Self {
            syntax: Some(syntax),
            checkpoints: vec![(0, start.clone())],
            next: Some(start),
            lines: Vec::new(),
            brackets: Vec::new(),
            palette: theme::index(),
            todos: crate::settings::current().todo_highlights,
            job: None,
            stale: None,
            text_lines: 0,
            #[cfg(test)]
            parsed: 0,
        };
        let buffer = Buffer::from_str(code);
        let lines = buffer.len_lines();
        let deadline = Instant::now() + std::time::Duration::from_millis(200);
        // On the spot, however long: the preview draws it once.
        highlighter.highlight_here(buffer.rope(), lines, deadline);
        highlighter.syntax?;
        Some(
            (0..lines)
                .map(|line| highlighter.line(line).unwrap_or_default().to_vec())
                .collect(),
        )
    }

    /// Grammar name, e.g. `Rust`.
    pub fn syntax_name(&self) -> Option<&str> {
        self.syntax.map(|syntax| syntax.name.as_str())
    }

    /// Code bracket columns; `None` if unknown (not yet highlighted or no
    /// grammar: all brackets count).
    pub fn code_brackets(&self, line: usize) -> Option<&[usize]> {
        self.syntax?;
        self.brackets.get(line).map(Vec::as_slice)
    }

    /// Lines highlighted so far.
    pub fn highlighted(&self) -> usize {
        self.lines.len()
    }

    /// Whether highlighting up to `end` of `buffer` is left to do: lines
    /// short of it, or all of them in a theme no longer current.
    pub fn pending(&self, buffer: &Buffer, end: usize) -> bool {
        let todos = crate::settings::current().todo_highlights;
        let restyle = self.palette != theme::index() || self.todos != todos;
        let short = self.lines.len() < end.min(buffer.len_lines()) && self.next.is_some();
        self.syntax.is_some() && (restyle || short)
    }

    /// Runs of a highlighted line.
    pub fn line(&self, line: usize) -> Option<&[Run]> {
        self.lines.get(line).map(Vec::as_slice)
    }

    /// Forgets lines from `line`, back to the checkpoint at or before it. A
    /// worker stops, its text out of date.
    pub fn invalidate_from(&mut self, line: usize) {
        self.job = None;
        self.stale = None;
        let Some(k) = self.checkpoint_before(line) else {
            return;
        };
        let at = self.checkpoints[k].0;
        self.checkpoints.truncate(k + 1);
        self.lines.truncate(at);
        self.brackets.truncate(at);
        self.next = Some(self.checkpoints[k].1.clone());
    }

    /// Lines `from` and on were edited, up to `tail` lines before the end of
    /// the text, which now has `lines` lines: highlighting restarts at the
    /// edit and, once back in step with what it found before, keeps the rest.
    pub fn edited(&mut self, from: usize, tail: usize, lines: usize) {
        self.job = None;
        self.stale = None;
        let shift = lines as isize - self.text_lines as isize;
        let old_untouched = self.text_lines.saturating_sub(tail);
        self.text_lines = lines;
        let Some(k) = self.checkpoint_before(from) else {
            return;
        };
        let at = self.checkpoints[k].0;
        let mut old = (
            self.lines.split_off(at),
            self.brackets.split_off(at),
            self.checkpoints.split_off(k + 1),
        );
        old.2.retain(|(line, _)| *line >= old_untouched);
        self.stale = Some(Stale {
            from: at,
            shift,
            untouched: lines.saturating_sub(tail),
            lines: old.0,
            brackets: old.1,
            checkpoints: old.2,
            next: self.next.replace(self.checkpoints[k].1.clone()),
        });
    }

    /// Index of the checkpoint at or before `line`, if highlighted that far.
    fn checkpoint_before(&self, line: usize) -> Option<usize> {
        if line >= self.lines.len() || self.checkpoints.is_empty() {
            return None;
        }
        Some(self.checkpoints.partition_point(|(at, _)| *at <= line) - 1)
    }

    /// After highlighting up to `line`, whose start is in `state`: the lines
    /// before the edit are met again if `state` is as it was there, and their
    /// highlighting is taken back. Returns whether they were.
    fn rejoin(&mut self, line: usize, state: &LineState) -> bool {
        let Some(stale) = &self.stale else {
            return false;
        };
        let old = line as isize - stale.shift;
        // Past what was highlighted, or past every checkpoint: no meeting.
        let last = stale.checkpoints.last().map(|(at, _)| *at as isize);
        if last.is_none_or(|last| old > last) {
            self.stale = None;
            return false;
        }
        if line < stale.untouched {
            return false;
        }
        let Ok(i) = stale
            .checkpoints
            .binary_search_by_key(&old, |(at, _)| *at as isize)
        else {
            return false;
        };
        if stale.checkpoints[i].1 != *state {
            return false;
        }
        let Some(mut stale) = self.stale.take() else {
            return false;
        };
        let skip = old as usize - stale.from;
        self.lines.extend(stale.lines.drain(skip..));
        self.brackets.extend(stale.brackets.drain(skip..));
        let moved = |(at, state): (usize, LineState)| ((at as isize + stale.shift) as usize, state);
        if self.checkpoints.last().is_none_or(|(at, _)| *at < line) {
            self.checkpoints.push((line, state.clone()));
        }
        self.checkpoints
            .extend(stale.checkpoints.drain(i + 1..).map(moved));
        self.next = stale.next;
        true
    }

    /// Highlights up to `end` (exclusive) until `deadline`. Returns whether
    /// done, or left to a worker ([`busy`]): `false` asks for another frame
    /// at once.
    pub fn highlight_until(&mut self, buffer: &Buffer, end: usize, deadline: Instant) -> bool {
        // Theme changed: restyle (parser states don't depend on it).
        let todos = crate::settings::current().todo_highlights;
        if self.palette != theme::index() || self.todos != todos {
            (self.palette, self.todos) = (theme::index(), todos);
            self.invalidate_from(0);
        }
        self.text_lines = buffer.len_lines();
        self.take_batches();
        let end = end.min(buffer.len_lines());
        if self.lines.len() >= end || self.next.is_none() {
            return true;
        }
        if let Some(job) = &self.job {
            job.target.fetch_max(end, Ordering::Relaxed);
            return true;
        }
        // After an edit, here: highlighting soon meets what it found before.
        let near = end - self.lines.len() <= SYNC_LINES || self.stale.is_some();
        if near || !self.start_job(buffer.rope().clone(), end) {
            return self.highlight_here(buffer.rope(), end, deadline);
        }
        true
    }

    /// Highlights up to `end` on this thread until `deadline`. Returns
    /// whether done.
    fn highlight_here(&mut self, text: &Rope, end: usize, deadline: Instant) -> bool {
        self.text_lines = text.len_lines();
        let palette = self.palette;
        while self.lines.len() < end {
            let Some(mut state) = self.next.take() else {
                return true;
            };
            let line = self.lines.len();
            let Some((runs, brackets)) = highlight_line(&mut state, text, line, palette) else {
                self.grammar_failed();
                return true;
            };
            self.lines.push(runs);
            self.brackets.push(brackets);
            #[cfg(test)]
            {
                self.parsed += 1;
            }
            let line = self.lines.len();
            if self.rejoin(line, &state) {
                continue;
            }
            if line.is_multiple_of(CHECKPOINT_LINES) {
                self.checkpoints.push((line, state.clone()));
            }
            self.next = Some(state);
            if Instant::now() >= deadline {
                return self.lines.len() >= end;
            }
        }
        true
    }

    /// Grammar failed (likely an unsupported regex): show plain.
    fn grammar_failed(&mut self) {
        self.syntax = None;
        self.job = None;
        self.stale = None;
        self.next = None;
        self.checkpoints.clear();
        self.lines.clear();
        self.brackets.clear();
    }
}
