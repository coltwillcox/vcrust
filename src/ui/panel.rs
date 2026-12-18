//! The panel under the editors: the integrated terminal and Problems.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::Span,
    widgets::{Block, Borders, Clear},
};
use unicode_width::UnicodeWidthStr;

use super::{lsp, popups::render_field, purple_border};
use crate::{
    app::{App, Focus, PanelButton, PanelView},
    theme,
};

/// The terminal panel: header with title, shell tabs and buttons, over the
/// active shell.
/// Header buttons from the right edge leftwards, while they clear `x`.
/// Returns the leftmost drawn button's x.
fn render_buttons(
    frame: &mut Frame,
    app: &mut App,
    header: Rect,
    x: u16,
    buttons: &[PanelButton],
) -> u16 {
    let mut right = header.right().saturating_sub(1);
    for &button in buttons {
        let icon = app.icons.panel_button(button);
        let width = icon.width() as u16 + 2;
        if right < x + width {
            break;
        }
        right -= width;
        let rect = Rect::new(right, header.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {icon} "), Style::new().fg(theme::palette().info)),
            rect,
        );
        app.view.panel_buttons.push((rect, button));
    }
    right
}

pub(super) fn render_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.panel = area;
    let [header, screen] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    app.view.panel_screen = screen;
    let focused = app.focus == Focus::Terminal;

    // The header sits on the top border.
    frame.render_widget(purple_border(Borders::TOP), header);
    let title_style = if focused {
        Style::new()
            .fg(theme::palette().fg)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::new()
            .fg(theme::palette().fg)
            .add_modifier(Modifier::BOLD)
    };
    let mut x = header.x + 1;
    let mut put = |frame: &mut Frame, text: &str, style: Style| {
        let width = (text.width() as u16).min(header.right().saturating_sub(x));
        let rect = Rect::new(x, header.y, width, 1);
        frame.render_widget(Span::styled(text.to_string(), style), rect);
        x += width;
        rect
    };
    // PROBLEMS and TERMINAL; the active one underlined.
    let (errors, warnings) = app.lsp.counts();
    let problems = if errors + warnings > 0 {
        format!(" PROBLEMS {} ", errors + warnings)
    } else {
        " PROBLEMS ".to_string()
    };
    let unselected = Style::new()
        .fg(theme::palette().border)
        .add_modifier(Modifier::BOLD);
    let console = app.panel.console && !app.panel.problems;
    let style = |on: bool| if on { title_style } else { unselected };
    let rect = put(frame, &problems, style(app.panel.problems));
    app.view.panel_views.push((rect, PanelView::Problems));
    // Shortened where the Problems filter needs the room.
    let label = match header.width >= 120 {
        true => " DEBUG CONSOLE ",
        false => " DEBUG ",
    };
    let rect = put(frame, label, style(console));
    app.view.panel_views.push((rect, PanelView::Console));
    let rect = put(frame, " TERMINAL ", style(!app.panel.problems && !console));
    app.view.panel_views.push((rect, PanelView::Terminal));
    let size = if app.panel.maximized {
        PanelButton::Restore
    } else {
        PanelButton::Maximize
    };
    if app.panel.problems {
        let left = render_buttons(frame, app, header, x, &[PanelButton::Close, size]);
        render_problem_controls(frame, app, header, x, left);
        frame.render_widget(Clear, screen);
        lsp::render_problems(frame, app, screen);
        return;
    }
    if console {
        render_buttons(frame, app, header, x, &[PanelButton::Close, size]);
        frame.render_widget(Clear, screen);
        render_console(frame, app, screen);
        return;
    }
    for (i, label) in app.panel.labels().iter().enumerate() {
        let style = if i == app.panel.active {
            Style::new()
                .fg(theme::palette().emphasis)
                .bg(theme::palette().surface)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().border)
        };
        put(frame, " ", Style::new());
        let rect = put(frame, &format!(" {label} "), style);
        app.view.panel_tabs.push((rect, i));
    }
    let buttons = [
        PanelButton::Close,
        size,
        PanelButton::Kill,
        PanelButton::New,
    ];
    render_buttons(frame, app, header, x, &buttons);

    frame.render_widget(Clear, screen);
    let Some(shell) = app.panel.active_mut() else {
        return;
    };
    shell.resize(screen.height, screen.width);
    let buf = frame.buffer_mut();
    let cursor = shell.with_screen(|term| {
        for row in 0..screen.height {
            for col in 0..screen.width {
                let Some(cell) = term.cell(row, col) else {
                    continue;
                };
                if cell.is_wide_continuation() {
                    continue;
                }
                let mut fg = terminal_color(cell.fgcolor(), theme::palette().fg);
                let mut bg = terminal_color(cell.bgcolor(), theme::palette().bg);
                if cell.inverse() {
                    std::mem::swap(&mut fg, &mut bg);
                }
                let mut style = Style::new().fg(fg).bg(bg);
                for (on, modifier) in [
                    (cell.bold(), Modifier::BOLD),
                    (cell.dim(), Modifier::DIM),
                    (cell.italic(), Modifier::ITALIC),
                    (cell.underline(), Modifier::UNDERLINED),
                ] {
                    if on {
                        style = style.add_modifier(modifier);
                    }
                }
                let symbol = if cell.has_contents() {
                    cell.contents()
                } else {
                    " "
                };
                buf[(screen.x + col, screen.y + row)]
                    .set_symbol(symbol)
                    .set_style(style);
            }
        }
        let shown = !term.hide_cursor() && term.scrollback() == 0;
        shown.then(|| term.cursor_position())
    });
    if focused
        && let Some((row, col)) = cursor
        && row < screen.height
        && col < screen.width
    {
        frame.set_cursor_position((screen.x + col, screen.y + row));
    }
}

/// A shell color, or the theme's for the default.
fn terminal_color(color: vt100::Color, default: Color) -> Color {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(n) => Color::Indexed(n),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// The Debug Console: the program's output, the last lines unless scrolled;
/// stderr in the error color, the adapter's own dim.
fn render_console(frame: &mut Frame, app: &mut App, area: Rect) {
    // The input line, at the bottom: what is typed to evaluate.
    if area.height >= 2 {
        let row = Rect::new(area.x, area.bottom() - 1, area.width, 1);
        let focused = app.focus == crate::app::Focus::Terminal;
        let palette = theme::palette();
        frame.render_widget(
            Span::styled(" › ", Style::new().fg(palette.accent)),
            Rect::new(row.x, row.y, 3.min(row.width), 1),
        );
        let field = Rect::new(row.x + 3, row.y, row.width.saturating_sub(3), 1);
        let input = &app.debug_console.input;
        if input.text.is_empty() && !focused {
            // gdb takes its own commands there; `print` evaluates.
            let hint = match app.dap.adapter() {
                Some("gdb") => "A gdb command: p x * 2 evaluates x * 2 (Enter)",
                Some(_) => "Evaluate an expression (Enter)",
                None => "Expressions are evaluated while debugging",
            };
            frame.render_widget(Span::styled(hint, Style::new().fg(palette.border)), field);
        } else {
            super::popups::render_field(frame, input, field, focused);
        }
    }
    let area = Rect::new(area.x, area.y, area.width, area.height.saturating_sub(1));
    let console = &app.debug_console;
    if console.lines.is_empty() {
        let text = match app.debugging() {
            true => " The program has printed nothing yet.",
            false => " F5 starts debugging; the program's output shows here.",
        };
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::palette().border)),
            area,
        );
        return;
    }
    let height = area.height as usize;
    let end = console.lines.len().saturating_sub(console.scroll);
    let start = end.saturating_sub(height);
    for (y, (category, text)) in (area.y..).zip(&console.lines[start..end]) {
        let color = match category.as_str() {
            "stderr" => theme::palette().diagnostic_error,
            "stdout" | "result" => theme::palette().fg,
            "input" => theme::palette().accent,
            _ => theme::palette().border,
        };
        let line = Rect::new(area.x, y, area.width, 1);
        frame.render_widget(
            Span::styled(format!(" {text}"), Style::new().fg(color)),
            line,
        );
    }
}

/// Problems controls in the panel header between `left` and `right`: filter
/// box, then a severity toggle with count each (dim when hidden).
fn render_problem_controls(frame: &mut Frame, app: &mut App, header: Rect, left: u16, right: u16) {
    let mut counts = [0usize; 3];
    // TODO tags count as information, hidden with it.
    for diagnostics in app.lsp.all_diagnostics().values().chain(app.todos.values()) {
        for d in diagnostics {
            counts[crate::app::severity_index(d.severity)] += 1;
        }
    }
    let mut x = right;
    for severity in (0..3).rev() {
        let icon = app.icons.panel_button(PanelButton::Severity(severity));
        let text = format!(" {icon} {} ", counts[severity]);
        let width = text.width() as u16;
        if x < left + width + 2 {
            return;
        }
        x -= width;
        let color = if app.panel.problem_severities[severity] {
            lsp::severity_color(match severity {
                0 => crate::lsp::Severity::Error,
                1 => crate::lsp::Severity::Warning,
                _ => crate::lsp::Severity::Information,
            })
        } else {
            theme::lerp(theme::palette().bg, theme::palette().border, 0.5)
        };
        let rect = Rect::new(x, header.y, width, 1);
        frame.render_widget(Span::styled(text, Style::new().fg(color)), rect);
        app.view
            .panel_buttons
            .push((rect, PanelButton::Severity(severity)));
    }
    // Filter box up to 30 wide.
    let width = x.saturating_sub(left + 2).min(30);
    if width < 10 {
        return;
    }
    let rect = Rect::new(x - width - 1, header.y, width, 1);
    frame.render_widget(Clear, rect);
    frame.render_widget(
        Block::new().style(
            Style::new()
                .bg(theme::palette().surface)
                .fg(theme::palette().fg),
        ),
        rect,
    );
    let inner = Rect::new(rect.x + 1, rect.y, rect.width - 2, 1);
    let filtering = app.panel.problem_filtering && app.focus == Focus::Terminal;
    let field = &app.panel.problem_filter;
    if field.text.is_empty() && !filtering {
        frame.render_widget(
            Span::styled("Filter (Ctrl+F)", Style::new().fg(theme::palette().border)),
            inner,
        );
    } else {
        render_field(frame, field, inner, filtering);
    }
    app.view.panel_buttons.push((rect, PanelButton::Filter));
}
