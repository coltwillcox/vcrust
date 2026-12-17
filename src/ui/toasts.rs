//! Toasts: notifications popped up at the bottom right (`vcrust.toasts`),
//! sliding in from the right and fading after a few seconds.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::Rect,
    style::Style,
    text::Line,
    widgets::{Borders, Widget},
};
use unicode_width::UnicodeWidthStr;

use super::purple_border;
use crate::{
    app::{App, TOAST_FADE, TOAST_LIFE, TOAST_SLIDE, Toast},
    layout::Areas,
    theme,
};

/// Widest a toast's text goes, and its most rows.
const TEXT_WIDTH: usize = 48;
const TEXT_ROWS: usize = 3;

/// Draws the toasts upward from just above the status bar's border, newest
/// lowest, against the right edge.
pub(super) fn render_toasts(frame: &mut Frame, app: &mut App, areas: &Areas) {
    app.notifications.expire_toasts();
    app.view.toasts.clear();
    let still = super::cassette::still();
    let right = areas.status.right();
    // Inside the outer frame, so a toast sliding in doesn't cut its edge.
    let clip = Rect::new(
        areas.status.x,
        areas.title.bottom(),
        areas.status.width,
        areas.status_border.y.saturating_sub(areas.title.bottom()),
    );
    let mut bottom = areas.status_border.y;
    for toast in app.notifications.toasts.iter().rev() {
        let lines = toast_lines(&toast.text);
        let width = lines.iter().map(|l| l.width()).max().unwrap_or(0) as u16 + 4;
        let height = lines.len() as u16 + 2;
        let Some(top) = bottom.checked_sub(height) else {
            break;
        };
        let Some(left) = right.checked_sub(width + 1) else {
            break;
        };
        if top < areas.title.bottom() || left < areas.status.x {
            break;
        }
        let rect = Rect::new(left, top, width, height);
        let (shift, fade) = if still {
            (0, 0.0)
        } else {
            motion(toast, width + 1)
        };
        draw(frame.buffer_mut(), rect, &lines, shift, fade, clip);
        app.view.toasts.push(rect);
        bottom = top;
    }
    // Newest last, as the list.
    app.view.toasts.reverse();
}

/// How far right a toast still is as it slides in, and how far it has faded
/// (0 to 1) as it goes.
fn motion(toast: &Toast, way: u16) -> (u16, f32) {
    let age = toast.at.elapsed();
    let shift = if age < TOAST_SLIDE {
        let left = 1.0 - age.as_secs_f32() / TOAST_SLIDE.as_secs_f32();
        (way as f32 * left.powi(3)).round() as u16
    } else {
        0
    };
    let fading = TOAST_LIFE - TOAST_FADE;
    let fade = if age > fading {
        ((age - fading).as_secs_f32() / TOAST_FADE.as_secs_f32()).min(1.0)
    } else {
        0.0
    };
    (shift, fade)
}

/// The text's rows: its lines, wrapped at `TEXT_WIDTH`, `…` past `TEXT_ROWS`.
fn toast_lines(text: &str) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    for line in text.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
        let mut row = String::new();
        for c in line.chars() {
            if row.width() + c.to_string().width() > TEXT_WIDTH {
                rows.push(std::mem::take(&mut row));
            }
            row.push(c);
        }
        rows.push(row);
    }
    if rows.len() > TEXT_ROWS {
        rows.truncate(TEXT_ROWS);
        let last = &mut rows[TEXT_ROWS - 1];
        while last.width() + 1 > TEXT_WIDTH {
            last.pop();
        }
        last.push('…');
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

/// Draws a toast at `rect`, `shift` columns further right (cut off outside
/// `clip`), faded `fade` toward its background.
fn draw(buf: &mut Buffer, rect: Rect, lines: &[String], shift: u16, fade: f32, clip: Rect) {
    let p = theme::palette();
    let own_area = Rect::new(0, 0, rect.width, rect.height);
    let mut own = Buffer::empty(own_area);
    // As a hover's.
    let block = purple_border(Borders::ALL).style(Style::new().bg(p.bg).fg(p.fg));
    let inner = block.inner(own_area);
    block.render(own_area, &mut own);
    for (i, line) in lines.iter().enumerate() {
        Line::styled(line.as_str(), Style::new().fg(p.fg)).render(
            Rect::new(
                inner.x + 1,
                inner.y + i as u16,
                inner.width.saturating_sub(2),
                1,
            ),
            &mut own,
        );
    }
    super::mark_box(Rect::new(rect.x + shift, rect.y, rect.width, rect.height).intersection(clip));
    for y in 0..rect.height {
        for x in 0..rect.width {
            let to = (rect.x + x + shift, rect.y + y);
            if !clip.contains(to.into()) {
                continue;
            }
            let mut cell = own[(x, y)].clone();
            if fade > 0.0 {
                cell.fg = theme::lerp(cell.fg, p.bg, fade);
            }
            buf[to] = cell;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_wraps_and_stops_at_three_rows() {
        assert_eq!(toast_lines("Pushed"), ["Pushed"]);
        let long = "x".repeat(TEXT_WIDTH + 5);
        assert_eq!(toast_lines(&long), ["x".repeat(TEXT_WIDTH), "x".repeat(5)]);
        let rows = toast_lines("a\n\nb\nc\nd");
        assert_eq!(rows, ["a", "b", "c…"], "blank lines skipped, cut with …");
    }
}
