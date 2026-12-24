//! The sidebar's Source Control view.

use std::path::Path;

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_width::UnicodeWidthStr;

use super::{
    gradient_spans, graph_view, label_style, popups::render_field, render_list_row,
    sidebar_title_style, underline_row,
};
use crate::{
    app::{App, Focus, ScmAction, ScmButton, scm_action},
    git::ChangeKind,
    icons::GitAction,
    scm::ScmRow,
    theme,
};

/// The Source Control view: message and Commit button, then sections of files
/// with icon, folder and status. Section buttons act on all; row buttons on
/// that file.
pub(super) fn render_source_control(frame: &mut Frame, app: &mut App, inner: Rect) {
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
    // Commit, Refresh, more.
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

    // Changes, then the graph.
    let (changes, line, graph) = graph_view::split(app, list.height);
    let split = list;
    let sash = Rect::new(list.x, list.y + changes, list.width, line);
    let heading = Rect::new(list.x, sash.bottom(), list.width, graph.min(1));
    let graph = Rect::new(
        list.x,
        heading.bottom(),
        list.width,
        graph.saturating_sub(1),
    );
    let list = Rect::new(list.x, list.y, list.width, changes);
    app.view.sidebar_list = list;
    app.view.hover_lists.push(list);
    let icons = app.icons;

    // Message input with its Enter hint.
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

    // Commit, or with nothing to commit, Sync Changes or Publish Branch.
    let button = Rect::new(input.x + 1, button.y, input.width.saturating_sub(2), 1);
    let action = scm_action(&app.git.snapshot, &app.scm.message.text);
    let (labels, hit) = match action {
        ScmAction::Commit => (
            vec![format!("{} Commit", icons.git(GitAction::Commit))],
            ScmButton::Commit,
        ),
        ScmAction::Sync { ahead, behind } => {
            let sync = icons.sync();
            let counts = format!("{behind}↓ {ahead}↑");
            (
                vec![
                    format!("{sync} Sync Changes {counts}"),
                    format!("{sync} Sync {counts}"),
                    format!("{sync} Sync"),
                ],
                ScmButton::Sync,
            )
        }
        ScmAction::Publish => (
            vec![
                format!("{} Publish Branch", icons.cloud()),
                format!("{} Publish", icons.cloud()),
            ],
            ScmButton::Publish,
        ),
    };
    // A push, pull or fetch running: its progress, dimmed.
    let busy = app.remote_progress.filter(|_| action != ScmAction::Commit);
    let label = match busy {
        Some(progress) => {
            let spin = crate::settings::current().spinners;
            if spin {
                app.view.spinning = !super::cassette::still();
            }
            let mark = if spin { super::spinner() } else { icons.sync() };
            format!("{mark} {progress}")
        }
        None => {
            let fits = |label: &&String| label.width() <= button.width as usize;
            let last = labels.last().cloned().unwrap_or_default();
            labels.iter().find(fits).cloned().unwrap_or(last)
        }
    };
    let (fg, fill) = match busy {
        Some(_) => (theme::palette().border, 0.2),
        None => (theme::palette().fg, 0.45),
    };
    let bg = theme::lerp(theme::palette().bg, theme::palette().highlight, fill);
    frame.render_widget(
        Line::styled(
            label,
            Style::new().fg(fg).bg(bg).add_modifier(Modifier::BOLD),
        )
        .centered()
        .style(Style::new().bg(bg)),
        button,
    );
    app.view.scm_hits.push((button, hit));

    let scm = &mut app.scm;
    scm.prepare_view(list.height as usize);
    let selected = scm.selected_index();
    let mut hits = Vec::new();
    let rows = scm.rows().iter().enumerate().skip(scm.scroll());
    for (y, (i, row)) in (list.y..list.bottom()).zip(rows) {
        let line_area = Rect::new(list.x, y, list.width, 1);
        match row {
            ScmRow::Header {
                title,
                count,
                folded,
            } => {
                app.view.no_hover.push(line_area);
                let spans = vec![
                    Span::raw(" "),
                    Span::styled(
                        format!("{} ", icons.chevron(!folded)),
                        Style::new().fg(theme::palette().fg),
                    ),
                    Span::styled(
                        *title,
                        Style::new()
                            .fg(theme::palette().fg)
                            .add_modifier(Modifier::BOLD),
                    ),
                ];
                // Badge gradient.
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
                        // Discard is checkout, which refuses unmerged files.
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
    if sash.height > 0 {
        graph_view::render_sash(frame, app, sash, split);
    }
    if heading.height > 0 {
        graph_view::render_graph(frame, app, heading, graph, focused);
    }
}

/// Clickable icon buttons ending at column `right` of row `y`.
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
