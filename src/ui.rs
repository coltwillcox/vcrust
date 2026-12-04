//! Rendering: title bar, editor view with line-number gutter, status bar.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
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

fn render_title(frame: &mut Frame, app: &App, area: Rect) {
    let line = Line::from(vec![
        Span::styled(
            " ▶ VCRUST ",
            Style::new()
                .fg(theme::NEON_PINK)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::new().fg(theme::FG_DIM)),
        Span::styled(app.editor.buffer.name(), Style::new().fg(theme::NEON_CYAN)),
    ]);
    frame.render_widget(
        Paragraph::new(line).style(Style::new().bg(theme::BG_BAR)),
        area,
    );
}

fn render_editor(frame: &mut Frame, app: &mut App, area: Rect) {
    let ed = &mut app.editor;
    let buffer_lines = ed.buffer.len_lines();
    // Line numbers plus one space of padding on each side.
    let gutter_width = buffer_lines.to_string().len() as u16 + 2;

    let [gutter, text] =
        Layout::horizontal([Constraint::Length(gutter_width), Constraint::Fill(1)]).areas(area);

    ed.scroll_to_cursor(text.width as usize, text.height as usize);
    let cursor = ed.cursor();
    let scroll = ed.scroll();

    let visible = scroll.line..buffer_lines.min(scroll.line + text.height as usize);

    let numbers: Vec<Line> = visible
        .clone()
        .map(|i| {
            let style = if i == cursor.line {
                Style::new()
                    .fg(theme::NEON_YELLOW)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::FG_DIM)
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

    // Highlight the current line across gutter and text.
    if visible.contains(&cursor.line) {
        let row = area.y + (cursor.line - scroll.line) as u16;
        let row_rect = Rect::new(area.x, row, area.width, 1);
        frame
            .buffer_mut()
            .set_style(row_rect, Style::new().bg(theme::BG_CURRENT_LINE));

        let col = text.x + (cursor.col - scroll.col) as u16;
        frame.set_cursor_position((col, row));
    }
}

fn render_status(frame: &mut Frame, app: &App, area: Rect) {
    let buffer = &app.editor.buffer;
    let cursor = app.editor.cursor();

    let mode = if buffer.is_dirty() {
        Span::styled(
            " ● REC ",
            Style::new().fg(theme::BG).bg(theme::NEON_PINK).bold(),
        )
    } else {
        Span::styled(
            " ▶ PLAY ",
            Style::new().fg(theme::BG).bg(theme::NEON_CYAN).bold(),
        )
    };

    let mut left = vec![mode, Span::raw(" ")];
    match &app.message {
        Some(msg) => left.push(Span::styled(
            msg.clone(),
            Style::new().fg(theme::NEON_YELLOW),
        )),
        None => left.push(Span::styled(
            "Ctrl+S save · Ctrl+Q quit",
            Style::new().fg(theme::FG_DIM),
        )),
    }

    let right = Line::from(Span::styled(
        format!("Ln {}, Col {} ", cursor.line + 1, cursor.col + 1),
        Style::new().fg(theme::NEON_PURPLE),
    ))
    .right_aligned();

    let bar = Style::new().bg(theme::BG_BAR);
    frame.render_widget(Paragraph::new(Line::from(left)).style(bar), area);
    frame.render_widget(right, area);
}
