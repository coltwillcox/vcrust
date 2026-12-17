//! Scrollbars: the thumb drawn over a track, and the scroll a press or drag
//! on the track asks for.

use std::ops::Range;

use ratatui::{buffer::Buffer, layout::Rect};

use crate::{settings::Settings, theme};

/// Which way a bar scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    Vertical,
    Horizontal,
}

/// `editor.scrollbar.vertical` / `.horizontal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// The thumb, when there is more to scroll.
    Auto,
    /// The track too, always.
    Visible,
    /// No bar, nor room for one.
    Hidden,
}

impl Show {
    pub fn of(settings: &Settings, axis: Axis) -> Self {
        let name = match axis {
            Axis::Vertical => &settings.scrollbar_vertical,
            Axis::Horizontal => &settings.scrollbar_horizontal,
        };
        match name.as_str() {
            "visible" => Self::Visible,
            "hidden" => Self::Hidden,
            _ => Self::Auto,
        }
    }

    /// Cells kept for the bar across it: one, or none when hidden.
    pub fn room(self) -> u16 {
        u16::from(self != Self::Hidden)
    }
}

/// How a bar is drawn: which way, when, and with what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub axis: Axis,
    pub show: Show,
    pub thumb: char,
    pub track: char,
}

impl Look {
    /// From `settings`: `vcrust.scrollbarCharacters` if it has two or four
    /// one-cell characters, else `vcrust.scrollbarStyle`'s.
    pub fn of(settings: &Settings, axis: Axis) -> Self {
        let (thumb, track) = characters(&settings.scrollbar_characters, axis)
            .unwrap_or_else(|| style(&settings.scrollbar_style, axis));
        Self {
            axis,
            show: Show::of(settings, axis),
            thumb,
            track,
        }
    }
}

/// A style's thumb and track for `axis`.
fn style(name: &str, axis: Axis) -> (char, char) {
    let vertical = axis == Axis::Vertical;
    match name {
        "block" if vertical => ('▐', '▐'),
        "block" => ('▄', '▄'),
        "thin" if vertical => ('│', '╎'),
        "thin" => ('─', '╌'),
        "full" => ('█', '░'),
        "shade" => ('▓', '░'),
        "dots" => ('●', '·'),
        // `line`.
        _ if vertical => ('┃', '│'),
        _ => ('━', '─'),
    }
}

/// Thumb and track for `axis` from `vcrust.scrollbarCharacters`: two for
/// both bars, or four (the vertical's, then the horizontal's).
fn characters(text: &str, axis: Axis) -> Option<(char, char)> {
    use unicode_width::UnicodeWidthChar;
    let chars: Vec<char> = text.chars().collect();
    if chars.iter().any(|c| c.width() != Some(1)) {
        return None;
    }
    match (chars.as_slice(), axis) {
        ([thumb, track], _)
        | ([thumb, track, _, _], Axis::Vertical)
        | ([_, _, thumb, track], Axis::Horizontal) => Some((*thumb, *track)),
        _ => None,
    }
}

/// What a scrollbar shows: `viewport` rows of `total`, from `position`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    pub total: usize,
    pub viewport: usize,
    pub position: usize,
}

impl Bar {
    pub fn new(total: usize, viewport: usize, position: usize) -> Self {
        Self {
            total,
            viewport,
            position,
        }
    }

    /// Whether there is anything to scroll.
    pub fn overflows(&self) -> bool {
        self.total > self.viewport
    }

    /// The furthest position: the last row at the bottom.
    pub fn max_position(&self) -> usize {
        self.total.saturating_sub(self.viewport)
    }

    /// Thumb length in cells of a `track` cells long, at least one.
    fn thumb_len(&self, track: usize) -> usize {
        if self.total == 0 {
            return track;
        }
        let len = (track * self.viewport + self.total / 2) / self.total;
        len.clamp(1, track.max(1))
    }

    /// The cells (offsets into the track) the thumb covers.
    pub fn thumb(&self, track: usize) -> Range<usize> {
        let len = self.thumb_len(track);
        let room = track.saturating_sub(len);
        let max = self.max_position();
        let position = self.position.min(max);
        let start = (position * room + max / 2).checked_div(max).unwrap_or(0);
        start..start + len
    }

    /// The position that puts the thumb's top at `top` (an offset into the
    /// track, maybe outside it).
    pub fn position_for(&self, top: isize, track: usize) -> usize {
        let room = track.saturating_sub(self.thumb_len(track));
        let top = top.clamp(0, room as isize) as usize;
        if room == 0 {
            return 0;
        }
        let max = self.max_position();
        (top * max + room / 2) / room
    }

    /// Where the press at `offset` into the track grabs the thumb: its own
    /// offset into the thumb, or the thumb's middle when off it (the thumb
    /// then jumps there).
    pub fn grab(&self, offset: usize, track: usize) -> usize {
        let thumb = self.thumb(track);
        if thumb.contains(&offset) {
            offset - thumb.start
        } else {
            thumb.len() / 2
        }
    }
}

/// Draws `bar` in `area`, a column or a row as `look` goes: the track when
/// always visible, the thumb when there is more to scroll (or, visible, a
/// thumb over all the track when there isn't).
pub fn render(buf: &mut Buffer, area: Rect, bar: Bar, look: Look) {
    let visible = look.show == Show::Visible;
    if area.is_empty() || look.show == Show::Hidden || !bar.overflows() && !visible {
        return;
    }
    let palette = theme::palette();
    let horizontal = look.axis == Axis::Horizontal;
    let track = if horizontal { area.width } else { area.height } as usize;
    let cell = |offset: usize| match horizontal {
        true => (area.x + offset as u16, area.y),
        false => (area.x, area.y + offset as u16),
    };
    if visible {
        let faint = theme::lerp(palette.bg, palette.scroll_thumb, 0.45);
        let mut symbol = [0; 4];
        let symbol = look.track.encode_utf8(&mut symbol);
        for offset in 0..track {
            buf[cell(offset)].set_symbol(symbol).set_fg(faint);
        }
    }
    let mut symbol = [0; 4];
    let symbol = look.thumb.encode_utf8(&mut symbol);
    for offset in bar.thumb(track).take_while(|&o| o < track) {
        buf[cell(offset)]
            .set_symbol(symbol)
            .set_fg(palette.scroll_thumb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_spans_the_viewport_share() {
        let bar = Bar::new(100, 25, 0);
        assert_eq!(bar.thumb(20), 0..5);
        assert_eq!(Bar::new(100, 25, 75).thumb(20), 15..20);
        // Scrolled past the end: still at the bottom.
        assert_eq!(Bar::new(100, 25, 99).thumb(20), 15..20);
        // Never shorter than a cell.
        assert_eq!(Bar::new(100_000, 10, 0).thumb(20).len(), 1);
    }

    #[test]
    fn position_for_inverts_thumb() {
        let bar = Bar::new(1000, 40, 0);
        for position in [0, 1, 100, 480, 959, 960] {
            let shown = Bar { position, ..bar };
            let top = shown.thumb(30).start;
            let back = Bar {
                position: bar.position_for(top as isize, 30),
                ..bar
            };
            assert_eq!(back.thumb(30).start, top);
        }
        assert_eq!(bar.position_for(-5, 30), 0);
        assert_eq!(bar.position_for(500, 30), bar.max_position());
    }

    #[test]
    fn looks_come_from_the_style_or_own_characters() {
        let mut settings = Settings::default();
        let look = |s: &Settings, axis| {
            let look = Look::of(s, axis);
            (look.thumb, look.track)
        };
        assert_eq!(look(&settings, Axis::Vertical), ('┃', '│'));
        assert_eq!(look(&settings, Axis::Horizontal), ('━', '─'));
        settings.scrollbar_style = "block".into();
        assert_eq!(look(&settings, Axis::Vertical), ('▐', '▐'));
        assert_eq!(look(&settings, Axis::Horizontal), ('▄', '▄'));
        settings.scrollbar_characters = "#.".into();
        assert_eq!(look(&settings, Axis::Horizontal), ('#', '.'));
        settings.scrollbar_characters = "▐▕▄▁".into();
        assert_eq!(look(&settings, Axis::Vertical), ('▐', '▕'));
        assert_eq!(look(&settings, Axis::Horizontal), ('▄', '▁'));
        // Three, or a wide one: the style's.
        for wrong in ["abc", "日."] {
            settings.scrollbar_characters = wrong.into();
            assert_eq!(look(&settings, Axis::Vertical), ('▐', '▐'), "{wrong}");
        }
        settings.scrollbar_vertical = "hidden".into();
        assert_eq!(Show::of(&settings, Axis::Vertical), Show::Hidden);
        assert_eq!(Show::of(&settings, Axis::Horizontal), Show::Auto);
    }

    #[test]
    fn grab_keeps_the_offset_or_centers() {
        let bar = Bar::new(100, 25, 0);
        assert_eq!(bar.grab(3, 20), 3);
        assert_eq!(bar.grab(12, 20), 2);
    }
}
