//! Vertical scrollbars: the thumb drawn over a track, and the scroll a
//! press or drag on the track asks for.

use std::ops::Range;

use ratatui::{buffer::Buffer, layout::Rect};

use crate::theme;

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

/// Draws the thumb in `area`, a column, when there is something to scroll.
pub fn render(buf: &mut Buffer, area: Rect, bar: Bar) {
    if !bar.overflows() || area.is_empty() {
        return;
    }
    let thumb = bar.thumb(area.height as usize);
    for offset in thumb {
        let y = area.y + offset as u16;
        if y < area.bottom() {
            buf[(area.x, y)]
                .set_symbol("▐")
                .set_fg(theme::palette().scroll_thumb);
        }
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
    fn grab_keeps_the_offset_or_centers() {
        let bar = Bar::new(100, 25, 0);
        assert_eq!(bar.grab(3, 20), 3);
        assert_eq!(bar.grab(12, 20), 2);
    }
}
