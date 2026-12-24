//! Drop shadows: the cells right of and below a floating box darkened, their
//! text kept, so the box seems to float over what is behind it.

use ratatui::{buffer::Buffer, layout::Rect, style::Color};

use crate::theme;

/// Columns of shadow right of a box: cells are about twice as tall as wide,
/// so two columns match the one row below.
const WIDTH: u16 = 2;
/// Rows of shadow below a box.
const HEIGHT: u16 = 1;
/// How far toward black a dark theme's cells go.
const DARK: f32 = 0.45;
/// A light theme's, less: black shows strongly on light backgrounds.
const LIGHT: f32 = 0.2;

thread_local! {
    /// This frame's shadows: each box's, with its place among the boxes marked
    /// this frame, so the boxes drawn after it cover it.
    static SHADOWS: std::cell::RefCell<Vec<(Rect, usize)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// A new frame: no shadows yet.
pub(super) fn clear() {
    SHADOWS.with(|shadows| shadows.borrow_mut().clear());
}

/// With `vcrust.dropShadows`, the box about to be drawn and marked at `rect`
/// casts a shadow, painted by [`paint`].
pub(super) fn cast(rect: Rect) {
    if crate::settings::current().drop_shadows {
        let index = super::BOXES.with(|boxes| boxes.borrow().len());
        SHADOWS.with(|shadows| shadows.borrow_mut().push((rect, index)));
    }
}

/// Darkens the cells right of and below each box cast this frame, starting
/// one cell in from its top right and bottom left corners, within the
/// screen; `boxes`, this frame's in order, keep those drawn later clear.
pub(super) fn paint(buf: &mut Buffer, boxes: &[Rect]) {
    let shadows = SHADOWS.with(|shadows| std::mem::take(&mut *shadows.borrow_mut()));
    for (rect, index) in shadows {
        darken(buf, rect, boxes.get(index + 1..).unwrap_or_default());
    }
}

/// One box's shadow, but not over the boxes in `over`.
fn darken(buf: &mut Buffer, rect: Rect, over: &[Rect]) {
    if rect.is_empty() {
        return;
    }
    let palette = theme::palette();
    let amount = if palette.light { LIGHT } else { DARK };
    let black = Color::Rgb(0, 0, 0);
    let right = Rect::new(
        rect.right(),
        rect.y.saturating_add(1),
        WIDTH,
        rect.height.saturating_sub(1),
    );
    let below = Rect::new(
        rect.x.saturating_add(1),
        rect.bottom(),
        (rect.width - 1).saturating_add(WIDTH),
        HEIGHT,
    );
    for area in [right, below] {
        let area = area.intersection(buf.area);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let at = ratatui::layout::Position::new(x, y);
                if over.iter().any(|rect| rect.contains(at)) {
                    continue;
                }
                let cell = &mut buf[(x, y)];
                let fg = match cell.fg {
                    Color::Rgb(..) => cell.fg,
                    _ => palette.fg,
                };
                let bg = match cell.bg {
                    Color::Rgb(..) => cell.bg,
                    _ => palette.bg,
                };
                cell.fg = theme::lerp(fg, black, amount);
                cell.bg = theme::lerp(bg, black, amount);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which cells of a `width` × `height` buffer a shadow darkened, as `#`.
    fn shape(width: u16, height: u16, rect: Rect) -> Vec<String> {
        let area = Rect::new(0, 0, width, height);
        let mut buf = Buffer::empty(area);
        let bg = Color::Rgb(100, 100, 100);
        for cell in &mut buf.content {
            cell.bg = bg;
        }
        darken(&mut buf, rect, &[]);
        (0..height)
            .map(|y| {
                (0..width)
                    .map(|x| match buf[(x, y)].bg == bg {
                        true => '.',
                        false => '#',
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn two_columns_right_and_a_row_below_one_cell_in() {
        assert_eq!(
            shape(8, 5, Rect::new(1, 1, 4, 2)),
            ["........", "........", ".....##.", "..#####.", "........"]
        );
    }

    #[test]
    fn boxes_drawn_later_stay_clear() {
        let area = Rect::new(0, 0, 8, 5);
        let mut buf = Buffer::empty(area);
        let bg = Color::Rgb(100, 100, 100);
        for cell in &mut buf.content {
            cell.bg = bg;
        }
        darken(&mut buf, Rect::new(1, 1, 4, 2), &[Rect::new(5, 0, 3, 5)]);
        let row = |y: u16| -> String {
            (0..8)
                .map(|x| if buf[(x, y)].bg == bg { '.' } else { '#' })
                .collect()
        };
        assert_eq!([row(2), row(3)], ["........", "..###..."]);
    }

    #[test]
    fn clipped_to_the_screen() {
        assert_eq!(
            shape(6, 3, Rect::new(2, 0, 4, 3)),
            ["......", "......", "......"],
            "nothing left on screen"
        );
        assert_eq!(
            shape(6, 3, Rect::new(1, 0, 4, 2)),
            ["......", ".....#", "..####"]
        );
    }

    #[test]
    fn text_is_kept_and_darkened() {
        let mut buf = Buffer::empty(Rect::new(0, 0, 4, 3));
        buf[(2, 1)].set_symbol("x").fg = Color::Rgb(200, 200, 200);
        buf[(2, 1)].bg = Color::Rgb(40, 40, 40);
        darken(&mut buf, Rect::new(0, 0, 2, 2), &[]);
        let cell = &buf[(2, 1)];
        assert_eq!(cell.symbol(), "x");
        let Color::Rgb(r, ..) = cell.fg else {
            panic!("{:?}", cell.fg)
        };
        assert!(r < 200);
        assert!(matches!(cell.bg, Color::Rgb(r, ..) if r < 40));
        assert!(
            matches!(buf[(0, 0)].bg, Color::Reset),
            "inside the box untouched"
        );
    }
}
