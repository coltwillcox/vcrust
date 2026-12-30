//! What opens over the workbench: hovers, About, menus, Quick Open and
//! prompts.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::{hit_spans, logo_spans, purple_border};
use crate::{app::App, field::Field, menu, prompt, quick, theme};

/// A bordered hover box below the mouse (above near the bottom), kept on
/// screen.
pub(super) fn render_hover(frame: &mut Frame, app: &App) {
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
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let lines: Vec<Line> = hover
        .lines
        .iter()
        .enumerate()
        .map(|(i, text)| {
            // First line is the title; the rest details.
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
    super::links::link_rows(frame.buffer_mut(), inner);
}

/// Help: About, centered: logo, lines, license, repository, buttons. Clipped on
/// small screens.
pub(super) fn render_about(frame: &mut Frame, app: &mut App) {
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
    // Lines, a button row, the border.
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
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .title(Line::styled(" About ", Style::new().fg(theme::palette().fg)).centered())
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect).inner(ratatui::layout::Margin::new(2, 0));
    frame.render_widget(block, rect);
    let [text, buttons] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(inner);
    frame.render_widget(Paragraph::new(lines), text);

    // Centered buttons, the selected one lit.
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

/// Menu placement: beside the activity bar with its bottom on the gear row, or
/// a context menu's top left, kept on screen.
pub(super) enum MenuPlace {
    Gear(Rect, u16),
    At((u16, u16)),
}

/// A menu at `place`, each item's key at the right.
pub(super) fn render_menu(frame: &mut Frame, app: &mut App, place: MenuPlace) {
    let Some(menu) = &app.menu else {
        return;
    };
    let rows: Vec<(String, String)> = menu
        .entries
        .iter()
        .map(|entry| match entry {
            menu::Entry::Item { label, command } => (label.to_string(), command.key_label()),
            menu::Entry::Toggle { label, command, on } => {
                let check = if *on { "✓" } else { " " };
                (format!("{check} {label}"), command.key_label())
            }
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
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    for (i, (y, (label, key))) in (inner.y..inner.bottom()).zip(&rows).enumerate() {
        let line = Rect::new(inner.x, y, inner.width, 1);
        if matches!(menu.entries[i], menu::Entry::Separator) {
            // Separator across the box.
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

/// Quick Open: input at the top of the editor, results with icons, names and
/// folders, matches cyan, selection highlighted.
/// The row a popup `height` high starts at in `area`, by
/// `vcrust.popupPosition`: placed as if `full` high (its most rows), so its
/// input stays put as its list narrows, and kept inside `area`.
pub(super) fn popup_y(area: Rect, full: u16, height: u16) -> u16 {
    let full = full.max(height).min(area.height);
    let y = match crate::settings::current().popup_position.as_str() {
        "center" => area.y + (area.height - full) / 2,
        "bottom" => area.bottom().saturating_sub(full + 1).max(area.y),
        _ => area.y + 1,
    };
    y.min(area.bottom().saturating_sub(height)).max(area.y)
}

pub(super) fn render_quick(frame: &mut Frame, app: &mut App, area: Rect) {
    let icons = app.icons;
    let Some(quick) = &mut app.quick else {
        return;
    };
    let line_mode = quick.mode() == quick::Mode::Line;
    // Line mode's message gets two rows to wrap.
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
    let full = match line_mode {
        true => height,
        false => (3 + quick::SHOWN as u16).min(area.height.saturating_sub(1)),
    };
    let y = popup_y(area, full, height);
    let rect = Rect::new(area.x + (area.width - width) / 2, y, width, height);
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let block = match quick.browse_title() {
        Some(title) => block.title(Span::styled(
            format!(" {title} "),
            Style::new()
                .fg(theme::palette().info)
                .add_modifier(Modifier::BOLD),
        )),
        None => block,
    };
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    let input = Rect::new(inner.x, inner.y, inner.width, 1);
    if quick.field.text.is_empty() {
        let placeholder = match quick.mode() {
            quick::Mode::List => quick.list_title().unwrap_or_default(),
            quick::Mode::Keys => "Type to search in keybindings (Ctrl+C copies the command ID)",
            quick::Mode::Symbols => "Go to symbol in the editor",
            quick::Mode::Branches if quick.create_only() => {
                "Please provide a new branch name (Enter to confirm, Esc to cancel)"
            }
            quick::Mode::Browse => "Type a path (~ for home)",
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
                // Previewing: show the original position.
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
        let unreadable;
        let empty = match quick.mode() {
            quick::Mode::Browse => match quick.browse_error() {
                Some(err) => {
                    unreadable = format!(" Cannot read this folder: {err}");
                    &unreadable
                }
                None => " No such file or folder here",
            },
            quick::Mode::Commands => " No matching commands",
            quick::Mode::Symbols if !quick.has_symbols() => " Loading symbols...",
            quick::Mode::Symbols if quick.field.text == "@" => " No editor symbols",
            quick::Mode::WorkspaceSymbols => match quick.workspace_servers() {
                _ if quick.workspace_query() == Some("") => {
                    " Type to search symbols across the workspace"
                }
                Some((0, _)) => " No language server running: open a file of its language",
                Some((_, waiting)) if waiting > 0 => " Searching symbols...",
                _ => " No matching symbols",
            },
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
        let icon = match item.target {
            quick::Target::File(_) => icons.file(&item.label),
            quick::Target::Directory(_) => icons.folder(false),
            _ => None,
        };
        if let Some(icon) = icon {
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
            // White folder on the selection.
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
        // Command key at the right.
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

/// The prompt box at the top of the editor, with completions after an ambiguous
/// Tab. Returns its area and each choice's row.
pub(super) fn render_prompt(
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
    // A text prompt's Tab matches open below it, where it is.
    let full = match prompt.input {
        true => 2 + input_rows,
        false => height,
    };
    let rect = Rect::new(x, popup_y(area, full, height), width, height);
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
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

    // Visible window follows the chosen one.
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

/// A one-line input scrolled to the cursor; places the terminal cursor when
/// `focused`.
pub(super) fn render_field(frame: &mut Frame, field: &Field, area: Rect, focused: bool) {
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
