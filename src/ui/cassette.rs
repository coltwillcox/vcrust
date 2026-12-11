//! The welcome page cassette: reels turn and tape winds left to right, then
//! rewinds fast. Still and rewound with `workbench.reduceMotion`. With
//! `vcrust.ejectAnimation`, closing the last tab slides it in from above
//! first.

use std::time::Duration;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

use super::{gradient_spans, logo_spans};
use crate::theme;

/// Size, shell included.
pub const WIDTH: u16 = 44;
pub const HEIGHT: u16 = 11;

/// Play time; rewinding takes as long.
const PLAY: Duration = Duration::from_secs(180);
const REWIND: Duration = Duration::from_secs(6);
/// Frame intervals; reels turn twice as fast rewinding.
const PLAY_FRAME: Duration = Duration::from_millis(200);
const REWIND_FRAME: Duration = Duration::from_millis(100);

/// Tape state at `elapsed`: share on the right reel (0 to 1), rewinding, and
/// reel turn (eighths).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tape {
    pub wound: f32,
    pub rewinding: bool,
    pub turn: usize,
}

impl Tape {
    pub fn at(elapsed: Duration) -> Self {
        let cycle = PLAY + REWIND;
        let t = Duration::from_nanos((elapsed.as_nanos() % cycle.as_nanos()) as u64);
        if t < PLAY {
            Self {
                wound: t.as_secs_f32() / PLAY.as_secs_f32(),
                rewinding: false,
                turn: (t.as_millis() / PLAY_FRAME.as_millis()) as usize,
            }
        } else {
            let back = t - PLAY;
            Self {
                wound: 1.0 - back.as_secs_f32() / REWIND.as_secs_f32(),
                rewinding: true,
                turn: usize::MAX - (back.as_millis() / REWIND_FRAME.as_millis()) as usize,
            }
        }
    }

    /// Time from `elapsed` to the next frame.
    pub fn next_frame(elapsed: Duration) -> Duration {
        let frame = if Self::at(elapsed).rewinding {
            REWIND_FRAME
        } else {
            PLAY_FRAME
        };
        let into = elapsed.as_nanos() % frame.as_nanos();
        frame - Duration::from_nanos(into as u64)
    }
}

/// The slide in after the last tab closes, and its frame interval.
const SLIDE: Duration = Duration::from_millis(450);
const SLIDE_FRAME: Duration = Duration::from_millis(30);

/// The slide in, `elapsed` into it: the share of the way still to go, eased
/// out; `None` once in place.
pub fn slide_left(elapsed: Duration) -> Option<f32> {
    (elapsed < SLIDE).then(|| (1.0 - elapsed.as_secs_f32() / SLIDE.as_secs_f32()).powi(3))
}

/// The tape's own time, `elapsed` since the page appeared: after the slide,
/// if it slid in.
pub fn tape_time(elapsed: Duration, slid: bool) -> Duration {
    if slid {
        elapsed.saturating_sub(SLIDE)
    } else {
        elapsed
    }
}

/// Time from `elapsed` to the next frame, sliding or playing.
pub fn next_frame(elapsed: Duration, slid: bool) -> Duration {
    if slid && elapsed < SLIDE {
        SLIDE_FRAME.min(SLIDE - elapsed)
    } else {
        Tape::next_frame(tape_time(elapsed, slid))
    }
}

/// Draws the cassette `rows_up` rows above `at`, only the part inside `clip`.
pub fn render_clipped(buf: &mut Buffer, at: (u16, u16), rows_up: u16, tape: Tape, clip: Rect) {
    let mut own = Buffer::empty(Rect::new(0, 0, WIDTH, HEIGHT));
    render(&mut own, (0, 0), tape);
    for y in 0..HEIGHT {
        let Some(row) = (at.1 + y).checked_sub(rows_up) else {
            continue;
        };
        for x in 0..WIDTH {
            let to = (at.0 + x, row);
            if clip.contains(to.into()) {
                buf[to] = own[(x, y)].clone();
            }
        }
    }
}

/// `workbench.reduceMotion` is on.
pub fn still() -> bool {
    crate::settings::current().reduce_motion == "on"
}

/// Draws with the top left at `at`.
pub fn render(buf: &mut Buffer, at: (u16, u16), tape: Tape) {
    let p = theme::palette();
    let shell = Style::new().fg(p.border);
    let window = Style::new().fg(p.accent);
    let reel = Style::new().fg(p.fg);
    let hub = Style::new().fg(p.highlight).add_modifier(Modifier::BOLD);
    let pack = Style::new().fg(theme::lerp(p.bg, p.highlight, 0.55));
    let (x0, y0) = at;
    // Fill the shell, unless using the terminal background.
    if !crate::settings::current().terminal_background {
        buf.set_style(Rect::new(x0, y0, WIDTH, HEIGHT), Style::new().bg(p.surface));
    }
    let inner = (WIDTH - 2) as usize;
    let mut put = |x: usize, y: u16, text: &str, style: Style| {
        buf.set_stringn(x0 + x as u16, y0 + y, text, text.width(), style);
    };
    put(0, 0, &format!("╭{}╮", "─".repeat(inner)), shell);
    put(0, 2, &format!("├{}┤", "─".repeat(inner)), shell);
    put(0, HEIGHT - 1, &format!("╰{}╯", "─".repeat(inner)), shell);
    for y in [1, 3, 4, 5, 6, 7, 8, 9] {
        put(0, y, "│", shell);
        put(WIDTH as usize - 1, y, "│", shell);
    }

    // Label: logo (`◀◀` when rewinding), stripes, motto.
    let logo = if tape.rewinding {
        "◀◀ VCRUST"
    } else {
        "▶ VCRUST "
    };
    let mut x = 3;
    for span in logo_spans(logo)
        .into_iter()
        .chain([ratatui::text::Span::raw(" ")])
        .chain(gradient_spans("▀▄▀▄▀▄▀▄▀▄▀", &p.logo_gradient(), false))
    {
        put(x, 1, &span.content, span.style);
        x += span.content.width();
    }
    put(
        x + 2,
        1,
        "BE KIND, REWIND",
        Style::new().fg(p.emphasis).add_modifier(Modifier::BOLD),
    );

    // Window and reels.
    put(6, 3, &format!("╭{}╮", "─".repeat(30)), window);
    put(6, 7, &format!("╰{}╯", "─".repeat(30)), window);
    // Spokes, an eighth turn per step.
    let hub_char = ["┼", "╳"][tape.turn % 2];
    let right = (tape.wound.clamp(0.0, 1.0) * 10.0).round() as usize;
    let left = 10 - right;
    for (row, (top, pack_char)) in [("╭───╮", "▄"), ("", "█"), ("╰───╯", "▀")]
        .into_iter()
        .enumerate()
    {
        let y = 4 + row as u16;
        put(6, y, "│", window);
        put(37, y, "│", window);
        for x in [9, 30] {
            if top.is_empty() {
                put(x, y, "│", reel);
                put(x + 2, y, hub_char, hub);
                put(x + 4, y, "│", reel);
            } else {
                put(x, y, top, reel);
            }
        }
        put(14, y, &pack_char.repeat(left), pack);
        put(30 - right, y, &pack_char.repeat(right), pack);
    }

    // Screws and flap.
    put(4, 8, "◦", shell);
    put(39, 8, "◦", shell);
    put(6, 9, &format!("╲{}╱", "▁".repeat(30)), shell);
}

/// A stable theme color per folder.
fn tape_color(root: &std::path::Path) -> ratatui::style::Color {
    let p = theme::palette();
    let colors = [
        p.accent,
        p.info,
        p.emphasis,
        p.highlight,
        p.git_added,
        p.git_modified,
    ];
    let hash = root
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0u32, |h, &b| h.wrapping_mul(31).wrapping_add(b as u32));
    colors[hash as usize % colors.len()]
}

/// Truncates `text` to `width` cells with `…`.
fn fit(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    for c in text.chars() {
        if out.width() + 1 + unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) > width {
            break;
        }
        out.push(c);
    }
    out + "…"
}

/// The shelf of recent folders, from `at` down. Returns each tape's area.
pub fn render_shelf(
    buf: &mut Buffer,
    at: (u16, u16),
    tapes: &[crate::session::Recent],
) -> Vec<(Rect, std::path::PathBuf)> {
    let p = theme::palette();
    let (x, mut y) = at;
    let inner = WIDTH as usize - 4;
    let mut drawn = Vec::new();
    for recent in tapes {
        let color = tape_color(&recent.root);
        let body = Style::new().bg(theme::lerp(p.bg, color, 0.2));
        let caps = Style::new().fg(color);
        let name = recent.root.file_name().map_or_else(
            || crate::app::tilde(&recent.root),
            |n| n.to_string_lossy().into_owned(),
        );
        let name = fit(&name, 16);
        let ago = crate::app::left_ago(recent);
        // Keep a space before the time.
        let room = inner.saturating_sub(name.width() + ago.width() + 5);
        let parent = recent
            .root
            .parent()
            .map_or_else(String::new, crate::app::tilde);
        let parent = fit(&parent, room);
        buf.set_string(x, y, "▐█", caps);
        buf.set_style(Rect::new(x + 2, y, inner as u16, 1), body);
        buf.set_string(x + 3, y, &name, body.fg(p.fg).add_modifier(Modifier::BOLD));
        buf.set_string(
            x + 3 + name.width() as u16 + 2,
            y,
            &parent,
            body.fg(p.border),
        );
        buf.set_string(
            x + 2 + (inner - 1 - ago.width()) as u16,
            y,
            &ago,
            body.fg(p.border),
        );
        buf.set_string(x + WIDTH - 2, y, "█▌", caps);
        drawn.push((Rect::new(x, y, WIDTH, 1), recent.root.clone()));
        y += 1;
    }
    buf.set_string(x, y, "━".repeat(WIDTH as usize), Style::new().fg(p.border));
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tape_plays_then_rewinds_fast() {
        let start = Tape::at(Duration::ZERO);
        assert_eq!((start.wound, start.rewinding, start.turn), (0.0, false, 0));
        let half = Tape::at(PLAY / 2);
        assert!((half.wound - 0.5).abs() < 0.01 && !half.rewinding);
        assert_eq!(Tape::at(PLAY_FRAME).turn, 1, "a step a frame");
        let back = Tape::at(PLAY + REWIND / 2);
        assert!(back.rewinding && (back.wound - 0.5).abs() < 0.01);
        let later = Tape::at(PLAY + REWIND / 2 + REWIND_FRAME);
        assert_eq!(later.turn % 4, (back.turn + 3) % 4, "turning back");
        assert_eq!(Tape::at(PLAY + REWIND), start, "and again");
        assert_eq!(
            Tape::next_frame(Duration::from_millis(250)),
            Duration::from_millis(150)
        );
    }
}
