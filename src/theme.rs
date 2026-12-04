//! Synthwave palette, taken from the "Synthwave x Fluoromachine & epic
//! animations & contrast" VS Code theme (`themes/synthwave-x-fluoromachine.json`
//! and `synthwave.css`). Every color the UI uses lives here, except the
//! per-file-type icon colors in `icons.rs`.
//!
//! Token colors for future syntax highlighting (JSON theme, with the CSS
//! overrides noted):
//! - keyword / storage: `#f92672` bold · storage.type: `#66d9ef` italic
//! - string: `#e6db74` · comment: `#fd971f` · number / constant: `#743ad5`
//! - function / class: `#a6e22e` · parameter: `#fd971f` italic
//! - CSS neon overrides: `#ff6a00`, `#61e2ff`, `#ffcc00` italic, `#fc199a`
//! - selection: `#ff008d` at 33% alpha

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
pub const GUTTER_ADDED: Color = rgb(0x2ea043);
pub const GUTTER_MODIFIED: Color = rgb(0x0078d4);
pub const GUTTER_DELETED: Color = rgb(0xf85149);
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

fn lerp(a: Color, b: Color, t: f32) -> Color {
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
