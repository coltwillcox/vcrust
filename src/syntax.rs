//! Syntax highlighting: Sublime grammars (syntect, plus bat's via two-face) on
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
    parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet},
};

use ropey::Rope;

use crate::{
    buffer::Buffer,
    theme::{self, PALETTES, Palette},
};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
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

/// Scope selector, foreground, background, font style.
type Rule = (
    &'static str,
    Option<Color>,
    Option<Color>,
    Option<FontStyle>,
);

/// The theme's `tokenColors`, styled as `synthwave-lowspec.css` does.
fn token_theme(p: &theme::Palette) -> Theme {
    const NONE: Option<FontStyle> = None;
    const PLAIN: Option<FontStyle> = Some(FontStyle::empty());
    const BOLD: Option<FontStyle> = Some(FontStyle::BOLD);
    const ITALIC: Option<FontStyle> = Some(FontStyle::ITALIC);
    let bold_italic = Some(FontStyle::BOLD | FontStyle::ITALIC);
    let underline_italic = Some(FontStyle::UNDERLINE | FontStyle::ITALIC);

    let rules: [Rule; 34] = [
        ("comment", Some(p.comment), None, NONE),
        ("string", Some(p.string), None, NONE),
        ("constant.numeric", Some(p.constant), None, NONE),
        ("constant.language", Some(p.constant), None, NONE),
        (
            "constant.character, constant.other",
            Some(p.constant),
            None,
            NONE,
        ),
        ("variable", None, None, PLAIN),
        ("keyword", Some(p.keyword), None, BOLD),
        ("storage", Some(p.keyword), None, BOLD),
        ("storage.type", Some(p.constant), None, ITALIC),
        (
            "entity.name.class",
            Some(p.function),
            None,
            underline_italic,
        ),
        (
            "entity.other.inherited-class",
            Some(p.function),
            None,
            underline_italic,
        ),
        ("entity.name.function", Some(p.function), None, ITALIC),
        ("variable.parameter", Some(p.fg), None, ITALIC),
        ("entity.name.tag", Some(p.keyword), None, BOLD),
        (
            "entity.other.attribute-name",
            Some(p.function),
            None,
            ITALIC,
        ),
        ("support.function", Some(p.constant), None, PLAIN),
        ("support.constant", Some(p.constant), None, PLAIN),
        (
            "support.type, support.class",
            Some(p.constant),
            None,
            ITALIC,
        ),
        ("support.other.variable", None, None, PLAIN),
        ("invalid", Some(p.function), Some(p.invalid_bg), bold_italic),
        (
            "invalid.deprecated",
            Some(p.function),
            Some(p.string),
            ITALIC,
        ),
        (
            "meta.structure.dictionary.json, string.quoted.double.json",
            Some(p.constant),
            None,
            ITALIC,
        ),
        ("meta.diff, meta.diff.header", Some(p.string), None, NONE),
        ("markup.deleted", Some(p.keyword), Some(p.invalid_bg), NONE),
        ("markup.inserted", Some(p.function), None, ITALIC),
        ("markup.changed", Some(p.string), None, NONE),
        ("variable.language", Some(p.function), None, ITALIC),
        ("heading.1.markdown", Some(p.function), None, bold_italic),
        (
            "punctuation.definition.heading.markdown, entity.name.section.markdown",
            Some(p.function),
            None,
            ITALIC,
        ),
        (
            "punctuation.definition.list.begin.markdown, markup.inline.raw.string.markdown, markup.raw.inline.markdown",
            Some(p.constant),
            None,
            NONE,
        ),
        ("meta.image.inline.markdown", Some(p.string), None, NONE),
        ("markup.bold.markdown", Some(p.fg), None, BOLD),
        ("markup.italic.markdown", Some(p.fg), None, ITALIC),
        ("meta.separator.markdown", Some(p.quiet), None, NONE),
    ];
    // Sublime scopes `fn`, `let`, `struct`, `impl` and primitives as
    // `storage.type`; VS Code calls them keywords.
    let rust_keywords = ("source.rust storage.type", Some(p.keyword), None, BOLD);
    let extra = [
        (
            "punctuation.definition.template-expression.begin, punctuation.definition.template-expression.end",
            Some(p.constant),
        ),
        (
            "variable.other.object, punctuation.accessor, meta.brace.round, variable.other.readwrite, punctuation.separator.comma",
            Some(p.fg),
        ),
    ];

    let scopes = rules
        .into_iter()
        .chain(extra.map(|(selector, fg)| (selector, fg, None, NONE)))
        .chain([rust_keywords])
        .map(|(selector, fg, bg, font_style)| ThemeItem {
            scope: ScopeSelectors::from_str(selector).expect("valid scope selector"),
            style: StyleModifier {
                foreground: fg.map(to_syntect),
                background: bg.map(to_syntect),
                font_style,
            },
        })
        .collect();
    Theme {
        name: None,
        author: None,
        settings: ThemeSettings::default(),
        scopes,
    }
}

fn to_syntect(color: Color) -> highlighting::Color {
    match color {
        Color::Rgb(r, g, b) => highlighting::Color { r, g, b, a: 0xff },
        _ => highlighting::Color::WHITE,
    }
}

fn from_syntect(color: highlighting::Color) -> Color {
    Color::Rgb(color.r, color.g, color.b)
}

/// Only what the theme sets; the rest shows through.
fn to_style(modifier: StyleModifier) -> Style {
    let mut style = Style::new();
    if let Some(fg) = modifier.foreground {
        style = style.fg(from_syntect(fg));
    }
    if let Some(bg) = modifier.background {
        style = style.bg(from_syntect(bg));
    }
    if let Some(font) = modifier.font_style {
        for (flag, m) in [
            (FontStyle::BOLD, Modifier::BOLD),
            (FontStyle::ITALIC, Modifier::ITALIC),
            (FontStyle::UNDERLINE, Modifier::UNDERLINED),
        ] {
            if font.contains(flag) {
                style = style.add_modifier(m);
            }
        }
    }
    style
}

/// A run of chars in one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub len: usize,
    pub style: Style,
}

/// Parser state at a line start.
#[derive(Clone, PartialEq, Eq)]
struct LineState {
    parse: ParseState,
    scopes: ScopeStack,
    /// Open brackets, for pair colors.
    depth: usize,
}

/// A highlighted line, from a worker.
struct Done {
    runs: Vec<Run>,
    brackets: Vec<usize>,
    /// The next line and the state at its start, when it starts a
    /// checkpoint.
    checkpoint: Option<(usize, LineState)>,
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

/// A worker's lines so far, and the state after them; `None` if the grammar
/// failed.
type Batch = Option<(Vec<Done>, LineState)>;

/// A worker highlighting from where the highlighter stopped.
struct Job {
    batches: Receiver<Batch>,
    /// Lines wanted: the worker stops there, unless raised.
    target: Arc<AtomicUsize>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// Counts a running worker.
struct Running;

impl Running {
    fn start() -> Self {
        WORKERS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        WORKERS.fetch_sub(1, Ordering::Relaxed);
    }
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
        let syntaxes: &'static SyntaxSet = &SYNTAXES;
        let name = path.and_then(Path::file_name).and_then(|n| n.to_str());
        let extension = path.and_then(Path::extension).and_then(|e| e.to_str());
        let syntax = name
            .and_then(|n| syntaxes.find_syntax_by_extension(n))
            .or_else(|| extension.and_then(|e| syntaxes.find_syntax_by_extension(e)))
            .or_else(|| {
                extension.and_then(|e| syntaxes.find_syntax_by_extension(&e.to_lowercase()))
            })
            .or_else(|| syntaxes.find_syntax_by_first_line(first_line))
            .filter(|syntax| syntax.name != "Plain Text");
        let start = syntax.map(|syntax| LineState {
            parse: ParseState::new(syntax),
            scopes: ScopeStack::new(),
            depth: 0,
        });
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
        let syntax = SYNTAXES
            .find_syntax_by_token(token)
            .filter(|syntax| syntax.name != "Plain Text")?;
        let start = LineState {
            parse: ParseState::new(syntax),
            scopes: ScopeStack::new(),
            depth: 0,
        };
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

    /// Starts a worker on `text` from the first unhighlighted line, up to
    /// `end`. Returns whether it started. Lines kept from before an edit are
    /// let go: a jump that far doesn't come back to them soon.
    fn start_job(&mut self, text: Rope, end: usize) -> bool {
        let Some(mut state) = self.next.clone() else {
            return false;
        };
        self.stale = None;
        let (tx, batches) = mpsc::channel();
        let target = Arc::new(AtomicUsize::new(end));
        let cancel = Arc::new(AtomicBool::new(false));
        let (wanted, stop) = (Arc::clone(&target), Arc::clone(&cancel));
        let (mut line, palette) = (self.lines.len(), self.palette);
        let running = Running::start();
        let spawned = thread::Builder::new()
            .name("highlight".into())
            .spawn(move || {
                let _running = running;
                let mut done = Vec::new();
                let mut since = Instant::now();
                while line < wanted.load(Ordering::Relaxed).min(text.len_lines()) {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Some((runs, brackets)) = highlight_line(&mut state, &text, line, palette)
                    else {
                        let _ = tx.send(None);
                        BATCHES.fetch_add(1, Ordering::Relaxed);
                        return;
                    };
                    line += 1;
                    let checkpoint = line
                        .is_multiple_of(CHECKPOINT_LINES)
                        .then(|| (line, state.clone()));
                    done.push(Done {
                        runs,
                        brackets,
                        checkpoint,
                    });
                    if done.len() >= BATCH_LINES || since.elapsed() >= BATCH_TIME {
                        let batch = std::mem::take(&mut done);
                        if tx.send(Some((batch, state.clone()))).is_err() {
                            return;
                        }
                        BATCHES.fetch_add(1, Ordering::Relaxed);
                        since = Instant::now();
                    }
                }
                if !done.is_empty() && tx.send(Some((done, state))).is_ok() {
                    BATCHES.fetch_add(1, Ordering::Relaxed);
                }
            });
        // No thread: highlight here, a budget a frame, as before.
        if spawned.is_ok() {
            self.job = Some(Job {
                batches,
                target,
                cancel,
            });
        }
        self.job.is_some()
    }

    /// Takes in the worker's lines; drops it once it has stopped.
    fn take_batches(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        loop {
            match job.batches.try_recv() {
                Ok(Some((lines, next))) => {
                    for done in lines {
                        self.lines.push(done.runs);
                        self.brackets.push(done.brackets);
                        self.checkpoints.extend(done.checkpoint);
                    }
                    self.next = Some(next);
                }
                Ok(None) => return self.grammar_failed(),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    return;
                }
            }
        }
    }
}

/// Highlights a line, advancing `state`: runs and code bracket columns. `None`
/// on grammar failure.
fn highlight_line(
    state: &mut LineState,
    rope: &Rope,
    line: usize,
    palette: usize,
) -> Option<(Vec<Run>, Vec<usize>)> {
    let slice = rope.line(line);
    let mut chars = slice.len_chars();
    // Without its break: `\r\n`, `\n` or `\r`.
    if chars > 0 && matches!(slice.char(chars - 1), '\n' | '\r') {
        chars -= 1;
        if chars > 0 && slice.char(chars) == '\n' && slice.char(chars - 1) == '\r' {
            chars -= 1;
        }
    }
    if chars > MAX_LINE_CHARS {
        let run = Run {
            len: chars,
            style: Style::new(),
        };
        return Some((vec![run], Vec::new()));
    }
    let mut text: String = slice.chars().take(chars).collect();
    text.push('\n');
    let ops = state.parse.parse_line(&text, &SYNTAXES).ok()?;

    let mut runs: Vec<Run> = Vec::new();
    let mut push = |len: usize, style: Style| match runs.last_mut() {
        Some(last) if last.style == style => last.len += len,
        _ if len > 0 => runs.push(Run { len, style }),
        _ => {}
    };

    let mut brackets = Vec::new();
    let mut col = 0;
    let line_end = text.len() - 1;
    let todo_highlights = crate::settings::current().todo_highlights;
    let mut pos = 0;
    let end_op = (line_end, ScopeStackOp::Noop);
    for (at, op) in ops.iter().chain(std::iter::once(&end_op)) {
        let at = (*at).min(line_end);
        if at > pos {
            let segment = &text[pos..at];
            let styler = &STYLERS[palette];
            let style = to_style(styler.style_mod_for_stack(state.scopes.as_slice()));
            let in_text = state
                .scopes
                .as_slice()
                .iter()
                .any(|scope| SCOPES.iter().any(|prefix| prefix.is_prefix_of(*scope)));
            let in_comment = in_text
                && todo_highlights
                && state
                    .scopes
                    .as_slice()
                    .iter()
                    .any(|scope| SCOPES[1].is_prefix_of(*scope));
            if in_comment {
                // TODO, FIXME, HACK and XXX in the accent color.
                let len = segment.chars().count();
                let tag = style
                    .fg(PALETTES[palette].accent)
                    .add_modifier(Modifier::BOLD);
                let mut at = 0;
                for (start, tag_len) in crate::todos::words(segment) {
                    push(start - at, style);
                    push(tag_len, tag);
                    at = start + tag_len;
                }
                push(len - at, style);
                col += len;
            } else if in_text {
                let len = segment.chars().count();
                push(len, style);
                col += len;
            } else {
                for c in segment.chars() {
                    if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') {
                        brackets.push(col);
                    }
                    push(
                        1,
                        bracket_style(c, &mut state.depth, style, PALETTES[palette]),
                    );
                    col += 1;
                }
            }
            pos = at;
        }
        state.scopes.apply(op).ok()?;
    }
    Some((runs, brackets))
}

/// Colors `()`, `[]`, `{}` by depth.
fn bracket_style(c: char, depth: &mut usize, style: Style, palette: &Palette) -> Style {
    let colors = &palette.brackets;
    match c {
        '(' | '[' | '{' => {
            let color = colors[*depth % colors.len()];
            *depth += 1;
            style.fg(color)
        }
        ')' | ']' | '}' => match depth.checked_sub(1) {
            Some(d) => {
                *depth = d;
                style.fg(colors[d % colors.len()])
            }
            None => style.fg(palette.bracket_unexpected),
        },
        _ => style,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn highlight(name: &str, text: &str) -> (Highlighter, Buffer) {
        let buffer = Buffer::from_str(text);
        let mut hl = Highlighter::new(Some(Path::new(name)), "");
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(hl.highlight_until(&buffer, usize::MAX, deadline));
        (hl, buffer)
    }

    /// Highlights to `end` as frames would, a worker taking the long way.
    fn highlight_in_frames(hl: &mut Highlighter, buffer: &Buffer, end: usize) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let frame = Instant::now() + Duration::from_millis(15);
            let done = hl.highlight_until(buffer, end, frame);
            if done && hl.job.is_none() && hl.lines.len() >= end.min(buffer.len_lines()) {
                return;
            }
            assert!(Instant::now() < deadline, "highlighting never finished");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Rust of `lines` lines, a block comment and a raw string crossing many.
    fn long_rust(lines: usize) -> String {
        let mut text = String::new();
        for i in 0..lines / 4 {
            match i % 50 {
                10 => text.push_str("/* a comment\n   across\n   lines */\nfn f() {}\n"),
                20 => text.push_str("let s = r#\"raw\n{ not code }\n\"#;\nlet t = (1, [2]);\n"),
                _ => text.push_str(&format!(
                    "fn f{i}(x: u32) -> u32 {{\n    // {i}\n    x + \"{i}\".len() as u32\n}}\n"
                )),
            }
        }
        text
    }

    /// Fresh highlighting of `buffer`, all of it.
    fn fresh(buffer: &Buffer) -> Highlighter {
        let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
        let deadline = Instant::now() + Duration::from_secs(20);
        assert!(hl.highlight_here(buffer.rope(), buffer.len_lines(), deadline));
        hl
    }

    /// Takes `buffer`'s edits as the editor does, and highlights it all.
    fn catch_up(hl: &mut Highlighter, buffer: &mut Buffer) {
        if let Some((from, tail)) = buffer.take_changed() {
            hl.edited(from, tail, buffer.len_lines());
        }
        let end = buffer.len_lines();
        let deadline = Instant::now() + Duration::from_secs(20);
        while !hl.highlight_until(buffer, end, deadline) || hl.lines.len() < end {
            assert!(Instant::now() < deadline, "highlighting never finished");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Same runs, code brackets and checkpoint states as fresh highlighting.
    fn assert_as_fresh(hl: &Highlighter, buffer: &Buffer, what: &str) {
        let fresh = fresh(buffer);
        assert_eq!(hl.lines.len(), fresh.lines.len(), "{what}");
        for line in 0..fresh.lines.len() {
            assert_eq!(hl.line(line), fresh.line(line), "{what}: line {line}");
            assert_eq!(
                hl.code_brackets(line),
                fresh.code_brackets(line),
                "{what}: line {line}"
            );
        }
        // One pass, stopping at each checkpoint to compare.
        let mut probe = Highlighter::new(Some(Path::new("a.rs")), "");
        let far = Instant::now() + Duration::from_secs(20);
        for (at, state) in &hl.checkpoints {
            probe.highlight_here(buffer.rope(), *at, far);
            assert!(
                probe.next.as_ref() == Some(state),
                "{what}: checkpoint at {at}"
            );
        }
        assert!(hl.next == fresh.next, "{what}: next");
    }

    #[test]
    fn typing_rehighlights_only_up_to_where_the_old_highlighting_resumes() {
        let mut buffer = Buffer::from_str(&long_rust(2000));
        let mut hl = fresh(&buffer);
        let before = hl.parsed;
        let at = buffer.char_idx(1000, 3);
        buffer.insert(at, "x");
        catch_up(&mut hl, &mut buffer);
        let parsed = hl.parsed - before;
        assert!(
            parsed <= 2 * CHECKPOINT_LINES,
            "{parsed} lines highlighted again"
        );
        assert_as_fresh(&hl, &buffer, "a char typed");

        // A new line moves the rest down a line, its highlighting with it.
        let before = hl.parsed;
        buffer.insert(at, "\n");
        catch_up(&mut hl, &mut buffer);
        assert!(hl.parsed - before <= 2 * CHECKPOINT_LINES);
        assert_as_fresh(&hl, &buffer, "a line added");
        let before = hl.parsed;
        buffer.remove(at..buffer.char_idx(1003, 0));
        catch_up(&mut hl, &mut buffer);
        assert!(hl.parsed - before <= 2 * CHECKPOINT_LINES);
        assert_as_fresh(&hl, &buffer, "lines removed");
    }

    #[test]
    fn an_edit_that_changes_what_follows_rehighlights_it_all() {
        let mut buffer = Buffer::from_str(&long_rust(400));
        let mut hl = fresh(&buffer);
        let at = buffer.char_idx(100, 0);
        buffer.insert(at, "/*");
        catch_up(&mut hl, &mut buffer);
        assert_as_fresh(&hl, &buffer, "a comment opened");
        buffer.remove(at..at + 2);
        catch_up(&mut hl, &mut buffer);
        assert_as_fresh(&hl, &buffer, "and closed");
    }

    #[test]
    fn random_edits_highlight_as_fresh() {
        // Edits that change the parser's state, between ones that don't.
        const PIECES: &[&str] = &[
            "x",
            "\n",
            "\n\n",
            "/*",
            "*/",
            "\"",
            "r#\"",
            "\"#",
            "{",
            "}",
            "// c",
            " ",
            "\r\n",
            "\r",
            "fn g() {\n}\n",
        ];
        let mut seed: u64 = 0x5eed;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut buffer = Buffer::from_str(&long_rust(200));
        let mut hl = fresh(&buffer);
        for round in 0..60 {
            // Sometimes several edits between frames, as multiple carets make.
            for _ in 0..1 + next(3) {
                let len = buffer.len_chars();
                let at = next(len + 1);
                if next(3) == 0 && at < len {
                    buffer.remove(at..(at + 1 + next(40)).min(len));
                } else {
                    buffer.insert(at, PIECES[next(PIECES.len())]);
                }
            }
            catch_up(&mut hl, &mut buffer);
            assert_as_fresh(&hl, &buffer, &format!("round {round}"));
        }
    }

    #[test]
    fn a_worker_highlights_far_ahead_as_on_the_spot() {
        let text = long_rust(4000);
        let buffer = Buffer::from_str(&text);
        let end = buffer.len_lines();
        let mut here = Highlighter::new(Some(Path::new("a.rs")), "");
        assert!(here.highlight_here(buffer.rope(), end, Instant::now() + Duration::from_secs(20)));

        let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
        // Far ahead: left to a worker, no frame waits for it.
        assert!(hl.highlight_until(&buffer, end, Instant::now()));
        assert!(hl.job.is_some());
        highlight_in_frames(&mut hl, &buffer, end);
        assert_eq!(hl.lines.len(), here.lines.len());
        for line in 0..end {
            assert_eq!(hl.line(line), here.line(line), "line {line}");
            assert_eq!(
                hl.code_brackets(line),
                here.code_brackets(line),
                "line {line}"
            );
        }
        assert_eq!(hl.checkpoints.len(), here.checkpoints.len());
    }

    #[test]
    fn an_edit_stops_the_worker_and_highlighting_starts_again_from_it() {
        let text = long_rust(4000);
        let mut buffer = Buffer::from_str(&text);
        let end = buffer.len_lines();
        let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
        assert!(hl.highlight_until(&buffer, end, Instant::now()));
        // An edit early on opens a block comment over the rest.
        buffer.insert(buffer.char_idx(5, 0), "/*");
        hl.invalidate_from(5);
        assert!(hl.job.is_none(), "stopped");
        highlight_in_frames(&mut hl, &buffer, end + 1);

        let mut here = Highlighter::new(Some(Path::new("a.rs")), "");
        let lines = buffer.len_lines();
        assert!(here.highlight_here(
            buffer.rope(),
            lines,
            Instant::now() + Duration::from_secs(20)
        ));
        for line in 0..lines {
            assert_eq!(hl.line(line), here.line(line), "line {line}");
        }
    }

    /// Style per char of a line.
    fn styles(hl: &Highlighter, line: usize) -> Vec<Style> {
        hl.line(line)
            .unwrap()
            .iter()
            .flat_map(|run| std::iter::repeat_n(run.style, run.len))
            .collect()
    }

    #[test]
    fn token_colors_are_the_palettes() {
        let mut palette = theme::SYNTHWAVE.clone();
        palette.comment = Color::Rgb(1, 2, 3);
        let styler_theme = token_theme(&palette);
        let styler = highlighting::Highlighter::new(&styler_theme);
        let scopes = ScopeStack::from_str("source.rust comment.line").unwrap();
        let style = to_style(styler.style_mod_for_stack(scopes.as_slice()));
        assert_eq!(style.fg, Some(Color::Rgb(1, 2, 3)));
    }

    #[test]
    fn another_theme_styles_the_lines_again() {
        let (mut hl, buffer) = highlight("a.rs", "// one\nfn two() {}\n");
        assert_eq!(hl.lines.len(), 3);
        // Pretend another palette.
        hl.palette = usize::MAX;
        hl.lines[0].clear();
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(hl.highlight_until(&buffer, 1, deadline));
        assert_eq!(hl.palette, theme::index());
        assert!(
            styles(&hl, 0)
                .iter()
                .all(|s| s.fg == Some(theme::palette().comment))
        );
    }

    #[test]
    fn picks_grammars_by_name_extension_and_first_line() {
        let name = |path: &str, first: &str| {
            Highlighter::new(Some(Path::new(path)), first)
                .syntax_name()
                .map(str::to_owned)
        };
        assert_eq!(name("main.rs", "").as_deref(), Some("Rust"));
        assert_eq!(name("Cargo.toml", "").as_deref(), Some("TOML"));
        assert_eq!(name("Makefile", "").as_deref(), Some("Makefile"));
        assert_eq!(
            name("run", "#!/bin/bash").as_deref(),
            Some("Bourne Again Shell (bash)")
        );
        assert_eq!(name("notes.txt", ""), None, "plain text is not highlighted");
    }

    #[test]
    fn rust_tokens_get_theme_colors() {
        let (hl, buffer) = highlight("a.rs", "// hi\nfn main() { let s = \"x\"; }\n");
        let comment = styles(&hl, 0);
        assert_eq!(comment.len(), buffer.line_len(0));
        assert!(
            comment
                .iter()
                .all(|s| s.fg == Some(theme::palette().comment))
        );

        let code = styles(&hl, 1);
        assert_eq!(code.len(), buffer.line_len(1), "runs cover the line");
        assert_eq!(code[0].fg, Some(theme::palette().keyword), "fn");
        assert_eq!(code[3].fg, Some(theme::palette().function), "main");
        assert!(code[3].add_modifier.contains(Modifier::ITALIC));
        let quote = "fn main() { let s = ".len();
        assert_eq!(code[quote].fg, Some(theme::palette().border), "string");
    }

    #[test]
    fn brackets_colored_by_depth_outside_strings() {
        let (hl, _) = highlight("a.rs", "f(a[0], \"(\");\n}\n");
        let s = styles(&hl, 0);
        assert_eq!(s[1].fg, Some(theme::palette().brackets[0]), "(");
        assert_eq!(s[3].fg, Some(theme::palette().brackets[1]), "[");
        assert_eq!(s[5].fg, Some(theme::palette().brackets[1]), "]");
        assert_eq!(s[9].fg, Some(theme::palette().border), "( inside a string");
        assert_eq!(s[11].fg, Some(theme::palette().brackets[0]), ")");
        assert_eq!(
            styles(&hl, 1)[0].fg,
            Some(theme::palette().bracket_unexpected)
        );
    }

    #[test]
    fn edits_rehighlight_from_the_changed_line() {
        let (mut hl, mut buffer) = highlight("a.rs", "let a = 1;\nlet b = 2;\n");
        buffer.insert(0, "/* ");
        hl.invalidate_from(buffer.take_changed().unwrap().0);
        assert!(hl.line(0).is_none() && hl.line(1).is_none());
        assert!(hl.next.is_some(), "resumes from the first checkpoint");
        let deadline = Instant::now() + Duration::from_secs(10);
        hl.highlight_until(&buffer, 3, deadline);
        assert!(
            styles(&hl, 1)
                .iter()
                .all(|s| s.fg == Some(theme::palette().comment)),
            "the opened block comment runs on"
        );
    }

    #[test]
    fn invalidation_resumes_from_the_checkpoint_before_the_edit() {
        let text = "let a = 1;\n".repeat(40);
        let (mut hl, mut buffer) = highlight("a.rs", &text);
        assert_eq!(hl.checkpoints.len(), 3, "lines 0, 16 and 32");
        let at = buffer.char_idx(20, 0);
        buffer.insert(at, "/* ");
        hl.invalidate_from(buffer.take_changed().unwrap().0);
        assert_eq!(hl.lines.len(), 16);
        assert_eq!(hl.checkpoints.len(), 2);
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(hl.highlight_until(&buffer, 41, deadline));
        assert!(
            styles(&hl, 19)
                .iter()
                .any(|s| s.fg == Some(theme::palette().keyword))
        );
        assert!(
            styles(&hl, 21)
                .iter()
                .all(|s| s.fg == Some(theme::palette().comment))
        );
    }
}
