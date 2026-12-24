//! Color themes: every UI color by role, one palette per theme (file icon
//! colors live in `icons.rs`). The first is the Synthwave x Fluoromachine VS
//! Code theme, with tokens as recolored by `synthwave-lowspec.css`.

use std::{env, sync::OnceLock};

use ratatui::style::Color;

mod palettes;
mod scheme;
#[cfg(test)]
mod tests;

pub use palettes::*;
use scheme::*;

const fn rgb(hex: u32) -> Color {
    Color::Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Every UI color by role. Synthwave's values document their sources.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    /// Name for `workbench.colorTheme`.
    pub name: &'static str,
    /// Light background: file icons are darkened.
    pub light: bool,
    /// Editor and panel background.
    pub bg: Color,
    /// Raised surfaces, and the editor glow's bottom.
    pub surface: Color,
    /// Editor background fades from `bg` to `surface`.
    pub glow: bool,
    /// `editor.foreground`.
    pub fg: Color,
    /// Borders, line numbers, quiet text.
    pub border: Color,
    /// Status bar text; border gradient center.
    pub accent: Color,
    /// Cursor, badges, logo.
    pub highlight: Color,
    /// Links, logo, informative text.
    pub info: Color,
    /// Active line number, badges, messages, selected row.
    pub emphasis: Color,
    /// Ignored files, incoming commits.
    pub muted: Color,
    /// Explorer indent guides.
    pub indent_guide: Color,
    /// `gitDecoration.*`.
    pub git_modified: Color,
    pub git_added: Color,
    pub git_deleted: Color,
    pub git_untracked: Color,
    pub git_conflict: Color,
    /// Diff backgrounds and filler hatching.
    pub diff_inserted: Color,
    pub diff_removed: Color,
    pub diff_filler: Color,
    /// `editorGutter.*Background`.
    pub gutter_added: Color,
    pub gutter_modified: Color,
    pub gutter_deleted: Color,
    /// Syntax tokens.
    pub comment: Color,
    pub keyword: Color,
    pub function: Color,
    pub constant: Color,
    pub string: Color,
    pub quiet: Color,
    pub invalid_bg: Color,
    /// Bracket pair colors by depth, and unmatched closers.
    pub brackets: [Color; 3],
    pub bracket_unexpected: Color,
    /// At [`SELECTION_ALPHA`].
    pub selection: Color,
    /// Current find match, others (at [`FIND_HIGHLIGHT_ALPHA`]), minimap
    /// matches.
    pub find_match: Color,
    pub find_highlight: Color,
    pub minimap_find: Color,
    /// At [`WORD_HIGHLIGHT_ALPHA`], also in the minimap.
    pub word_highlight: Color,
    pub minimap_occurrence: Color,
    /// `editor.rulers`.
    pub ruler: Color,
    /// Text indent guides, active one too.
    pub indent_guide_text: Color,
    pub indent_guide_active: Color,
    /// At [`BRACKET_MATCH_ALPHA`].
    pub bracket_match: Color,
    /// By severity.
    pub diagnostic_error: Color,
    pub diagnostic_warning: Color,
    pub diagnostic_info: Color,
    pub diagnostic_hint: Color,
    /// Error text.
    pub error: Color,
    /// Minimap slider (at [`MINIMAP_SLIDER_ALPHA`]) and scrollbar thumbs.
    pub minimap_slider: Color,
    pub scroll_thumb: Color,
    /// Terminal cursor (OSC 12).
    pub cursor: Color,
}

impl Palette {
    /// Logo letters after "VCR".
    pub fn logo_gradient(&self) -> [Color; 2] {
        [self.info, self.highlight]
    }

    /// Badges.
    pub fn badge_gradient(&self) -> [Color; 2] {
        [self.emphasis, self.highlight]
    }

    /// Current line, selected rows, hovered tabs.
    pub fn border_gradient(&self) -> [Color; 3] {
        [self.border, self.accent, self.border]
    }

    /// `#fc28a8`, for OSC 12.
    pub fn cursor_hex(&self) -> String {
        match self.cursor {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            _ => "#ffffff".into(),
        }
    }
}

/// Selection opacity.
pub const SELECTION_ALPHA: f32 = 0.33;
/// Non-current matches (`#eeeeee44`).
pub const FIND_HIGHLIGHT_ALPHA: f32 = 0x44 as f32 / 255.0;
/// `#575757b8`.
pub const WORD_HIGHLIGHT_ALPHA: f32 = 0xb8 as f32 / 255.0;
pub const BRACKET_MATCH_ALPHA: f32 = 0.4;
pub const MINIMAP_SLIDER_ALPHA: f32 = 0.2;

/// Where the background gradient starts, as a fraction of height.
pub const GLOW_START: f32 = 0.65;

/// In fm84's order; the first is the default.
pub const PALETTES: &[&Palette] = &[
    &SYNTHWAVE,
    &OUTRUN,
    &VAPORWAVE,
    &HIGH_CONTRAST,
    &MILITARY,
    &PICARD,
    &PACMAN,
    &DRACULA,
    &MONOKAI,
    &NORD,
    &GRUVBOX_DARK,
    &SOLARIZED_DARK,
    &TOKYO_NIGHT,
    &CATPPUCCIN_MOCHA,
    &SOLARIZED_LIGHT,
    &GRUVBOX_LIGHT,
    &CATPPUCCIN_LATTE,
    &GITHUB_LIGHT,
];

/// Names for `workbench.colorTheme`.
pub const NAMES: [&str; PALETTES.len()] = {
    let mut names = [""; PALETTES.len()];
    let mut i = 0;
    while i < names.len() {
        names[i] = PALETTES[i].name;
        i += 1;
    }
    names
};

/// Palette index by case-insensitive name.
pub fn find(name: &str) -> Option<usize> {
    NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name.trim()))
}

/// Applies palette `index`.
pub fn set(index: usize) {
    #[cfg(not(test))]
    CURRENT.store(index, std::sync::atomic::Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.with(|c| c.set(index));
}

/// Darkens dark-theme icon colors for light themes.
pub fn readable(color: Color) -> Color {
    if palette().light {
        lerp(color, Color::Rgb(0, 0, 0), 0.35)
    } else {
        color
    }
}

#[cfg(not(test))]
static CURRENT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Current palette index.
#[cfg(not(test))]
pub fn index() -> usize {
    CURRENT
        .load(std::sync::atomic::Ordering::Relaxed)
        .min(PALETTES.len() - 1)
}

// Per-thread theme for parallel tests.
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub fn index() -> usize {
    CURRENT.with(|c| c.get()).min(PALETTES.len() - 1)
}

/// Current palette.
pub fn palette() -> &'static Palette {
    PALETTES[index()]
}

/// Samples a gradient at `t` in `0.0..=1.0`; non-RGB stops pass through.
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

/// 24-bit color support. macOS Terminal.app lacks it and gets 256 colors.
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

/// Nearest xterm 256-color entry for an RGB color; others pass through.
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
