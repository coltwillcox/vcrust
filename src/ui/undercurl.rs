//! Wavy underlines (`CSI 4:3 m`) for diagnostics and the link under a
//! Ctrl-held mouse, where the terminal draws them; the straight colored one
//! elsewhere. `vcrust.undercurl`.
//!
//! Painters note the cells; the frame's last pass waves those still
//! underlined in their color (not drawn over by a popup since).

use std::{cell::RefCell, num::NonZeroU16};

use ratatui::{
    buffer::{Buffer, Cell, CellDiffOption},
    style::{Color, Modifier},
};
use unicode_width::UnicodeWidthStr;

pub const WAVY: &str = "\x1b[4:3m";
pub const STRAIGHT: &str = "\x1b[4:1m";

thread_local! {
    /// This frame's cells to wave, with their underline color.
    static MARKED: RefCell<Vec<(u16, u16, Color)>> = const { RefCell::new(Vec::new()) };
}

/// Underlines `cell` at `(x, y)` in `color`, waved at the frame's end.
pub fn underline(cell: &mut Cell, x: u16, y: u16, color: Color) {
    cell.modifier.insert(Modifier::UNDERLINED);
    cell.underline_color = color;
    MARKED.with(|marked| marked.borrow_mut().push((x, y, color)));
}

/// Waves the cells marked this frame, then forgets them.
pub fn apply(buf: &mut Buffer) {
    let marked = MARKED.with(|marked| std::mem::take(&mut *marked.borrow_mut()));
    if !enabled() {
        return;
    }
    for (x, y, color) in marked {
        if !buf.area.contains((x, y).into()) {
            continue;
        }
        let cell = &mut buf[(x, y)];
        let symbol = cell.symbol();
        let still = cell.modifier.contains(Modifier::UNDERLINED) && cell.underline_color == color;
        if !still || symbol.is_empty() || symbol.starts_with(WAVY) {
            continue;
        }
        // Back to the straight style after it: the one the backend set, so
        // it knows the underline it left.
        let width = shown_width(cell);
        let wavy = format!("{WAVY}{symbol}{STRAIGHT}");
        cell.set_symbol(&wavy)
            .set_diff_option(CellDiffOption::ForcedWidth(width));
    }
}

/// A cell's width on screen, a link's escapes aside.
fn shown_width(cell: &Cell) -> NonZeroU16 {
    match cell.diff_option {
        CellDiffOption::ForcedWidth(width) => width,
        _ => NonZeroU16::new(cell.symbol().width().max(1) as u16).unwrap_or(NonZeroU16::MIN),
    }
}

/// On, and the terminal draws them.
fn enabled() -> bool {
    crate::settings::current().undercurl && supported()
}

/// kitty, WezTerm and Ghostty draw `4:3` as a wavy line; others may read it
/// as underlined and italic. Not through tmux.
#[cfg(not(test))]
fn supported() -> bool {
    static SUPPORTED: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let var = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
        if std::env::var_os("TMUX").is_some() {
            return false;
        }
        std::env::var_os("KITTY_WINDOW_ID").is_some()
            || ["xterm-kitty", "wezterm", "xterm-ghostty"].contains(&var("TERM").as_str())
            || ["wezterm", "ghostty"].contains(&var("TERM_PROGRAM").as_str())
    });
    *SUPPORTED
}

/// Tests don't depend on the terminal they run in.
#[cfg(test)]
fn supported() -> bool {
    SUPPORTED.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    pub static SUPPORTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The text a cell shows, without its wavy style.
#[cfg(test)]
pub fn unwaved(symbol: &str) -> &str {
    symbol
        .strip_prefix(WAVY)
        .and_then(|rest| rest.strip_suffix(STRAIGHT))
        .unwrap_or(symbol)
}

#[cfg(test)]
mod tests {
    use ratatui::{layout::Rect, style::Style};

    use super::*;

    #[test]
    fn marked_cells_are_waved_unless_drawn_over_or_unsupported() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 10, 1));
        buf.set_string(0, 0, "abcdef", Style::new());
        let red = Color::Red;
        let draw = |buf: &mut Buffer| {
            for x in 0..4 {
                underline(&mut buf[(x, 0)], x, 0, red);
            }
            // A popup over the last one.
            buf[(3, 0)].reset();
            buf[(3, 0)].set_symbol("│");
            apply(buf);
        };
        draw(&mut buf);
        assert_eq!(buf[(0, 0)].symbol(), "a", "unsupported: straight");
        assert!(buf[(0, 0)].modifier.contains(Modifier::UNDERLINED));
        SUPPORTED.with(|s| s.set(true));
        draw(&mut buf);
        SUPPORTED.with(|s| s.set(false));
        assert_eq!(buf[(0, 0)].symbol(), format!("{WAVY}a{STRAIGHT}"));
        assert_eq!(unwaved(buf[(2, 0)].symbol()), "c");
        assert_eq!(buf[(3, 0)].symbol(), "│", "drawn over");
        assert_eq!(buf[(4, 0)].symbol(), "e", "not marked");
        assert_eq!(
            buf[(0, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::MIN)
        );
    }
}
