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

use crate::{
    app::GroupHit,
    app::{App, DiffButton, DiffHit, Focus, PanelButton, PeekButton, StatusItem, TabHit},
    diff::{DiffKind, Row as DiffRow},
    editor::Editor,
    field::Field,
    find::{Button, Input},
    git::{ChangeKind, LineMarker},
    icons::Activity,
    language,
    layout::Areas,
    minimap, prompt, quick,
    scm::ScmRow,
    search::Row,
    text, theme,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::BG).fg(theme::FG)),
        frame.area(),
    );

    let areas = Areas::compute(frame.area(), &app.layout);
    app.view.search_hits.clear();
    app.view.explorer_hits.clear();
    app.view.diff_hits.clear();
    app.view.diff_buttons.clear();
    app.view.peek_buttons.clear();
    app.view.peek = Rect::default();
    if areas.sidebar.is_none() && app.focus == Focus::Sidebar {
        app.focus = Focus::Editor;
    }
    app.view.areas = areas;

    render_title(frame, app, areas.title);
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
    match panel {
        Some(panel) => render_panel(frame, app, panel),
        None => {
            app.view.panel = Rect::default();
            app.view.panel_screen = Rect::default();
        }
    }
    render_status_border(frame, &areas);
    render_status(frame, app, areas.status);
    if let Some(prompt) = &app.prompt {
        render_prompt(frame, prompt, areas.editor);
    }
    app.view.quick_list = Rect::default();
    if app.quick.is_some() {
        render_quick(frame, app, areas.editor);
    }
    render_hover(frame, app);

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
            .fg(theme::FG)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else {
        Style::new().fg(theme::FG).add_modifier(Modifier::BOLD)
    };
    let mut x = header.x + 1;
    let mut put = |frame: &mut Frame, text: &str, style: Style| {
        let width = (text.width() as u16).min(header.right().saturating_sub(x));
        let rect = Rect::new(x, header.y, width, 1);
        frame.render_widget(Span::styled(text.to_string(), style), rect);
        x += width;
        rect
    };
    put(frame, " TERMINAL ", title_style);
    for (i, label) in app.panel.labels().iter().enumerate() {
        let style = if i == app.panel.active {
            Style::new()
                .fg(theme::YELLOW)
                .bg(theme::BG_GLOW)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::PURPLE)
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
            Span::styled(format!(" {icon} "), Style::new().fg(theme::CYAN)),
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
                let mut fg = terminal_color(cell.fgcolor(), theme::FG);
                let mut bg = terminal_color(cell.bgcolor(), theme::BG);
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
    let block = purple_border(Borders::ALL).style(Style::new().bg(theme::BG).fg(theme::FG));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines: Vec<Line> = hover
        .lines
        .iter()
        .enumerate()
        .map(|(i, text)| {
            // The first line says what it is; the rest are details.
            let style = if i == 0 {
                Style::new().fg(theme::FG).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::FG)
            };
            Line::styled(format!(" {text}"), style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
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
            let color = theme::gradient(theme::LOGO_GRADIENT, step as f32 / steps as f32);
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
        parts.push(if ed.buffer.is_deleted() {
            format!("{} (deleted)", ed.buffer.name())
        } else {
            ed.buffer.name()
        });
    }
    parts.push(app.workspace.root_name());
    parts.push("VCRust".into());

    let caption = Line::styled(parts.join(" - "), Style::new().fg(theme::PURPLE)).centered();
    let logo = Line::from(logo_spans(" ▶ VCRUST "));
    frame.render_widget(caption, area);
    frame.render_widget(logo, area);
}

/// Rows between activity bar icons.
const ACTIVITY_SPACING: u16 = 2;

/// Which activity bar icon is at `at`, if any.
pub fn activity_at(area: Rect, at: Position) -> Option<Activity> {
    let offset = at.y.checked_sub(area.y)?;
    Activity::ALL
        .get((offset / ACTIVITY_SPACING) as usize)
        .copied()
}

/// The shown view's icon is yellow with a magenta marker; the others are
/// magenta (`activityBar.inactiveForeground`). Source Control carries the
/// number of changed files below its icon, on the neon CSS's sunset
/// gradient.
fn render_activity_bar(frame: &mut Frame, app: &App, area: Rect) {
    frame.render_widget(purple_border(Borders::RIGHT), area);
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
                Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD),
            )
        } else {
            (" ", Style::new().fg(theme::MAGENTA))
        };
        let line = Line::from(vec![
            Span::styled(marker, Style::new().fg(theme::MAGENTA)),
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
                Line::from(gradient_spans(&badge, theme::BADGE_GRADIENT, true)),
                Rect::new(area.x + inner - width, y + 1, width, 1),
            );
        }
    }
}

fn sidebar_title_style(focused: bool) -> Style {
    if focused {
        Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::MAGENTA)
    }
}

/// A list row's label: yellow when selected, otherwise `color`.
fn label_style(selected: bool, focused: bool, color: Color) -> Style {
    match (selected, focused) {
        (true, true) => Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD),
        (true, false) => Style::new().fg(theme::YELLOW),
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
        _ => render_explorer(frame, app, inner),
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
            Span::styled(format!(" {label}"), Style::new().fg(theme::FG)),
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
            Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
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
            Span::styled("│ ".repeat(row.depth), Style::new().fg(theme::INDENT_GUIDE)),
        ];
        let icon = if entry.is_dir {
            spans.push(Span::styled(
                format!("{} ", icons.chevron(row.expanded)),
                Style::new().fg(theme::FG),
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
            None if entry.ignored => theme::IGNORED,
            None => theme::FG,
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
                Style::new().bg(theme::lerp(theme::BG, theme::PURPLE, 0.45)),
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
    let input_style = Style::new().bg(theme::lerp(theme::BG, theme::PURPLE, 0.15));
    frame.buffer_mut().set_style(
        Rect::new(input.x + 1, input.y, input.width.saturating_sub(1), 1),
        input_style,
    );
    let in_input = focused && search.in_input;
    if search.query.text.is_empty() {
        frame.render_widget(
            Span::styled("Search", Style::new().fg(theme::PURPLE)),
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
                .fg(theme::YELLOW)
                .bg(theme::lerp(theme::BG, theme::PURPLE, 0.45))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::FG)
        };
        frame.render_widget(Span::styled(format!(" {label}"), style), area);
        app.view.search_hits.push((area, b));
        x = area.right();
    }

    let (matches, files) = search.counts();
    let message = if let Some(error) = &search.error {
        Span::styled(
            format!(" {}", error.lines().last().unwrap_or("Invalid regex")),
            Style::new().fg(theme::ERROR),
        )
    } else if search.query.text.is_empty() {
        Span::raw("")
    } else if matches == 0 && search.running {
        Span::styled(" Searching...", Style::new().fg(theme::PURPLE))
    } else if matches == 0 {
        Span::styled(" No results found.", Style::new().fg(theme::PURPLE))
    } else {
        let results = if matches == 1 { "result" } else { "results" };
        let in_files = if files == 1 { "file" } else { "files" };
        let more = if search.limited { "+" } else { "" };
        Span::styled(
            format!(" {matches}{more} {results} in {files} {in_files}"),
            Style::new().fg(theme::PURPLE),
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
                        Style::new().fg(theme::FG),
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
                    label_style(is_selected, focused, theme::FG),
                ));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(theme::PURPLE),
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
                    Line::from(gradient_spans(&count, theme::BADGE_GRADIENT, true)),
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
    let fg = if selected { theme::YELLOW } else { theme::FG };
    let base = Style::new().fg(fg);
    let hit = Style::new()
        .fg(theme::FG)
        .bg(theme::lerp(
            theme::BG,
            theme::FIND_HIGHLIGHT,
            theme::FIND_HIGHLIGHT_ALPHA,
        ))
        .add_modifier(Modifier::BOLD);
    let mut spans = Vec::new();
    let mut used = 0;
    if ellipsis {
        spans.push(Span::styled("…", Style::new().fg(theme::PURPLE)));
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

/// The Source Control view: "Staged Changes" and "Changes", each file with
/// its icon, its folder (dimmed) and its status letter.
fn render_source_control(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    app.view.sidebar_list = list;
    let focused = app.focus == Focus::Sidebar;
    frame.render_widget(
        Line::styled(" SOURCE CONTROL", sidebar_title_style(focused)),
        title,
    );

    let Some(workdir) = app.git.workdir() else {
        frame.render_widget(
            Paragraph::new(" The folder currently open doesn't have a git repository.")
                .style(Style::new().fg(theme::PURPLE))
                .wrap(ratatui::widgets::Wrap { trim: false }),
            list,
        );
        return;
    };

    let icons = app.icons;
    let scm = &mut app.scm;
    scm.prepare_view(list.height as usize);
    let selected = scm.selected_index();
    let rows = scm.rows().iter().enumerate().skip(scm.scroll());
    for (y, (i, row)) in (list.y..list.bottom()).zip(rows) {
        let line_area = Rect::new(list.x, y, list.width, 1);
        match row {
            ScmRow::Header { title, count } => {
                let spans = vec![
                    Span::raw(" "),
                    Span::styled(
                        format!("{} ", icons.chevron(true)),
                        Style::new().fg(theme::FG),
                    ),
                    Span::styled(
                        *title,
                        Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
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
                    Line::from(gradient_spans(&count, theme::BADGE_GRADIENT, true)),
                    badge,
                );
            }
            ScmRow::File { change, .. } => {
                let name = change
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = change
                    .path
                    .parent()
                    .and_then(|p| p.strip_prefix(workdir).ok())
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
                        Style::new().fg(theme::PURPLE),
                    ));
                }
                let letter =
                    Span::styled(change.kind.letter(), Style::new().fg(change.kind.color()));
                render_list_row(frame, line_area, spans, Some(letter));
                if is_selected && focused {
                    underline_row(frame.buffer_mut(), line_area);
                }
            }
        }
    }
}

fn render_editor_part(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.tabs.clear();
    app.view.breadcrumbs.clear();
    app.view.groups.clear();
    app.view.split_buttons.clear();
    app.view.editor_body = Rect::default();
    app.view.editor_text = Rect::default();
    app.view.highlight_pending = false;
    app.view.minimap = Rect::default();
    app.view.find_hits.clear();
    if app.workspace.active().is_none() {
        return render_welcome(frame, area);
    }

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
                    buf[(x, y)].set_symbol(symbol).set_fg(theme::PURPLE);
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
    render_breadcrumbs(frame, app, breadcrumbs, group);

    if app.workspace.group_diff(group).is_some() {
        let focused = group == app.workspace.focused_group() && app.focus == Focus::Editor;
        render_diff(frame, app, group, body, focused);
        app.view.groups.push(GroupHit {
            area,
            ..GroupHit::default()
        });
        return;
    }

    if group != app.workspace.focused_group() {
        let drawn = app
            .workspace
            .with_group(group, |ed| render_editor(frame, ed, body, false, None));
        if let Some(drawn) = drawn {
            app.view.highlight_pending |= drawn.highlight_pending;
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
        let drawn = render_editor(frame, ed, body, focused, found);
        app.view.highlight_pending |= drawn.highlight_pending;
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

/// A diff tab: the old text left and the new right, a changed line facing
/// what it became and filler where one side has no line; or inline, the
/// removed lines over the added ones. The working tree's side is the
/// editor's own, cursor and selection included.
fn render_diff(frame: &mut Frame, app: &mut App, group: usize, area: Rect, focused: bool) {
    paint_background_glow(frame.buffer_mut(), area);
    let Some(kind) = app.workspace.group_diff(group) else {
        return;
    };
    let Some(path) = app
        .workspace
        .group_editor(group)
        .and_then(|ed| ed.buffer.path())
        .map(Path::to_path_buf)
    else {
        return;
    };
    // VS Code's `diffEditor.useInlineViewWhenSpaceIsLimited`.
    let inline = app.diff_inline || area.width < 70;
    let snapshot = &app.git.snapshot;
    let (head, index) = (
        text_in(&snapshot.heads, &path),
        text_in(&snapshot.bases, &path),
    );
    let doc = app.diffs.entry((path.clone(), kind)).or_default();
    let mut hit = DiffHit {
        group,
        area,
        ..DiffHit::default()
    };
    let mut pending = false;
    app.workspace.with_group(group, |ed| {
        match kind {
            DiffKind::WorkingTree => {
                let ed = &*ed;
                doc.update(ed.git_base().unwrap_or(""), None, ed, &path, inline);
            }
            DiffKind::Staged => doc.update(head, Some(index), ed, &path, inline),
        }
        let [body, scrollbar] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(1)]).areas(area);
        let height = body.height as usize;
        doc.height = height;

        // The view follows the editor's cursor when it moves.
        let editable = kind == DiffKind::WorkingTree;
        let cursor = ed.cursor();
        if editable && doc.last_cursor != Some((cursor.line, cursor.col)) {
            doc.last_cursor = Some((cursor.line, cursor.col));
            if let Some(row) = doc.row_of(cursor.line) {
                let bottom = doc.scroll + height;
                // A step off an edge scrolls a row; a jump (a change, a
                // search) puts the row a third of the way down.
                if row + 1 == doc.scroll {
                    doc.scroll = row;
                } else if row == bottom {
                    doc.scroll += 1;
                } else if row < doc.scroll || row > bottom {
                    doc.scroll = row.saturating_sub(height / 3);
                }
            }
        }
        let shown: Vec<DiffRow> = doc
            .rows
            .iter()
            .skip(doc.scroll)
            .take(height)
            .copied()
            .collect();

        let old_lines = doc.old.as_ref().map_or(1, |s| s.buffer.len_lines());
        let new_lines = match &doc.new {
            Some(side) => side.buffer.len_lines(),
            None => ed.buffer.len_lines(),
        };
        let digits = |n: usize| n.to_string().len() as u16;
        let (old_digits, new_digits) = (digits(old_lines), digits(new_lines));

        // Where each side's numbers and text go.
        let (old_gutter, old_text, new_gutter, new_text) = if inline {
            let gutter = old_digits + new_digits + 4;
            let [gutter, text] =
                Layout::horizontal([Constraint::Length(gutter), Constraint::Fill(1)]).areas(body);
            (gutter, text, gutter, text)
        } else {
            let [left, separator, right] = Layout::horizontal([
                Constraint::Fill(1),
                Constraint::Length(1),
                Constraint::Fill(1),
            ])
            .areas(body);
            for y in separator.y..separator.bottom() {
                frame.buffer_mut()[(separator.x, y)]
                    .set_symbol("│")
                    .set_fg(theme::PURPLE);
            }
            let [old_gutter, old_text] =
                Layout::horizontal([Constraint::Length(old_digits + 2), Constraint::Fill(1)])
                    .areas(left);
            let [new_gutter, new_text] =
                Layout::horizontal([Constraint::Length(new_digits + 2), Constraint::Fill(1)])
                    .areas(right);
            (old_gutter, old_text, new_gutter, new_text)
        };

        let scroll_vcol = if editable {
            ed.prepare_view(new_text.width as usize, height);
            ed.scroll_vcol()
        } else {
            doc.scroll_vcol
        };
        let deadline = Instant::now() + HIGHLIGHT_BUDGET;
        let old_end = shown
            .iter()
            .filter_map(|r| r.old)
            .max()
            .map_or(0, |l| l + 1);
        let new_end = shown
            .iter()
            .filter_map(|r| r.new)
            .max()
            .map_or(0, |l| l + 1);
        if let Some(side) = &mut doc.old {
            pending |= !side.highlight(old_end, deadline);
        }
        match &mut doc.new {
            Some(side) => pending |= !side.highlight(new_end, deadline),
            None => pending |= !ed.highlight(new_end, deadline),
        }

        let selection = ed.selection().filter(|_| editable);
        let buf = frame.buffer_mut();
        for (i, row) in shown.iter().enumerate() {
            let y = body.y + i as u16;
            let line_rect = |r: Rect| Rect::new(r.x, y, r.width, 1);
            let number_style = |line: usize, new: bool| {
                if new && editable && line == cursor.line {
                    Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD)
                } else {
                    Style::new().fg(theme::PURPLE)
                }
            };
            if inline {
                // Both numbers, then `-` or `+`, then the line.
                let (text_side, line, bg, sign) = match (row.old, row.new) {
                    (Some(old), None) => (false, old, Some(theme::DIFF_REMOVED), "-"),
                    (_, Some(new)) if row.changed => (true, new, Some(theme::DIFF_INSERTED), "+"),
                    (_, Some(new)) => (true, new, None, " "),
                    (None, None) => continue,
                };
                let old_number = row.old.map(|l| (l + 1).to_string()).unwrap_or_default();
                let new_number = row.new.map(|l| (l + 1).to_string()).unwrap_or_default();
                let gutter = line_rect(old_gutter);
                buf.set_string(
                    gutter.x,
                    y,
                    format!(
                        "{old_number:>o$} {new_number:>n$} {sign} ",
                        o = old_digits as usize,
                        n = new_digits as usize
                    ),
                    number_style(line, text_side),
                );
                let rect = line_rect(old_text);
                if text_side {
                    draw_diff_line(buf, ed, doc.new.as_ref(), line, rect, scroll_vcol);
                } else if let Some(side) = &doc.old {
                    draw_side_line(buf, side, line, rect, scroll_vcol);
                }
                if let Some(bg) = bg {
                    tint_row(
                        buf,
                        Rect::new(gutter.x, y, gutter.width + rect.width, 1),
                        bg,
                    );
                }
                if text_side {
                    hit_line(&mut hit, i, row.new);
                }
            } else {
                for (new, gutter, text, line) in [
                    (false, old_gutter, old_text, row.old),
                    (true, new_gutter, new_text, row.new),
                ] {
                    let whole = Rect::new(gutter.x, y, gutter.width + text.width, 1);
                    let Some(line) = line else {
                        // Filler, hatched as VS Code's diagonal fill.
                        buf.set_string(
                            whole.x,
                            y,
                            "╱".repeat(whole.width as usize),
                            Style::new().fg(theme::DIFF_FILLER),
                        );
                        continue;
                    };
                    buf.set_string(
                        gutter.x,
                        y,
                        format!("{:>w$} ", line + 1, w = gutter.width as usize - 1),
                        number_style(line, new),
                    );
                    let rect = line_rect(text);
                    if new {
                        draw_diff_line(buf, ed, doc.new.as_ref(), line, rect, scroll_vcol);
                    } else if let Some(side) = &doc.old {
                        draw_side_line(buf, side, line, rect, scroll_vcol);
                    }
                    if row.changed {
                        let bg = if new {
                            theme::DIFF_INSERTED
                        } else {
                            theme::DIFF_REMOVED
                        };
                        tint_row(buf, whole, bg);
                    }
                }
                hit_line(&mut hit, i, row.new);
            }

            // The selection, on the working tree's lines.
            if let (Some((start, end)), Some(line)) = (selection, row.new)
                && (start.line..=end.line).contains(&line)
                && (row.old.is_none() || !inline || row.new.is_some())
            {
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
                for v in from.max(scroll_vcol)..to.min(scroll_vcol + new_text.width as usize) {
                    let cell = &mut buf[(new_text.x + (v - scroll_vcol) as u16, y)];
                    let background = match cell.bg {
                        Color::Rgb(..) => cell.bg,
                        _ => theme::BG,
                    };
                    cell.set_bg(theme::lerp(
                        background,
                        theme::SELECTION,
                        theme::SELECTION_ALPHA,
                    ));
                }
            }
        }

        if doc.rows.len() > height {
            let mut state = ScrollbarState::new(doc.rows.len().saturating_sub(height))
                .position(doc.scroll)
                .viewport_content_length(height);
            let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .track_symbol(None)
                .thumb_symbol("▐")
                .thumb_style(Style::new().fg(theme::SCROLL_THUMB));
            frame.render_stateful_widget(bar, scrollbar, &mut state);
        }

        // The cursor, on its row of the new side.
        if editable && let Some(i) = shown.iter().position(|r| r.new == Some(cursor.line)) {
            let y = body.y + i as u16;
            underline_row(
                frame.buffer_mut(),
                Rect::new(new_text.x, y, new_text.width, 1),
            );
            let vcol = ed.cursor_vcol();
            if focused && (scroll_vcol..scroll_vcol + new_text.width as usize).contains(&vcol) {
                frame.set_cursor_position((new_text.x + (vcol - scroll_vcol) as u16, y));
            }
        }
        hit.text = new_text;
    });
    app.view.highlight_pending |= pending;
    app.view.diff_hits.push(hit);
}

/// A file's text in a snapshot's texts; empty when it has none.
fn text_in<'a>(
    texts: &'a std::collections::HashMap<PathBuf, Option<String>>,
    path: &Path,
) -> &'a str {
    texts.get(path).and_then(|t| t.as_deref()).unwrap_or("")
}

/// Notes the new line a diff row shows, for clicks.
fn hit_line(hit: &mut DiffHit, row: usize, line: Option<usize>) {
    if hit.lines.len() <= row {
        hit.lines.resize(row + 1, None);
    }
    hit.lines[row] = line;
}

/// A line of a diff's new side: the editor's, or the index's for a staged
/// diff.
fn draw_diff_line(
    buf: &mut Buffer,
    ed: &Editor,
    index: Option<&crate::diff::Side>,
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    match index {
        Some(side) => draw_side_line(buf, side, line, rect, scroll_vcol),
        None => draw_code(
            buf,
            &ed.buffer,
            ed.highlighter().line(line).unwrap_or_default(),
            line,
            rect,
            scroll_vcol,
        ),
    }
}

fn draw_side_line(
    buf: &mut Buffer,
    side: &crate::diff::Side,
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    let runs = side.highlighter.line(line).unwrap_or_default();
    draw_code(buf, &side.buffer, runs, line, rect, scroll_vcol);
}

/// A highlighted line of code into a one-row `rect`.
fn draw_code(
    buf: &mut Buffer,
    buffer: &crate::buffer::Buffer,
    runs: &[crate::syntax::Run],
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    let styles = runs
        .iter()
        .flat_map(|run| std::iter::repeat_n(run.style, run.len))
        .chain(std::iter::repeat(Style::new()));
    let spans: Vec<Span> = text::visible_runs(
        buffer.line_chars(line).zip(styles),
        scroll_vcol,
        rect.width as usize,
    )
    .into_iter()
    .map(|(content, style)| Span::styled(content, style))
    .collect();
    buf.set_line(rect.x, rect.y, &Line::from(spans), rect.width);
}

fn tint_row(buf: &mut Buffer, row: Rect, bg: Color) {
    for x in row.x..row.right() {
        buf[(x, row.y)].set_bg(bg);
    }
}

/// The peek at a change (a gutter marker clicked), as VS Code's: a box
/// under the change with its removed lines and the ones added, the change's
/// number, and buttons to the previous and next one. `None` when the
/// change is gone; nothing is drawn when its line is out of view.
fn render_peek(
    frame: &mut Frame,
    icons: crate::icons::IconSet,
    peek: &crate::app::Peek,
    ed: &Editor,
    body: Rect,
    text: Rect,
) -> Option<(Rect, Vec<(Rect, PeekButton)>)> {
    if ed.buffer.path() != Some(peek.path.as_path()) {
        return None;
    }
    let hunks = ed.change_hunks();
    let hunk = hunks.get(peek.hunk)?;
    let lines = ed.buffer.len_lines();
    let last = if hunk.new.is_empty() {
        hunk.new.start.min(lines - 1)
    } else {
        hunk.new.end - 1
    };
    let scroll = ed.scroll_line();
    if !(scroll..scroll + text.height as usize).contains(&last) || text.height < 5 {
        return Some((Rect::default(), Vec::new()));
    }

    let base = ed.git_base().unwrap_or("");
    let old: Vec<&str> = base.split('\n').collect();
    let mut rows: Vec<(String, Color)> = Vec::new();
    for line in hunk.old.clone() {
        let content = old.get(line).copied().unwrap_or("");
        rows.push((format!("- {content}"), theme::DIFF_REMOVED));
    }
    for line in hunk.new.clone() {
        let content: String = ed.buffer.line_chars(line).collect();
        rows.push((format!("+ {content}"), theme::DIFF_INSERTED));
    }
    let height = (rows.len() as u16 + 2).min(text.height / 2).max(3);
    let below = text.y + (last - scroll) as u16 + 1;
    let y = if below + height <= text.bottom() {
        below
    } else {
        // No room under the change: over it.
        (below - 1).saturating_sub(height).max(text.y)
    };
    // Over the line numbers too, as VS Code's peek.
    let area = Rect::new(body.x, y, body.width, height);
    frame.render_widget(Clear, area);
    let title = format!(
        " {}: {} of {} changes ",
        ed.buffer.name(),
        peek.hunk + 1,
        hunks.len()
    );
    let block = purple_border(Borders::TOP | Borders::BOTTOM)
        .title(Span::styled(
            title,
            Style::new().fg(theme::FG).add_modifier(Modifier::BOLD),
        ))
        .style(Style::new().bg(theme::BG));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let buf = frame.buffer_mut();
    for (i, (content, bg)) in rows.iter().take(inner.height as usize).enumerate() {
        let y = inner.y + i as u16;
        let shown: String =
            text::visible_runs(content.chars().map(|c| (c, ())), 0, inner.width as usize)
                .into_iter()
                .map(|(part, ())| part)
                .collect();
        buf.set_string(inner.x, y, shown, Style::new().fg(theme::FG));
        tint_row(buf, Rect::new(inner.x, y, inner.width, 1), *bg);
    }

    let mut buttons = Vec::new();
    let mut right = area.right().saturating_sub(1);
    for (button, icon) in [
        (PeekButton::Close, icons.find_button(Button::Close)),
        (PeekButton::Next, icons.find_button(Button::Next)),
        (PeekButton::Previous, icons.find_button(Button::Previous)),
    ] {
        let width = icon.width() as u16 + 2;
        right = right.saturating_sub(width);
        let rect = Rect::new(right, area.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {icon} "), Style::new().fg(theme::CYAN)),
            rect,
        );
        buttons.push((rect, button));
    }
    Some((area, buttons))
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
    let block = purple_border(Borders::ALL).style(Style::new().bg(theme::BG).fg(theme::FG));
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
        Span::styled(icons.chevron(find.replacing), Style::new().fg(theme::FG)),
        Rect::new(inner.x, inner.y, 1, 1),
    );
    hits.push((chevron, Button::ToggleReplace));

    let input_style = Style::new().bg(theme::lerp(theme::BG, theme::PURPLE, 0.15));
    let mut draw_input = |frame: &mut Frame, y: u16, field: &Field, which: Input, placeholder| {
        let area = Rect::new(inner.x + 2, y, field_width, 1).intersection(inner);
        frame.buffer_mut().set_style(area, input_style);
        let focused = find.focused && find.input == Some(which);
        if field.text.is_empty() {
            frame.render_widget(
                Span::styled(placeholder, Style::new().fg(theme::PURPLE)),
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
                .fg(theme::YELLOW)
                .bg(theme::lerp(theme::BG, theme::PURPLE, 0.45))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::FG)
        };
        row_hits.push(button(frame, &mut x, inner.y, b, style));
    }
    let count_style = if !has_matches && !find.query.text.is_empty() {
        Style::new().fg(theme::ERROR)
    } else {
        Style::new().fg(theme::FG)
    };
    let count_area = Rect::new(x, inner.y, COUNT_WIDTH, 1).intersection(inner);
    frame.render_widget(Span::styled(format!("  {count}"), count_style), count_area);
    x = count_area.right();
    let arrow_style = Style::new().fg(if has_matches {
        theme::FG
    } else {
        theme::PURPLE
    });
    for b in arrows {
        let style = if b == Button::Close {
            Style::new().fg(theme::FG)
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
    let docs: Vec<&crate::editor::Editor> = app
        .workspace
        .group_tabs(group)
        .into_iter()
        .map(|doc| &all[doc])
        .collect();
    let names: Vec<String> = docs.iter().map(|doc| doc.buffer.name()).collect();
    docs.iter()
        .zip(&names)
        .enumerate()
        .map(|(tab, (doc, name))| {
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
            Span::styled(format!(" {label} "), Style::new().fg(theme::FG)),
            button,
        );
        app.view.split_buttons.push((button, group));
        // A diff's own buttons, left of it: open the file, inline.
        let mut right = button.x;
        if app.workspace.group_diff(group).is_some() {
            for kind in [DiffButton::ToggleInline, DiffButton::OpenFile] {
                let label = app.icons.diff_button(kind);
                let width = label.width() as u16 + 2;
                right = right.saturating_sub(width);
                let rect = Rect::new(right, area.y, width, 1);
                frame.render_widget(
                    Span::styled(format!(" {label} "), Style::new().fg(theme::FG)),
                    rect,
                );
                app.view.diff_buttons.push((rect, group, kind));
            }
        }
        Rect::new(area.x, area.y, area.width - width, 1)
    } else {
        area
    };
    let focused_group = group == app.workspace.focused_group();
    let active = app.workspace.group_active(group);
    let tab_docs = app.workspace.group_tabs(group);
    let mut tabs: Vec<(Vec<Span>, u16)> = Vec::new();
    for (i, (name, description)) in tab_labels(app, group).into_iter().enumerate() {
        let doc = &app.workspace.docs()[tab_docs[i]];
        let is_active = active == Some(i);
        let mut spans = vec![Span::raw(" ")];
        if let Some(icon) = app.icons.file(&name) {
            spans.push(Span::styled(
                format!("{} ", icon.glyph),
                Style::new().fg(icon.color),
            ));
        }
        let mut name_style = if is_active {
            Style::new().fg(theme::FG).add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::FG)
        };
        // Deleted from disk: struck through, as VS Code shows it.
        if doc.buffer.is_deleted() {
            name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
        }
        spans.push(Span::styled(name, name_style));
        if let Some(description) = description {
            spans.push(Span::styled(
                format!(" {description}"),
                Style::new().fg(theme::PURPLE),
            ));
        }
        spans.push(Span::raw(" "));
        let close_offset = span_width(&spans);
        spans.push(match (doc.buffer.is_dirty(), is_active) {
            (true, _) => Span::styled("●", Style::new().fg(theme::MAGENTA)),
            (false, true) => Span::styled("×", Style::new().fg(theme::FG)),
            (false, false) => Span::raw(" "),
        });
        spans.push(Span::raw(" "));
        tabs.push((spans, close_offset));
    }

    // Scroll the bar so the active tab is fully visible.
    let widths: Vec<u16> = tabs
        .iter()
        .map(|(spans, _)| span_width(spans) + 1)
        .collect();
    let mut first = 0;
    if let Some(active) = active {
        while first < active && widths[first..=active].iter().sum::<u16>() > area.width {
            first += 1;
        }
    }

    let mut x = area.x;
    for (i, (spans, close_offset)) in tabs.into_iter().enumerate().skip(first) {
        if x >= area.right() {
            break;
        }
        let width = span_width(&spans).min(area.right() - x);
        let tab_area = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), tab_area);
        // The focused group's active tab is underlined; another group's
        // active tab is only bold.
        if active == Some(i) && focused_group {
            frame.buffer_mut().set_style(
                tab_area,
                Style::new()
                    .add_modifier(Modifier::UNDERLINED)
                    .underline_color(theme::FG),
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
                Span::styled("│", Style::new().fg(theme::PURPLE)),
                Rect::new(x, area.y, 1, 1),
            );
            x += 1;
        }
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
            spans.push(Span::styled(text, Style::new().fg(theme::FG)));
        } else {
            spans.push(Span::styled(text, Style::new().fg(theme::PURPLE)));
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
                Span::styled(" › ", Style::new().fg(theme::PURPLE)),
                separator,
            );
            x += separator.width;
        }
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
    let block = purple_border(Borders::ALL).style(Style::new().bg(theme::BG).fg(theme::FG));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let input = Rect::new(inner.x, inner.y, inner.width, 1);
    if quick.field.text.is_empty() {
        let placeholder = match quick.mode() {
            quick::Mode::Keys => "Type to search in keybindings",
            _ => "Search files by name (append : to go to line, > for commands)",
        };
        frame.render_widget(
            Span::styled(placeholder, Style::new().fg(theme::PURPLE)),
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
                .style(Style::new().fg(theme::FG))
                .wrap(ratatui::widgets::Wrap { trim: true })
                .block(Block::new().padding(ratatui::widgets::Padding::horizontal(1))),
            list,
        );
        return;
    }
    if quick.items.is_empty() {
        let empty = match quick.mode() {
            quick::Mode::Commands => " No matching commands",
            _ if quick.field.text.is_empty() => " No recently opened files",
            _ => " No matching results",
        };
        frame.render_widget(Span::styled(empty, Style::new().fg(theme::PURPLE)), list);
        return;
    }
    let hit = Style::new().fg(theme::CYAN).add_modifier(Modifier::BOLD);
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
            Style::new().fg(theme::FG),
            hit,
        ));
        if !item.description.is_empty() {
            spans.push(Span::raw(" "));
            // On the purple selection, the folder shows in white.
            let folder = if i == quick.selected {
                theme::FG
            } else {
                theme::PURPLE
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
            line = line.style(Style::new().bg(theme::PURPLE));
        }
        frame.render_widget(line, row);
        // A command's key, at the right.
        if !item.key.is_empty() {
            let width = item.key.width() as u16 + 1;
            let key_area = Rect::new(row.right().saturating_sub(width), y, width, 1);
            let color = if selected { theme::FG } else { theme::MAGENTA };
            frame.render_widget(
                Span::styled(format!("{} ", item.key), Style::new().fg(color)),
                key_area.intersection(row),
            );
        }
    }
}

/// The Save As prompt, as VS Code's quick input: a box at the top of the
/// editor with the input and, after an ambiguous Tab, what it can complete to.
fn render_prompt(frame: &mut Frame, prompt: &prompt::Prompt, area: Rect) {
    let shown = prompt.matches.len().min(prompt::SHOWN);
    let input_rows = prompt.input as u16;
    let width = area.width.saturating_sub(4).min(72);
    let height = (2 + input_rows + shown as u16).min(area.height);
    if width < 10 || height < 3 {
        return;
    }
    let x = area.x + (area.width - width) / 2;
    let rect = Rect::new(x, area.y + 1, width, height);
    frame.render_widget(Clear, rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::BG).fg(theme::FG))
        .title(Span::styled(
            format!(" {} ", prompt.title),
            Style::new().fg(theme::CYAN).add_modifier(Modifier::BOLD),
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
            Style::new().fg(theme::FG).bg(theme::lerp(
                theme::BG,
                theme::SELECTION,
                theme::SELECTION_ALPHA,
            ))
        } else {
            Style::new().fg(theme::PURPLE)
        };
        frame.render_widget(Paragraph::new(format!(" {name}")).style(style), line);
    }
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
    let mut style = Style::new().fg(theme::FG);
    if field.all_selected {
        style = style.bg(theme::lerp(
            theme::BG,
            theme::SELECTION,
            theme::SELECTION_ALPHA,
        ));
    }
    frame.render_widget(Span::styled(visible, style), area);
    if focused {
        let cursor_x = area.x + (before.width() - skipped).min(room) as u16;
        frame.set_cursor_position((cursor_x, area.y));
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
        Line::from(logo_spans("▶ VCRUST")),
        Line::default(),
        key("vcrust FILE", "Open a file"),
        key("Ctrl+N", "New file"),
        key("Ctrl+P", "Go to file"),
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
}

/// Draws a document: line numbers, text, minimap (when there is room) and
/// scrollbar.
/// Find matches to show: their char ranges and which one is current.
type Found<'a> = Option<(&'a [std::ops::Range<usize>], Option<usize>)>;

fn render_editor(
    frame: &mut Frame,
    ed: &mut Editor,
    area: Rect,
    focused: bool,
    found: Found,
) -> DrawnEditor {
    let inner = area;

    paint_background_glow(frame.buffer_mut(), inner);

    let buffer_lines = ed.buffer.len_lines();
    // Line numbers plus one space of padding on each side.
    let gutter_width = buffer_lines.to_string().len() as u16 + 2;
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

    ed.prepare_view(text.width as usize, text.height as usize);
    let cursor = ed.cursor();
    let scroll_line = ed.scroll_line();
    let scroll_vcol = ed.scroll_vcol();
    let visible = scroll_line..buffer_lines.min(scroll_line + text.height as usize);

    // The column right of the numbers carries git's change markers.
    let markers = ed.line_markers();
    let numbers: Vec<Line> = visible
        .clone()
        .map(|i| {
            let style = if i == cursor.line {
                Style::new().fg(theme::YELLOW).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::PURPLE)
            };
            let marker = match markers.get(i).copied().flatten() {
                None => Span::raw(" "),
                Some(LineMarker::Added) => Span::styled("▎", Style::new().fg(theme::GUTTER_ADDED)),
                Some(LineMarker::Modified) => {
                    Span::styled("▎", Style::new().fg(theme::GUTTER_MODIFIED))
                }
                Some(LineMarker::DeletedAbove) => {
                    Span::styled("▔", Style::new().fg(theme::GUTTER_DELETED))
                }
                Some(LineMarker::DeletedBelow) => {
                    Span::styled("▁", Style::new().fg(theme::GUTTER_DELETED))
                }
            };
            Line::from(vec![
                Span::styled(
                    format!("{:>w$}", i + 1, w = gutter_width as usize - 1),
                    style,
                ),
                marker,
            ])
        })
        .collect();

    // The minimap shows up to two lines per row; highlight those too.
    let minimap_end =
        minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line)
            + 2 * minimap_area.height as usize;
    let highlighted = ed.highlight(
        visible.end.max(minimap_end),
        Instant::now() + HIGHLIGHT_BUDGET,
    );
    let lines: Vec<Line> = visible
        .clone()
        .map(|i| {
            let runs = ed.highlighter().line(i).unwrap_or_default();
            let styles = runs
                .iter()
                .flat_map(|run| std::iter::repeat_n(run.style, run.len))
                .chain(std::iter::repeat(Style::new()));
            let spans: Vec<Span> = text::visible_runs(
                ed.buffer.line_chars(i).zip(styles),
                scroll_vcol,
                text.width as usize,
            )
            .into_iter()
            .map(|(content, style)| Span::styled(content, style))
            .collect();
            Line::from(spans)
        })
        .collect();

    frame.render_widget(Paragraph::new(numbers), gutter);
    frame.render_widget(Paragraph::new(lines), text);
    if let Some((start, end)) = ed.selection() {
        let tint = (theme::SELECTION, theme::SELECTION_ALPHA);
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
    paint_rulers(frame.buffer_mut(), ed, visible.clone(), text);
    paint_indent_guides(frame.buffer_mut(), ed, visible.clone(), text);
    paint_brackets(frame.buffer_mut(), ed, visible.clone(), text);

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
        underline_row(frame.buffer_mut(), Rect::new(text.x, row, text.width, 1));

        let vcol = ed.cursor_vcol();
        let on_screen = (scroll_vcol..scroll_vcol + text.width as usize).contains(&vcol);
        if focused && on_screen {
            frame.set_cursor_position((text.x + (vcol - scroll_vcol) as u16, row));
        }
    }

    let minimap_top = if minimap_area.is_empty() {
        0
    } else {
        let top = minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line);
        let lines = top..top + 2 * minimap_area.height as usize;
        let marks = match found {
            Some((matches, _)) => minimap_marks(ed, matches, lines, theme::MINIMAP_FIND),
            None => minimap_marks(ed, &occurrences, lines, theme::MINIMAP_OCCURRENCE),
        };
        minimap::render(frame.buffer_mut(), minimap_area, ed, &marks)
    };

    DrawnEditor {
        body,
        text,
        minimap: minimap_area,
        minimap_top,
        highlight_pending: !highlighted,
    }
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
    let scroll_line = ed.scroll_line();
    let scroll_vcol = ed.scroll_vcol();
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
        let y = text.y + (line - scroll_line) as u16;
        for v in from.max(scroll_vcol)..to.min(scroll_vcol + text.width as usize) {
            let cell = &mut buf[(text.x + (v - scroll_vcol) as u16, y)];
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => theme::BG,
            };
            cell.set_bg(theme::lerp(background, color, alpha));
        }
    }
}

/// `editor.rulers`: a faint line down each ruler's column, in the blank
/// cells (VS Code's default `editorRuler.foreground`).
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
                cell.set_symbol("│").set_fg(theme::RULER);
            }
        }
    }
}

/// Indent guides: a faint `│` at each level of a line's indentation, in its
/// blank cells, through blank lines too; the cursor's block a little
/// brighter, as VS Code draws them.
fn paint_indent_guides(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, text: Rect) {
    let (scroll_line, scroll_vcol) = (ed.scroll_line(), ed.scroll_vcol());
    let active = ed.active_guide();
    for line in visible {
        let indent = ed.guide_indent(line);
        let y = text.y + (line - scroll_line) as u16;
        for column in (0..indent).step_by(text::tab_size()) {
            if column < scroll_vcol || column >= scroll_vcol + text.width as usize {
                continue;
            }
            let cell = &mut buf[(text.x + (column - scroll_vcol) as u16, y)];
            if cell.symbol() != " " {
                continue;
            }
            let is_active = active
                .as_ref()
                .is_some_and(|(at, lines)| *at == column && lines.contains(&line));
            let color = if is_active {
                theme::INDENT_GUIDE_ACTIVE
            } else {
                theme::INDENT_GUIDE_TEXT
            };
            cell.set_symbol("│").set_fg(color);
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
    let (scroll_line, scroll_vcol) = (ed.scroll_line(), ed.scroll_vcol());
    let columns = scroll_vcol..scroll_vcol + text.width as usize;
    let vcol = |line: usize, col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
    let cell = |line: usize, vcol: usize| {
        (visible.contains(&line) && columns.contains(&vcol)).then(|| {
            (
                text.x + (vcol - scroll_vcol) as u16,
                text.y + (line - scroll_line) as u16,
            )
        })
    };

    if let Some((open, close)) = ed.enclosing_pair()
        && close.line > open.line + 1
    {
        let color = style_at(ed, open)
            .and_then(|style| style.fg)
            .unwrap_or(theme::BRACKETS[0]);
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
                    _ => theme::BG,
                };
                buf[at].set_bg(theme::lerp(
                    background,
                    theme::BRACKET_MATCH,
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
            (theme::FIND_MATCH, 1.0)
        } else {
            (theme::FIND_HIGHLIGHT, theme::FIND_HIGHLIGHT_ALPHA)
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
    let tint = (theme::WORD_HIGHLIGHT, theme::WORD_HIGHLIGHT_ALPHA);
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

/// The theme outlines the current line and selected list rows with a
/// purple→magenta→purple gradient border; a terminal row can only carry an
/// underline.
fn underline_row(buf: &mut Buffer, row: Rect) {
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

/// The full-width line above the status bar, joined to the vertical borders
/// of the activity bar and sidebar.
fn render_status_border(frame: &mut Frame, areas: &Areas) {
    let row = areas.status_border;
    let style = Style::new().fg(theme::PURPLE);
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
    let mut left = gradient_spans(badge, theme::BADGE_GRADIENT, true);
    left.push(Span::raw(" "));
    // The branch, clickable like VS Code's (which opens a branch picker;
    // here it shows the Source Control view).
    if let Some(branch) = &app.git.snapshot.branch {
        let x = area.x + span_width(&left);
        let label = format!("{} {branch}", app.icons.branch());
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Branch));
        left.push(Span::styled(label, Style::new().fg(theme::MAGENTA)));
        left.push(Span::raw("  "));
    }
    left.push(match &app.message {
        Some(msg) => Span::styled(msg.clone(), Style::new().fg(theme::YELLOW)),
        None => Span::styled(
            "Ctrl+S save · Ctrl+B sidebar · Ctrl+Q quit",
            Style::new().fg(theme::PURPLE),
        ),
    });

    let mut items: Vec<(String, Option<StatusItem>)> = Vec::new();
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
        items.push((position, None));
        // As VS Code's indentation item: spaces or a tab, and the size.
        let indentation = if ed.indents_with_spaces() {
            "Spaces"
        } else {
            "Tab Size"
        };
        items.push((format!("{indentation}: {}", text::tab_size()), None));
        items.push((
            ed.buffer.encoding().label().into(),
            Some(StatusItem::Encoding),
        ));
        items.push((
            ed.buffer.line_ending().label().into(),
            Some(StatusItem::LineEnding),
        ));
        let language = ed
            .buffer
            .path()
            .map_or("Plain Text", language::language_name);
        items.push((language.into(), None));
    }

    // Items are two spaces apart, with one space at the right edge.
    let width: u16 = items.iter().map(|(text, _)| text.width() as u16 + 2).sum();
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(area);

    // Rendered into separate areas so a long message is clipped instead of
    // running into the items.
    frame.render_widget(Line::from(left), left_area);
    let mut x = right_area.x + 1;
    for (text, item) in items {
        let item_area = Rect::new(x, area.y, text.width() as u16, 1).intersection(right_area);
        if let Some(item) = item {
            app.view.status_items.push((item_area, item));
        }
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::MAGENTA)),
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
            colors[..5].iter().all(|&c| c == theme::CYAN),
            "▶, space, V, C, R"
        );
        // Even steps from cyan: U a third of the way, S two thirds, T pink.
        assert_eq!(colors[5], theme::gradient(theme::LOGO_GRADIENT, 1.0 / 3.0));
        assert_eq!(colors[6], theme::gradient(theme::LOGO_GRADIENT, 2.0 / 3.0));
        assert_eq!(colors[7], theme::PINK);
        // A trailing space does not stretch the gradient.
        let padded: Vec<Color> = logo_spans(" ▶ VCRUST ")
            .iter()
            .map(|span| span.style.fg.unwrap())
            .collect();
        assert_eq!(padded[8], theme::PINK, "T");
    }
}
