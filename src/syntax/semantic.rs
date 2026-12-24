//! Semantic token styles: each type by the TextMate scope VS Code falls back
//! to when a theme has no `semanticTokenColors`, styled by the theme's token
//! colors; modifiers on top. Only names and similar are styled: keywords,
//! strings, comments, numbers and punctuation keep the grammar's look.

use std::collections::HashMap;

use super::*;
use crate::lsp::Legend;

/// Token types (standard, then rust-analyzer's) and their scopes.
const SCOPES: &[(&str, &str)] = &[
    ("namespace", "entity.name.namespace"),
    ("type", "entity.name.type"),
    ("class", "entity.name.type.class"),
    ("enum", "entity.name.type.enum"),
    ("interface", "entity.name.type.interface"),
    ("struct", "entity.name.type.struct"),
    ("typeParameter", "entity.name.type.parameter"),
    ("parameter", "variable.parameter"),
    ("variable", "variable.other.readwrite"),
    ("property", "variable.other.property"),
    ("enumMember", "variable.other.enummember"),
    ("event", "variable.other.event"),
    ("function", "entity.name.function"),
    ("method", "entity.name.function.member"),
    ("macro", "entity.name.function.macro"),
    ("label", "entity.name.label"),
    ("decorator", "entity.name.function.decorator"),
    ("lifetime", "storage.modifier.lifetime"),
    ("typeAlias", "entity.name.type.alias"),
    ("union", "entity.name.type.union"),
    ("builtinType", "support.type.primitive"),
    ("selfKeyword", "variable.language.self"),
    ("selfTypeKeyword", "variable.language.self"),
    ("const", "variable.other.constant"),
    ("static", "variable.other.static"),
    ("constParameter", "variable.other.constant"),
    ("attribute", "entity.other.attribute-name"),
    ("derive", "entity.name.function.macro"),
    ("deriveHelper", "entity.other.attribute-name"),
    ("procMacro", "entity.name.function.macro"),
    ("toolModule", "entity.name.namespace"),
];

/// Scopes a modifier picks instead, as VS Code's fallbacks.
const READONLY: &str = "variable.other.constant";
const LIBRARY_FUNCTION: &str = "support.function";
const LIBRARY_TYPE: &str = "support.type";

/// Each palette's style for each scope above.
static STYLES: LazyLock<Vec<HashMap<&'static str, Style>>> = LazyLock::new(|| {
    let scopes: Vec<&'static str> = SCOPES
        .iter()
        .map(|&(_, scope)| scope)
        .chain([READONLY, LIBRARY_FUNCTION, LIBRARY_TYPE])
        .collect();
    STYLERS
        .iter()
        .map(|styler| {
            scopes
                .iter()
                .map(|&scope| (scope, scope_style(styler, scope)))
                .collect()
        })
        .collect()
});

/// A scope's style alone: its color, and its font style replacing the
/// grammar's where the theme sets one.
fn scope_style(styler: &highlighting::Highlighter<'static>, scope: &str) -> Style {
    let Ok(scope) = Scope::new(scope) else {
        return Style::new();
    };
    let modifier = styler.style_mod_for_stack(&[scope]);
    let mut style = to_style(modifier);
    if let Some(font) = modifier.font_style {
        for (flag, m) in [
            (FontStyle::BOLD, Modifier::BOLD),
            (FontStyle::ITALIC, Modifier::ITALIC),
            (FontStyle::UNDERLINE, Modifier::UNDERLINED),
        ] {
            if !font.contains(flag) {
                style = style.remove_modifier(m);
            }
        }
    }
    style
}

/// The style over the grammar's for a token of type `kind` with `modifiers`,
/// as `legend` names them; `None` to leave the grammar's.
pub fn semantic_style(legend: &Legend, kind: u32, modifiers: u32) -> Option<Style> {
    let name = legend.kind(kind)?;
    let has = |modifier: &str| legend.has(modifiers, modifier);
    let scope = match name {
        "variable" | "property" if has("readonly") => Some(READONLY),
        "function" | "method" if has("defaultLibrary") => Some(LIBRARY_FUNCTION),
        "type" | "class" | "struct" | "enum" if has("defaultLibrary") => Some(LIBRARY_TYPE),
        _ => SCOPES
            .iter()
            .find(|&&(kind, _)| kind == name)
            .map(|&(_, scope)| scope),
    };
    let mut style = match scope {
        Some(scope) => STYLES[theme::index()]
            .get(scope)
            .copied()
            .unwrap_or_default(),
        // An unsafe operation or keyword is marked all the same.
        None if has("unsafe") => Style::new(),
        None => return None,
    };
    if has("mutable") {
        style = style.add_modifier(Modifier::UNDERLINED);
    }
    if has("unsafe") {
        style = style
            .fg(theme::palette().error)
            .add_modifier(Modifier::BOLD);
    }
    if has("deprecated") {
        style = style.add_modifier(Modifier::CROSSED_OUT);
    }
    Some(style)
}

/// `runs` with `tokens` (ascending char ranges and their styles) over them.
pub fn overlay(runs: &[Run], tokens: &[(std::ops::Range<usize>, Style)]) -> Vec<Run> {
    let end = tokens.iter().map(|(cols, _)| cols.end).max().unwrap_or(0);
    let mut styles: Vec<Style> = runs
        .iter()
        .flat_map(|run| std::iter::repeat_n(run.style, run.len))
        .collect();
    if styles.len() < end {
        styles.resize(end, Style::new());
    }
    for (cols, style) in tokens {
        for at in cols.clone() {
            styles[at] = styles[at].patch(*style);
        }
    }
    let mut merged: Vec<Run> = Vec::new();
    for style in styles {
        match merged.last_mut() {
            Some(run) if run.style == style => run.len += 1,
            _ => merged.push(Run { len: 1, style }),
        }
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legend() -> Legend {
        Legend {
            types: [
                "variable",
                "macro",
                "keyword",
                "interface",
                "lifetime",
                "function",
            ]
            .map(String::from)
            .to_vec(),
            modifiers: ["mutable", "unsafe", "deprecated", "readonly"]
                .map(String::from)
                .to_vec(),
        }
    }

    #[test]
    fn names_get_the_themes_colors_and_modifiers_add_to_them() {
        let legend = legend();
        let p = theme::palette();
        let mutable = semantic_style(&legend, 0, 0b0001).unwrap();
        assert!(mutable.add_modifier.contains(Modifier::UNDERLINED));
        let macro_style = semantic_style(&legend, 1, 0).unwrap();
        assert_eq!(macro_style.fg, Some(p.function));
        assert!(macro_style.add_modifier.contains(Modifier::BOLD));
        let lifetime = semantic_style(&legend, 4, 0).unwrap();
        assert_eq!(lifetime.fg, Some(p.keyword));
        assert!(lifetime.add_modifier.contains(Modifier::ITALIC));
        assert!(
            lifetime.sub_modifier.contains(Modifier::BOLD),
            "not storage's bold"
        );
        let trait_style = semantic_style(&legend, 3, 0).unwrap();
        assert!(trait_style.add_modifier.contains(Modifier::UNDERLINED));
        let constant = semantic_style(&legend, 0, 0b1000).unwrap();
        assert_eq!(constant.fg, Some(p.constant));
        let deprecated = semantic_style(&legend, 5, 0b0100).unwrap();
        assert!(deprecated.add_modifier.contains(Modifier::CROSSED_OUT));
    }

    #[test]
    fn keywords_and_unknown_types_keep_the_grammars_look_unless_unsafe() {
        let legend = legend();
        assert_eq!(semantic_style(&legend, 2, 0), None);
        assert_eq!(semantic_style(&legend, 9, 0), None);
        let unsafe_keyword = semantic_style(&legend, 2, 0b0010).unwrap();
        assert_eq!(unsafe_keyword.fg, Some(theme::palette().error));
        assert!(unsafe_keyword.add_modifier.contains(Modifier::BOLD));
    }

    #[test]
    fn every_theme_styles_every_scope() {
        for styles in STYLES.iter() {
            for (_, scope) in SCOPES {
                assert!(styles.contains_key(scope), "{scope}");
            }
        }
        assert_eq!(STYLES.len(), theme::PALETTES.len());
    }

    #[test]
    fn tokens_patch_the_runs_under_them() {
        let red = Style::new().fg(Color::Red);
        let bold = Style::new().add_modifier(Modifier::BOLD);
        let runs = [
            Run { len: 3, style: red },
            Run {
                len: 2,
                style: Style::new(),
            },
        ];
        let merged = overlay(&runs, &[(2..4, bold), (6..7, bold)]);
        let run = |len, style| Run { len, style };
        assert_eq!(
            merged,
            [
                run(2, red),
                run(1, red.patch(bold)),
                run(1, bold),
                run(2, Style::new()),
                run(1, bold),
            ]
        );
    }
}
