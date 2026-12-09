//! Rendering of the workbench: title bar, activity bar, sidebar, editor and
//! status bar. Styled after the Synthwave x Fluoromachine theme.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};
use unicode_width::UnicodeWidthStr;

pub mod cassette;
mod diff;
mod graph_view;
mod lsp;
mod settings_view;

use diff::{render_diff, render_peek};

use crate::{
    app::GroupHit,
    app::{App, DiffButton, Focus, PanelButton, ScmButton, StatusItem, TabHit},
    editor::Editor,
    field::Field,
    find::{Button, Input},
    git::{ChangeKind, LineMarker},
    icons::{Activity, GitAction},
    layout::Areas,
    menu, minimap, prompt, quick,
    scm::ScmRow,
    search::Row,
    text, theme,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg)),
        frame.area(),
    );

    let areas = Areas::compute(
        frame.area(),
        &app.layout,
        crate::settings::current().outer_frame,
    );
    app.view.search_hits.clear();
    app.view.search_actions.clear();
    app.view.scm_hits.clear();
    app.view.graph_list = Rect::default();
    app.view.explorer_hits.clear();
    app.view.outline_hits.clear();
    app.view.diff_hits.clear();
    app.view.diff_buttons.clear();
    app.view.peek_buttons.clear();
    app.view.sticky.clear();
    app.view.conflict_actions.clear();
    app.view.blame = None;
    app.view.lightbulb = None;
    app.view.inlays.clear();
    app.view.settings = Default::default();
    app.view.peek = Rect::default();
    app.view.cursor_cell = None;
    if areas.sidebar.is_none() && app.focus == Focus::Sidebar {
        app.focus = Focus::Editor;
    }
    app.view.areas = areas;

    render_activity_bar(frame, app, areas.activity_bar);
    match areas.sidebar {
        Some(sidebar) => render_sidebar(frame, app, sidebar),
        None => app.view.sidebar_list = Rect::default(),
    }
    if app.focus == Focus::Terminal && !app.panel.visible {
        app.focus = Focus::Editor;
    }
    let (editor, panel) = if app.panel.visible {
        crate::layout::split_panel(areas.editor)
    } else {
        (areas.editor, None)
    };
    render_editor_part(frame, app, editor);
    app.view.panel_tabs.clear();
    app.view.panel_buttons.clear();
    app.view.panel_views.clear();
    app.view.problem_rows.clear();
    match panel {
        Some(panel) => render_panel(frame, app, panel),
        None => {
            app.view.panel = Rect::default();
            app.view.panel_screen = Rect::default();
        }
    }
    render_status_border(frame, &areas);
    render_status(frame, app, areas.status);
    // Around what it holds, joined to its lines, and under what pops up.
    if let Some(area) = areas.frame {
        render_outer_frame(frame.buffer_mut(), area);
    }
    render_title(frame, app, &areas);
    if app.focus == Focus::Editor && app.prompt.is_none() && app.quick.is_none() {
        lsp::render_signature(frame, app);
        lsp::render_completion(frame, app);
    }
    app.view.prompt = Rect::default();
    app.view.prompt_rows.clear();
    if let Some(prompt) = &app.prompt {
        let (rect, rows) = render_prompt(frame, prompt, areas.editor);
        app.view.prompt = rect;
        app.view.prompt_rows = rows;
    }
    app.view.quick_list = Rect::default();
    if app.quick.is_some() {
        render_quick(frame, app, areas.editor);
    }
    app.view.about = Rect::default();
    app.view.about_buttons.clear();
    if app.about.is_some() {
        render_about(frame, app);
    }
    app.view.menu = Rect::default();
    if let Some(menu) = &app.menu {
        match (menu.anchor, manage_row(areas.activity_bar)) {
            (Some(at), _) => render_menu(frame, app, MenuPlace::At(at)),
            (None, Some(row)) => render_menu(frame, app, MenuPlace::Gear(areas.activity_bar, row)),
            // The gear went: so does its menu.
            (None, None) => app.menu = None,
        }
    }
    render_hover(frame, app);

    // `vcrust.terminalBackground`: the terminal's own background (a
    // picture, a tint, transparency) wherever the theme's would be.
    if crate::settings::current().terminal_background {
        let bg = theme::palette().bg;
        for cell in &mut frame.buffer_mut().content {
            if cell.bg == bg {
                cell.bg = Color::Reset;
            }
        }
    }
    if !theme::truecolor_supported() {
        for cell in &mut frame.buffer_mut().content {
            cell.fg = theme::to_ansi256(cell.fg);
            cell.bg = theme::to_ansi256(cell.bg);
            cell.underline_color = theme::to_ansi256(cell.underline_color);
        }
    }
}

/// The terminal panel: a header with its title, a tab per shell and its
/// buttons, over the active shell's screen.
fn render_panel(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.panel = area;
    let [header, screen] =
        Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
    app.view.panel_screen = screen;
    let focused = app.focus == Focus::Terminal;

    // The header sits on the panel's top border, as VS Code's panel title.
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
    // PROBLEMS and TERMINAL, the one showing underlined.
    let (errors, warnings) = app.lsp.counts();
    let problems = if errors + warnings > 0 {
        format!(" PROBLEMS {} ", errors + warnings)
    } else {
        " PROBLEMS ".to_string()
    };
    let unselected = Style::new()
        .fg(theme::palette().border)
        .add_modifier(Modifier::BOLD);
    let (problems_style, terminal_style) = if app.panel.problems {
        (title_style, unselected)
    } else {
        (unselected, title_style)
    };
    let rect = put(frame, &problems, problems_style);
    app.view.panel_views.push((rect, true));
    let rect = put(frame, " TERMINAL ", terminal_style);
    app.view.panel_views.push((rect, false));
    if app.panel.problems {
        let right = header.right().saturating_sub(1);
        let icon = app.icons.panel_button(PanelButton::Close);
        let width = icon.width() as u16 + 2;
        let rect = Rect::new(right.saturating_sub(width), header.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {icon} "), Style::new().fg(theme::palette().info)),
            rect,
        );
        app.view.panel_buttons.push((rect, PanelButton::Close));
        render_problem_controls(frame, app, header, x, rect.x);
        frame.render_widget(Clear, screen);
        lsp::render_problems(frame, app, screen);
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
    let mut right = header.right().saturating_sub(1);
    for button in [PanelButton::Close, PanelButton::Kill, PanelButton::New] {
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

/// A shell's color: the program's own, or the theme's for the default.
fn terminal_color(color: vt100::Color, default: Color) -> Color {
    match color {
        vt100::Color::Default => default,
        vt100::Color::Idx(n) => Color::Indexed(n),
        vt100::Color::Rgb(r, g, b) => Color::Rgb(r, g, b),
    }
}

/// A hover, as VS Code's: a bordered box under the mouse (over it near the
/// bottom), kept inside the screen.
fn render_hover(frame: &mut Frame, app: &App) {
    let Some(hover) = app
        .hover
        .as_ref()
        .filter(|h| h.shown && !h.lines.is_empty())
    else {
        return;
    };
    let screen = frame.area();
    let widest = hover.lines.iter().map(|l| l.width()).max().unwrap_or(0) as u16;
    let width = (widest + 4).min(screen.width);
    let height = (hover.lines.len() as u16 + 2).min(screen.height);
    let x = hover.at.x.min(screen.right().saturating_sub(width));
    let y = if hover.at.y + 1 + height <= screen.bottom() {
        hover.at.y + 1
    } else {
        hover.at.y.saturating_sub(height)
    };
    let rect = Rect::new(x, y, width, height);
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines: Vec<Line> = hover
        .lines
        .iter()
        .enumerate()
        .map(|(i, text)| {
            // The first line says what it is; the rest are details.
            let style = if i == 0 {
                Style::new()
                    .fg(theme::palette().fg)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::palette().fg)
            };
            Line::styled(format!(" {text}"), style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The gear's menu, as VS Code's: beside the activity bar, its bottom at
/// the gear's row, opening upward. Each item's key at the right.
/// Help: About, in the middle of the screen: the logo, a labelled line
/// each, the license and the repository, then its buttons. A screen too
/// small cuts it.
fn render_about(frame: &mut Frame, app: &mut App) {
    let Some(about) = &app.about else {
        return;
    };
    let label_style = Style::new().fg(theme::palette().border);
    let value_style = Style::new().fg(theme::palette().fg);
    let mut lines = vec![
        Line::from(logo_spans("▶ VCRUST")).centered(),
        Line::styled(
            "Synthwave code editor for the terminal",
            Style::new().fg(theme::palette().muted),
        )
        .centered(),
        Line::default(),
    ];
    lines.extend(about.lines.iter().map(|(label, value)| {
        Line::from(vec![
            Span::styled(format!("{label:<10}"), label_style),
            Span::styled(value.clone(), value_style),
        ])
    }));
    lines.push(Line::default());
    lines.push(
        Line::styled(
            format!(
                "{} · {}",
                env!("CARGO_PKG_LICENSE"),
                crate::about::repository()
            ),
            Style::new().fg(theme::palette().info),
        )
        .centered(),
    );
    lines.push(Line::default());

    let widest = lines.iter().map(Line::width).max().unwrap_or(0) as u16;
    let screen = frame.area();
    let width = (widest + 6).min(screen.width);
    // The lines, a row for the buttons, the border.
    let height = (lines.len() as u16 + 3).min(screen.height);
    if width < 12 || height < 5 {
        return;
    }
    let rect = Rect::new(
        screen.x + (screen.width - width) / 2,
        screen.y + (screen.height - height) / 2,
        width,
        height,
    );
    app.view.about = rect;
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .title(Line::styled(" About ", Style::new().fg(theme::palette().fg)).centered())
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect).inner(ratatui::layout::Margin::new(2, 0));
    frame.render_widget(block, rect);
    let [text, buttons] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
    frame.render_widget(Paragraph::new(lines), text);

    // The buttons, centered, the chosen one lit.
    let labels: Vec<String> = crate::about::BUTTONS
        .iter()
        .map(|label| format!("[ {label} ]"))
        .collect();
    let total = labels.iter().map(|l| l.width() as u16).sum::<u16>() + 3;
    let mut x = buttons.x + buttons.width.saturating_sub(total) / 2;
    for (i, label) in labels.iter().enumerate() {
        let w = (label.width() as u16).min(buttons.right().saturating_sub(x));
        let at = Rect::new(x, buttons.y, w, 1);
        let style = if about.button == i {
            Style::new()
                .bg(theme::palette().border)
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().accent)
        };
        frame.render_widget(Span::styled(label.clone(), style), at);
        app.view.about_buttons.push((at, i));
        x += w + 3;
    }
}

/// Where a menu goes: right of the activity bar, its bottom on the gear's
/// row; or a context menu's top left corner, kept on the screen.
enum MenuPlace {
    Gear(Rect, u16),
    At((u16, u16)),
}

fn render_menu(frame: &mut Frame, app: &mut App, place: MenuPlace) {
    let Some(menu) = &app.menu else {
        return;
    };
    let rows: Vec<(String, String)> = menu
        .entries
        .iter()
        .map(|entry| match entry {
            menu::Entry::Item { label, command } => (label.to_string(), command.key_label()),
            menu::Entry::Action(i) => app
                .code_action_choices
                .get(*i)
                .map_or((String::new(), String::new()), |c| {
                    (c.title.clone(), String::new())
                }),
            menu::Entry::Tape(action) => (action.label().to_string(), String::new()),
            menu::Entry::Separator => (String::new(), String::new()),
        })
        .collect();
    let widest = rows
        .iter()
        .map(|(label, key)| label.width() + if key.is_empty() { 0 } else { key.width() + 4 })
        .max()
        .unwrap_or(0) as u16;
    let screen = frame.area();
    let rect = match place {
        MenuPlace::Gear(bar, row) => {
            let width = (widest + 4).min(screen.width.saturating_sub(bar.right()));
            let height = (rows.len() as u16 + 2).min(row + 1);
            Rect::new(bar.right(), row + 1 - height, width, height)
        }
        MenuPlace::At((x, y)) => {
            let width = (widest + 4).min(screen.width);
            let height = (rows.len() as u16 + 2).min(screen.height);
            let x = x.min(screen.width - width);
            let y = y.min(screen.height - height);
            Rect::new(x, y, width, height)
        }
    };
    if rect.width < 8 || rect.height < 3 {
        return;
    }
    app.view.menu = rect;
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    for (i, (y, (label, key))) in (inner.y..inner.bottom()).zip(&rows).enumerate() {
        let line = Rect::new(inner.x, y, inner.width, 1);
        if matches!(menu.entries[i], menu::Entry::Separator) {
            // Across the box, joining its sides.
            let rule = format!("├{}┤", "─".repeat(inner.width as usize));
            let across = Rect::new(rect.x, y, rect.width, 1);
            frame.render_widget(
                Span::styled(rule, Style::new().fg(theme::palette().border)),
                across,
            );
            continue;
        }
        let selected = menu.selected == Some(i);
        let mut text = Line::from(format!(" {label}"));
        if selected {
            text = text.style(
                Style::new()
                    .bg(theme::palette().border)
                    .fg(theme::palette().fg),
            );
        }
        frame.render_widget(text, line);
        if !key.is_empty() {
            let width = key.width() as u16 + 1;
            let at = Rect::new(line.right().saturating_sub(width), y, width, 1);
            let color = if selected {
                theme::palette().fg
            } else {
                theme::palette().accent
            };
            frame.render_widget(
                Span::styled(format!("{key} "), Style::new().fg(color)),
                at.intersection(line),
            );
        }
    }
}

/// Splits `text` into one span per char, colored along a gradient: as the
/// foreground, or as the background with black text.
/// The VCRust logo as one gradient in which "VCR" (and anything before it)
/// counts as a single step: VCR in the first color, then each following
/// letter one even step further, the last letter in the last color.
fn logo_spans(text: &str) -> Vec<Span<'static>> {
    let chars: Vec<char> = text.chars().collect();
    let solid = text
        .find("VCR")
        .map_or(0, |i| text[..i + 3].chars().count());
    let last_letter = chars.iter().rposition(|c| !c.is_whitespace()).unwrap_or(0);
    let steps = last_letter.saturating_sub(solid) + 1;

    chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let step = (i + 1).saturating_sub(solid).min(steps);
            let color = theme::gradient(
                &theme::palette().logo_gradient(),
                step as f32 / steps as f32,
            );
            Span::styled(
                c.to_string(),
                Style::new().fg(color).add_modifier(Modifier::BOLD),
            )
        })
        .collect()
}

fn gradient_spans(text: &str, stops: &[Color], as_bg: bool) -> Vec<Span<'static>> {
    let n = text.chars().count().max(2) - 1;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            let color = theme::gradient(stops, i as f32 / n as f32);
            let style = if as_bg {
                Style::new().fg(theme::palette().bg).bg(color)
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
        .border_style(Style::new().fg(theme::palette().border))
}

/// The Problems view's controls in the panel's header, between `left` and
/// `right`: its filter box, then a toggle per severity with its count, dim
/// while hidden, as VS Code's filter menu has them.
fn render_problem_controls(frame: &mut Frame, app: &mut App, header: Rect, left: u16, right: u16) {
    let mut counts = [0usize; 3];
    for diagnostics in app.lsp.all_diagnostics().values() {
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
    // The filter box, as wide as there is room for, up to 30.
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

/// VS Code's default window title: `file - folder - app`. On the outer
/// frame, it is written on its top edge, inside the corners.
fn render_title(frame: &mut Frame, app: &App, areas: &Areas) {
    let area = match areas.frame {
        Some(_) => Rect {
            x: areas.title.x + 1,
            width: areas.title.width.saturating_sub(2),
            ..areas.title
        },
        None => areas.title,
    };
    let mut parts = Vec::new();
    if let Some(ed) = app.workspace.active() {
        parts.push(if ed.buffer.is_deleted() {
            format!("{} (deleted)", ed.buffer.name())
        } else {
            ed.buffer.name()
        });
    }
    parts.push(app.workspace.root_name());
    parts.push("VCRust".into());

    let caption = Line::styled(
        format!(" {} ", parts.join(" - ")),
        Style::new().fg(theme::palette().border),
    )
    .centered();
    let logo = Line::from(logo_spans(" ▶ VCRUST "));
    frame.render_widget(caption, area);
    frame.render_widget(logo, area);
}

/// Rows between activity bar icons.
const ACTIVITY_SPACING: u16 = 2;

/// What the activity bar holds at a row: a view's icon, or the gear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityHit {
    View(Activity),
    Manage,
}

/// The gear's row: the bar's last, as in VS Code, while it is below the
/// views' icons (and the badge under one).
pub fn manage_row(area: Rect) -> Option<u16> {
    let row = area.bottom().checked_sub(1)?;
    let views_end = area.y + Activity::ALL.len() as u16 * ACTIVITY_SPACING;
    (row >= views_end).then_some(row)
}

/// Which activity bar icon is at `at`, if any.
pub fn activity_at(area: Rect, at: Position) -> Option<ActivityHit> {
    if manage_row(area) == Some(at.y) {
        return Some(ActivityHit::Manage);
    }
    let offset = at.y.checked_sub(area.y)?;
    Activity::ALL
        .get((offset / ACTIVITY_SPACING) as usize)
        .map(|&activity| ActivityHit::View(activity))
}

/// The shown view's icon is yellow with a magenta marker; the others are
/// magenta (`activityBar.inactiveForeground`). Source Control carries the
/// number of changed files below its icon, on the neon CSS's sunset
/// gradient.
fn render_activity_bar(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(purple_border(Borders::RIGHT), area);
    // The gear: yellow while its menu is open.
    if let Some(y) = manage_row(area) {
        let color = if app.menu.is_some() {
            theme::palette().emphasis
        } else {
            theme::palette().accent
        };
        let icon = Span::styled(app.icons.manage(), Style::new().fg(color));
        let line = Line::from(vec![Span::raw(" "), icon]);
        frame.render_widget(line, Rect::new(area.x, y, area.width.saturating_sub(1), 1));
    }
    let sidebar_shown = app.view.areas.sidebar.is_some();
    for (i, activity) in Activity::ALL.into_iter().enumerate() {
        let y = area.y + i as u16 * ACTIVITY_SPACING;
        if y >= area.bottom() {
            break;
        }
        let active = sidebar_shown && activity == app.sidebar_view;
        let (marker, style) = if active {
            (
                "▎",
                Style::new()
                    .fg(theme::palette().emphasis)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            (" ", Style::new().fg(theme::palette().accent))
        };
        let line = Line::from(vec![
            Span::styled(marker, Style::new().fg(theme::palette().accent)),
            Span::styled(app.icons.activity(activity), style),
        ]);
        frame.render_widget(line, Rect::new(area.x, y, area.width.saturating_sub(1), 1));

        let count = app.git.snapshot.change_count();
        if activity == Activity::SourceControl && count > 0 && y + 1 < area.bottom() {
            let badge = if count > 99 {
                "99+".to_owned()
            } else {
                count.to_string()
            };
            let inner = area.width.saturating_sub(1);
            let width = (badge.len() as u16).min(inner);
            frame.render_widget(
                Line::from(gradient_spans(
                    &badge,
                    &theme::palette().badge_gradient(),
                    true,
                )),
                Rect::new(area.x + inner - width, y + 1, width, 1),
            );
        }
    }
}

fn sidebar_title_style(focused: bool) -> Style {
    if focused {
        Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::palette().accent)
    }
}

/// A list row's label: yellow when selected, otherwise `color`.
fn label_style(selected: bool, focused: bool, color: Color) -> Style {
    match (selected, focused) {
        (true, true) => Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD),
        (true, false) => Style::new().fg(theme::palette().emphasis),
        (false, _) => Style::new().fg(color),
    }
}

/// Draws `spans` on a list row, with a git status letter (or a dot, for a
/// folder) at the right edge, as VS Code's explorer does.
fn render_list_row(frame: &mut Frame, row: Rect, spans: Vec<Span>, decoration: Option<Span>) {
    let Some(decoration) = decoration else {
        frame.render_widget(Line::from(spans), row);
        return;
    };
    let [label, badge] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(2)]).areas(row);
    frame.render_widget(Line::from(spans), label);
    frame.render_widget(decoration, badge);
}

fn render_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = purple_border(Borders::RIGHT);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match app.sidebar_view {
        Activity::SourceControl => render_source_control(frame, app, inner),
        Activity::Search => render_search(frame, app, inner),
        Activity::Outline => lsp::render_outline(frame, app, inner),
        Activity::Explorer => render_explorer(frame, app, inner),
    }
}

fn render_explorer(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, header, tree] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    app.view.sidebar_list = tree;

    let focused = app.focus == Focus::Sidebar;
    let icons = app.icons;
    frame.render_widget(
        Line::styled(" EXPLORER", sidebar_title_style(focused)),
        title,
    );
    // New File, New Folder and Collapse, at the right of the title.
    let mut x = title.right().saturating_sub(1);
    for action in crate::explorer::Action::ALL.into_iter().rev() {
        let label = icons.explorer_action(action);
        let width = label.width() as u16 + 1;
        x = x.saturating_sub(width);
        if x <= title.x + 9 {
            break;
        }
        let area = Rect::new(x, title.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(theme::palette().fg)),
            area,
        );
        app.view.explorer_hits.push((area, action));
    }
    frame.render_widget(
        Line::styled(
            format!(
                " {} {}",
                icons.chevron(true),
                app.workspace.root_name().to_uppercase()
            ),
            Style::new()
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD),
        ),
        header,
    );

    let decorations = &app.git.snapshot.decorations;
    let explorer = &mut app.explorer;
    explorer.prepare_view(tree.height as usize);
    let selected = explorer.selected_index();
    let scroll = explorer.scroll();
    let rows = explorer.rows().iter().enumerate().skip(scroll);
    for (y, (i, row)) in (tree.y..tree.bottom()).zip(rows) {
        let entry = &row.entry;
        // Indent guides are always shown (`workbench.tree.renderIndentGuides`).
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(
                "│ ".repeat(row.depth),
                Style::new().fg(theme::palette().indent_guide),
            ),
        ];
        let icon = if entry.is_dir {
            spans.push(Span::styled(
                format!("{} ", icons.chevron(row.expanded)),
                Style::new().fg(theme::palette().fg),
            ));
            icons.folder(row.expanded)
        } else {
            spans.push(Span::raw("  "));
            icons.file(&entry.name)
        };
        if let Some(icon) = icon {
            spans.push(Span::styled(
                format!("{} ", icon.glyph),
                Style::new().fg(icon.color),
            ));
        }

        // Git colors the name; ignored entries are grey
        // (`gitDecoration.ignoredResourceForeground`).
        let change = decorations.get(&entry.path).copied();
        let color = match change {
            Some(kind) => kind.color(),
            None if entry.ignored => theme::palette().muted,
            None => theme::palette().fg,
        };
        let is_selected = selected == Some(i);
        let mut name_style = label_style(is_selected, focused, color);
        if change == Some(ChangeKind::Deleted) {
            name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
        }
        spans.push(Span::styled(entry.name.clone(), name_style));
        let decoration = change.map(|kind| {
            let mark = if entry.is_dir { "•" } else { kind.letter() };
            Span::styled(mark, Style::new().fg(kind.color()))
        });

        let line_area = Rect::new(tree.x, y, tree.width, 1);
        // The folder a dragged entry would go into (`list.dropBackground`).
        if app.drop_target.as_ref() == Some(&entry.path) {
            frame.buffer_mut().set_style(
                line_area,
                Style::new().bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.45,
                )),
            );
        }
        render_list_row(frame, line_area, spans, decoration);
        // The theme's selected row: yellow label over a gradient border.
        if is_selected && focused {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}

/// The Search view: the query with its case, whole word and regex toggles,
/// the count, then each file with matches (its icon, name, folder and
/// number of matches) and under it each match's line, the match tinted.
fn render_search(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, input, info, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    app.view.sidebar_list = list;
    let focused = app.focus == Focus::Sidebar;
    let icons = app.icons;
    let search = &mut app.search;
    frame.render_widget(
        Line::styled(
            format!(" {}", Activity::Search.title().to_uppercase()),
            sidebar_title_style(focused),
        ),
        title,
    );

    // Refresh, Clear and Collapse All, at the right of the title; faint
    // with nothing to act on.
    let has_results = !search.results().is_empty();
    let mut x = title.right().saturating_sub(1);
    for action in crate::search::Action::ALL.into_iter().rev() {
        let label = icons.search_action(action, search.all_collapsed());
        let width = label.width() as u16 + 1;
        x = x.saturating_sub(width);
        if x <= title.x + 7 {
            break;
        }
        let live = match action {
            crate::search::Action::Refresh => !search.query.text.is_empty(),
            _ => has_results,
        };
        let color = if live {
            theme::palette().fg
        } else {
            theme::palette().border
        };
        let area = Rect::new(x, title.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(color)),
            area,
        );
        app.view.search_actions.push((area, action));
    }

    // The input, with the toggles at its right end, as VS Code's.
    let toggles = [
        (Button::Case, search.options.case),
        (Button::Word, search.options.word),
        (Button::Regex, search.options.regex),
    ];
    let toggles_width: u16 = toggles
        .iter()
        .map(|&(b, _)| icons.find_button(b).width() as u16 + 1)
        .sum();
    let field = Rect::new(
        input.x + 1,
        input.y,
        input.width.saturating_sub(2 + toggles_width),
        1,
    );
    let input_style = Style::new().bg(theme::lerp(
        theme::palette().bg,
        theme::palette().border,
        0.15,
    ));
    frame.buffer_mut().set_style(
        Rect::new(input.x + 1, input.y, input.width.saturating_sub(1), 1),
        input_style,
    );
    let in_input = focused && search.in_input;
    if search.query.text.is_empty() {
        frame.render_widget(
            Span::styled("Search", Style::new().fg(theme::palette().border)),
            field,
        );
        if in_input {
            frame.set_cursor_position((field.x, field.y));
        }
    } else {
        render_field(frame, &search.query, field, in_input);
    }
    app.view.search_hits.push((field, Button::FindInput));
    let mut x = field.right();
    for (b, on) in toggles {
        let label = icons.find_button(b);
        let area = Rect::new(x, input.y, label.width() as u16 + 1, 1).intersection(input);
        let style = if on {
            Style::new()
                .fg(theme::palette().emphasis)
                .bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.45,
                ))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().fg)
        };
        frame.render_widget(Span::styled(format!(" {label}"), style), area);
        app.view.search_hits.push((area, b));
        x = area.right();
    }

    let (matches, files) = search.counts();
    let message = if let Some(error) = &search.error {
        Span::styled(
            format!(" {}", error.lines().last().unwrap_or("Invalid regex")),
            Style::new().fg(theme::palette().error),
        )
    } else if search.query.text.is_empty() {
        Span::raw("")
    } else if matches == 0 && search.running {
        Span::styled(" Searching...", Style::new().fg(theme::palette().border))
    } else if matches == 0 {
        Span::styled(
            " No results found.",
            Style::new().fg(theme::palette().border),
        )
    } else {
        let results = if matches == 1 { "result" } else { "results" };
        let in_files = if files == 1 { "file" } else { "files" };
        let more = if search.limited { "+" } else { "" };
        Span::styled(
            format!(" {matches}{more} {results} in {files} {in_files}"),
            Style::new().fg(theme::palette().border),
        )
    };
    frame.render_widget(message, info);

    search.prepare_view(list.height as usize);
    let selected = search
        .selected_index()
        .filter(|_| focused && !search.in_input);
    let rows = search.rows().iter().enumerate().skip(search.scroll());
    for (y, (i, &row)) in (list.y..list.bottom()).zip(rows) {
        let line_area = Rect::new(list.x, y, list.width, 1);
        let is_selected = selected == Some(i);
        match row {
            Row::File(f) => {
                let file = &search.results()[f];
                let (name, folder) = match file.relative.rsplit_once(['/', '\\']) {
                    Some((folder, name)) => (name.to_string(), folder.to_string()),
                    None => (file.relative.clone(), String::new()),
                };
                let mut spans = vec![
                    Span::raw(" "),
                    Span::styled(
                        format!("{} ", icons.chevron(!search.is_collapsed(f))),
                        Style::new().fg(theme::palette().fg),
                    ),
                ];
                if let Some(icon) = icons.file(&name) {
                    spans.push(Span::styled(
                        format!("{} ", icon.glyph),
                        Style::new().fg(icon.color),
                    ));
                }
                spans.push(Span::styled(
                    name,
                    label_style(is_selected, focused, theme::palette().fg),
                ));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(theme::palette().border),
                    ));
                }
                let count = format!(" {} ", file.matches.len());
                let [label, badge, _] = Layout::horizontal([
                    Constraint::Fill(1),
                    Constraint::Length(count.len() as u16),
                    Constraint::Length(1),
                ])
                .areas(line_area);
                frame.render_widget(Line::from(spans), label);
                frame.render_widget(
                    Line::from(gradient_spans(
                        &count,
                        &theme::palette().badge_gradient(),
                        true,
                    )),
                    badge,
                );
            }
            Row::Match(..) => {
                let Some((_, found)) = search.row_match(row) else {
                    continue;
                };
                let indent = 5;
                let room = line_area.width.saturating_sub(indent + 1) as usize;
                let spans = match_spans(&found.text, found.range.clone(), room, is_selected);
                let mut line = vec![Span::raw(" ".repeat(indent as usize))];
                line.extend(spans);
                frame.render_widget(Line::from(line), line_area);
            }
        }
        if is_selected {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}

/// A match's line for the Search view, fitted to `room` cells: leading
/// whitespace dropped, and the start cut (`…`) when the match would sit
/// far to the right; the match tinted as find matches are.
fn match_spans(
    text: &str,
    range: std::ops::Range<usize>,
    room: usize,
    selected: bool,
) -> Vec<Span<'static>> {
    let chars: Vec<char> = text
        .chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .collect();
    let lead = chars
        .iter()
        .take_while(|c| c.is_whitespace())
        .count()
        .min(range.start);
    // Cut only when the match would not fit.
    let (start, ellipsis) =
        if range.end.saturating_sub(lead) > room && range.start > lead + room / 3 {
            (range.start - room / 3 + 1, true)
        } else {
            (lead, false)
        };
    let fg = if selected {
        theme::palette().emphasis
    } else {
        theme::palette().fg
    };
    let base = Style::new().fg(fg);
    let hit = Style::new()
        .fg(theme::palette().fg)
        .bg(theme::lerp(
            theme::palette().bg,
            theme::palette().find_highlight,
            theme::FIND_HIGHLIGHT_ALPHA,
        ))
        .add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    let mut used = 0;
    if ellipsis {
        spans.push(Span::styled("…", Style::new().fg(theme::palette().border)));
        used += 1;
    }
    let mut take = |from: usize, to: usize, style: Style, spans: &mut Vec<Span<'static>>| {
        let mut piece = String::new();
        for &c in chars.iter().take(to).skip(from) {
            let w = c.to_string().width();
            if used + w > room {
                break;
            }
            used += w;
            piece.push(c);
        }
        if !piece.is_empty() {
            spans.push(Span::styled(piece, style));
        }
    };
    take(start, range.start, base, &mut spans);
    take(range.start, range.end, hit, &mut spans);
    take(range.end, chars.len(), base, &mut spans);
    spans
}

/// The Source Control view: the commit message and the Commit button, then
/// "Staged Changes" and "Changes", each file with its icon, its folder
/// (dimmed) and its status letter. The sections' buttons stage, unstage or
/// discard them all; the selected file's, that file.
fn render_source_control(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, input, button, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    let focused = app.focus == Focus::Sidebar;
    frame.render_widget(
        Line::styled(" SOURCE CONTROL", sidebar_title_style(focused)),
        title,
    );

    let Some(workdir) = app.git.workdir().map(Path::to_path_buf) else {
        let rest = Rect::new(input.x, input.y, input.width, inner.bottom() - input.y);
        app.view.sidebar_list = rest;
        frame.render_widget(
            Paragraph::new(" The folder currently open doesn't have a git repository.")
                .style(Style::new().fg(theme::palette().border))
                .wrap(ratatui::widgets::Wrap { trim: false }),
            rest,
        );
        return;
    };
    // Commit, Refresh and more, at the right of the title, as VS Code's.
    let buttons = [
        (app.icons.git(GitAction::Commit), ScmButton::Commit),
        (app.icons.refresh(), ScmButton::Refresh),
        (app.icons.more(), ScmButton::More(0, 0)),
    ];
    let mut x = title.right().saturating_sub(1);
    for (label, button) in buttons.into_iter().rev() {
        let width = label.width() as u16 + 1;
        x = x.saturating_sub(width);
        if x <= title.x + 15 {
            break;
        }
        let area = Rect::new(x, title.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(theme::palette().fg)),
            area,
        );
        let button = match button {
            ScmButton::More(..) => ScmButton::More(area.x + 1, area.y + 1),
            other => other,
        };
        app.view.scm_hits.push((area, button));
    }

    // The changes, then the graph under its heading.
    let (changes, graph) = graph_view::split(app, list.height);
    let heading = Rect::new(list.x, list.y + changes, list.width, graph.min(1));
    let graph = Rect::new(
        list.x,
        heading.bottom(),
        list.width,
        graph.saturating_sub(1),
    );
    let list = Rect::new(list.x, list.y, list.width, changes);
    app.view.sidebar_list = list;
    let icons = app.icons;

    // The message, as VS Code's input: what Enter does, where.
    let field = Rect::new(input.x + 1, input.y, input.width.saturating_sub(2), 1);
    frame.buffer_mut().set_style(
        field,
        Style::new().bg(theme::lerp(
            theme::palette().bg,
            theme::palette().border,
            0.15,
        )),
    );
    let in_input = focused && app.scm.in_input;
    if app.scm.message.text.is_empty() {
        let branch = app.git.snapshot.branch.as_deref().unwrap_or("HEAD");
        frame.render_widget(
            Span::styled(
                format!("Message (Enter to commit on '{branch}')"),
                Style::new().fg(theme::palette().border),
            ),
            field,
        );
        if in_input {
            frame.set_cursor_position((field.x, field.y));
        }
    } else {
        render_field(frame, &app.scm.message, field, in_input);
    }
    app.view.scm_hits.push((field, ScmButton::Input));

    let commit = format!("{} Commit", icons.git(GitAction::Commit));
    let button = Rect::new(input.x + 1, button.y, input.width.saturating_sub(2), 1);
    frame.render_widget(
        Line::styled(
            commit,
            Style::new()
                .fg(theme::palette().fg)
                .bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().highlight,
                    0.45,
                ))
                .add_modifier(Modifier::BOLD),
        )
        .centered()
        .style(Style::new().bg(theme::lerp(
            theme::palette().bg,
            theme::palette().highlight,
            0.45,
        ))),
        button,
    );
    app.view.scm_hits.push((button, ScmButton::Commit));

    let scm = &mut app.scm;
    scm.prepare_view(list.height as usize);
    let selected = scm.selected_index();
    let mut hits = Vec::new();
    let rows = scm.rows().iter().enumerate().skip(scm.scroll());
    for (y, (i, row)) in (list.y..list.bottom()).zip(rows) {
        let line_area = Rect::new(list.x, y, list.width, 1);
        match row {
            ScmRow::Header { title, count } => {
                let spans = vec![
                    Span::raw(" "),
                    Span::styled(
                        format!("{} ", icons.chevron(true)),
                        Style::new().fg(theme::palette().fg),
                    ),
                    Span::styled(
                        *title,
                        Style::new()
                            .fg(theme::palette().fg)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                // Count badges wear the neon CSS's sunset gradient.
                let count = format!(" {count} ");
                let [label, badge, _] = Layout::horizontal([
                    Constraint::Fill(1),
                    Constraint::Length(count.len() as u16),
                    Constraint::Length(1),
                ])
                .areas(line_area);
                frame.render_widget(Line::from(spans), label);
                frame.render_widget(
                    Line::from(gradient_spans(
                        &count,
                        &theme::palette().badge_gradient(),
                        true,
                    )),
                    badge,
                );
                let buttons: &[(GitAction, ScmButton)] = if *title == crate::scm::STAGED_CHANGES {
                    &[(GitAction::Unstage, ScmButton::UnstageAll)]
                } else if *title == crate::scm::MERGE_CHANGES {
                    &[(GitAction::Stage, ScmButton::StageAllMerge)]
                } else if *title == crate::scm::STASHES {
                    &[(GitAction::Pop, ScmButton::PopLatestStash)]
                } else {
                    &[
                        (GitAction::Stash, ScmButton::Stash),
                        (GitAction::Discard, ScmButton::DiscardAll),
                        (GitAction::Stage, ScmButton::StageAll),
                    ]
                };
                render_row_buttons(frame, icons, badge.x, y, buttons, &mut hits);
            }
            ScmRow::File { change, staged } => {
                let name = change
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = change
                    .path
                    .parent()
                    .and_then(|p| p.strip_prefix(&workdir).ok())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let mut spans = vec![Span::raw("     ")];
                if let Some(icon) = icons.file(&name) {
                    spans.push(Span::styled(
                        format!("{} ", icon.glyph),
                        Style::new().fg(icon.color),
                    ));
                }
                let is_selected = selected == Some(i);
                let mut name_style = label_style(is_selected, focused, change.kind.color());
                if change.kind == ChangeKind::Deleted {
                    name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
                }
                spans.push(Span::styled(name, name_style));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(theme::palette().border),
                    ));
                }
                let letter =
                    Span::styled(change.kind.letter(), Style::new().fg(change.kind.color()));
                render_list_row(frame, line_area, spans, Some(letter));
                if is_selected {
                    let buttons: &[(GitAction, ScmButton)] = if *staged {
                        &[(GitAction::Unstage, ScmButton::Unstage(i))]
                    } else if change.kind == ChangeKind::Conflict {
                        // Discarding is git's checkout, which refuses an
                        // unmerged file.
                        &[(GitAction::Stage, ScmButton::Stage(i))]
                    } else {
                        &[
                            (GitAction::Discard, ScmButton::Discard(i)),
                            (GitAction::Stage, ScmButton::Stage(i)),
                        ]
                    };
                    let right = line_area.right().saturating_sub(2);
                    render_row_buttons(frame, icons, right, y, buttons, &mut hits);
                }
                if is_selected && focused && !scm.in_input && !app.graph.active {
                    underline_row(frame.buffer_mut(), line_area);
                }
            }
            ScmRow::Stash { stash, expanded } => {
                let is_selected = selected == Some(i);
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(
                        format!("{} ", icons.chevron(*expanded)),
                        Style::new().fg(theme::palette().fg),
                    ),
                    Span::styled(
                        stash.message.clone(),
                        label_style(is_selected, focused, theme::palette().fg),
                    ),
                    Span::styled(
                        format!(" {}", stash.name()),
                        Style::new().fg(theme::palette().border),
                    ),
                ];
                render_list_row(frame, line_area, spans, None);
                if is_selected {
                    let buttons = [
                        (GitAction::Drop, ScmButton::StashDrop(i)),
                        (GitAction::Apply, ScmButton::StashApply(i)),
                        (GitAction::Pop, ScmButton::StashPop(i)),
                    ];
                    let right = line_area.right().saturating_sub(1);
                    render_row_buttons(frame, icons, right, y, &buttons, &mut hits);
                }
                if is_selected && focused && !scm.in_input && !app.graph.active {
                    underline_row(frame.buffer_mut(), line_area);
                }
            }
            ScmRow::StashFile { file, .. } => {
                let name = file
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = file
                    .path
                    .parent()
                    .and_then(|p| p.strip_prefix(&workdir).ok())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let mut spans = vec![Span::raw("       ")];
                if let Some(icon) = icons.file(&name) {
                    spans.push(Span::styled(
                        format!("{} ", icon.glyph),
                        Style::new().fg(icon.color),
                    ));
                }
                let is_selected = selected == Some(i);
                let mut name_style = label_style(is_selected, focused, file.kind.color());
                if file.kind == ChangeKind::Deleted {
                    name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
                }
                spans.push(Span::styled(name, name_style));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(theme::palette().border),
                    ));
                }
                let letter = Span::styled(file.kind.letter(), Style::new().fg(file.kind.color()));
                render_list_row(frame, line_area, spans, Some(letter));
                if is_selected && focused && !scm.in_input && !app.graph.active {
                    underline_row(frame.buffer_mut(), line_area);
                }
            }
        }
    }
    app.view.scm_hits.extend(hits);
    if heading.height > 0 {
        graph_view::render_graph(frame, app, heading, graph, focused);
    }
}

/// Buttons ending at column `right` of row `y`, each its icon with a space
/// either side, noted for clicks.
fn render_row_buttons(
    frame: &mut Frame,
    icons: crate::icons::IconSet,
    right: u16,
    y: u16,
    buttons: &[(GitAction, ScmButton)],
    hits: &mut Vec<(Rect, ScmButton)>,
) {
    let mut x = right;
    for &(action, button) in buttons.iter().rev() {
        let icon = icons.git(action);
        let width = icon.width() as u16 + 2;
        x = x.saturating_sub(width);
        let area = Rect::new(x, y, width, 1);
        frame.render_widget(
            Span::styled(
                format!(" {icon} "),
                Style::new().fg(theme::palette().info).bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.25,
                )),
            ),
            area,
        );
        hits.push((area, button));
    }
}

fn render_editor_part(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.tabs.clear();
    app.view.tab_bars.clear();
    app.view.breadcrumbs.clear();
    app.view.symbol_crumbs.clear();
    app.view.groups.clear();
    app.view.split_buttons.clear();
    app.view.editor_body = Rect::default();
    app.view.editor_text = Rect::default();
    app.view.highlight_pending = false;
    app.view.minimap = Rect::default();
    app.view.find_hits.clear();
    // No tab open (the Settings editor is one, without a document).
    app.view.welcome_animating = false;
    app.view.tapes.clear();
    if app.workspace.active_index().is_none() {
        return render_welcome(frame, app, area);
    }
    app.welcome_since = None;

    // The groups side by side (or stacked), a purple line between them.
    let count = app.workspace.group_count();
    let stacked = app.workspace.stacked();
    let constraints: Vec<Constraint> = (0..count)
        .flat_map(|g| {
            let separator = (g > 0).then_some(Constraint::Length(1));
            separator.into_iter().chain([Constraint::Fill(1)])
        })
        .collect();
    let parts = if stacked {
        Layout::vertical(constraints).split(area)
    } else {
        Layout::horizontal(constraints).split(area)
    };
    for group in 0..count {
        if group > 0 {
            let line = parts[2 * group - 1];
            let symbol = if stacked { "─" } else { "│" };
            let buf = frame.buffer_mut();
            for y in line.top()..line.bottom() {
                for x in line.left()..line.right() {
                    buf[(x, y)]
                        .set_symbol(symbol)
                        .set_fg(theme::palette().border);
                }
            }
        }
        render_group(frame, app, group, parts[2 * group]);
    }
    let focused = app.workspace.focused_group();
    if let Some(hit) = app.view.groups.get(focused).copied() {
        app.view.editor_body = hit.body;
        app.view.editor_text = hit.text;
        app.view.minimap = hit.minimap;
        app.view.minimap_top = hit.minimap_top;
    }
}

/// An editor group: its tabs, the breadcrumbs and the editor. Only the
/// focused group shows the find widget and the cursor.
fn render_group(frame: &mut Frame, app: &mut App, group: usize, area: Rect) {
    let [tabs, breadcrumbs, body] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    render_tabs(frame, app, tabs, group);
    // The Settings editor: no breadcrumbs, its rows too.
    if app.workspace.group_shows_settings(group) {
        let focused = group == app.workspace.focused_group() && app.focus == Focus::Editor;
        settings_view::render_settings(frame, app, breadcrumbs.union(body), focused);
        app.view.groups.push(GroupHit {
            area,
            ..GroupHit::default()
        });
        return;
    }
    render_breadcrumbs(frame, app, breadcrumbs, group);

    if let Some(kind) = app.workspace.group_diff(group) {
        let focused = group == app.workspace.focused_group() && app.focus == Focus::Editor;
        render_diff(frame, app, group, body, focused);
        // Presses in a working tree diff place the editor's cursor (by the
        // diff's own rows); a staged diff shows no cursor. No text area:
        // a diff has no gutter markers to hover or click.
        let body = if kind.read_only() {
            Rect::default()
        } else {
            body
        };
        app.view.groups.push(GroupHit {
            area,
            body,
            ..GroupHit::default()
        });
        return;
    }

    if group != app.workspace.focused_group() {
        let lsp = &app.lsp;
        let icons = app.icons;
        let inlay_hints = &app.inlay_hints;
        let drawn = app.workspace.with_group(group, |ed| {
            let diagnostics = ed.buffer.path().map_or(&[][..], |p| lsp.diagnostics(p));
            let extras = EditorExtras {
                found: None,
                blame: None,
                diagnostics,
                icons,
                lightbulb: false,
                hints: crate::app::hints_for(inlay_hints, ed),
            };
            render_editor(frame, ed, body, false, extras)
        });
        if let Some(drawn) = drawn {
            app.view.highlight_pending |= drawn.highlight_pending;
            app.view
                .sticky
                .extend(drawn.sticky.iter().map(|&(row, line)| (row, group, line)));
            app.view.conflict_actions.extend(
                drawn
                    .conflict_actions
                    .iter()
                    .map(|&(rect, line, action)| (rect, group, line, action)),
            );
            app.view.groups.push(GroupHit {
                area,
                body: drawn.body,
                text: drawn.text,
                minimap: drawn.minimap,
                minimap_top: drawn.minimap_top,
            });
        } else {
            app.view.groups.push(GroupHit {
                area,
                ..GroupHit::default()
            });
        }
        return;
    }

    let blame = app.blame_text().map(str::to_owned);
    let lightbulb = app.lightbulb_shown();
    let find = &mut app.find;
    let focused = app.focus == Focus::Editor && !(find.visible && find.focused);
    // The find widget takes rows of its own above the text (as VS Code's
    // `editor.find.addExtraSpaceOnTop`), so no match is ever under it.
    let band = if find.visible {
        3 + find.replacing as u16
    } else {
        0
    };
    let [band, body] = Layout::vertical([
        Constraint::Length(band.min(body.height / 2)),
        Constraint::Fill(1),
    ])
    .areas(body);
    if let Some(ed) = app.workspace.active_mut() {
        let found = if find.visible {
            let current = find.current(ed);
            Some((find.matches(ed), current))
        } else {
            None
        };
        let diagnostics = ed.buffer.path().map_or(&[][..], |p| app.lsp.diagnostics(p));
        let extras = EditorExtras {
            found,
            blame: blame.as_deref(),
            diagnostics,
            icons: app.icons,
            lightbulb,
            hints: crate::app::hints_for(&app.inlay_hints, ed),
        };
        let drawn = render_editor(frame, ed, body, focused, extras);
        app.view.highlight_pending |= drawn.highlight_pending;
        app.view
            .sticky
            .extend(drawn.sticky.iter().map(|&(row, line)| (row, group, line)));
        app.view.lightbulb = drawn.lightbulb;
        app.view.inlays.extend(&drawn.inlays);
        app.view.conflict_actions.extend(
            drawn
                .conflict_actions
                .iter()
                .map(|&(rect, line, action)| (rect, group, line, action)),
        );
        app.view.blame = drawn.blame;
        app.view.cursor_cell = lsp::cursor_cell(ed, drawn.text);
        if let Some(peek) = &app.peek {
            match render_peek(frame, app.icons, peek, ed, drawn.body, drawn.text) {
                Some((rect, buttons)) => {
                    app.view.peek = rect;
                    app.view.peek_buttons = buttons;
                }
                None if ed.buffer.path() == Some(peek.path.as_path()) => app.peek = None,
                None => {}
            }
        }
        app.view.groups.push(GroupHit {
            area,
            body: drawn.body,
            text: drawn.text,
            minimap: drawn.minimap,
            minimap_top: drawn.minimap_top,
        });
        // Right-aligned with the minimap, left of the scrollbar.
        let region = Rect::new(band.x, band.y, band.width.saturating_sub(1), band.height);
        if app.find.visible {
            render_find(frame, app, region);
        }
    } else {
        app.view.groups.push(GroupHit {
            area,
            ..GroupHit::default()
        });
    }
}

/// The find widget, as VS Code's: at the top right of the editor, above the
/// text. The find input with its case, whole word and regex
/// toggles, the count, previous, next and close; below, when replacing, the
/// replace input with replace and replace all. The chevron on the left
/// shows or hides the replace row.
fn render_find(frame: &mut Frame, app: &mut App, region: Rect) {
    let icons = app.icons;
    let Some(ed) = app.workspace.active() else {
        return;
    };
    let find = &mut app.find;
    let count = if find.invalid {
        "Bad regex".to_string()
    } else {
        find.count(ed)
    };
    let has_matches = !find.matches(ed).is_empty();
    let hits = &mut app.view.find_hits;

    let rows = 1 + find.replacing as u16;
    let width = region.width.min(54);
    let rect = Rect::new(
        region.right() - width,
        region.y,
        width,
        (rows + 2).min(region.height),
    );
    if rect.width < 12 || rect.height < 3 {
        return;
    }
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    // Right of the find input: the toggles, the count, the arrows.
    let toggles = [
        (Button::Case, find.options.case),
        (Button::Word, find.options.word),
        (Button::Regex, find.options.regex),
    ];
    let label_width = |b: Button| icons.find_button(b).width() as u16 + 1;
    let toggles_width: u16 = toggles.iter().map(|&(b, _)| label_width(b)).sum();
    const COUNT_WIDTH: u16 = 13;
    let arrows = [Button::Previous, Button::Next, Button::Close];
    let arrows_width: u16 = arrows.iter().map(|&b| label_width(b)).sum::<u16>() + 1;
    let field_width = inner
        .width
        .saturating_sub(2 + toggles_width + COUNT_WIDTH + arrows_width)
        .max(4);

    let chevron = Rect::new(inner.x, inner.y, 2, inner.height);
    frame.render_widget(
        Span::styled(
            icons.chevron(find.replacing),
            Style::new().fg(theme::palette().fg),
        ),
        Rect::new(inner.x, inner.y, 1, 1),
    );
    hits.push((chevron, Button::ToggleReplace));

    let input_style = Style::new().bg(theme::lerp(
        theme::palette().bg,
        theme::palette().border,
        0.15,
    ));
    let mut draw_input = |frame: &mut Frame, y: u16, field: &Field, which: Input, placeholder| {
        let area = Rect::new(inner.x + 2, y, field_width, 1).intersection(inner);
        frame.buffer_mut().set_style(area, input_style);
        let focused = find.focused && find.input == Some(which);
        if field.text.is_empty() {
            frame.render_widget(
                Span::styled(placeholder, Style::new().fg(theme::palette().border)),
                area,
            );
            if focused {
                frame.set_cursor_position((area.x, area.y));
            }
        } else {
            render_field(frame, field, area, focused);
        }
        let button = match which {
            Input::Find => Button::FindInput,
            Input::Replace => Button::ReplaceInput,
        };
        hits.push((area, button));
        area.right()
    };

    // A button: a space, then its label.
    let button = |frame: &mut Frame, x: &mut u16, y: u16, b: Button, style: Style| {
        let label = icons.find_button(b);
        let area = Rect::new(*x, y, label.width() as u16 + 1, 1).intersection(inner);
        frame.render_widget(Span::styled(format!(" {label}"), style), area);
        *x = area.right();
        (area, b)
    };

    let mut x = draw_input(frame, inner.y, &find.query, Input::Find, "Find");
    let mut row_hits = Vec::new();
    for (b, on) in toggles {
        let style = if on {
            Style::new()
                .fg(theme::palette().emphasis)
                .bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.45,
                ))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().fg)
        };
        row_hits.push(button(frame, &mut x, inner.y, b, style));
    }
    let count_style = if !has_matches && !find.query.text.is_empty() {
        Style::new().fg(theme::palette().error)
    } else {
        Style::new().fg(theme::palette().fg)
    };
    let count_area = Rect::new(x, inner.y, COUNT_WIDTH, 1).intersection(inner);
    frame.render_widget(Span::styled(format!("  {count}"), count_style), count_area);
    x = count_area.right();
    let arrow_style = Style::new().fg(if has_matches {
        theme::palette().fg
    } else {
        theme::palette().border
    });
    for b in arrows {
        let style = if b == Button::Close {
            Style::new().fg(theme::palette().fg)
        } else {
            arrow_style
        };
        row_hits.push(button(frame, &mut x, inner.y, b, style));
    }

    if find.replacing && inner.height > 1 {
        let y = inner.y + 1;
        let mut x = draw_input(frame, y, &find.replacement, Input::Replace, "Replace");
        for b in [Button::ReplaceOne, Button::ReplaceAll] {
            row_hits.push(button(frame, &mut x, y, b, arrow_style));
        }
    }
    hits.extend(row_hits);
}

fn span_width(spans: &[Span]) -> u16 {
    spans.iter().map(|s| s.width() as u16).sum()
}

/// Tab labels: the file name, plus the parent folder (dimmed) when several
/// open files share a name, as VS Code does.
fn tab_labels(app: &App, group: usize) -> Vec<(String, Option<String>)> {
    let all = app.workspace.docs();
    let docs: Vec<Option<&crate::editor::Editor>> = app
        .workspace
        .group_tabs(group)
        .into_iter()
        .map(|doc| doc.map(|doc| &all[doc]))
        .collect();
    // Without a document: a commit's file, or the Settings editor.
    let names: Vec<String> = docs
        .iter()
        .enumerate()
        .map(
            |(tab, doc)| match (doc, app.workspace.tab_commit(group, tab)) {
                (Some(doc), _) => doc.buffer.name(),
                (None, Some(commit)) => commit
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                (None, None) => "Settings".into(),
            },
        )
        .collect();
    docs.iter()
        .zip(&names)
        .enumerate()
        .map(|(tab, (doc, name))| {
            let Some(doc) = doc else {
                let name = match app.workspace.tab_diff(group, tab) {
                    Some(kind) => format!("{name} ({})", kind.label()),
                    None => name.clone(),
                };
                return (name, None);
            };
            let shared = names.iter().filter(|n| *n == name).count() > 1;
            let folder = doc.buffer.path().and_then(Path::parent).filter(|_| shared);
            let description = folder.map(|folder| {
                let root = app.workspace.root();
                match folder.strip_prefix(root) {
                    Ok(relative) if relative.as_os_str().is_empty() => app.workspace.root_name(),
                    Ok(relative) => relative.display().to_string(),
                    Err(_) => folder.display().to_string(),
                }
            });
            // A diff tab, as VS Code labels it: `main.rs (Working Tree)`.
            let name = match app.workspace.tab_diff(group, tab) {
                Some(kind) => format!("{name} ({})", kind.label()),
                None => name.clone(),
            };
            (name, description)
        })
        .collect()
}

/// The tab bar. The active tab is bold white over a white underline (the
/// theme's `tab.activeBorder`); tabs are separated by purple borders
/// (`tab.border`). Unsaved tabs show a dot where the close button goes.
fn render_tabs(frame: &mut Frame, app: &mut App, area: Rect, group: usize) {
    // The split button, at the right end (VS Code's "Split Editor Right").
    let area = if area.width > 12 {
        let label = app.icons.split();
        let width = label.width() as u16 + 2;
        let button = Rect::new(area.right() - width, area.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label} "), Style::new().fg(theme::palette().fg)),
            button,
        );
        app.view.split_buttons.push((button, group));
        // A diff's own buttons, left of it (right to left): inline, open
        // the file, the next and previous change; a tracked file's history.
        let mut right = button.x;
        let kinds: &[DiffButton] = if app.workspace.group_diff(group).is_some() {
            &[
                DiffButton::ToggleInline,
                DiffButton::OpenFile,
                DiffButton::NextChange,
                DiffButton::PreviousChange,
            ]
        } else if app.git.has_repo()
            && app
                .workspace
                .group_editor(group)
                .is_some_and(|ed| ed.git_base().is_some())
        {
            &[DiffButton::History]
        } else {
            &[]
        };
        {
            for &kind in kinds {
                let label = app.icons.diff_button(kind);
                let width = label.width() as u16 + 2;
                right = right.saturating_sub(width);
                let rect = Rect::new(right, area.y, width, 1);
                frame.render_widget(
                    Span::styled(format!(" {label} "), Style::new().fg(theme::palette().fg)),
                    rect,
                );
                app.view.diff_buttons.push((rect, group, kind));
            }
        }
        // The tabs end where the buttons start.
        Rect::new(area.x, area.y, right.saturating_sub(area.x), 1)
    } else {
        area
    };
    let focused_group = group == app.workspace.focused_group();
    let active = app.workspace.group_active(group);
    let tab_docs = app.workspace.group_tabs(group);
    let mut tabs: Vec<(Vec<Span>, u16)> = Vec::new();
    for (i, (name, description)) in tab_labels(app, group).into_iter().enumerate() {
        let doc = tab_docs[i].map(|doc| &app.workspace.docs()[doc]);
        let is_active = active == Some(i);
        let mut spans = vec![Span::raw(" ")];
        let commit = app.workspace.tab_commit(group, i).is_some();
        if doc.is_none() && !commit {
            if let Some(gear) = app.icons.settings_tab() {
                spans.push(Span::styled(
                    format!("{gear} "),
                    Style::new().fg(theme::palette().accent),
                ));
            }
        } else if let Some(icon) = app.icons.file(&name) {
            spans.push(Span::styled(
                format!("{} ", icon.glyph),
                Style::new().fg(icon.color),
            ));
        }
        let mut name_style = if is_active {
            Style::new()
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().fg)
        };
        // A preview, in italics, as VS Code shows it.
        if app.workspace.tab_preview(group, i) {
            name_style = name_style.add_modifier(Modifier::ITALIC);
        }
        // Deleted from disk: struck through, as VS Code shows it.
        if doc.is_some_and(|doc| doc.buffer.is_deleted()) {
            name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
        }
        spans.push(Span::styled(name, name_style));
        if let Some(description) = description {
            spans.push(Span::styled(
                format!(" {description}"),
                Style::new().fg(theme::palette().border),
            ));
        }
        spans.push(Span::raw(" "));
        let close_offset = span_width(&spans);
        let dirty = doc.is_some_and(|doc| doc.buffer.is_dirty());
        spans.push(match (dirty, is_active) {
            (true, _) => Span::styled("●", Style::new().fg(theme::palette().accent)),
            (false, true) => Span::styled("×", Style::new().fg(theme::palette().fg)),
            (false, false) => Span::raw(" "),
        });
        spans.push(Span::raw(" "));
        tabs.push((spans, close_offset));
    }

    // Scroll the bar so the active tab is fully visible, unless the wheel
    // scrolled it since that tab was activated.
    let widths: Vec<u16> = tabs
        .iter()
        .map(|(spans, _)| span_width(spans) + 1)
        .collect();
    // More than fit (the last needs no separator): an arrow at each end.
    let bar = area;
    let overflow = widths.iter().sum::<u16>() > area.width + 1 && area.width > 6;
    let area = if overflow {
        Rect::new(area.x + 1, area.y, area.width - 2, 1)
    } else {
        area
    };
    let mut max_first = widths.len().saturating_sub(1);
    while max_first > 0 && widths[max_first - 1..].iter().sum::<u16>() <= area.width {
        max_first -= 1;
    }
    if app.tab_scroll.len() <= group {
        app.tab_scroll.resize(group + 1, None);
    }
    let first = match app.tab_scroll[group] {
        Some((first, at)) if at == active => first.min(max_first),
        _ => {
            app.tab_scroll[group] = None;
            let mut first = 0;
            if let Some(active) = active {
                while first < active && widths[first..=active].iter().sum::<u16>() > area.width {
                    first += 1;
                }
            }
            first
        }
    };
    let arrows = overflow.then(|| {
        (
            Rect::new(bar.x, bar.y, 1, 1),
            Rect::new(bar.right() - 1, bar.y, 1, 1),
        )
    });
    app.view.tab_bars.push(crate::app::TabBar {
        group,
        area: bar,
        first,
        max_first,
        arrows,
    });
    let tab_count = tabs.len();
    let mut last_whole = None;

    let mut x = area.x;
    for (i, (spans, close_offset)) in tabs.into_iter().enumerate().skip(first) {
        if x >= area.right() {
            break;
        }
        let whole = span_width(&spans);
        let width = whole.min(area.right() - x);
        if width == whole {
            last_whole = Some(i);
        }
        let tab_area = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), tab_area);
        // The focused group's active tab is underlined; another group's
        // active tab is only bold.
        if active == Some(i) && focused_group {
            frame.buffer_mut().set_style(
                tab_area,
                Style::new()
                    .add_modifier(Modifier::UNDERLINED)
                    .underline_color(theme::palette().fg),
            );
        }
        app.view.tabs.push(TabHit {
            group,
            index: i,
            area: tab_area,
            close: Rect::new(x + close_offset, area.y, 1, 1).intersection(tab_area),
        });
        x += width;
        if x < area.right() {
            frame.render_widget(
                Span::styled("│", Style::new().fg(theme::palette().border)),
                Rect::new(x, area.y, 1, 1),
            );
            x += 1;
        }
    }
    // Bright where tabs are out of sight that way, faint where not.
    if let Some((left, right)) = arrows {
        let style = |more: bool| {
            Style::new().fg(if more {
                theme::palette().info
            } else {
                theme::palette().border
            })
        };
        let more_right = last_whole.is_none_or(|last| last + 1 < tab_count);
        frame.render_widget(Span::styled("‹", style(first > 0)), left);
        frame.render_widget(Span::styled("›", style(more_right)), right);
    }
}

/// The active file's path relative to the workspace, as clickable
/// breadcrumbs: folders in purple (`breadcrumb.foreground`), the file in white
/// with its icon. Symbols inside the file need syntax parsing (Phase 5).
fn render_breadcrumbs(frame: &mut Frame, app: &mut App, area: Rect, group: usize) {
    let Some(path) = app
        .workspace
        .group_editor(group)
        .and_then(|ed| ed.buffer.path())
    else {
        return;
    };
    let root = app.workspace.root();
    let (mut current, relative) = match path.strip_prefix(root) {
        Ok(relative) => (root.to_path_buf(), relative),
        Err(_) => (PathBuf::new(), path),
    };
    let components: Vec<_> = relative.components().collect();

    let mut x = area.x + 1;
    for (n, component) in components.iter().enumerate() {
        current.push(component);
        let text = component.as_os_str().to_string_lossy();
        // Hide Windows' verbatim prefix (`\\?\C:`).
        let text = text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned();
        let last = n + 1 == components.len();

        let mut spans = Vec::new();
        if last {
            if let Some(icon) = app.icons.file(&text) {
                spans.push(Span::styled(
                    format!("{} ", icon.glyph),
                    Style::new().fg(icon.color),
                ));
            }
            spans.push(Span::styled(text, Style::new().fg(theme::palette().fg)));
        } else {
            spans.push(Span::styled(text, Style::new().fg(theme::palette().border)));
        }

        if x >= area.right() {
            break;
        }
        let width = span_width(&spans).min(area.right() - x);
        let crumb = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), crumb);
        app.view.breadcrumbs.push((crumb, current.clone()));
        x += width;

        if !last && x < area.right() {
            let separator = Rect::new(x, area.y, 3.min(area.right() - x), 1);
            frame.render_widget(
                Span::styled(" › ", Style::new().fg(theme::palette().border)),
                separator,
            );
            x += separator.width;
        }
    }

    // Then the symbols the cursor is in, as VS Code's go on.
    let Some(ed) = app.workspace.group_editor(group) else {
        return;
    };
    let cursor = ed.cursor();
    let Some(symbols) = app.doc_symbols(path) else {
        return;
    };
    let mut crumbs = Vec::new();
    for symbol in crate::symbols::path_at(symbols, (cursor.line, cursor.col)) {
        let (glyph, color) = lsp::symbol_icon(app.icons, symbol.kind);
        let spans = vec![
            Span::styled(" › ", Style::new().fg(theme::palette().border)),
            Span::styled(format!("{glyph} "), Style::new().fg(color)),
            Span::styled(symbol.name.clone(), Style::new().fg(theme::palette().fg)),
        ];
        crumbs.push((spans, symbol.at));
    }
    for (spans, at) in crumbs {
        if x >= area.right() {
            break;
        }
        let width = span_width(&spans).min(area.right() - x);
        let crumb = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), crumb);
        app.view.symbol_crumbs.push((crumb, group, at));
        x += width;
    }
}

/// `text` as spans, the chars at `hits` (indexes) in `hit` style.
fn hit_spans(text: &str, hits: &[usize], base: Style, hit: Style) -> Vec<Span<'static>> {
    let mut spans: Vec<Span> = Vec::new();
    let mut run = String::new();
    let mut run_hit = false;
    for (i, c) in text.chars().enumerate() {
        let is_hit = hits.contains(&i);
        if is_hit != run_hit && !run.is_empty() {
            let style = if run_hit { hit } else { base };
            spans.push(Span::styled(std::mem::take(&mut run), style));
        }
        run_hit = is_hit;
        run.push(c);
    }
    if !run.is_empty() {
        spans.push(Span::styled(run, if run_hit { hit } else { base }));
    }
    spans
}

/// Quick Open, as VS Code's quick input: the input at the top of the
/// editor, the results below with their icons, names and folders, the
/// matched chars in cyan, the chosen row on the theme's list selection.
fn render_quick(frame: &mut Frame, app: &mut App, area: Rect) {
    let icons = app.icons;
    let Some(quick) = &mut app.quick else {
        return;
    };
    let line_mode = quick.mode() == quick::Mode::Line;
    // The line mode's message takes two rows, to wrap in narrow editors.
    let rows = if line_mode {
        2
    } else {
        quick.items.len().clamp(1, quick::SHOWN) as u16
    };
    let width = area.width.saturating_sub(4).min(80);
    let height = (3 + rows).min(area.height.saturating_sub(1));
    if width < 12 || height < 4 {
        return;
    }
    let rect = Rect::new(area.x + (area.width - width) / 2, area.y + 1, width, height);
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let input = Rect::new(inner.x, inner.y, inner.width, 1);
    if quick.field.text.is_empty() {
        let placeholder = match quick.mode() {
            quick::Mode::List => quick.list_title().unwrap_or_default(),
            quick::Mode::Keys => "Type to search in keybindings",
            quick::Mode::Symbols => "Go to symbol in the editor",
            quick::Mode::Branches if quick.create_only() => {
                "Please provide a new branch name (Enter to confirm, Esc to cancel)"
            }
            quick::Mode::Branches => "Select a branch to checkout, or type a new branch's name",
            _ => "Search files by name (append : to go to line, @ for symbols, > for commands)",
        };
        frame.render_widget(
            Span::styled(placeholder, Style::new().fg(theme::palette().border)),
            input,
        );
        frame.set_cursor_position((input.x, input.y));
    } else {
        render_field(frame, &quick.field, input, true);
    }

    let list = Rect::new(inner.x, inner.y + 1, inner.width, inner.height - 1);
    app.view.quick_list = list;
    quick.prepare_view(list.height as usize);
    if line_mode {
        let message = match app.workspace.active() {
            Some(ed) => {
                let total = ed.buffer.len_lines();
                // While previewing, the cursor is on the line shown: say
                // where it was.
                let (line, col) = match quick.preview {
                    Some(state) => state.cursor(),
                    None => (ed.cursor().line, ed.cursor().col),
                };
                quick::go_to_message(quick.target_line(total), line, col, total)
            }
            None => "Open a text editor first to go to a line.".into(),
        };
        frame.render_widget(
            Paragraph::new(message)
                .style(Style::new().fg(theme::palette().fg))
                .wrap(ratatui::widgets::Wrap { trim: true })
                .block(Block::new().padding(ratatui::widgets::Padding::horizontal(1))),
            list,
        );
        return;
    }
    if quick.items.is_empty() {
        let empty = match quick.mode() {
            quick::Mode::Commands => " No matching commands",
            quick::Mode::Symbols if !quick.has_symbols() => " Loading symbols...",
            quick::Mode::Symbols if quick.field.text == "@" => " No editor symbols",
            quick::Mode::Branches => " Type the new branch's name",
            _ if quick.field.text.is_empty() => " No recently opened files",
            _ => " No matching results",
        };
        frame.render_widget(
            Span::styled(empty, Style::new().fg(theme::palette().border)),
            list,
        );
        return;
    }
    let hit = Style::new()
        .fg(theme::palette().info)
        .add_modifier(Modifier::BOLD);
    let rows = quick.items.iter().enumerate().skip(quick.scroll);
    for (y, (i, item)) in (list.y..list.bottom()).zip(rows) {
        let selected = i == quick.selected;
        let mut spans = vec![Span::raw(" ")];
        let is_file = matches!(item.target, quick::Target::File(_));
        if is_file && let Some(icon) = icons.file(&item.label) {
            spans.push(Span::styled(
                format!("{} ", icon.glyph),
                Style::new().fg(icon.color),
            ));
        }
        spans.extend(hit_spans(
            &item.label,
            &item.label_hits,
            Style::new().fg(theme::palette().fg),
            hit,
        ));
        if !item.description.is_empty() {
            spans.push(Span::raw(" "));
            // On the purple selection, the folder shows in white.
            let folder = if i == quick.selected {
                theme::palette().fg
            } else {
                theme::palette().border
            };
            spans.extend(hit_spans(
                &item.description,
                &item.description_hits,
                Style::new().fg(folder),
                hit,
            ));
        }
        let row = Rect::new(list.x, y, list.width, 1);
        let mut line = Line::from(spans);
        if selected {
            line = line.style(Style::new().bg(theme::palette().border));
        }
        frame.render_widget(line, row);
        // A command's key, at the right.
        if !item.key.is_empty() {
            let width = item.key.width() as u16 + 1;
            let key_area = Rect::new(row.right().saturating_sub(width), y, width, 1);
            let color = if selected {
                theme::palette().fg
            } else {
                theme::palette().accent
            };
            frame.render_widget(
                Span::styled(format!("{} ", item.key), Style::new().fg(color)),
                key_area.intersection(row),
            );
        }
    }
}

/// The Save As prompt, as VS Code's quick input: a box at the top of the
/// editor with the input and, after an ambiguous Tab, what it can complete to.
/// The prompt; where it went, and the row of each choice shown.
fn render_prompt(
    frame: &mut Frame,
    prompt: &prompt::Prompt,
    area: Rect,
) -> (Rect, Vec<(Rect, usize)>) {
    let mut rows = Vec::new();
    let shown = prompt.matches.len().min(prompt::SHOWN);
    let input_rows = prompt.input as u16;
    let width = area.width.saturating_sub(4).min(72);
    let height = (2 + input_rows + shown as u16).min(area.height);
    if width < 10 || height < 3 {
        return (Rect::default(), rows);
    }
    let x = area.x + (area.width - width) / 2;
    let rect = Rect::new(x, area.y + 1, width, height);
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg))
        .title(Span::styled(
            format!(" {} ", prompt.title),
            Style::new()
                .fg(theme::palette().info)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    if prompt.input {
        let input = Rect::new(inner.x, inner.y, inner.width, 1);
        render_field(frame, &prompt.field, input, true);
    }

    // Completions or choices, the window following the chosen one.
    let first = prompt
        .chosen
        .map_or(0, |chosen| (chosen + 1).saturating_sub(shown));
    for (row, (i, name)) in prompt
        .matches
        .iter()
        .enumerate()
        .skip(first)
        .take(shown)
        .enumerate()
    {
        let line = Rect::new(inner.x, inner.y + input_rows + row as u16, inner.width, 1);
        if line.y >= inner.bottom() {
            break;
        }
        let style = if prompt.chosen == Some(i) {
            Style::new().fg(theme::palette().fg).bg(theme::lerp(
                theme::palette().bg,
                theme::palette().selection,
                theme::SELECTION_ALPHA,
            ))
        } else {
            Style::new().fg(theme::palette().border)
        };
        frame.render_widget(Paragraph::new(format!(" {name}")).style(style), line);
        rows.push((line, i));
    }
    (rect, rows)
}

/// A one-line input, scrolled so the cursor shows; the terminal cursor
/// goes there when `focused`. Selected text shows on the selection color.
fn render_field(frame: &mut Frame, field: &Field, area: Rect, focused: bool) {
    let chars: Vec<char> = field.text.chars().collect();
    let before: String = chars[..field.cursor].iter().collect();
    let room = area.width.saturating_sub(1) as usize;
    let skip = before.width().saturating_sub(room);
    let mut skipped = 0;
    let visible: String = chars
        .iter()
        .skip_while(|c| {
            let w = c.to_string().width();
            let skip_it = skipped < skip;
            if skip_it {
                skipped += w;
            }
            skip_it
        })
        .collect();
    let mut style = Style::new().fg(theme::palette().fg);
    if field.all_selected {
        style = style.bg(theme::lerp(
            theme::palette().bg,
            theme::palette().selection,
            theme::SELECTION_ALPHA,
        ));
    }
    frame.render_widget(Span::styled(visible, style), area);
    if focused {
        let cursor_x = area.x + (before.width() - skipped).min(room) as u16;
        frame.set_cursor_position((cursor_x, area.y));
    }
}

/// No tab open: the cassette (with room for it; else the logo) over the
/// keys to begin with.
fn render_welcome(frame: &mut Frame, app: &mut App, area: Rect) {
    let key = |k: &'static str, what: &'static str| {
        Line::from(vec![
            Span::styled(
                format!("{k:>12}  "),
                Style::new().fg(theme::palette().emphasis),
            ),
            Span::styled(
                format!("{what:<16}"),
                Style::new().fg(theme::palette().border),
            ),
        ])
    };
    let keys = vec![
        key("vcrust FILE", "Open a file"),
        key("Ctrl+N", "New file"),
        key("Ctrl+P", "Go to file"),
        key("Ctrl+B", "Toggle sidebar"),
        key("Ctrl+Q", "Eject"),
    ];
    // The shelf's folders are read as the page shows.
    if app.welcome_since.is_none() {
        app.welcome_recent = app.recent_folders();
    }
    let shown = app
        .welcome_recent
        .len()
        .min(crate::settings::current().recent_folders as usize);
    let since = *app.welcome_since.get_or_insert_with(Instant::now);
    // As room allows: the cassette over the shelf, beside it, the logo over
    // it, the cassette alone, the logo alone.
    let keys_h = keys.len() as u16;
    let (w, h) = (area.width, area.height);
    let (cw, ch) = (cassette::WIDTH, cassette::HEIGHT);
    let shelf_h = match shown {
        0 => 0,
        n => n as u16 + 1,
    };
    let shelf = shelf_h > 0;
    let (art, shelf, side) = if shelf && w >= cw && h >= ch + 1 + shelf_h + 1 + keys_h {
        (ch, true, false)
    } else if shelf && w >= 2 * cw + 4 && h >= ch.max(shelf_h) + 1 + keys_h {
        (ch, true, true)
    } else if shelf && w >= cw && h >= 1 + 1 + shelf_h + 1 + keys_h {
        (1, true, false)
    } else if w >= cw && h >= ch + 1 + keys_h {
        (ch, false, false)
    } else {
        (1, false, false)
    };
    let top_h = match (shelf, side) {
        (true, true) => ch.max(shelf_h),
        (true, false) => art + 1 + shelf_h,
        _ => art,
    };
    let [_, middle, _] = Layout::vertical([
        Constraint::Fill(1),
        Constraint::Length(top_h + 1 + keys_h),
        Constraint::Fill(1),
    ])
    .areas(area);
    let [top, _, below] = Layout::vertical([
        Constraint::Length(top_h),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(middle);
    // Where the cassette (or logo) and the shelf go.
    let (art_x, shelf_at) = if side {
        let x = top.x + (top.width - 2 * cw - 4) / 2;
        (x, (x + cw + 4, top.y + (ch - shelf_h.min(ch)) / 2))
    } else {
        let x = top.x + top.width.saturating_sub(cw) / 2;
        (x, (x, top.y + art + 1))
    };
    if shelf {
        app.view.tapes =
            cassette::render_shelf(frame.buffer_mut(), shelf_at, &app.welcome_recent[..shown]);
    }
    let top = Rect::new(top.x, top.y, top.width, art);
    if art == 1 {
        frame.render_widget(Line::from(logo_spans("▶ VCRUST")).centered(), top);
    } else {
        // Still: rewound, as a tape is left.
        let still = cassette::still();
        let tape = cassette::Tape::at(if still {
            Duration::ZERO
        } else {
            since.elapsed()
        });
        cassette::render(frame.buffer_mut(), (art_x, top.y), tape);
        app.view.welcome_animating = !still;
    }
    frame.render_widget(Paragraph::new(keys).centered(), below);
}

/// Time a draw may spend highlighting; lines not reached yet are drawn plain
/// and colored on the following draws.
const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(15);

/// Where a document was drawn.
struct DrawnEditor {
    /// Line numbers plus text.
    body: Rect,
    text: Rect,
    minimap: Rect,
    minimap_top: usize,
    /// Whether visible lines still await highlighting.
    highlight_pending: bool,
    /// The sticky lines: the row each is drawn on, and the line.
    sticky: Vec<(Rect, usize)>,
    /// The merge conflicts' actions: where each was drawn, the line of
    /// its conflict's `<<<<<<<`, and what it does.
    conflict_actions: Vec<(Rect, usize, crate::editor::ConflictAction)>,
    /// Where the line's blame was drawn.
    blame: Option<Rect>,
    /// Where the lightbulb was drawn.
    lightbulb: Option<Rect>,
    /// Where inlay hints were drawn.
    inlays: Vec<Rect>,
}

/// Draws a document: line numbers, text, minimap (when there is room) and
/// scrollbar.
/// Find matches to show: their char ranges and which one is current.
type Found<'a> = Option<(&'a [std::ops::Range<usize>], Option<usize>)>;

/// What an editor shows besides its text: the find widget's matches, the
/// current line's blame, the diagnostics, and the icons of its chevrons.
struct EditorExtras<'a> {
    found: Found<'a>,
    blame: Option<&'a str>,
    diagnostics: &'a [crate::lsp::Diagnostic],
    icons: crate::icons::IconSet,
    /// Whether the cursor's line has code actions.
    lightbulb: bool,
    /// The inlay hints, and a line to leave out.
    hints: Option<(&'a [crate::lsp::InlayHint], Option<usize>)>,
}

fn render_editor(
    frame: &mut Frame,
    ed: &mut Editor,
    area: Rect,
    focused: bool,
    extras: EditorExtras,
) -> DrawnEditor {
    let EditorExtras {
        found,
        blame,
        diagnostics,
        icons,
        lightbulb,
        hints,
    } = extras;
    let inner = area;

    paint_background_glow(frame.buffer_mut(), inner);

    let buffer_lines = ed.buffer.len_lines();
    // Line numbers plus one space of padding on each side, then the
    // folding chevrons and a space.
    let line_numbers = LineNumbers::current();
    let gutter_width = match line_numbers {
        LineNumbers::Off => 4,
        _ => buffer_lines.to_string().len() as u16 + 4,
    };
    let [body, scrollbar] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
    let room = gutter_width + minimap::MIN_TEXT_WIDTH + minimap::WIDTH;
    let minimap_on = crate::settings::current().minimap && !ed.buffer.is_large();
    let (body, minimap_area) = if minimap_on && body.width >= room {
        let [body, minimap_area] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(minimap::WIDTH)])
                .areas(body);
        (body, minimap_area)
    } else {
        (body, Rect::default())
    };
    let [gutter, text] =
        Layout::horizontal([Constraint::Length(gutter_width), Constraint::Fill(1)]).areas(body);

    // Not a large file: it would be laid out a line at a time.
    ed.set_wrap(crate::settings::current().word_wrap && !ed.buffer.is_large());
    ed.prepare_view(text.width as usize, text.height as usize);
    // No cell for the text (a window a row high or a column wide): the
    // view is laid out a cell wide all the same, which is not there to
    // paint.
    if text.is_empty() {
        return DrawnEditor {
            body,
            text,
            minimap: Rect::default(),
            minimap_top: 0,
            highlight_pending: false,
            sticky: Vec::new(),
            conflict_actions: Vec::new(),
            blame: None,
            lightbulb: None,
            inlays: Vec::new(),
        };
    }
    let cursor = ed.cursor();
    let scroll_line = ed.scroll_line();
    let scroll_vcol = ed.scroll_vcol();
    // The rows shown, a piece of a line each, folds skipped; `visible`
    // spans their lines.
    let rows = ed.view_rows().to_vec();
    let visible = scroll_line..rows.last().map_or(scroll_line, |last| last.line + 1);

    // The minimap shows up to two lines per row; highlight those too.
    let minimap_end =
        minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line)
            + 2 * minimap_area.height as usize;
    let highlighted = ed.highlight(
        visible.end.max(minimap_end),
        Instant::now() + HIGHLIGHT_BUDGET,
    );

    // The column right of the numbers carries git's change markers, the
    // next one the chevrons of the regions that fold (a folded one's
    // bright).
    // (Brackets are told from strings by the highlighting: after it.)
    let chevrons = !ed.buffer.is_large();
    let folding: Vec<Option<bool>> = rows
        .iter()
        .map(|row| {
            let i = row.line;
            if !chevrons || row.start > 0 {
                None
            } else if ed.is_folded(i) {
                Some(true)
            } else {
                ed.fold_range(i).map(|_| false)
            }
        })
        .collect();
    let markers = ed.line_markers();
    let numbers: Vec<Line> = rows
        .iter()
        .zip(&folding)
        .map(|(row, folding)| {
            let i = row.line;
            let style = if i == cursor.line {
                Style::new()
                    .fg(theme::palette().emphasis)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::palette().border)
            };
            let marker = match markers.get(i).copied().flatten() {
                None => Span::raw(" "),
                Some(LineMarker::Added) => {
                    Span::styled("▎", Style::new().fg(theme::palette().gutter_added))
                }
                Some(LineMarker::Modified) => {
                    Span::styled("▎", Style::new().fg(theme::palette().gutter_modified))
                }
                Some(LineMarker::DeletedAbove) => {
                    Span::styled("▔", Style::new().fg(theme::palette().gutter_deleted))
                }
                Some(LineMarker::DeletedBelow) => {
                    Span::styled("▁", Style::new().fg(theme::palette().gutter_deleted))
                }
            };
            let chevron = match folding {
                Some(true) => Span::styled(
                    icons.chevron(false),
                    Style::new().fg(theme::palette().emphasis),
                ),
                Some(false) => Span::styled(
                    icons.chevron(true),
                    Style::new().fg(theme::lerp(
                        theme::palette().bg,
                        theme::palette().border,
                        0.7,
                    )),
                ),
                None => Span::raw(" "),
            };
            // A wrapped line is numbered on its first row; relative
            // numbers count from the cursor's line, which keeps its own.
            let number = match line_numbers {
                _ if row.start > 0 => String::new(),
                LineNumbers::Off => String::new(),
                LineNumbers::Relative if i != cursor.line => i.abs_diff(cursor.line).to_string(),
                _ => (i + 1).to_string(),
            };
            Line::from(vec![
                Span::styled(
                    format!("{number:>w$}", w = gutter_width as usize - 3),
                    style,
                ),
                marker,
                chevron,
                Span::raw(" "),
            ])
        })
        .collect();
    let lines: Vec<Line> = rows
        .iter()
        .map(|row| {
            let runs = ed.highlighter().line(row.line).unwrap_or_default();
            let styles = runs
                .iter()
                .flat_map(|run| std::iter::repeat_n(run.style, run.len))
                .chain(std::iter::repeat(Style::new()));
            // A wrapped row starts at the line's indentation.
            let mut spans = vec![Span::raw(" ".repeat(row.x))];
            spans.extend(
                text::visible_runs(
                    ed.buffer.line_chars(row.line).take(row.end).zip(styles),
                    row.vcol + scroll_vcol,
                    (text.width as usize).saturating_sub(row.x),
                )
                .into_iter()
                .map(|(content, style)| Span::styled(content, style)),
            );
            Line::from(spans)
        })
        .collect();

    frame.render_widget(Paragraph::new(numbers), gutter);
    frame.render_widget(Paragraph::new(lines), text);
    let conflicts = ed.conflicts();
    paint_conflicts(frame.buffer_mut(), ed, &conflicts, text);
    // A folded region's first line ends with `⋯`, as VS Code's.
    for row in rows.iter().filter(|row| row.last) {
        let line = row.line;
        if !ed.is_folded(line) {
            continue;
        }
        let end = text::vcol_of(ed.buffer.line_chars(line), ed.buffer.line_len(line));
        if let Some((row, x)) = ed.cell_of(line, end)
            && x + 3 <= text.width as usize
        {
            frame.render_widget(
                Span::styled(
                    " ⋯ ",
                    Style::new().fg(theme::palette().fg).bg(theme::lerp(
                        theme::palette().bg,
                        theme::palette().border,
                        0.35,
                    )),
                ),
                Rect::new(text.x + x as u16, text.y + row as u16, 3, 1),
            );
        }
    }
    if let Some((start, end)) = ed.selection() {
        let tint = (theme::palette().selection, theme::SELECTION_ALPHA);
        tint_range(
            frame.buffer_mut(),
            ed,
            visible.clone(),
            text,
            start,
            end,
            tint,
        );
    }
    // Word highlight, under the find matches, which take its place in the
    // minimap while the find widget is open.
    let occurrences = ed.word_occurrences().to_vec();
    paint_occurrences(frame.buffer_mut(), ed, visible.clone(), text, &occurrences);
    if let Some((matches, current)) = found {
        paint_matches(
            frame.buffer_mut(),
            ed,
            visible.clone(),
            text,
            matches,
            current,
        );
    }
    lsp::paint_diagnostics(frame.buffer_mut(), ed, visible.clone(), text, diagnostics);
    paint_whitespace(frame.buffer_mut(), ed, visible.clone(), text);
    paint_indent_guides(frame.buffer_mut(), ed, visible.clone(), text);
    paint_brackets(frame.buffer_mut(), ed, visible.clone(), text);
    // Over all the text's own marks, which move along with it; the rulers
    // stay at their columns.
    let inlays = match hints {
        Some((list, skip)) => paint_inlay_hints(frame.buffer_mut(), ed, text, list, skip),
        None => Vec::new(),
    };
    // A cell `x` of `row` once the hints before it pushed it right (one
    // at `x` itself goes after it: the cursor is never in its way).
    let shifted = |row: usize, x: usize| {
        let y = text.y + row as u16;
        let before: u16 = inlays
            .iter()
            .filter(|(r, at)| r.y == y && *at < x)
            .map(|(r, _)| r.width)
            .sum();
        x + before as usize
    };
    paint_rulers(frame.buffer_mut(), ed, visible.clone(), text);

    if buffer_lines > text.height as usize {
        let mut state = ScrollbarState::new(buffer_lines.saturating_sub(text.height as usize))
            .position(scroll_line)
            .viewport_content_length(text.height as usize);
        let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("▐")
            .thumb_style(Style::new().fg(theme::palette().scroll_thumb));
        frame.render_stateful_widget(bar, scrollbar, &mut state);
    }
    lsp::paint_scrollbar_marks(frame.buffer_mut(), scrollbar, buffer_lines, diagnostics);
    paint_conflict_scrollbar(frame.buffer_mut(), scrollbar, buffer_lines, &conflicts);

    let mut blame_area = None;
    let mut lightbulb_area = None;
    let vcol = ed.cursor_vcol();
    let cursor_cell = ed
        .cell_of(cursor.line, vcol)
        .map(|(row, x)| (row, shifted(row, x)))
        .filter(|&(_, x)| x < text.width as usize);
    if let Some(row) = cursor_cell.map(|(row, _)| row).or(ed.row_of(cursor.line)) {
        let row = text.y + row as u16;
        underline_row(frame.buffer_mut(), Rect::new(text.x, row, text.width, 1));

        // The lightbulb, in the gutter's first column (a number's padding),
        // as VS Code's in its glyph margin.
        if lightbulb && gutter.width > 0 {
            let rect = Rect::new(gutter.x, row, 1, 1);
            frame.render_widget(
                Span::styled(
                    icons.lightbulb(),
                    Style::new().fg(theme::palette().emphasis),
                ),
                rect,
            );
            lightbulb_area = Some(rect);
        }

        // The line's blame, faded, three columns after its text.
        if let Some(blame) = blame {
            let end = text::vcol_of(
                ed.buffer.line_chars(cursor.line),
                ed.buffer.line_len(cursor.line),
            );
            if let Some((row, x)) = ed
                .cell_of(cursor.line, end + 3)
                .map(|(row, x)| (row, shifted(row, x)))
                .filter(|&(_, x)| x < text.width as usize)
            {
                let row = text.y + row as u16;
                let area = Rect::new(text.x + x as u16, row, text.width - x as u16, 1);
                let width = (blame.width() as u16).min(area.width);
                blame_area = Some(Rect::new(area.x, area.y, width, 1));
                frame.render_widget(
                    Span::styled(
                        blame,
                        Style::new()
                            .fg(theme::lerp(
                                theme::palette().bg,
                                theme::palette().border,
                                0.8,
                            ))
                            .add_modifier(Modifier::ITALIC),
                    ),
                    area,
                );
            }
        }

        if focused && let Some((_, x)) = cursor_cell {
            frame.set_cursor_position((text.x + x as u16, row));
        }
    }

    // Over the blame, which a marker line does not need.
    let conflict_actions = render_conflict_actions(frame.buffer_mut(), ed, &conflicts, text);

    // Over the rows above the cursor's, so it is never under them.
    let sticky = if crate::settings::current().sticky_scroll {
        let cursor_row = cursor_cell
            .map(|(row, _)| row)
            .or(ed.row_of(cursor.line))
            .unwrap_or(usize::MAX);
        let max = STICKY_MAX.min(text.height as usize / 3).min(cursor_row);
        let lines = ed.sticky_lines(max);
        render_sticky(frame.buffer_mut(), ed, &lines, body, gutter_width, icons)
    } else {
        Vec::new()
    };

    let minimap_top = if minimap_area.is_empty() {
        0
    } else {
        let top = minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line);
        let lines = top..top + 2 * minimap_area.height as usize;
        let mut marks = match found {
            Some((matches, _)) => {
                minimap_marks(ed, matches, lines.clone(), theme::palette().minimap_find)
            }
            None => minimap_marks(
                ed,
                &occurrences,
                lines.clone(),
                theme::palette().minimap_occurrence,
            ),
        };
        marks.extend(lsp::minimap_marks(ed, diagnostics, lines.clone()));
        marks.extend(conflict_minimap_marks(&conflicts, lines));
        marks.sort_by_key(|mark| mark.line);
        minimap::render(frame.buffer_mut(), minimap_area, ed, &marks)
    };

    DrawnEditor {
        body,
        text,
        minimap: minimap_area,
        minimap_top,
        highlight_pending: !highlighted,
        sticky,
        conflict_actions,
        blame: blame_area,
        lightbulb: lightbulb_area,
        inlays: inlays.into_iter().map(|(rect, _)| rect).collect(),
    }
}

/// VS Code's merge conflict colors (`merge.currentHeaderBackground` and
/// the rest): the current change teal, the incoming blue, the base grey.
const CONFLICT_CURRENT: Color = Color::Rgb(0x40, 0xc8, 0xae);
const CONFLICT_INCOMING: Color = Color::Rgb(0x40, 0xa6, 0xff);
const CONFLICT_BASE: Color = Color::Rgb(0x60, 0x60, 0x60);

/// The color of a conflict's line: its current change's (and the
/// `<<<<<<<` line's), its incoming change's (and the `>>>>>>>` line's).
fn conflict_side_color(conflict: &crate::editor::Conflict, line: usize) -> Option<Color> {
    if line == conflict.start || conflict.current().contains(&line) {
        Some(CONFLICT_CURRENT)
    } else if line == conflict.end || conflict.incoming().contains(&line) {
        Some(CONFLICT_INCOMING)
    } else {
        None
    }
}

/// The conflicts' sides in the minimap, whole lines in their colors.
fn conflict_minimap_marks(
    conflicts: &[crate::editor::Conflict],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    let mut marks = Vec::new();
    for conflict in conflicts {
        for line in conflict.start.max(lines.start)..=conflict.end.min(lines.end.saturating_sub(1))
        {
            if let Some(color) = conflict_side_color(conflict, line) {
                marks.push(minimap::Mark {
                    line,
                    from: 0,
                    to: usize::from(minimap::WIDTH) * 8,
                    color,
                });
            }
        }
    }
    marks
}

/// Each conflict in the scrollbar: its current change's rows teal, its
/// incoming change's blue, as VS Code's overview ruler.
fn paint_conflict_scrollbar(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    conflicts: &[crate::editor::Conflict],
) {
    if bar.is_empty() || total == 0 {
        return;
    }
    let row_of = |line: usize| (line * bar.height as usize / total).min(bar.height as usize - 1);
    for conflict in conflicts {
        for line in conflict.start..=conflict.end {
            let Some(color) = conflict_side_color(conflict, line) else {
                continue;
            };
            let cell = &mut buf[(bar.x, bar.y + row_of(line) as u16)];
            cell.set_symbol("▐");
            cell.fg = color;
        }
    }
}

/// Tints each conflict's rows: its marker lines strongly (VS Code's
/// headers, at half), its sides faintly (a fifth).
fn paint_conflicts(
    buf: &mut Buffer,
    ed: &Editor,
    conflicts: &[crate::editor::Conflict],
    text: Rect,
) {
    let tint_of = |line: usize| {
        let c = conflicts.iter().find(|c| c.contains(line))?;
        Some(if line == c.start {
            (CONFLICT_CURRENT, 0.5)
        } else if line == c.end {
            (CONFLICT_INCOMING, 0.5)
        } else if Some(line) == c.base {
            (CONFLICT_BASE, 0.5)
        } else if c.current().contains(&line) {
            (CONFLICT_CURRENT, 0.2)
        } else if c.incoming().contains(&line) {
            (CONFLICT_INCOMING, 0.2)
        } else if c.base_lines().contains(&line) {
            (CONFLICT_BASE, 0.2)
        } else {
            // The `=======` line, between them.
            return None;
        })
    };
    if conflicts.is_empty() {
        return;
    }
    for (i, row) in ed.view_rows().iter().enumerate() {
        let Some((color, alpha)) = tint_of(row.line) else {
            continue;
        };
        let y = text.y + i as u16;
        if y >= text.bottom() {
            break;
        }
        let palette = theme::palette();
        let marks = [
            palette.selection,
            palette.find_match,
            palette.word_highlight,
        ];
        for x in text.left()..text.right() {
            let cell = &mut buf[(x, y)];
            // The selection and the matches show through.
            if marks.contains(&cell.bg) {
                continue;
            }
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => palette.bg,
            };
            cell.set_bg(theme::lerp(background, color, alpha));
        }
    }
}

/// After each conflict's markers, what they are, faint; after its
/// `<<<<<<<` line's, its actions as VS Code's CodeLens has them. Returns
/// where each action was drawn.
fn render_conflict_actions(
    buf: &mut Buffer,
    ed: &Editor,
    conflicts: &[crate::editor::Conflict],
    text: Rect,
) -> Vec<(Rect, usize, crate::editor::ConflictAction)> {
    use crate::editor::{ConflictAction, Resolution};
    let faint = Style::new().fg(theme::lerp(theme::palette().bg, theme::palette().fg, 0.6));
    let link = Style::new().fg(theme::palette().info);
    let mut hits = Vec::new();
    // Writes `text` after `line`'s end and `gap` cells; where it was.
    let mut put = |line: usize, offset: usize, label: &str, style: Style| -> Option<Rect> {
        let end = text::vcol_of(ed.buffer.line_chars(line), ed.buffer.line_len(line));
        let (row, x) = ed.cell_of(line, end + offset)?;
        let x = text.x + x as u16;
        let y = text.y + row as u16;
        if y >= text.bottom() || x >= text.right() {
            return None;
        }
        let width = (label.width() as u16).min(text.right() - x);
        let rect = Rect::new(x, y, width, 1);
        buf.set_stringn(x, y, label, width as usize, style);
        Some(rect)
    };
    let full = [
        "Accept Current Change",
        "Accept Incoming Change",
        "Accept Both Changes",
        "Compare Changes",
    ];
    let short = [
        "Accept Current",
        "Accept Incoming",
        "Accept Both",
        "Compare",
    ];
    let actions = [
        ConflictAction::Accept(Resolution::Current),
        ConflictAction::Accept(Resolution::Incoming),
        ConflictAction::Accept(Resolution::Both),
        ConflictAction::Compare,
    ];
    // The actions' width, ` | ` between them.
    let width = |labels: &[&str]| labels.iter().map(|l| l.width() + 3).sum::<usize>() - 3;
    let tag = "(Current Change)";
    for conflict in conflicts {
        put(conflict.end, 1, "(Incoming Change)", faint);
        // As much as fits after the marker: VS Code's labels, else short
        // ones, else without the tag.
        let end = text::vcol_of(
            ed.buffer.line_chars(conflict.start),
            ed.buffer.line_len(conflict.start),
        );
        let room = (text.width as usize).saturating_sub(end.saturating_sub(ed.scroll_vcol()) + 1);
        let (labels, tagged) = if tag.width() + 3 + width(&full) <= room {
            (full, true)
        } else if tag.width() + 3 + width(&short) <= room {
            (short, true)
        } else {
            (short, false)
        };
        let mut offset = 1;
        if tagged {
            put(conflict.start, offset, tag, faint);
            offset += tag.width() + 3;
        }
        for (i, (label, action)) in labels.into_iter().zip(actions).enumerate() {
            if i > 0 {
                put(conflict.start, offset, "|", faint);
                offset += 2;
            }
            if let Some(rect) = put(conflict.start, offset, label, link) {
                hits.push((rect, conflict.start, action));
            }
            offset += label.width() + 1;
        }
    }
    hits
}

/// `editor.lineNumbers`: how the gutter numbers the lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineNumbers {
    On,
    Off,
    Relative,
}

impl LineNumbers {
    /// As set; a name not known means on.
    fn current() -> Self {
        match crate::settings::current().line_numbers.as_str() {
            "off" => Self::Off,
            "relative" => Self::Relative,
            _ => Self::On,
        }
    }
}

/// Sticky lines at most, as VS Code's `editor.stickyScroll.maxLineCount`.
const STICKY_MAX: usize = 5;

/// Draws the sticky `lines` over the top rows of `body` (line numbers and
/// text), on a raised background, the last underlined where the text goes
/// on under it. Returns the row each is on, with the line.
fn render_sticky(
    buf: &mut Buffer,
    ed: &Editor,
    lines: &[usize],
    body: Rect,
    gutter_width: u16,
    icons: crate::icons::IconSet,
) -> Vec<(Rect, usize)> {
    let p = theme::palette();
    let text_width = body.width.saturating_sub(gutter_width) as usize;
    let mut drawn = Vec::new();
    let numbered = LineNumbers::current() != LineNumbers::Off;
    for (i, &line) in lines.iter().enumerate() {
        let number = if numbered {
            (line + 1).to_string()
        } else {
            String::new()
        };
        let row = Rect::new(body.x, body.y + i as u16, body.width, 1);
        if row.y >= body.bottom() {
            break;
        }
        ratatui::widgets::Widget::render(Clear, row, buf);
        buf.set_style(row, Style::new().bg(p.surface).fg(p.fg));
        let runs = ed.highlighter().line(line).unwrap_or_default();
        let styles = runs
            .iter()
            .flat_map(|run| std::iter::repeat_n(run.style, run.len))
            .chain(std::iter::repeat(Style::new()));
        let mut spans = vec![
            Span::styled(
                format!("{number:>w$}", w = gutter_width as usize - 3),
                Style::new().fg(p.border),
            ),
            Span::raw(" "),
            Span::styled(
                icons.chevron(true),
                Style::new().fg(theme::lerp(p.bg, p.border, 0.7)),
            ),
            Span::raw(" "),
        ];
        spans.extend(
            text::visible_runs(
                ed.buffer.line_chars(line).zip(styles),
                ed.scroll_vcol(),
                text_width,
            )
            .into_iter()
            .map(|(content, style)| Span::styled(content, style)),
        );
        ratatui::widgets::Widget::render(Line::from(spans), row, buf);
        if i + 1 == lines.len() {
            for x in row.left()..row.right() {
                buf[(x, row.y)].set_style(
                    Style::new()
                        .add_modifier(Modifier::UNDERLINED)
                        .underline_color(p.border),
                );
            }
        }
        drawn.push((row, line));
    }
    drawn
}

/// Tints the text from `start` to `end` with `color` at `alpha`. A line break
/// inside the range shows as one tinted cell after the line's text, as VS
/// Code shows a selected one.
fn tint_range(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    start: crate::editor::Position,
    end: crate::editor::Position,
    (color, alpha): (Color, f32),
) {
    for line in visible.start.max(start.line)..visible.end.min(end.line + 1) {
        let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
        let from = if line == start.line {
            vcol(start.col)
        } else {
            0
        };
        let to = if line == end.line {
            vcol(end.col)
        } else {
            vcol(ed.buffer.line_len(line)) + 1
        };
        for v in from..to {
            let Some((row, x)) = ed.cell_of(line, v) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => theme::palette().bg,
            };
            cell.set_bg(theme::lerp(background, color, alpha));
        }
    }
}

/// `editor.rulers`: a faint line down each ruler's column, in the blank
/// cells (VS Code's default `editorRuler.foreground`).
/// Inlay hints, faded, between the text: each row's cells from a hint's
/// char on pushed right by its width. A row whose text would then go past
/// the edge keeps none (nor does line `skip`). Where they were drawn, and
/// the cell of the row each was put before.
fn paint_inlay_hints(
    buf: &mut Buffer,
    ed: &Editor,
    text: Rect,
    hints: &[crate::lsp::InlayHint],
    skip: Option<usize>,
) -> Vec<(Rect, usize)> {
    let rows = ed.view_rows();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Vec::new();
    };
    let (first, last) = (first.line, last.line);
    let from = hints.partition_point(|h| h.line < first);
    let lines = ed.buffer.len_lines();
    // Each row's hints: the cell they go at, their label.
    let mut by_row: std::collections::BTreeMap<usize, Vec<(usize, &str)>> = Default::default();
    for hint in hints[from..].iter().take_while(|h| h.line <= last) {
        if Some(hint.line) == skip || hint.line >= lines {
            continue;
        }
        let col = hint.col.min(ed.buffer.line_len(hint.line));
        let vcol = text::vcol_of(ed.buffer.line_chars(hint.line), col);
        if let Some((row, x)) = ed.cell_of(hint.line, vcol) {
            by_row.entry(row).or_default().push((x, &hint.label));
        }
    }
    let style = Style::new()
        .fg(theme::lerp(theme::palette().bg, theme::palette().fg, 0.5))
        .bg(theme::lerp(
            theme::palette().bg,
            theme::palette().border,
            0.2,
        ));
    let width = text.width as usize;
    let mut drawn = Vec::new();
    for (row, mut list) in by_row {
        let r = &rows[row];
        // A line's last row ends with it (its `end_vcol` is open).
        let end_vcol = if r.last {
            text::vcol_of(ed.buffer.line_chars(r.line), ed.buffer.line_len(r.line))
        } else {
            r.end_vcol
        };
        let end = (r.x + end_vcol.saturating_sub(r.vcol)).saturating_sub(ed.scroll_vcol());
        let total: usize = list.iter().map(|(_, label)| label.width()).sum();
        // Room after the text for the cursor too.
        if end + 1 + total > width {
            continue;
        }
        list.sort_by_key(|&(x, _)| x);
        let y = text.y + row as u16;
        let cells: Vec<ratatui::buffer::Cell> = (0..text.width)
            .map(|x| buf[(text.x + x, y)].clone())
            .collect();
        let mut out = 0;
        let mut next = list.iter().peekable();
        let mut labels = Vec::new();
        for (x, cell) in cells.into_iter().enumerate() {
            while let Some(&&(at, label)) = next.peek()
                && at == x
            {
                labels.push((out, x, label));
                out += label.width();
                next.next();
            }
            if out >= width {
                break;
            }
            buf[(text.x + out as u16, y)] = cell;
            out += 1;
        }
        for (at, x, label) in labels {
            let rect = Rect::new(text.x + at as u16, y, label.width() as u16, 1);
            buf.set_stringn(rect.x, y, label, label.width(), style);
            drawn.push((rect, x));
        }
    }
    drawn
}

fn paint_rulers(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, text: Rect) {
    let rulers = crate::settings::current().rulers.clone();
    let scroll_vcol = ed.scroll_vcol();
    let rows = (visible.end - visible.start).min(text.height as usize) as u16;
    for column in rulers {
        if column < scroll_vcol || column >= scroll_vcol + text.width as usize {
            continue;
        }
        let x = text.x + (column - scroll_vcol) as u16;
        for y in text.y..text.y + text.height.max(rows) {
            let cell = &mut buf[(x, y)];
            if cell.symbol() == " " {
                cell.set_symbol("│").set_fg(theme::palette().ruler);
            }
        }
    }
}

/// Indent guides: a faint `│` at each level of a line's indentation, in its
/// blank cells, through blank lines too; the cursor's block a little
/// brighter, as VS Code draws them.
fn paint_indent_guides(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, text: Rect) {
    let active = ed.active_guide();
    for line in visible {
        let indent = ed.guide_indent(line);
        for column in (0..indent).step_by(text::tab_size()) {
            let Some((row, x)) = ed.cell_of(line, column) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            if cell.symbol() != " " {
                continue;
            }
            let is_active = active
                .as_ref()
                .is_some_and(|(at, lines)| *at == column && lines.contains(&line));
            let color = if is_active {
                theme::palette().indent_guide_active
            } else {
                theme::palette().indent_guide_text
            };
            cell.set_symbol("│").set_fg(color);
        }
    }
}

/// `editor.renderWhitespace`: spaces as `·` and tabs as `→`, faint, in
/// the blank cells: nowhere (the default), in the selection, all but single spaces between words
/// (`boundary`), at the ends of lines (`trailing`), everywhere, or nowhere.
fn paint_whitespace(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, text: Rect) {
    let settings = crate::settings::current();
    let mode = settings.render_whitespace.as_str();
    let selection = ed.selection();
    // `none`, the default, and names not known: nothing shown.
    match mode {
        "all" | "boundary" | "trailing" => {}
        "selection" if selection.is_some() => {}
        _ => return,
    }
    let color = theme::lerp(theme::palette().bg, theme::palette().border, 0.5);
    for line in visible {
        let chars: Vec<char> = ed
            .buffer
            .line_chars(line)
            .take(ed.buffer.line_len(line))
            .collect();
        let trailing = chars
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |i| i + 1);
        let mut vcol = 0;
        for (col, &c) in chars.iter().enumerate() {
            let at = vcol;
            vcol += text::char_width(c, vcol);
            let glyph = match c {
                ' ' => "·",
                '\t' => "→",
                _ => continue,
            };
            let shown = match mode {
                "all" => true,
                "trailing" => col >= trailing,
                "boundary" => {
                    let word = |i: Option<usize>| {
                        i.and_then(|i| chars.get(i))
                            .is_some_and(|c| !c.is_whitespace())
                    };
                    c != ' ' || !(word(col.checked_sub(1)) && word(Some(col + 1)))
                }
                // `selection`.
                _ => selection.is_some_and(|(start, end)| {
                    let p = crate::editor::Position { line, col };
                    start <= p && p < end
                }),
            };
            if !shown {
                continue;
            }
            let Some((row, x)) = ed.cell_of(line, at) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            if cell.symbol() == " " {
                cell.set_symbol(glyph).set_fg(color);
            }
        }
    }
}

/// The style a char was highlighted in, if its line is highlighted.
fn style_at(ed: &Editor, p: crate::editor::Position) -> Option<Style> {
    let mut at = 0;
    for run in ed.highlighter().line(p.line)? {
        if p.col < at + run.len {
            return Some(run.style);
        }
        at += run.len;
    }
    None
}

/// Brackets: the pair at the cursor tinted, as VS Code outlines it, and the
/// guide of the pair around the cursor drawn down the blank cells between
/// them in the pair's color (`editor.guides.bracketPairs: active`).
fn paint_brackets(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, text: Rect) {
    let vcol = |line: usize, col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
    let cell = |line: usize, vcol: usize| {
        let (row, x) = ed.cell_of(line, vcol).filter(|_| visible.contains(&line))?;
        Some((text.x + x as u16, text.y + row as u16))
    };

    if let Some((open, close)) = ed.enclosing_pair()
        && close.line > open.line + 1
    {
        let color = style_at(ed, open)
            .and_then(|style| style.fg)
            .unwrap_or(theme::palette().brackets[0]);
        let indent = ed
            .buffer
            .line_chars(open.line)
            .take_while(|c| c.is_whitespace())
            .count();
        let guide = vcol(close.line, close.col).min(vcol(open.line, indent));
        for line in open.line + 1..close.line {
            if let Some(at) = cell(line, guide)
                && buf[at].symbol() == " "
            {
                buf[at].set_symbol("│").set_fg(color);
            }
        }
    }

    if let Some((open, close)) = ed.bracket_pair() {
        for p in [open, close] {
            if let Some(at) = cell(p.line, vcol(p.line, p.col)) {
                let background = match buf[at].bg {
                    Color::Rgb(..) => buf[at].bg,
                    _ => theme::palette().bg,
                };
                buf[at].set_bg(theme::lerp(
                    background,
                    theme::palette().bracket_match,
                    theme::BRACKET_MATCH_ALPHA,
                ));
            }
        }
    }
}

fn position(ed: &Editor, idx: usize) -> crate::editor::Position {
    let (line, col) = ed.buffer.line_col(idx);
    crate::editor::Position { line, col }
}

/// Tints the visible find matches; the current one in its own color.
fn paint_matches(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    matches: &[std::ops::Range<usize>],
    current: Option<usize>,
) {
    if visible.is_empty() {
        return;
    }
    let first = ed.buffer.char_idx(visible.start, 0);
    let last_line = visible.end - 1;
    let last = ed.buffer.char_idx(last_line, ed.buffer.line_len(last_line));
    let from = matches.partition_point(|m| m.end <= first);
    for (i, m) in matches.iter().enumerate().skip(from) {
        if m.start > last {
            break;
        }
        let tint = if current == Some(i) {
            (theme::palette().find_match, 1.0)
        } else {
            (theme::palette().find_highlight, theme::FIND_HIGHLIGHT_ALPHA)
        };
        let (start, end) = (position(ed, m.start), position(ed, m.end));
        tint_range(buf, ed, visible.clone(), text, start, end, tint);
    }
}

/// Tints the visible occurrences of the word under the cursor.
fn paint_occurrences(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    occurrences: &[std::ops::Range<usize>],
) {
    if visible.is_empty() {
        return;
    }
    let first = ed.buffer.char_idx(visible.start, 0);
    let from = occurrences.partition_point(|m| m.end <= first);
    let tint = (theme::palette().word_highlight, theme::WORD_HIGHLIGHT_ALPHA);
    for m in &occurrences[from..] {
        let (start, end) = (position(ed, m.start), position(ed, m.end));
        if start.line >= visible.end {
            break;
        }
        tint_range(buf, ed, visible.clone(), text, start, end, tint);
    }
}

/// Matches on `lines`, for the minimap: each on the line it starts on, to
/// its end or the line's.
fn minimap_marks(
    ed: &Editor,
    matches: &[std::ops::Range<usize>],
    lines: std::ops::Range<usize>,
    color: Color,
) -> Vec<minimap::Mark> {
    let lines = lines.start..lines.end.min(ed.buffer.len_lines());
    if lines.is_empty() {
        return Vec::new();
    }
    let first = ed.buffer.char_idx(lines.start, 0);
    let from = matches.partition_point(|m| m.end <= first);
    let mut marks = Vec::new();
    for m in &matches[from..] {
        let start = position(ed, m.start);
        if start.line >= lines.end {
            break;
        }
        let end = position(ed, m.end);
        let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(start.line), col);
        let to = if end.line == start.line {
            end.col
        } else {
            ed.buffer.line_len(start.line)
        };
        marks.push(minimap::Mark {
            line: start.line,
            from: vcol(start.col),
            to: vcol(to).max(vcol(start.col) + 1),
            color,
        });
    }
    marks
}

/// The theme fades the editor background from black to plum over its
/// bottom third.
fn paint_background_glow(buf: &mut Buffer, area: Rect) {
    // A flat theme, or the terminal's background: the background as it is.
    if !theme::palette().glow || crate::settings::current().terminal_background {
        return;
    }
    let height = area.height.max(1) as f32;
    for dy in 0..area.height {
        let pos = (dy as f32 + 0.5) / height;
        if pos < theme::GLOW_START {
            continue;
        }
        let t = (pos - theme::GLOW_START) / (1.0 - theme::GLOW_START);
        let color = theme::gradient(&[theme::palette().bg, theme::palette().surface], t);
        buf.set_style(
            Rect::new(area.x, area.y + dy, area.width, 1),
            Style::new().bg(color),
        );
    }
}

/// The theme outlines the current line and selected list rows with a
/// purple→magenta→purple gradient border; a terminal row can only carry an
/// underline.
fn underline_row(buf: &mut Buffer, row: Rect) {
    let n = row.width.max(2) - 1;
    for dx in 0..row.width {
        let color = theme::gradient(&theme::palette().border_gradient(), dx as f32 / n as f32);
        buf[(row.x + dx, row.y)].set_style(
            Style::new()
                .add_modifier(Modifier::UNDERLINED)
                .underline_color(color),
        );
    }
}

/// The full-width line above the status bar, joined to the vertical borders
/// of the activity bar and sidebar.
fn render_status_border(frame: &mut Frame, areas: &Areas) {
    let row = areas.status_border;
    let style = Style::new().fg(theme::palette().border);
    frame.render_widget(Line::styled("─".repeat(row.width as usize), style), row);
    let joints = [Some(areas.activity_bar), areas.sidebar]
        .into_iter()
        .flatten()
        .filter(|part| part.width > 0)
        .map(|part| part.right() - 1);
    for x in joints {
        frame.render_widget(Span::styled("┴", style), Rect::new(x, row.y, 1, 1));
    }
}

/// The strokes of a line-drawing `symbol`, out from its middle: up, down,
/// left and right. `None` for anything else.
fn strokes(symbol: &str) -> Option<[bool; 4]> {
    Some(match symbol {
        "─" => [false, false, true, true],
        "│" => [true, true, false, false],
        "┌" | "╭" => [false, true, false, true],
        "┐" | "╮" => [false, true, true, false],
        "└" | "╰" => [true, false, false, true],
        "┘" | "╯" => [true, false, true, false],
        "├" => [true, true, false, true],
        "┤" => [true, true, true, false],
        "┬" => [false, true, true, true],
        "┴" => [true, false, true, true],
        "┼" => [true, true, true, true],
        _ => return None,
    })
}

/// The line-drawing symbol with these strokes (up, down, left, right).
fn stroke_symbol(strokes: [bool; 4]) -> &'static str {
    match strokes {
        [true, true, false, false] => "│",
        [false, true, false, true] => "┌",
        [false, true, true, false] => "┐",
        [true, false, false, true] => "└",
        [true, false, true, false] => "┘",
        [true, true, false, true] => "├",
        [true, true, true, false] => "┤",
        [false, true, true, true] => "┬",
        [true, false, true, true] => "┴",
        [true, true, true, true] => "┼",
        _ => "─",
    }
}

/// `vcrust.outerFrame`: a line around `area`, as fm84 draws one. A line of
/// the workbench's own (its borders, in the border color) that runs out to
/// the edge joins it, as the status bar's border does with `├` and `┤`;
/// text that happens to draw lines does not.
fn render_outer_frame(buf: &mut Buffer, area: Rect) {
    if area.width < 2 || area.height < 2 {
        return;
    }
    let border = theme::palette().border;
    let (left, right) = (area.left(), area.right() - 1);
    let (top, bottom) = (area.top(), area.bottom() - 1);
    // Whether the workbench's line at `at` has a stroke toward the frame.
    let reaches = |buf: &Buffer, at: (u16, u16), stroke: usize| {
        let cell = &buf[at];
        cell.fg == border && strokes(cell.symbol()).is_some_and(|s| s[stroke])
    };
    let ring = (left..=right)
        .flat_map(|x| [(x, top), (x, bottom)])
        .chain((top + 1..bottom).flat_map(|y| [(left, y), (right, y)]));
    let mut symbols = Vec::new();
    for (x, y) in ring {
        // [up, down, left, right]: along the edge, then in to a line.
        let mut s = [false; 4];
        if x == left || x == right {
            s[0] = y > top;
            s[1] = y < bottom;
        }
        if y == top || y == bottom {
            s[2] = x > left;
            s[3] = x < right;
        }
        let inside = (left < x && x < right) || (top < y && y < bottom);
        if inside {
            if y == top && top + 1 < bottom {
                s[1] |= reaches(buf, (x, top + 1), 0);
            }
            if y == bottom && bottom > top + 1 {
                s[0] |= reaches(buf, (x, bottom - 1), 1);
            }
            if x == left && left + 1 < right {
                s[3] |= reaches(buf, (left + 1, y), 2);
            }
            if x == right && right > left + 1 {
                s[2] |= reaches(buf, (right - 1, y), 3);
            }
        }
        symbols.push(((x, y), stroke_symbol(s)));
    }
    for (at, symbol) in symbols {
        buf[at].set_symbol(symbol).set_fg(border);
    }
}

/// VS Code's status bar: the left side carries VCRust's PLAY/REC badge and
/// messages; the right side the active document's position, indentation,
/// encoding, line endings and language. Clicking the line endings converts
/// the document.
fn render_status(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.status_items.clear();
    let active = app.workspace.active();

    let badge = if active.is_some_and(|ed| ed.buffer.is_dirty()) {
        " ● REC "
    } else {
        " ▶ PLAY "
    };
    let badge_width = (badge.width() as u16).min(area.width);
    app.view
        .status_items
        .push((Rect::new(area.x, area.y, badge_width, 1), StatusItem::Badge));
    let mut left = gradient_spans(badge, &theme::palette().badge_gradient(), true);
    left.push(Span::raw(" "));
    // The branch, which opens the branch picker as VS Code's does, and
    // its sync item: the commits to pull and to push, as `2↓ 1↑`.
    if let Some(branch) = &app.git.snapshot.branch {
        let x = area.x + span_width(&left);
        let label = format!("{} {branch}", app.icons.branch());
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Branch));
        left.push(Span::styled(
            label,
            Style::new().fg(theme::palette().accent),
        ));
        left.push(Span::raw(" "));
        if let Some(upstream) = &app.git.snapshot.upstream {
            let mut label = app.icons.sync().to_string();
            if upstream.ahead + upstream.behind > 0 {
                label.push_str(&format!(" {}↓ {}↑", upstream.behind, upstream.ahead));
            }
            let x = area.x + span_width(&left);
            let width = (label.width() as u16).min(area.right().saturating_sub(x));
            app.view
                .status_items
                .push((Rect::new(x, area.y, width, 1), StatusItem::Sync));
            left.push(Span::styled(label, Style::new().fg(theme::palette().info)));
            left.push(Span::raw(" "));
        } else if app.git.snapshot.publishable {
            // VS Code's cloud with an arrow: the branch is only here.
            let label = match app.icons {
                crate::icons::IconSet::Nerd => "\u{eb40} Publish",
                crate::icons::IconSet::Plain => "\u{2601} Publish",
            };
            let x = area.x + span_width(&left);
            let width = (label.width() as u16).min(area.right().saturating_sub(x));
            app.view
                .status_items
                .push((Rect::new(x, area.y, width, 1), StatusItem::Publish));
            left.push(Span::styled(label, Style::new().fg(theme::palette().info)));
            left.push(Span::raw(" "));
        }
        left.push(Span::raw(" "));
    }
    // The problems, as VS Code counts them: errors and warnings.
    if app.lsp.active() {
        let (errors, warnings) = app.lsp.counts();
        let (error, warning) = match app.icons {
            crate::icons::IconSet::Nerd => ("\u{ea87}", "\u{ea6c}"),
            crate::icons::IconSet::Plain => ("⊗", "⚠"),
        };
        let x = area.x + span_width(&left);
        let spans = [
            Span::styled(
                format!("{error} {errors}"),
                Style::new().fg(theme::palette().diagnostic_error),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{warning} {warnings}"),
                Style::new().fg(theme::palette().diagnostic_warning),
            ),
        ];
        let width = span_width(&spans).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Problems));
        left.extend(spans);
        left.push(Span::raw("  "));
    }
    // The active file's merge conflicts: a click goes to the next one.
    let conflicts = active.map_or(0, |ed| ed.conflicts().len());
    if conflicts > 0 {
        let noun = if conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        let label = format!("⇄ {conflicts} {noun}");
        let x = area.x + span_width(&left);
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Conflicts));
        left.push(Span::styled(
            label,
            Style::new().fg(theme::palette().git_conflict),
        ));
        left.push(Span::raw("  "));
    }
    // The idle hint: a click on a part runs it (quitting is left to the
    // key, a stray click being too easy).
    let mut hints = Vec::new();
    match &app.message {
        Some(msg) => left.push(Span::styled(
            msg.clone(),
            Style::new().fg(theme::palette().emphasis),
        )),
        None => {
            let faint = Style::new().fg(theme::palette().border);
            let parts = [
                ("Ctrl+S save", Some(crate::commands::Command::Save)),
                (
                    "Ctrl+B sidebar",
                    Some(crate::commands::Command::ToggleSidebar),
                ),
                ("Ctrl+Q quit", None),
            ];
            for (i, (text, command)) in parts.into_iter().enumerate() {
                if i > 0 {
                    left.push(Span::styled(" · ", faint));
                }
                let x = area.x + span_width(&left);
                if let Some(command) = command {
                    hints.push((Rect::new(x, area.y, text.width() as u16, 1), command));
                }
                left.push(Span::styled(text, faint));
            }
        }
    }

    let mut items: Vec<(String, Option<StatusItem>)> = Vec::new();
    if let Some(progress) = app.lsp.progress() {
        let progress: String = progress.chars().take(48).collect();
        items.push((progress, Some(StatusItem::Progress)));
    }
    if let Some(ed) = active {
        if ed.buffer.is_large() {
            items.push(("Large File: Read-only".into(), None));
        }
        let cursor = ed.cursor();
        let mut position = format!("Ln {}, Col {}", cursor.line + 1, ed.cursor_vcol() + 1);
        let selected = ed.selected_chars();
        if selected > 0 {
            position.push_str(&format!(" ({selected} selected)"));
        }
        items.push((position, Some(StatusItem::Position)));
        // As VS Code's indentation item: spaces or a tab, and the size.
        let indentation = if ed.indents_with_spaces() {
            "Spaces"
        } else {
            "Tab Size"
        };
        items.push((
            format!("{indentation}: {}", text::tab_size()),
            Some(StatusItem::Indentation),
        ));
        items.push((
            ed.buffer.encoding().label().into(),
            Some(StatusItem::Encoding),
        ));
        items.push((
            ed.buffer.line_ending().label().into(),
            Some(StatusItem::LineEnding),
        ));
        items.push((ed.language().into(), Some(StatusItem::Language)));
    }

    // Items are two spaces apart, with one space at the right edge.
    let width: u16 = items.iter().map(|(text, _)| text.width() as u16 + 2).sum();
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(area);

    // Rendered into separate areas so a long message is clipped instead of
    // running into the items.
    frame.render_widget(Line::from(left), left_area);
    for (rect, command) in hints {
        let rect = rect.intersection(left_area);
        if !rect.is_empty() {
            app.view.status_items.push((rect, StatusItem::Run(command)));
        }
    }
    let mut x = right_area.x + 1;
    for (text, item) in items {
        let item_area = Rect::new(x, area.y, text.width() as u16, 1).intersection(right_area);
        if let Some(item) = item {
            app.view.status_items.push((item_area, item));
        }
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::palette().accent)),
            item_area,
        );
        x = item_area.right() + 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logo_keeps_vcr_in_the_first_color() {
        let colors: Vec<Color> = logo_spans("▶ VCRUST")
            .iter()
            .map(|span| span.style.fg.unwrap())
            .collect();
        assert!(
            colors[..5].iter().all(|&c| c == theme::palette().info),
            "▶, space, V, C, R"
        );
        // Even steps from cyan: U a third of the way, S two thirds, T pink.
        assert_eq!(
            colors[5],
            theme::gradient(&theme::palette().logo_gradient(), 1.0 / 3.0)
        );
        assert_eq!(
            colors[6],
            theme::gradient(&theme::palette().logo_gradient(), 2.0 / 3.0)
        );
        assert_eq!(colors[7], theme::palette().highlight);
        // A trailing space does not stretch the gradient.
        let padded: Vec<Color> = logo_spans(" ▶ VCRUST ")
            .iter()
            .map(|span| span.style.fg.unwrap())
            .collect();
        assert_eq!(padded[8], theme::palette().highlight, "T");
    }
}
