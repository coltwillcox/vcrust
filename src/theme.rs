//! Synthwave palette, taken from the "Synthwave x Fluoromachine & epic
//! animations & contrast" VS Code theme (`themes/synthwave-x-fluoromachine.json`
//! and `synthwave.css`). Every color the UI uses lives here, except the
//! per-file-type icon colors in `icons.rs`.
//!
//! Syntax token colors follow the theme's `tokenColors` as repainted by the
//! neon overrides in `synthwave-lowspec.css` (see `syntax.rs`).

use std::{env, sync::OnceLock};

use ratatui::style::Color;

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `editor.background`, and every other panel background.
pub const BG: Color = rgb(0x000000);
/// Bottom of the editor's background gradient (`#000000 65%` → `#3d0b43`).
pub const BG_GLOW: Color = rgb(0x3d0b43);
/// `editor.foreground`.
pub const FG: Color = rgb(0xffffff);

/// Borders, line numbers, title bar text.
pub const PURPLE: Color = rgb(0x743ad5);
/// Status bar text; the center of the purple border gradients.
pub const MAGENTA: Color = rgb(0xf222ff);
/// Neon pink: cursor, badges, logo.
pub const PINK: Color = rgb(0xfc28a8);
pub const CYAN: Color = rgb(0x03edf9);
/// Active line number, badges, messages.
pub const YELLOW: Color = rgb(0xffd318);
/// VS Code's default `tree.indentGuidesStroke`.
pub const INDENT_GUIDE: Color = rgb(0x585858);
/// VS Code's default `gitDecoration.ignoredResourceForeground`.
pub const IGNORED: Color = rgb(0x8c8c8c);
/// VS Code's default git decoration colors (`gitDecoration.*`).
pub const GIT_MODIFIED: Color = rgb(0xe2c08d);
pub const GIT_ADDED: Color = rgb(0x81b88b);
pub const GIT_DELETED: Color = rgb(0xc74e39);
pub const GIT_UNTRACKED: Color = rgb(0x73c991);
pub const GIT_CONFLICT: Color = rgb(0xe4676b);
/// VS Code's default gutter change markers (`editorGutter.*Background`).
/// The diff editor's backgrounds: the theme's `diffEditor.inserted` /
/// `removedTextBackground` (`#0beb9935`, `#fe445035`) over the background;
/// filler rows are hatched with `diffEditor.diagonalFill`.
pub const DIFF_INSERTED: Color = rgb(0x023223);
pub const DIFF_REMOVED: Color = rgb(0x350e0f);
pub const DIFF_FILLER: Color = rgb(0x3a2a55);

pub const GUTTER_ADDED: Color = rgb(0x2ea043);
pub const GUTTER_MODIFIED: Color = rgb(0x0078d4);
pub const GUTTER_DELETED: Color = rgb(0xf85149);
/// Token colors from `synthwave-lowspec.css`, which recolors the theme's
/// token classes: comments orange, keywords cyan, functions yellow (italic),
/// numbers and types pink; strings take the theme's purple.
pub const TOKEN_ORANGE: Color = rgb(0xff6a00);
pub const TOKEN_CYAN: Color = rgb(0x61e2ff);
pub const TOKEN_YELLOW: Color = rgb(0xffcc00);
pub const TOKEN_PINK: Color = rgb(0xfc199a);
pub const TOKEN_GREY: Color = rgb(0x8f8f8f);
/// Backgrounds of `invalid` and `markup.deleted` tokens (theme `#F92672`).
pub const TOKEN_INVALID_BG: Color = rgb(0xf92672);
/// VS Code's default bracket pair colors (the theme sets none), cycling by
/// nesting depth, and the color of a closing bracket without an opening one.
pub const BRACKETS: [Color; 3] = [rgb(0xffd700), rgb(0xda70d6), rgb(0x179fff)];
pub const BRACKET_UNEXPECTED: Color = rgb(0xff1212);
/// Selected text: `#ff008d` at 33% over the background (the neon CSS's
/// `.selected-text { background-color: #ff008d55 }`, over the theme's
/// `editor.selectionBackground`).
pub const SELECTION: Color = rgb(0xff008d);
pub const SELECTION_ALPHA: f32 = 0.33;
/// Find matches: the current one `#6688cc` (`editor.findMatchBackground`),
/// the others `#eeeeee44` (`editor.findMatchHighlightBackground`).
pub const FIND_MATCH: Color = rgb(0x6688cc);
pub const FIND_HIGHLIGHT: Color = rgb(0xeeeeee);
pub const FIND_HIGHLIGHT_ALPHA: f32 = 0x44 as f32 / 255.0;
/// Find matches in the minimap: VS Code's default
/// `minimap.findMatchHighlight` (the theme sets none).
pub const MINIMAP_FIND: Color = rgb(0xd18616);
/// Word highlight: VS Code's default `editor.wordHighlightBackground`
/// (`#575757b8`) and `minimap.selectionOccurrenceHighlight` (`#676767`),
/// the theme setting neither.
pub const WORD_HIGHLIGHT: Color = rgb(0x575757);
pub const WORD_HIGHLIGHT_ALPHA: f32 = 0xb8 as f32 / 255.0;
pub const MINIMAP_OCCURRENCE: Color = rgb(0x676767);
/// `editor.rulers`: VS Code's default `editorRuler.foreground` (the theme
/// sets none).
pub const RULER: Color = rgb(0x5a5a5a);
/// Indent guides in the text: VS Code's default
/// `editorIndentGuide.background1`, and the theme's
/// `editorIndentGuide.activeBackground1` for the cursor's block.
pub const INDENT_GUIDE_TEXT: Color = rgb(0x404040);
pub const INDENT_GUIDE_ACTIVE: Color = rgb(0x505050);
/// The bracket pair at the cursor: VS Code's default
/// `editorBracketMatch.border` (the theme sets none), as a tint.
pub const BRACKET_MATCH: Color = rgb(0x888888);
pub const BRACKET_MATCH_ALPHA: f32 = 0.4;
/// Diagnostics: VS Code's `editorError.foreground`, `editorWarning`'s,
/// `editorInfo`'s and a dim hint.
pub const DIAGNOSTIC_ERROR: Color = rgb(0xf14c4c);
pub const DIAGNOSTIC_WARNING: Color = rgb(0xcca700);
pub const DIAGNOSTIC_INFO: Color = rgb(0x3794ff);
pub const DIAGNOSTIC_HINT: Color = rgb(0x8f8f8f);
/// "No results": VS Code's default `errorForeground`.
pub const ERROR: Color = rgb(0xf48771);
/// The minimap slider: `#8400de` at 20% (`.minimap-slider` in the neon CSS).
pub const MINIMAP_SLIDER: Color = rgb(0x8400de);
pub const MINIMAP_SLIDER_ALPHA: f32 = 0.2;
/// Scrollbar slider: `rgb(153, 99, 255)` at 50% opacity over black.
pub const SCROLL_THUMB: Color = rgb(0x4c3280);

/// Cursor color sent to the terminal (OSC 12).
pub const CURSOR_HEX: &str = "#fc28a8";

/// Fraction of the editor height where the background gradient starts.
pub const GLOW_START: f32 = 0.65;

/// Logo gradient: the second half of the VS Code theme's welcome-screen
/// title gradient (pink, cyan, cyan, pink), so the few letters after "VCR"
/// change color gently.
pub const LOGO_GRADIENT: &[Color] = &[CYAN, PINK];
/// Activity bar badges.
pub const BADGE_GRADIENT: &[Color] = &[YELLOW, PINK];
/// Current line, selected list rows, hovered tabs.
pub const BORDER_GRADIENT: &[Color] = &[PURPLE, MAGENTA, PURPLE];

/// Samples a multi-stop gradient at `t` in `0.0..=1.0`. Non-RGB stops are
/// returned as-is.
pub fn gradient(stops: &[Color], t: f32) -> Color {
    match stops {
        [] => Color::Reset,
        [only] => *only,
        _ => {
            let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
            let i = (scaled as usize).min(stops.len() - 2);
            lerp(stops[i], stops[i + 1], scaled - i as f32)
        }
    }
}

pub fn lerp(a: Color, b: Color, t: f32) -> Color {
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color::Rgb(mix(r1, r2), mix(g1, g2), mix(b1, b2))
        }
        _ => a,
    }
}

/// Whether the terminal shows 24-bit color. Most do; macOS Terminal.app is
/// the common exception, and gets the nearest 256-color palette entries.
pub fn truecolor_supported() -> bool {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        detect_truecolor(
            env::var("COLORTERM").ok().as_deref(),
            env::var("TERM_PROGRAM").ok().as_deref(),
        )
    })
}

fn detect_truecolor(colorterm: Option<&str>, term_program: Option<&str>) -> bool {
    matches!(colorterm, Some("truecolor" | "24bit")) || term_program != Some("Apple_Terminal")
}

/// Maps an RGB color to the nearest entry of the xterm 256-color palette
/// (6x6x6 cube or grayscale ramp). Other colors are returned as-is.
pub fn to_ansi256(color: Color) -> Color {
    let Color::Rgb(r, g, b) = color else {
        return color;
    };
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| match v {
        0..48 => 0,
        48..115 => 1,
        _ => (v - 35) / 40,
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = [
        LEVELS[ri as usize],
        LEVELS[gi as usize],
        LEVELS[bi as usize],
    ];

    let average = (r as u32 + g as u32 + b as u32) / 3;
    let gray_index = (average.saturating_sub(3) / 10).min(23) as u8;
    let gray = 8 + 10 * gray_index;

    let distance = |[x, y, z]: [u8; 3]| {
        let d = |a: u8, b: u8| (a as i32 - b as i32).pow(2);
        d(x, r) + d(y, g) + d(z, b)
    };
    if distance([gray; 3]) < distance(cube) {
        Color::Indexed(232 + gray_index)
    } else {
        Color::Indexed(16 + 36 * ri + 6 * gi + bi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_hits_stops_and_midpoints() {
        let stops = &[rgb(0x000000), rgb(0xff0000), rgb(0x000000)];
        assert_eq!(gradient(stops, 0.0), rgb(0x000000));
        assert_eq!(gradient(stops, 0.25), Color::Rgb(128, 0, 0));
        assert_eq!(gradient(stops, 0.5), rgb(0xff0000));
        assert_eq!(gradient(stops, 1.0), rgb(0x000000));
        assert_eq!(gradient(stops, 7.0), rgb(0x000000), "t is clamped");
    }

    #[test]
    fn ansi256_fallback() {
        assert_eq!(to_ansi256(BG), Color::Indexed(16));
        assert_eq!(to_ansi256(FG), Color::Indexed(231));
        assert_eq!(to_ansi256(PURPLE), Color::Indexed(98));
        assert_eq!(to_ansi256(rgb(0x808080)), Color::Indexed(244), "gray ramp");
        assert_eq!(to_ansi256(Color::Reset), Color::Reset);
    }

    #[test]
    fn truecolor_detection() {
        assert!(detect_truecolor(None, None));
        assert!(!detect_truecolor(None, Some("Apple_Terminal")));
        assert!(detect_truecolor(Some("truecolor"), Some("Apple_Terminal")));
        assert!(detect_truecolor(None, Some("iTerm.app")));
    }
}
