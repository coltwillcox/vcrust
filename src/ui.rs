//! Rendering: title bar, bordered editor view with line-number gutter and
//! scrollbar, status bar. Styled after the Synthwave x Fluoromachine theme.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::{app::App, theme};

pub fn render(frame: &mut Frame, app: &mut App) {
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::FG)),
        frame.area(),
    );

    let [title, body, status] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    render_title(frame, app, title);
    render_editor(frame, app, body);
    render_status(frame, app, status);
}

/// Splits `text` into one span per char, colored along a gradient: as the
/// foreground, or as the background with black text.
fn gradient_spans(text: &str, stops: &[Color], as_bg: bool) -> Vec<Span<'static>> {
    let n = text.chars().count().max(2) - 1;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            let color = theme::gradient(stops, i as f32 / n as f32);
            let style = if as_bg {
                Style::new().fg(theme::BG).bg(color)
            } else {
                Style::new().fg(color)
            };
            Span::styled(c.to_string(), style.add_modifier(Modifier::BOLD))
        })
        .collect()
}

fn render_title(frame: &mut Frame, app: &App, area: Rect) {
    let logo = Line::from(gradient_spans(" ▶ VCRUST ", theme::LOGO_GRADIENT, false));
    let caption = Line::styled(
        format!("{} — VCRust", app.editor.buffer.name()),
        Style::new().fg(theme::PURPLE),
    )
    .centered();
    frame.render_widget(caption, area);
    frame.render_widget(logo, area);
}

fn render_editor(frame: &mut Frame, app: &mut App, area: Rect) {
    let ed = &mut app.editor;

    // The block's top border doubles as the tab strip: the active tab is
    // white, with a purple dot when modified.
    let mut tab = vec![Span::styled(
        format!(" {} ", ed.buffer.name()),
        Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
    )];
    if ed.buffer.is_dirty() {
        tab.push(Span::styled("● ", Style::new().fg(theme::MAGENTA)));
    }
    let block = Block::new()
        .borders(Borders::TOP | Borders::BOTTOM)
        .border_style(Style::new().fg(theme::PURPLE))
        .title(Line::from(tab));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    paint_background_glow(frame.buffer_mut(), inner);

    let buffer_lines = ed.buffer.len_lines();
    // Line numbers plus one space of padding on each side.
    let gutter_width = buffer_lines.to_string().len() as u16 + 2;
    let [gutter, text, scrollbar] = Layout::horizontal([
        Constraint::Length(gutter_width),
        Constraint::Fill(1),
        Constraint::Length(1),
    ])
    .areas(inner);

    ed.scroll_to_cursor(text.width as usize, text.height as usize);
    let cursor = ed.cursor();
    let scroll = ed.scroll();
    let visible = scroll.line..buffer_lines.min(scroll.line + text.height as usize);

    let numbers: Vec<Line> = visible
        .clone()
        .map(|i| {
            let style = if i == cursor.line {
                Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::PURPLE)
            };
            Line::styled(
                format!("{:>w$} ", i + 1, w = gutter_width as usize - 1),
                style,
            )
        })
        .collect();

    // Assumes one terminal cell per char; tabs are shown as a single space.
    let lines: Vec<Line> = visible
        .clone()
        .map(|i| {
            let content: String = ed
                .buffer
                .line(i)
                .chars()
                .take(ed.buffer.line_len(i))
                .skip(scroll.col)
                .take(text.width as usize)
                .map(|c| if c == '\t' { ' ' } else { c })
                .collect();
            Line::raw(content)
        })
        .collect();

    frame.render_widget(Paragraph::new(numbers), gutter);
    frame.render_widget(Paragraph::new(lines), text);

    if buffer_lines > text.height as usize {
        let mut state = ScrollbarState::new(buffer_lines.saturating_sub(text.height as usize))
            .position(scroll.line)
            .viewport_content_length(text.height as usize);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("▐")
            .thumb_style(Style::new().fg(theme::SCROLL_THUMB));
        frame.render_stateful_widget(bar, scrollbar, &mut state);
    }

    if visible.contains(&cursor.line) {
        let row = text.y + (cursor.line - scroll.line) as u16;
        underline_current_line(frame.buffer_mut(), Rect::new(text.x, row, text.width, 1));

        let col = text.x + (cursor.col - scroll.col) as u16;
        frame.set_cursor_position((col, row));
    }
}

/// The theme fades the editor background from black to plum over its
/// bottom third.
fn paint_background_glow(buf: &mut Buffer, area: Rect) {
    let height = area.height.max(1) as f32;
    for dy in 0..area.height {
        let pos = (dy as f32 + 0.5) / height;
        if pos < theme::GLOW_START {
            continue;
        }
        let t = (pos - theme::GLOW_START) / (1.0 - theme::GLOW_START);
        let color = theme::gradient(&[theme::BG, theme::BG_GLOW], t);
        buf.set_style(
            Rect::new(area.x, area.y + dy, area.width, 1),
            Style::new().bg(color),
        );
    }
}

/// The theme outlines the current line with a purple→magenta→purple
/// gradient border; a terminal row can only carry an underline.
fn underline_current_line(buf: &mut Buffer, row: Rect) {
    let n = row.width.max(2) - 1;
    for dx in 0..row.width {
        let color = theme::gradient(theme::BORDER_GRADIENT, dx as f32 / n as f32);
        buf[(row.x + dx, row.y)].set_style(
            Style::new()
                .add_modifier(Modifier::UNDERLINED)
                .underline_color(color),
        );
    }
}

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    let buffer = &app.editor.buffer;
    let cursor = app.editor.cursor();

    let badge = if buffer.is_dirty() {
        " ● REC "
    } else {
        " ▶ PLAY "
    };
    let mut left = gradient_spans(badge, theme::BADGE_GRADIENT, true);
    left.push(Span::raw(" "));
    left.push(match &app.message {
        Some(msg) => Span::styled(msg.clone(), Style::new().fg(theme::YELLOW)),
        None => Span::styled("Ctrl+S save · Ctrl+Q quit", Style::new().fg(theme::PURPLE)),
    });

    let position = format!(" Ln {}, Col {} ", cursor.line + 1, cursor.col + 1);
    let [left_area, right_area] = Layout::horizontal([
        Constraint::Fill(1),
        Constraint::Length(position.chars().count() as u16),
    ])
    .areas(area);

    // Rendered into separate areas so a long message is clipped instead of
    // running into the cursor position.
    frame.render_widget(Line::from(left), left_area);
    frame.render_widget(
        Line::styled(position, Style::new().fg(theme::MAGENTA)),
        right_area,
    );
}
