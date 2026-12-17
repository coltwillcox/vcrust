//! The definition and references peek: the selected target's code,
//! highlighted, in a box under the line, with the targets listed beside it.

use std::time::Instant;

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
    widgets::{Borders, Clear},
};
use unicode_width::UnicodeWidthStr;

use super::{HIGHLIGHT_BUDGET, purple_border};
use crate::{
    app::{LocationPeek, PeekHit},
    editor::Editor,
    find::Button,
    text, theme,
};

/// Rows of the box, borders included.
const MAX_HEIGHT: u16 = 16;

/// What [`render_location_peek`] drew: its area, its parts and whether
/// highlighting is still going.
pub(super) struct DrawnPeek {
    pub area: Rect,
    pub hits: Vec<(Rect, PeekHit)>,
    pub pending: bool,
}

/// Draws the peek under its line of `ed`, or above it without room below.
/// `None` when `ed` isn't its file; an empty area when the line is off screen.
pub(super) fn render_location_peek(
    frame: &mut Frame,
    icons: crate::icons::IconSet,
    peek: &mut LocationPeek,
    ed: &Editor,
    body: Rect,
    text: Rect,
) -> Option<DrawnPeek> {
    if ed.buffer.path() != Some(peek.path.as_path()) {
        return None;
    }
    let nothing = DrawnPeek {
        area: Rect::default(),
        hits: Vec::new(),
        pending: false,
    };
    let Some(row) = ed.last_row_of(peek.line).filter(|_| text.height >= 6) else {
        return Some(nothing);
    };
    let height = (text.height / 2).clamp(5, MAX_HEIGHT);
    let below = text.y + row as u16 + 1;
    let y = if below + height <= text.bottom() {
        below
    } else {
        (below - 1).saturating_sub(height).max(text.y)
    };
    let area = Rect::new(body.x, y, body.width, height);
    frame.render_widget(Clear, area);
    super::mark_box(area);

    let count = peek.targets.len();
    let target = peek.target().clone();
    let title = if count == 1 {
        format!(
            " {}:{} · {} ",
            target.relative,
            target.line + 1,
            peek.kind.title(1)
        )
    } else {
        format!(
            " {}:{} · {} ({} of {count}) ",
            target.relative,
            target.line + 1,
            peek.kind.title(count),
            peek.selected + 1
        )
    };
    let block = purple_border(Borders::TOP | Borders::BOTTOM)
        .title(Span::styled(
            title,
            Style::new()
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::new().bg(theme::palette().bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut hits = Vec::new();
    // Title buttons, right to left.
    let mut right = area.right().saturating_sub(1);
    let mut buttons = vec![(PeekHit::Close, icons.find_button(Button::Close))];
    if count > 1 {
        buttons.push((PeekHit::Next, icons.find_button(Button::Next)));
        buttons.push((PeekHit::Previous, icons.find_button(Button::Previous)));
    }
    for (hit, icon) in buttons {
        let width = icon.width() as u16 + 2;
        right = right.saturating_sub(width);
        let rect = Rect::new(right, area.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {icon} "), Style::new().fg(theme::palette().info)),
            rect,
        );
        hits.push((rect, hit));
    }

    // With several targets and room, the list on the right.
    let (code, list) = if count > 1 && inner.width >= 50 {
        let list_width = (inner.width / 3).clamp(24, 50);
        let code = Rect::new(inner.x, inner.y, inner.width - list_width - 1, inner.height);
        let list = Rect::new(code.right() + 1, inner.y, list_width, inner.height);
        let buf = frame.buffer_mut();
        for y in inner.y..inner.bottom() {
            buf[(code.right(), y)]
                .set_symbol("│")
                .set_fg(theme::palette().border);
        }
        (code, Some(list))
    } else {
        (inner, None)
    };

    let pending = render_code(frame, peek, code);
    hits.push((code, PeekHit::Code));
    if let Some(list) = list {
        render_list(frame, peek, list, &mut hits);
    }
    Some(DrawnPeek {
        area,
        hits,
        pending,
    })
}

/// The selected target's lines around it: numbers, highlighted text, its line
/// tinted and the symbol marked. Returns whether highlighting goes on.
fn render_code(frame: &mut Frame, peek: &mut LocationPeek, area: Rect) -> bool {
    let target = peek.target().clone();
    let Some(file) = peek.files.get_mut(&target.path) else {
        return false;
    };
    let lines = file.buffer.len_lines();
    let rows = area.height as usize;
    // The target a third of the way down.
    let first = target
        .line
        .saturating_sub(rows / 3)
        .min(lines.saturating_sub(rows));
    let last = (first + rows).min(lines);
    let done = file.highlight(last, Instant::now() + HIGHLIGHT_BUDGET);

    let digits = last.to_string().len();
    let gutter = digits as u16 + 3;
    let text_width = area.width.saturating_sub(gutter) as usize;
    let palette = theme::palette();
    let target_bg = theme::lerp(palette.bg, palette.border, 0.2);
    let symbol_bg = theme::lerp(
        palette.bg,
        palette.find_highlight,
        theme::FIND_HIGHLIGHT_ALPHA,
    );
    let buf = frame.buffer_mut();
    for (i, line) in (first..last).enumerate() {
        let y = area.y + i as u16;
        let is_target = line == target.line;
        let number_style = if is_target {
            Style::new().fg(palette.emphasis)
        } else {
            Style::new().fg(palette.border)
        };
        buf.set_string(area.x, y, format!(" {:>digits$}  ", line + 1), number_style);
        // A style per char: the grammar's, the symbol marked.
        let content = file.line(line);
        let mut styles = Vec::with_capacity(content.len());
        if let Some(runs) = file.runs(line) {
            for run in runs {
                styles.extend(std::iter::repeat_n(run.style, run.len));
            }
        }
        let base = Style::new().fg(palette.fg);
        let chars = content.chars().enumerate().map(|(col, c)| {
            let mut style = styles.get(col).copied().unwrap_or(base);
            if is_target && target.cols.contains(&col) {
                style = style.bg(symbol_bg);
            }
            (c, style)
        });
        let mut x = area.x + gutter;
        for (piece, style) in text::visible_runs(chars, 0, text_width) {
            let width = piece.width() as u16;
            buf.set_string(x, y, &piece, style);
            x += width;
        }
        if is_target {
            for x in area.x + gutter..area.right() {
                let cell = &mut buf[(x, y)];
                if cell.bg == palette.bg || cell.bg == ratatui::style::Color::Reset {
                    cell.set_bg(target_bg);
                }
            }
        }
    }
    !done
}

/// The targets: file name, line and the line's text; the selected one marked.
fn render_list(
    frame: &mut Frame,
    peek: &mut LocationPeek,
    area: Rect,
    hits: &mut Vec<(Rect, PeekHit)>,
) {
    let rows = area.height as usize;
    if peek.selected < peek.list_scroll {
        peek.list_scroll = peek.selected;
    } else if peek.selected >= peek.list_scroll + rows {
        peek.list_scroll = peek.selected + 1 - rows;
    }
    let palette = theme::palette();
    let buf = frame.buffer_mut();
    for (i, index) in (peek.list_scroll..peek.targets.len())
        .take(rows)
        .enumerate()
    {
        let target = &peek.targets[index];
        let y = area.y + i as u16;
        let row = Rect::new(area.x, y, area.width, 1);
        let selected = index == peek.selected;
        let name = target
            .path
            .file_name()
            .map_or_else(|| target.relative.clone(), |n| n.to_string_lossy().into());
        let line_text = peek
            .files
            .get(&target.path)
            .map(|file| file.line(target.line))
            .unwrap_or_default();
        let place = format!(" {name}:{} ", target.line + 1);
        let (place_style, text_style) = if selected {
            let bg = theme::lerp(palette.bg, palette.border, 0.45);
            (
                Style::new()
                    .fg(palette.emphasis)
                    .bg(bg)
                    .add_modifier(Modifier::BOLD),
                Style::new().fg(palette.fg).bg(bg),
            )
        } else {
            (Style::new().fg(palette.fg), Style::new().fg(palette.border))
        };
        if selected {
            buf.set_style(row, place_style);
        }
        let shown: String = text::visible_runs(
            place
                .chars()
                .chain(line_text.trim().chars())
                .map(|c| (c, ())),
            0,
            area.width as usize,
        )
        .into_iter()
        .map(|(part, ())| part)
        .collect();
        let place_chars = place.chars().count();
        let (head, tail): (String, String) = (
            shown.chars().take(place_chars).collect(),
            shown.chars().skip(place_chars).collect(),
        );
        buf.set_string(area.x, y, &head, place_style);
        buf.set_string(area.x + head.width() as u16, y, &tail, text_style);
        hits.push((row, PeekHit::Row(index)));
    }
}
