//! Rendering of the workbench: title bar, activity bar, sidebar, editor and
//! status bar. Styled after the Synthwave x Fluoromachine theme.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use crate::{
    app::{App, Focus},
    editor::Editor,
    layout::Areas,
    text, theme,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::FG)),
        frame.area(),
    );

    let areas = Areas::compute(frame.area(), &app.layout);
    if areas.sidebar.is_none() && app.focus == Focus::Sidebar {
        app.focus = Focus::Editor;
    }
    app.view.areas = areas;

    render_title(frame, app, areas.title);
    render_activity_bar(frame, areas.activity_bar);
    if let Some(sidebar) = areas.sidebar {
        render_sidebar(frame, app, sidebar);
    }
    render_editor_part(frame, app, areas.editor);
    render_status(frame, app, areas.status);

    if !theme::truecolor_supported() {
        for cell in &mut frame.buffer_mut().content {
            cell.fg = theme::to_ansi256(cell.fg);
            cell.bg = theme::to_ansi256(cell.bg);
            cell.underline_color = theme::to_ansi256(cell.underline_color);
        }
    }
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

fn purple_border(borders: Borders) -> Block<'static> {
    Block::new()
        .borders(borders)
        .border_style(Style::new().fg(theme::PURPLE))
}

/// VS Code's default window title: `file - folder - app`.
fn render_title(frame: &mut Frame, app: &App, area: Rect) {
    let mut parts = Vec::new();
    if let Some(ed) = app.workspace.active() {
        parts.push(ed.buffer.name());
    }
    parts.push(app.workspace.root_name());
    parts.push("VCRust".into());

    let caption = Line::styled(parts.join(" - "), Style::new().fg(theme::PURPLE)).centered();
    let logo = Line::from(gradient_spans(" ▶ VCRUST ", theme::LOGO_GRADIENT, false));
    frame.render_widget(caption, area);
    frame.render_widget(logo, area);
}

/// Icons arrive in Phase 1; for now only the border.
fn render_activity_bar(frame: &mut Frame, area: Rect) {
    frame.render_widget(purple_border(Borders::RIGHT), area);
}

/// The explorer tree arrives in Phase 1; for now the view title and root.
fn render_sidebar(frame: &mut Frame, app: &App, area: Rect) {
    let block = purple_border(Borders::RIGHT);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let title_style = if app.focus == Focus::Sidebar {
        Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::MAGENTA)
    };
    let lines = vec![
        Line::styled(" EXPLORER", title_style),
        Line::styled(
            format!(" ▾ {}", app.workspace.root_name().to_uppercase()),
            Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
        ),
    ];
    frame.render_widget(Paragraph::new(lines), inner);
}

fn render_editor_part(frame: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.focus == Focus::Editor;
    match app.workspace.active_mut() {
        Some(ed) => {
            let (body, text) = render_editor(frame, ed, area, focused);
            app.view.editor_body = body;
            app.view.editor_text = text;
        }
        None => {
            render_welcome(frame, area);
            app.view.editor_body = Rect::default();
            app.view.editor_text = Rect::default();
        }
    }
}

fn render_welcome(frame: &mut Frame, area: Rect) {
    let key = |k: &'static str, what: &'static str| {
        Line::from(vec![
            Span::styled(format!("{k:>12}  "), Style::new().fg(theme::YELLOW)),
            Span::styled(format!("{what:<16}"), Style::new().fg(theme::PURPLE)),
        ])
    };
    let lines = vec![
        Line::from(gradient_spans("▶ VCRUST", theme::LOGO_GRADIENT, false)),
        Line::default(),
        key("vcrust FILE", "Open a file"),
        key("Ctrl+B", "Toggle sidebar"),
        key("Ctrl+Q", "Eject"),
    ];
    let height = lines.len() as u16;
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(height),
        Constraint::Fill(1),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(lines).centered(), middle);
}

/// Draws a document and returns its body (line numbers + text) and text areas.
fn render_editor(frame: &mut Frame, ed: &mut Editor, area: Rect, focused: bool) -> (Rect, Rect) {
    // The block's top border doubles as the tab strip: the active tab is
    // white, with a magenta dot when modified. Real tabs arrive in Phase 2.
    let mut tab = vec![Span::styled(
        format!(" {} ", ed.buffer.name()),
        Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
    )];
    if ed.buffer.is_dirty() {
        tab.push(Span::styled("● ", Style::new().fg(theme::MAGENTA)));
    }
    let block = purple_border(Borders::TOP | Borders::BOTTOM).title(Line::from(tab));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    paint_background_glow(frame.buffer_mut(), inner);

    let buffer_lines = ed.buffer.len_lines();
    // Line numbers plus one space of padding on each side.
    let gutter_width = buffer_lines.to_string().len() as u16 + 2;
    let [body, scrollbar] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
    let [gutter, text] =
        Layout::horizontal([Constraint::Length(gutter_width), Constraint::Fill(1)]).areas(body);

    ed.prepare_view(text.width as usize, text.height as usize);
    let cursor = ed.cursor();
    let scroll_line = ed.scroll_line();
    let scroll_vcol = ed.scroll_vcol();
    let visible = scroll_line..buffer_lines.min(scroll_line + text.height as usize);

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

    let lines: Vec<Line> = visible
        .clone()
        .map(|i| {
            Line::raw(text::visible_text(
                ed.buffer.line_chars(i),
                scroll_vcol,
                text.width as usize,
            ))
        })
        .collect();

    frame.render_widget(Paragraph::new(numbers), gutter);
    frame.render_widget(Paragraph::new(lines), text);

    if buffer_lines > text.height as usize {
        let mut state = ScrollbarState::new(buffer_lines.saturating_sub(text.height as usize))
            .position(scroll_line)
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
        let row = text.y + (cursor.line - scroll_line) as u16;
        underline_current_line(frame.buffer_mut(), Rect::new(text.x, row, text.width, 1));

        let vcol = ed.cursor_vcol();
        let on_screen = (scroll_vcol..scroll_vcol + text.width as usize).contains(&vcol);
        if focused && on_screen {
            frame.set_cursor_position((text.x + (vcol - scroll_vcol) as u16, row));
        }
    }

    (body, text)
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
    let active = app.workspace.active();

    let badge = if active.is_some_and(|ed| ed.buffer.is_dirty()) {
        " ● REC "
    } else {
        " ▶ PLAY "
    };
    let mut left = gradient_spans(badge, theme::BADGE_GRADIENT, true);
    left.push(Span::raw(" "));
    left.push(match &app.message {
        Some(msg) => Span::styled(msg.clone(), Style::new().fg(theme::YELLOW)),
        None => Span::styled(
            "Ctrl+S save · Ctrl+B sidebar · Ctrl+Q quit",
            Style::new().fg(theme::PURPLE),
        ),
    });

    let position = match active {
        Some(ed) => {
            let cursor = ed.cursor();
            format!(" Ln {}, Col {} ", cursor.line + 1, ed.cursor_vcol() + 1)
        }
        None => String::new(),
    };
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
