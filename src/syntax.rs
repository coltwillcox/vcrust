//! Syntax highlighting: Sublime Text grammars (syntect, with bat's extra
//! syntaxes from two-face) run by a pure-Rust regex engine, colored with the
//! theme's token colors, plus VS Code's bracket pair colorization.
//!
//! Highlighting is lazy and incremental: lines are highlighted only as far as
//! the view needs, the state at each line start is kept, and an edit
//! restarts from the line it changed.

use std::{path::Path, str::FromStr, sync::LazyLock, time::Instant};

use ratatui::style::{Color, Modifier, Style};
use syntect::{
    highlighting::{
        self, FontStyle, ScopeSelectors, StyleModifier, Theme, ThemeItem, ThemeSettings,
    },
    parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxReference, SyntaxSet},
};

use crate::{buffer::Buffer, theme};

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);
/// Each palette's token colors, as syntect takes them, and what styles a
/// line's scopes with them.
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

/// Longer lines are not highlighted (VS Code's
/// `editor.maxTokenizationLineLength`).
const MAX_LINE_CHARS: usize = 20_000;

/// Parser states are kept at every this many lines: an edit re-highlights
/// from the checkpoint before it, and memory stays small.
const CHECKPOINT_LINES: usize = 16;

/// A scope selector with its foreground, background and font style.
type Rule = (
    &'static str,
    Option<Color>,
    Option<Color>,
    Option<FontStyle>,
);

/// The theme's `tokenColors` with the colors and italics of
/// `synthwave-lowspec.css`, which restyles them by color class.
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
    // Sublime's Rust grammar files `fn`, `let`, `struct` and `impl` (and
    // primitive types, which share the scope) under `storage.type`; VS Code's
    // grammar calls them keywords.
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

/// Only what the theme sets: the default foreground and the editor's
/// background glow show through elsewhere.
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

/// A stretch of a line's chars in one style.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run {
    pub len: usize,
    pub style: Style,
}

/// The parser state at the start of a line.
#[derive(Clone)]
struct LineState {
    parse: ParseState,
    scopes: ScopeStack,
    /// Open brackets, for bracket pair colors.
    depth: usize,
}

pub struct Highlighter {
    syntax: Option<&'static SyntaxReference>,
    /// `checkpoints[k]` is the state at the start of line
    /// `k * CHECKPOINT_LINES`, for every such line highlighted so far.
    checkpoints: Vec<LineState>,
    /// The state at the start of the first line not highlighted yet.
    next: Option<LineState>,
    lines: Vec<Vec<Run>>,
    /// For each highlighted line, the columns of its brackets that are code
    /// (not in strings or comments), for bracket matching.
    brackets: Vec<Vec<usize>>,
    /// The palette the lines were styled with: another theme, and they are
    /// styled again.
    palette: usize,
}

impl Highlighter {
    /// Picks the grammar from the file name, then the extension, then the
    /// first line (`#!/bin/sh`, `<?xml`). Without one, nothing is highlighted.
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
            checkpoints: start.clone().into_iter().collect(),
            next: start,
            lines: Vec::new(),
            brackets: Vec::new(),
            palette: theme::index(),
        }
    }

    /// The grammar's name, as `Rust` or `Bourne Again Shell (bash)`.
    pub fn syntax_name(&self) -> Option<&str> {
        self.syntax.map(|syntax| syntax.name.as_str())
    }

    /// The columns of a line's brackets that are code: `None` where it is
    /// not known (the line is not highlighted yet, or there is no grammar,
    /// and then every bracket counts).
    pub fn code_brackets(&self, line: usize) -> Option<&[usize]> {
        self.syntax?;
        self.brackets.get(line).map(Vec::as_slice)
    }

    /// The styled runs of a highlighted line.
    pub fn line(&self, line: usize) -> Option<&[Run]> {
        self.lines.get(line).map(Vec::as_slice)
    }

    /// Forgets lines from `line` on (they changed), back to the checkpoint
    /// at or before it.
    pub fn invalidate_from(&mut self, line: usize) {
        if line >= self.lines.len() {
            return;
        }
        let k = line / CHECKPOINT_LINES;
        self.checkpoints.truncate(k + 1);
        self.lines.truncate(k * CHECKPOINT_LINES);
        self.brackets.truncate(k * CHECKPOINT_LINES);
        self.next = self.checkpoints.get(k).cloned();
    }

    /// Highlights lines up to `end` (exclusive), stopping at `deadline`.
    /// Returns whether `end` was reached.
    pub fn highlight_until(&mut self, buffer: &Buffer, end: usize, deadline: Instant) -> bool {
        // Another theme: every line styled again (the parser's states do
        // not depend on it).
        if self.palette != theme::index() {
            self.palette = theme::index();
            self.invalidate_from(0);
        }
        let end = end.min(buffer.len_lines());
        while self.lines.len() < end {
            let Some(mut state) = self.next.take() else {
                return true;
            };
            let line = self.lines.len();
            let (runs, brackets) = match highlight_line(&mut state, buffer, line) {
                Some(line) => line,
                None => {
                    // The grammar failed (an unsupported regex, most likely):
                    // show the file plain.
                    self.syntax = None;
                    self.checkpoints.clear();
                    self.lines.clear();
                    self.brackets.clear();
                    return true;
                }
            };
            self.lines.push(runs);
            self.brackets.push(brackets);
            if self.lines.len().is_multiple_of(CHECKPOINT_LINES) {
                self.checkpoints.push(state.clone());
            }
            self.next = Some(state);
            if Instant::now() >= deadline {
                return self.lines.len() >= end;
            }
        }
        true
    }
}

/// Highlights one line, advancing `state` past it: its runs, and the
/// columns of its code brackets. `None` if the grammar fails.
fn highlight_line(
    state: &mut LineState,
    buffer: &Buffer,
    line: usize,
) -> Option<(Vec<Run>, Vec<usize>)> {
    let chars = buffer.line_len(line);
    if chars > MAX_LINE_CHARS {
        let run = Run {
            len: chars,
            style: Style::new(),
        };
        return Some((vec![run], Vec::new()));
    }
    let mut text: String = buffer.line_chars(line).collect();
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
    let mut pos = 0;
    let end_op = (line_end, ScopeStackOp::Noop);
    for (at, op) in ops.iter().chain(std::iter::once(&end_op)) {
        let at = (*at).min(line_end);
        if at > pos {
            let segment = &text[pos..at];
            let styler = &STYLERS[theme::index()];
            let style = to_style(styler.style_mod_for_stack(state.scopes.as_slice()));
            let in_text = state
                .scopes
                .as_slice()
                .iter()
                .any(|scope| SCOPES.iter().any(|prefix| prefix.is_prefix_of(*scope)));
            if in_text {
                let len = segment.chars().count();
                push(len, style);
                col += len;
            } else {
                for c in segment.chars() {
                    if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') {
                        brackets.push(col);
                    }
                    push(1, bracket_style(c, &mut state.depth, style));
                    col += 1;
                }
            }
            pos = at;
        }
        state.scopes.apply(op).ok()?;
    }
    Some((runs, brackets))
}

/// Bracket pair colorization: `()`, `[]` and `{}` colored by nesting depth.
fn bracket_style(c: char, depth: &mut usize, style: Style) -> Style {
    match c {
        '(' | '[' | '{' => {
            let color = theme::palette().brackets[*depth % theme::palette().brackets.len()];
            *depth += 1;
            style.fg(color)
        }
        ')' | ']' | '}' => match depth.checked_sub(1) {
            Some(d) => {
                *depth = d;
                style.fg(theme::palette().brackets[d % theme::palette().brackets.len()])
            }
            None => style.fg(theme::palette().bracket_unexpected),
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

    /// The style of each char of a line.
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
        // As if the lines were styled with another palette.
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
        hl.invalidate_from(buffer.take_changed_from().unwrap());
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
        hl.invalidate_from(buffer.take_changed_from().unwrap());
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
