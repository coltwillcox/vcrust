//! The palette's token colors as a syntect theme, and styles to and from
//! syntect's.

use super::*;

/// Scope selector, foreground, background, font style.
type Rule = (
    &'static str,
    Option<Color>,
    Option<Color>,
    Option<FontStyle>,
);

/// The theme's `tokenColors`, styled as `synthwave-lowspec.css` does.
pub(super) fn token_theme(p: &theme::Palette) -> Theme {
    const NONE: Option<FontStyle> = None;
    const PLAIN: Option<FontStyle> = Some(FontStyle::empty());
    const BOLD: Option<FontStyle> = Some(FontStyle::BOLD);
    const ITALIC: Option<FontStyle> = Some(FontStyle::ITALIC);
    let bold_italic = Some(FontStyle::BOLD | FontStyle::ITALIC);
    let underline_italic = Some(FontStyle::UNDERLINE | FontStyle::ITALIC);

    let rules: [Rule; 39] = [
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
        // Semantic tokens' scopes (see `semantic.rs`), grammars' too.
        (
            "entity.name.function.macro, entity.name.function.preprocessor",
            Some(p.function),
            None,
            BOLD,
        ),
        (
            "entity.name.type.interface",
            Some(p.function),
            None,
            underline_italic,
        ),
        ("storage.modifier.lifetime", Some(p.keyword), None, ITALIC),
        (
            "variable.other.constant, variable.other.static",
            Some(p.constant),
            None,
            PLAIN,
        ),
        ("entity.name.type.parameter", Some(p.constant), None, ITALIC),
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
    // Blood's the same, but for its primitives.
    let blood_keywords = (
        "source.blood storage.type - storage.type.primitive",
        Some(p.keyword),
        None,
        BOLD,
    );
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
        .chain([rust_keywords, blood_keywords])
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
pub(super) fn to_style(modifier: StyleModifier) -> Style {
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
