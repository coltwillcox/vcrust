//! The welcome page's VHS cassette: its reels turn and its tape winds
//! from the left reel to the right one while the page shows, then rewinds
//! fast (be kind). `workbench.reduceMotion` keeps it still, rewound.

use std::time::Duration;

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Modifier, Style},
};
use unicode_width::UnicodeWidthStr;

use super::{gradient_spans, logo_spans};
use crate::theme;

/// The cassette's size, its shell included.
pub const WIDTH: u16 = 44;
pub const HEIGHT: u16 = 11;

/// How long the tape plays, and how long it takes to rewind.
const PLAY: Duration = Duration::from_secs(180);
const REWIND: Duration = Duration::from_secs(6);
/// The time between two frames: playing, and rewinding (the reels go
/// twice as fast then).
const PLAY_FRAME: Duration = Duration::from_millis(200);
const REWIND_FRAME: Duration = Duration::from_millis(100);

/// The tape `elapsed` after the page showed: how much of it is on the
/// right reel (0 to 1), whether it is rewinding, and how far round the
/// reels have turned (an eighth of a turn a step).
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
                // Back the other way.
                turn: usize::MAX - (back.as_millis() / REWIND_FRAME.as_millis()) as usize,
            }
        }
    }

    /// How long from `elapsed` until the next frame.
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

/// Whether the cassette is kept still (`workbench.reduceMotion` on).
pub fn still() -> bool {
    crate::settings::current().reduce_motion == "on"
}

/// Draws the cassette with its top left corner at `at`.
pub fn render(buf: &mut Buffer, at: (u16, u16), tape: Tape) {
    let p = theme::palette();
    let shell = Style::new().fg(p.border);
    let window = Style::new().fg(p.accent);
    let reel = Style::new().fg(p.fg);
    let hub = Style::new().fg(p.highlight).add_modifier(Modifier::BOLD);
    let pack = Style::new().fg(theme::lerp(p.bg, p.highlight, 0.55));
    let (x0, y0) = at;
    // The shell, filled, as a raised surface (not over the terminal's own
    // background).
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

    // The label: the logo (rewinding: `◀◀`), stripes, the motto.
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

    // The window, the reels in it, each with its pack of tape.
    put(6, 3, &format!("╭{}╮", "─".repeat(30)), window);
    put(6, 7, &format!("╰{}╯", "─".repeat(30)), window);
    // Four spokes, an eighth of a turn a step.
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

    // Its screws and the flap over the tape.
    put(4, 8, "◦", shell);
    put(39, 8, "◦", shell);
    put(6, 9, &format!("╲{}╱", "▁".repeat(30)), shell);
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
