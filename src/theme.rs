//! The color themes: every color the UI uses, by its role, one palette a
//! theme (the per-file-type icon colors are `icons.rs`'s). The first is
//! the "Synthwave x Fluoromachine & epic animations & contrast" VS Code
//! theme (`themes/synthwave-x-fluoromachine.json` and `synthwave.css`).
//!
//! Syntax token colors follow the theme's `tokenColors` as repainted by the
//! neon overrides in `synthwave-lowspec.css` (see `syntax.rs`).

use std::{env, sync::OnceLock};

use ratatui::style::Color;

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Every color the UI uses, by its role; one palette a theme. Their
/// first, Synthwave x Fluoromachine, says where each comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// `editor.background`, and every other panel background.
    pub bg: Color,
    /// Raised surfaces (inputs, the selected setting), and the bottom of
    /// the editor's background gradient where the theme glows.
    pub surface: Color,
    /// Whether the editor's background fades from `bg` to `surface`.
    pub glow: bool,
    /// `editor.foreground`.
    pub fg: Color,
    /// Borders, line numbers, title bar text, quiet text.
    pub border: Color,
    /// Status bar text; the center of the border gradients.
    pub accent: Color,
    /// The cursor, badges, the logo.
    pub highlight: Color,
    /// Links, the logo, informative text.
    pub info: Color,
    /// The active line number, badges, messages, the selected row.
    pub emphasis: Color,
    /// Text that matters less: ignored files, incoming commits.
    pub muted: Color,
    /// The explorer's indent guides.
    pub indent_guide: Color,
    /// Git decorations (`gitDecoration.*`).
    pub git_modified: Color,
    pub git_added: Color,
    pub git_deleted: Color,
    pub git_untracked: Color,
    pub git_conflict: Color,
    /// The diff editor's backgrounds, and its filler rows' hatching.
    pub diff_inserted: Color,
    pub diff_removed: Color,
    pub diff_filler: Color,
    /// Gutter change markers (`editorGutter.*Background`).
    pub gutter_added: Color,
    pub gutter_modified: Color,
    pub gutter_deleted: Color,
    /// Syntax tokens: comments, keywords, functions, numbers and types,
    /// strings, separators, and behind invalid code.
    pub comment: Color,
    pub keyword: Color,
    pub function: Color,
    pub constant: Color,
    pub string: Color,
    pub quiet: Color,
    pub invalid_bg: Color,
    /// Bracket pair colors by nesting depth, and a closing bracket without
    /// an opening one.
    pub brackets: [Color; 3],
    pub bracket_unexpected: Color,
    /// Selected text, at [`SELECTION_ALPHA`] over the background.
    pub selection: Color,
    /// Find: the current match, the others (at [`FIND_HIGHLIGHT_ALPHA`]),
    /// and matches in the minimap.
    pub find_match: Color,
    pub find_highlight: Color,
    pub minimap_find: Color,
    /// Word highlight (at [`WORD_HIGHLIGHT_ALPHA`]), and in the minimap.
    pub word_highlight: Color,
    pub minimap_occurrence: Color,
    /// `editor.rulers`.
    pub ruler: Color,
    /// Indent guides in the text, and the cursor's block's.
    pub indent_guide_text: Color,
    pub indent_guide_active: Color,
    /// The bracket pair at the cursor, at [`BRACKET_MATCH_ALPHA`].
    pub bracket_match: Color,
    /// Diagnostics by severity.
    pub diagnostic_error: Color,
    pub diagnostic_warning: Color,
    pub diagnostic_info: Color,
    pub diagnostic_hint: Color,
    /// "No results" and other errors in words.
    pub error: Color,
    /// The minimap slider (at [`MINIMAP_SLIDER_ALPHA`]), and the
    /// scrollbars' thumb.
    pub minimap_slider: Color,
    pub scroll_thumb: Color,
    /// The terminal's cursor (OSC 12).
    pub cursor: Color,
}

impl Palette {
    /// The logo: the few letters after "VCR" change color gently.
    pub fn logo_gradient(&self) -> [Color; 2] {
        [self.info, self.highlight]
    }

    /// Activity bar and section badges.
    pub fn badge_gradient(&self) -> [Color; 2] {
        [self.emphasis, self.highlight]
    }

    /// The current line, selected list rows, hovered tabs.
    pub fn border_gradient(&self) -> [Color; 3] {
        [self.border, self.accent, self.border]
    }

    /// The cursor's color as OSC 12 takes it: `#fc28a8`.
    pub fn cursor_hex(&self) -> String {
        match self.cursor {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            _ => "#ffffff".into(),
        }
    }
}

/// Synthwave x Fluoromachine: the VS Code theme's colors, as repainted by
/// its neon CSS; VS Code's defaults where it sets none.
pub const SYNTHWAVE: Palette = Palette {
    bg: rgb(0x000000),
    // Bottom of the editor's background gradient (`#000000 65%` → `#3d0b43`).
    surface: rgb(0x3d0b43),
    glow: true,
    fg: rgb(0xffffff),
    border: rgb(0x743ad5),
    accent: rgb(0xf222ff),
    highlight: rgb(0xfc28a8),
    info: rgb(0x03edf9),
    emphasis: rgb(0xffd318),
    // VS Code's default `gitDecoration.ignoredResourceForeground`.
    muted: rgb(0x8c8c8c),
    // VS Code's default `tree.indentGuidesStroke`.
    indent_guide: rgb(0x585858),
    // VS Code's default git decoration colors.
    git_modified: rgb(0xe2c08d),
    git_added: rgb(0x81b88b),
    git_deleted: rgb(0xc74e39),
    git_untracked: rgb(0x73c991),
    git_conflict: rgb(0xe4676b),
    // The theme's `diffEditor.inserted` / `removedTextBackground`
    // (`#0beb9935`, `#fe445035`) over the background; filler rows hatched
    // with `diffEditor.diagonalFill`.
    diff_inserted: rgb(0x023223),
    diff_removed: rgb(0x350e0f),
    diff_filler: rgb(0x3a2a55),
    // VS Code's default gutter change markers.
    gutter_added: rgb(0x2ea043),
    gutter_modified: rgb(0x0078d4),
    gutter_deleted: rgb(0xf85149),
    // `synthwave-lowspec.css` recolors the theme's token classes: comments
    // orange, keywords cyan, functions yellow, numbers and types pink;
    // strings take the theme's purple. `invalid` on the theme's `#F92672`.
    comment: rgb(0xff6a00),
    keyword: rgb(0x61e2ff),
    function: rgb(0xffcc00),
    constant: rgb(0xfc199a),
    string: rgb(0x743ad5),
    quiet: rgb(0x8f8f8f),
    invalid_bg: rgb(0xf92672),
    // VS Code's default bracket pair colors (the theme sets none).
    brackets: [rgb(0xffd700), rgb(0xda70d6), rgb(0x179fff)],
    bracket_unexpected: rgb(0xff1212),
    // The neon CSS's `.selected-text { background-color: #ff008d55 }`.
    selection: rgb(0xff008d),
    // `editor.findMatchBackground`, `findMatchHighlightBackground`, and
    // VS Code's default `minimap.findMatchHighlight`.
    find_match: rgb(0x6688cc),
    find_highlight: rgb(0xeeeeee),
    minimap_find: rgb(0xd18616),
    // VS Code's default `editor.wordHighlightBackground` and
    // `minimap.selectionOccurrenceHighlight`.
    word_highlight: rgb(0x575757),
    minimap_occurrence: rgb(0x676767),
    // VS Code's default `editorRuler.foreground`.
    ruler: rgb(0x5a5a5a),
    // VS Code's default `editorIndentGuide.background1`, and the theme's
    // `activeBackground1`.
    indent_guide_text: rgb(0x404040),
    indent_guide_active: rgb(0x505050),
    // VS Code's default `editorBracketMatch.border`, as a tint.
    bracket_match: rgb(0x888888),
    // VS Code's `editorError.foreground` and the others, a dim hint.
    diagnostic_error: rgb(0xf14c4c),
    diagnostic_warning: rgb(0xcca700),
    diagnostic_info: rgb(0x3794ff),
    diagnostic_hint: rgb(0x8f8f8f),
    // VS Code's default `errorForeground`.
    error: rgb(0xf48771),
    // `.minimap-slider` in the neon CSS: `#8400de` at 20%; the scrollbar
    // slider `rgb(153, 99, 255)` at 50% over black.
    minimap_slider: rgb(0x8400de),
    scroll_thumb: rgb(0x4c3280),
    cursor: rgb(0xfc28a8),
};

/// Selected text's opacity over the background.
pub const SELECTION_ALPHA: f32 = 0.33;
/// Find matches other than the current one (`#eeeeee44`).
pub const FIND_HIGHLIGHT_ALPHA: f32 = 0x44 as f32 / 255.0;
/// Word highlight (`#575757b8`).
pub const WORD_HIGHLIGHT_ALPHA: f32 = 0xb8 as f32 / 255.0;
pub const BRACKET_MATCH_ALPHA: f32 = 0.4;
pub const MINIMAP_SLIDER_ALPHA: f32 = 0.2;

/// Fraction of the editor height where the background gradient starts.
pub const GLOW_START: f32 = 0.65;

/// The palettes, the first one the default.
pub const PALETTES: &[&Palette] = &[&SYNTHWAVE];

#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// The palette in force, by its index in [`PALETTES`].
#[cfg(not(test))]
pub fn index() -> usize {
    CURRENT
        .load(std::sync::atomic::Ordering::Relaxed)
        .min(PALETTES.len() - 1)
}

// Tests run side by side, each on a thread of its own: a theme one puts in
// force is its own.
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub fn index() -> usize {
    CURRENT.with(|c| c.get()).min(PALETTES.len() - 1)
}

/// The palette in force.
pub fn palette() -> &'static Palette {
    PALETTES[index()]
}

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
        assert_eq!(to_ansi256(SYNTHWAVE.bg), Color::Indexed(16));
        assert_eq!(to_ansi256(SYNTHWAVE.fg), Color::Indexed(231));
        assert_eq!(to_ansi256(SYNTHWAVE.border), Color::Indexed(98));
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
