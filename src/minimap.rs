//! The minimap: blocks, not letters, with the slider always shown. Each cell is
//! two lines (half blocks) of [`COLS_PER_CELL`] columns, colored by the
//! dominant token, faded by blankness; or, as `vcrust.minimapStyle` says,
//! dots (braille): a row of dots a line, a dot for each half of a cell with
//! text, a blank row between lines. Tall documents scroll proportionally.
//! Marks (matches, problems, conflicts, git changes) go over the text, rulers
//! under it.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

use crate::{editor::Editor, text, theme};

/// Cells across; 120 text columns.
pub const WIDTH: u16 = 15;
pub const COLS_PER_CELL: usize = 8;
/// Narrower text areas hide the minimap.
pub const MIN_TEXT_WIDTH: u16 = 40;

/// Highlighted text (find matches, word under cursor) or a git change: a
/// line and visual columns.
pub struct Mark {
    pub line: usize,
    pub from: usize,
    pub to: usize,
    pub color: Color,
}

/// What a line puts in a cell: its main color, how much of it is text, and
/// whether its left and right halves have any (a dot each).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ink {
    color: Color,
    coverage: f32,
    left: bool,
    right: bool,
}

/// A line's ink in a cell, if any.
type Half = Option<Ink>;

/// Dots across a cell, as braille draws them.
const DOTS_PER_CELL: usize = 2;

/// First line shown in a minimap of `capacity` lines.
pub fn top_line(total: usize, capacity: usize, scroll: usize) -> usize {
    let max_top = total.saturating_sub(capacity);
    let max_scroll = total.saturating_sub(1);
    if max_top == 0 || max_scroll == 0 {
        return 0;
    }
    scroll.min(max_scroll) * max_top / max_scroll
}

/// Editor scroll putting the slider at `slider_top`; inverse of [`top_line`].
pub fn scroll_for_slider(slider_top: isize, total: usize, capacity: usize) -> usize {
    let slider_top = slider_top.max(0) as usize;
    let max_scroll = total.saturating_sub(1);
    let scroll = if total <= capacity {
        slider_top
    } else {
        // The slider moves `capacity - 1` lines across `max_scroll`.
        slider_top * max_scroll / capacity.saturating_sub(1).max(1)
    };
    scroll.min(max_scroll)
}

/// A cell's count so far: non-blank columns, by color, and its halves with
/// text.
type CellCount = (usize, Vec<(Color, usize)>, [bool; DOTS_PER_CELL]);

/// A line's halves, per cell.
fn line_halves(
    chars: impl Iterator<Item = char>,
    styles: impl Iterator<Item = Style>,
) -> [Half; WIDTH as usize] {
    // Per cell: non-blank count, colors, and the halves with text.
    let mut cells: [CellCount; WIDTH as usize] = Default::default();
    let mut vcol = 0;
    for (c, style) in chars.zip(styles) {
        let width = text::char_width(c, vcol);
        if !c.is_whitespace() {
            let color = style.fg.unwrap_or(theme::palette().fg);
            for col in vcol..vcol + width {
                let Some((filled, colors, halves)) = cells.get_mut(col / COLS_PER_CELL) else {
                    break;
                };
                *filled += 1;
                halves[col % COLS_PER_CELL * DOTS_PER_CELL / COLS_PER_CELL] = true;
                match colors.iter_mut().find(|(c, _)| *c == color) {
                    Some((_, n)) => *n += 1,
                    None => colors.push((color, 1)),
                }
            }
        }
        vcol += width;
        if vcol >= WIDTH as usize * COLS_PER_CELL {
            break;
        }
    }
    cells.map(|(filled, colors, [left, right])| {
        let (color, _) = colors.into_iter().max_by_key(|&(_, n)| n)?;
        Some(Ink {
            color,
            coverage: filled as f32 / COLS_PER_CELL as f32,
            left,
            right,
        })
    })
}

/// A half's color over `base`: blank is `base`, text at least faint.
fn shade(base: Color, half: Half) -> Color {
    match half {
        Some(ink) => theme::lerp(base, ink.color, 0.35 + 0.65 * ink.coverage.min(1.0)),
        None => base,
    }
}

/// A cell of dots: `upper`'s on the top row, `lower`'s on the third (a blank
/// row under each line), in the color of the inkier.
fn dots(upper: Half, lower: Half) -> (String, Option<Ink>) {
    // Braille's dots 1 and 4 (the top row), 3 and 6 (the third).
    let bits = |half: Half, left: u32, right: u32| {
        half.map_or(0, |ink| {
            (u32::from(ink.left) * left) | (u32::from(ink.right) * right)
        })
    };
    let bits = bits(upper, 0x01, 0x08) | bits(lower, 0x04, 0x20);
    let ink = [upper, lower]
        .into_iter()
        .flatten()
        .max_by(|a, b| a.coverage.total_cmp(&b.coverage));
    let symbol = char::from_u32(0x2800 + bits).map_or_else(|| " ".into(), String::from);
    (symbol, ink)
}

/// Draws `ed`'s minimap with `marks` (sorted by line). Returns the first line
/// shown.
pub fn render(buf: &mut Buffer, area: Rect, ed: &Editor, marks: &[Mark]) -> usize {
    let total = ed.buffer.len_lines();
    let capacity = area.height as usize * 2;
    let scroll = ed.shown_scroll_line();
    let top = top_line(total, capacity, scroll);
    // The slider spans the view, folded lines included.
    let shown = ed.shown_lines(ed.viewport_height());
    let slider = scroll..shown.last().map_or(scroll, |&last| last + 1);
    let rulers = ed.settings().rulers.clone();
    let dotted = ed.settings().minimap_style == "dots";

    let halves = |line: usize| -> [Half; WIDTH as usize] {
        if line >= total {
            return [None; WIDTH as usize];
        }
        let runs = ed.line_runs(line);
        let styles = runs
            .iter()
            .flat_map(|run| std::iter::repeat_n(run.style, run.len))
            .chain(std::iter::repeat(Style::new()));
        let mut halves = line_halves(ed.buffer.line_chars(line), styles);
        // Rulers, faint, where the line is blank: a dot on their side.
        for &column in &rulers {
            if let Some(half @ None) = halves.get_mut(column / COLS_PER_CELL) {
                let left = column % COLS_PER_CELL < COLS_PER_CELL / DOTS_PER_CELL;
                *half = Some(Ink {
                    color: theme::palette().ruler,
                    coverage: 0.0,
                    left,
                    right: !left,
                });
            }
        }
        let first = marks.partition_point(|mark| mark.line < line);
        for mark in marks[first..].iter().take_while(|mark| mark.line == line) {
            let cells = mark.from / COLS_PER_CELL..mark.to.div_ceil(COLS_PER_CELL);
            for half in halves.iter_mut().take(cells.end).skip(cells.start) {
                *half = Some(Ink {
                    color: mark.color,
                    coverage: 1.0,
                    left: true,
                    right: true,
                });
            }
        }
        halves
    };

    for row in 0..area.height {
        let upper_line = top + 2 * row as usize;
        let lower_line = upper_line + 1;
        let (upper, lower) = (halves(upper_line), halves(lower_line));
        for (dx, (u, l)) in upper.into_iter().zip(lower).enumerate() {
            if dx as u16 >= area.width {
                break;
            }
            let cell = &mut buf[(area.x + dx as u16, area.y + row)];
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => theme::palette().bg,
            };
            // Slider tint.
            let base = |line: usize| {
                if slider.contains(&line) {
                    theme::lerp(
                        background,
                        theme::palette().minimap_slider,
                        theme::MINIMAP_SLIDER_ALPHA,
                    )
                } else {
                    background
                }
            };
            if dotted {
                // One background a cell: the slider's from its upper line.
                let (symbol, ink) = dots(u, l);
                let base = base(upper_line);
                cell.set_symbol(&symbol)
                    .set_fg(shade(base, ink))
                    .set_bg(base);
            } else {
                cell.set_symbol("▀")
                    .set_fg(shade(base(upper_line), u))
                    .set_bg(shade(base(lower_line), l));
            }
        }
    }
    top
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimap_scrolls_proportionally() {
        // Fits: no scroll.
        assert_eq!(top_line(30, 40, 20), 0);
        assert_eq!(top_line(1000, 100, 0), 0);
        assert_eq!(top_line(1000, 100, 999), 900);
        assert_eq!(top_line(1000, 100, 333), 300);
    }

    #[test]
    fn slider_position_maps_back_to_scroll() {
        for scroll in [0, 1, 250, 500, 998, 999] {
            let top = top_line(1000, 100, scroll);
            let back = scroll_for_slider((scroll - top) as isize, 1000, 100);
            assert!(back.abs_diff(scroll) <= 10, "{scroll} -> {back}");
        }
        assert_eq!(scroll_for_slider(-5, 1000, 100), 0);
        assert_eq!(scroll_for_slider(7, 30, 40), 7, "a short document maps 1:1");
        assert_eq!(scroll_for_slider(500, 30, 40), 29);
    }

    #[test]
    fn halves_take_the_main_color_and_coverage() {
        let red = Color::Rgb(255, 0, 0);
        let blue = Color::Rgb(0, 0, 255);
        // Cell 0: 3 red + 2 blue of 8; cell 1: a tab, blank.
        let line = "aaa bb  \t";
        let styles = [red, red, red, red, blue, blue, blue, blue, blue].map(|c| Style::new().fg(c));
        let halves = line_halves(line.chars(), styles.into_iter());
        let ink = halves[0].unwrap();
        assert_eq!((ink.color, ink.coverage), (red, 5.0 / 8.0));
        assert_eq!(halves[1], None);
    }

    #[test]
    fn dots_mark_the_halves_with_text() {
        let red = Color::Rgb(255, 0, 0);
        // Cell 0: text in its left half only; cell 1: in both.
        let line = "ab      cdefghij";
        let styles = std::iter::repeat(Style::new().fg(red));
        let halves = line_halves(line.chars(), styles);
        let first = halves[0].unwrap();
        assert!(first.left && !first.right);
        let second = halves[1].unwrap();
        assert!(second.left && second.right);
        // The upper line on the top row, the lower on the third.
        assert_eq!(dots(halves[0], None).0, "⠁");
        assert_eq!(dots(None, halves[1]).0, "⠤");
        assert_eq!(dots(halves[1], halves[0]).0, "⠍");
        assert_eq!(dots(None, None), ("⠀".to_string(), None));
        assert_eq!(
            dots(halves[0], halves[1]).1,
            halves[1],
            "the inkier's color"
        );
    }
}
