//! The Source Control Graph: a heading, then a row per commit with lanes, refs,
//! summary and author.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::{label_style, render_list_row, underline_row};
use crate::{
    app::{App, ScmButton},
    git::RefKind,
    icons::Remote,
    scm_graph::Item,
    theme,
};

/// Lane colors, cycled.
fn lanes() -> [Color; 6] {
    let p = theme::palette();
    [
        p.accent,
        p.info,
        p.emphasis,
        p.git_added,
        p.comment,
        p.diagnostic_info,
    ]
}

/// Splits `height` between the changes, the line between them (when there is
/// room for it) and the graph, its heading included: the graph as high as it
/// was dragged, else at least half when it has commits; only its heading when
/// folded.
pub(super) fn split(app: &App, height: u16) -> (u16, u16, u16) {
    // `scm.showHistoryGraph` off.
    if !crate::settings::current().show_history_graph {
        return (height, 0, 0);
    }
    if height == 0 {
        return (0, 0, 0);
    }
    let line = u16::from(height >= 3);
    // Changes and commits.
    let room = height - line - 1;
    if app.graph.collapsed {
        return (room, line, 1);
    }
    let changes = match app.graph.size {
        0 => {
            let changes = app.scm.rows().len() as u16;
            let graph = (app.graph.commits.len() as u16).max(1);
            changes.min((room / 2).max(room.saturating_sub(graph)))
        }
        size => room - (size - 1).min(room),
    };
    (changes, line, height - line - changes)
}

/// The line between the changes and the graph, joined to the borders on its
/// sides: brighter while dragged.
pub(super) fn render_sash(frame: &mut Frame, app: &mut App, area: Rect, split: Rect) {
    let color = match app.resizing_graph {
        true => theme::palette().accent,
        false => theme::palette().border,
    };
    frame.render_widget(
        Span::styled("─".repeat(area.width as usize), Style::new().fg(color)),
        area,
    );
    // A stroke toward the line on the activity bar's border (left) and the
    // sidebar's (right), where they run past it.
    let buf = frame.buffer_mut();
    let sides = [(area.x.checked_sub(1), 3), (Some(area.right()), 2)];
    for (x, toward) in sides {
        let Some(x) = x.filter(|&x| x < buf.area.right()) else {
            continue;
        };
        let cell = &mut buf[(x, area.y)];
        let Some(mut strokes) = super::status::strokes(cell.symbol()) else {
            continue;
        };
        if !(strokes[0] && strokes[1]) {
            continue;
        }
        strokes[toward] = true;
        cell.set_symbol(super::status::stroke_symbol(strokes, &super::border_set()));
    }
    app.view.graph_sash = area;
    app.view.graph_split = split;
}

/// Draws the heading and the commits.
pub(super) fn render_graph(
    frame: &mut Frame,
    app: &mut App,
    heading: Rect,
    area: Rect,
    focused: bool,
) {
    let icons = app.icons;
    let open = !app.graph.collapsed;
    frame.render_widget(
        Line::from(vec![
            Span::raw(" "),
            Span::styled(
                format!("{} ", icons.chevron(open)),
                Style::new().fg(theme::palette().fg),
            ),
            Span::styled(
                "Graph",
                Style::new()
                    .fg(theme::palette().fg)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        heading,
    );
    app.view.scm_hits.push((heading, ScmButton::GraphHeading));
    // Buttons right to left: refresh, then push, pull, fetch if they fit. Added
    // before the heading so they win clicks.
    let buttons = [
        (icons.refresh(), ScmButton::GraphRefresh, 12),
        (icons.remote(Remote::Push), ScmButton::GraphPush, 24),
        (icons.remote(Remote::Pull), ScmButton::GraphPull, 24),
        (icons.remote(Remote::Fetch), ScmButton::GraphFetch, 24),
    ];
    let mut x = heading.right();
    for (label, button, room) in buttons {
        if heading.width <= room {
            break;
        }
        x -= 3;
        let rect = Rect::new(x, heading.y, 3, 1);
        frame.render_widget(
            Span::styled(format!(" {label} "), Style::new().fg(theme::palette().fg)),
            rect,
        );
        app.view.scm_hits.insert(0, (rect, button));
    }
    app.view.graph_list = area;
    if !open || area.height == 0 {
        return;
    }

    let graph = &mut app.graph;
    if graph.commits.is_empty() {
        let text = if graph.loading {
            " Loading..."
        } else {
            " No commits yet"
        };
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::palette().border)),
            area,
        );
        return;
    }
    app.view.hover_lists.push(area);
    if graph.prepare_view(area.height as usize) {
        graph.load_more(&app.git);
    }
    let graph = &app.graph;
    let active = focused && graph.active;
    // Lanes take at most a third of the row.
    let lanes_room = (area.width as usize / 3).max(3);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let workdir = app.git.workdir().map(std::path::Path::to_path_buf);
    let lanes = lanes();
    let items = graph.items();
    let mut menu_button = None;
    for (y, &item) in (area.y..area.bottom()).zip(items.iter().skip(graph.scroll())) {
        let line = Rect::new(area.x, y, area.width, 1);
        let selected = graph.selected() == Some(item);
        let commit = &graph.commits[item.commit()];
        let row = &graph.rows[item.commit()];
        // Lanes continue past an expanded commit's files.
        let below;
        let cells = match item {
            Item::Commit(_) => &row.cells,
            Item::File(..) => {
                below = row.below();
                &below
            }
        };
        let mut spans = vec![Span::raw(" ")];
        let mut shown = cells.iter().take(lanes_room).peekable();
        while let Some(cell) = shown.next() {
            let mut ch = cell.ch.to_string();
            if shown.peek().is_none() && cells.len() > lanes_room {
                ch = "…".into();
            }
            spans.push(Span::styled(
                ch,
                Style::new().fg(lanes[cell.color % lanes.len()]),
            ));
        }
        spans.push(Span::raw(" "));
        if let Item::File(c, f) = item {
            let Some(file) = graph.file(c, f) else {
                continue;
            };
            spans.push(Span::raw("  "));
            let name = file
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(icon) = icons.file(&name) {
                spans.push(Span::styled(
                    format!("{} ", icon.glyph),
                    Style::new().fg(icon.color),
                ));
            }
            let mut style = label_style(selected, active, file.kind.color());
            if file.kind == crate::git::ChangeKind::Deleted {
                style = style.add_modifier(Modifier::CROSSED_OUT);
            }
            spans.push(Span::styled(name, style));
            let folder = file
                .path
                .parent()
                .zip(workdir.as_deref())
                .and_then(|(parent, root)| parent.strip_prefix(root).ok())
                .map(|p| p.display().to_string())
                .unwrap_or_default();
            if !folder.is_empty() {
                spans.push(Span::styled(
                    format!(" {folder}"),
                    Style::new().fg(theme::palette().border),
                ));
            }
            let letter = Span::styled(file.kind.letter(), Style::new().fg(file.kind.color()));
            render_list_row(frame, line, spans, Some(letter));
            if selected && active {
                underline_row(frame.buffer_mut(), line);
            }
            continue;
        }
        for label in &commit.refs {
            let color = match label.kind {
                RefKind::Head => theme::palette().accent,
                RefKind::Branch => theme::palette().highlight,
                RefKind::Remote => theme::palette().info,
                RefKind::Tag => theme::palette().emphasis,
            };
            let mut style = Style::new().fg(color);
            if label.kind == RefKind::Head {
                style = style.add_modifier(Modifier::BOLD);
            }
            spans.push(Span::styled(
                format!("{} {} ", icons.git_ref(label.kind), label.name),
                style,
            ));
        }
        let color = if commit.incoming {
            theme::palette().muted
        } else {
            theme::palette().fg
        };
        spans.push(Span::styled(
            commit.summary.clone(),
            label_style(selected, active, color),
        ));
        let used: usize = spans.iter().map(|s| s.content.width()).sum();
        let author = format!(
            "  {}, {}",
            commit.author,
            crate::git::ago(commit.seconds, now)
        );
        if used + author.width() <= area.width as usize {
            spans.push(Span::styled(
                author,
                Style::new().fg(theme::palette().border),
            ));
        }
        frame.render_widget(Line::from(spans), line);
        // The selected commit's menu button.
        if selected && line.width > 4 {
            let rect = Rect::new(line.right() - 4, y, 3, 1);
            frame.render_widget(
                Span::styled(
                    " ⋯ ",
                    Style::new().fg(theme::palette().info).bg(theme::lerp(
                        theme::palette().bg,
                        theme::palette().border,
                        0.25,
                    )),
                ),
                rect,
            );
            menu_button = Some(rect);
        }
        if selected && active {
            underline_row(frame.buffer_mut(), line);
        }
    }
    if let Some(rect) = menu_button {
        let button = ScmButton::CommitMenu(rect.x, rect.y + 1);
        app.view.scm_hits.insert(0, (rect, button));
    }
    let end = (area.y as usize + items.len() - graph.scroll()) as u16;
    if graph.loading && end < area.bottom() {
        frame.render_widget(
            Span::styled(" Loading...", Style::new().fg(theme::palette().border)),
            Rect::new(area.x, end, area.width, 1),
        );
    }
}
