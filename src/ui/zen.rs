//! Zen mode (Ctrl+K Z): the focused editor alone in a centered column over
//! the background glow, and below its last line a sunset grid scrolling
//! slowly toward you (held with `workbench.reduceMotion`).

use std::time::{Duration, Instant};

use ratatui::{buffer::Buffer, layout::Rect};

use super::cassette;
use crate::{layout::Areas, theme};

/// The column's widest, gutter included.
const WIDTH: u16 = 104;
/// Fewest rows below the text to draw the grid in.
const MIN_GRID_ROWS: u16 = 3;
/// Time between the grid's frames.
pub const FRAME: Duration = Duration::from_millis(120);
/// Grid lines passing a point each second.
const SPEED: f32 = 0.35;

/// The screen's parts in Zen mode: the editor's column, under a blank row;
/// no title, bars or status (empty, for what places itself by them).
pub fn areas(screen: Rect) -> Areas {
    let width = screen.width.min(WIDTH);
    let top = u16::from(screen.height > 1);
    let editor = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + top,
        width,
        screen.height - top,
    );
    let bottom = Rect::new(screen.x, screen.bottom(), screen.width, 0);
    Areas {
        frame: None,
        title: Rect::new(screen.x, screen.y, screen.width, 0),
        activity_bar: Rect::new(screen.x, screen.y, 0, screen.height),
        sidebar: None,
        editor,
        status_border: bottom,
        status: bottom,
    }
}

/// The glow over the whole width, matching the column's.
pub fn glow(buf: &mut Buffer, screen: Rect) {
    let editor = areas(screen).editor;
    super::paint_background_glow(
        buf,
        Rect::new(screen.x, editor.y, screen.width, editor.height),
    );
}

/// How far the grid has scrolled, in lines; still with reduced motion.
fn phase() -> f32 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    if cassette::still() {
        return 0.0;
    }
    START.get_or_init(Instant::now).elapsed().as_secs_f32() * SPEED
}

/// The grid in the rows from `top` down, across `screen`: the horizon, then
/// lines spreading from its middle, rows between them nearer as they near
/// it. Returns whether drawn (to animate).
pub fn render_grid(buf: &mut Buffer, screen: Rect, top: u16) -> bool {
    if top >= screen.bottom() || screen.bottom() - top < MIN_GRID_ROWS || screen.width < 8 {
        return false;
    }
    paint_grid(
        buf,
        Rect::new(screen.x, top, screen.width, screen.bottom() - top),
        phase(),
    );
    true
}

fn paint_grid(buf: &mut Buffer, area: Rect, phase: f32) {
    let p = theme::palette();
    let height = area.height as f32;
    let depth = |r: u16| r as f32 / (height - 1.0).max(1.0);
    let color = |s: f32| {
        let line = theme::gradient(&[p.accent, p.highlight], s);
        theme::lerp(p.bg, line, 0.3 + 0.7 * s)
    };
    // Horizontal lines: their depths spread as a square, so further apart
    // nearer, and moving down with the phase.
    let count = (area.height / 3).max(2) as f32;
    let mut across = vec![false; area.height as usize];
    across[0] = true;
    for n in 0..=count as usize + 1 {
        let s = ((n as f32 + phase.fract()) / count).powi(2);
        let r = (s * (height - 1.0)).round();
        if (1.0..height).contains(&r) {
            across[r as usize] = true;
        }
    }
    // Lines from the horizon's middle: a column each `spread` cells at the
    // bottom, reaching past the sides.
    let center = area.x as f32 + area.width as f32 / 2.0;
    let spread = 14.0;
    let reach = (area.width as f32 * 1.5 / spread).ceil() as i32;
    for r in 0..area.height {
        let y = area.y + r;
        let s = depth(r);
        let style = ratatui::style::Style::new().fg(color(s));
        if across[r as usize] {
            for x in area.left()..area.right() {
                buf[(x, y)].set_symbol("─").set_style(style);
            }
        } else {
            for x in area.left()..area.right() {
                buf[(x, y)].set_symbol(" ");
            }
        }
        if r == 0 {
            continue;
        }
        for k in -reach..=reach {
            // One cell a row, where the line crosses its middle.
            let x = (center + k as f32 * spread * s).round() as i32;
            let symbol = match k {
                0 => "│",
                k if k < 0 => "╱",
                _ => "╲",
            };
            if (area.left() as i32..area.right() as i32).contains(&x) {
                buf[(x as u16, y)].set_symbol(symbol).set_style(style);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(buf: &Buffer) -> Vec<String> {
        let area = buf.area;
        (area.top()..area.bottom())
            .map(|y| {
                (area.left()..area.right())
                    .map(|x| buf[(x, y)].symbol())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn the_grid_runs_from_the_horizon_and_scrolls_toward_you() {
        let area = Rect::new(0, 0, 40, 10);
        let mut still = Buffer::empty(area);
        paint_grid(&mut still, area, 0.0);
        let shown = rows(&still);
        assert!(
            shown[0].chars().all(|c| c == '─'),
            "the horizon: {shown:#?}"
        );
        // From its middle the lines spread, leaning outward.
        let last = &shown[9];
        assert!(
            last.contains('│') && last.contains('╱') && last.contains('╲'),
            "{shown:#?}"
        );
        // The line nearest the middle is further out nearer.
        let inner = |row: &str| row.chars().take(20).collect::<String>().rfind('╱');
        assert!(inner(&shown[9]) < inner(&shown[2]), "{shown:#?}");
        // Rows across, further apart nearer.
        let across: Vec<usize> = (1..10).filter(|&r| shown[r].starts_with('─')).collect();
        assert!(across.len() >= 2, "{shown:#?}");
        // A moment later they have moved.
        let mut later = Buffer::empty(area);
        paint_grid(&mut later, area, 0.5);
        assert_ne!(rows(&later), shown);
    }

    #[test]
    fn the_column_is_centered_and_the_grid_needs_room() {
        let screen = Rect::new(0, 0, 200, 40);
        let editor = areas(screen).editor;
        assert_eq!((editor.x, editor.width, editor.y), (48, WIDTH, 1));
        assert_eq!(areas(Rect::new(0, 0, 60, 20)).editor.width, 60);
        let mut buf = Buffer::empty(screen);
        assert!(!render_grid(&mut buf, screen, 38), "two rows");
        assert!(render_grid(&mut buf, screen, 30));
    }
}
