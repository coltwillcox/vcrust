//! Synthwave palette, taken from the "Synthwave x Fluoromachine & epic
//! animations & contrast" VS Code theme (`themes/synthwave-x-fluoromachine.json`
//! and `synthwave.css`). Every color the UI uses lives here.
//!
//! Token colors for future syntax highlighting (JSON theme, with the CSS
//! overrides noted):
//! - keyword / storage: `#f92672` bold · storage.type: `#66d9ef` italic
//! - string: `#e6db74` · comment: `#fd971f` · number / constant: `#743ad5`
//! - function / class: `#a6e22e` · parameter: `#fd971f` italic
//! - CSS neon overrides: `#ff6a00`, `#61e2ff`, `#ffcc00` italic, `#fc199a`
//! - selection: `#ff008d` at 33% alpha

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
/// Scrollbar slider: `rgb(153, 99, 255)` at 50% opacity over black.
pub const SCROLL_THUMB: Color = rgb(0x4c3280);

/// Cursor color sent to the terminal (OSC 12).
pub const CURSOR_HEX: &str = "#fc28a8";

/// Fraction of the editor height where the background gradient starts.
pub const GLOW_START: f32 = 0.65;

/// Welcome-screen title gradient.
pub const LOGO_GRADIENT: &[Color] = &[PINK, CYAN, CYAN, PINK];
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
}
