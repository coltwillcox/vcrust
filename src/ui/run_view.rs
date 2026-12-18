//! The Run and Debug view.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::{label_style, sidebar_title_style, underline_row};
use crate::{
    app::{App, Focus, RunRow, RunSection},
    dap::State,
    theme,
};

pub(super) fn render_run(frame: &mut Frame, app: &mut App, inner: Rect) {
    app.refresh_run_view();
    let [title, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    let focused = app.focus == Focus::Sidebar;
    let palette = theme::palette();

    // The toolbar from the right, as far as the title leaves room.
    let mut x = title.right().saturating_sub(1);
    for (button, enabled) in app.debug_buttons().into_iter().rev() {
        let label = app.icons.debug_button(button);
        let width = label.width() as u16 + 1;
        if x < title.x + 7 + width {
            break;
        }
        x -= width;
        let area = Rect::new(x, title.y, width, 1);
        let color = match enabled {
            true => palette.fg,
            false => palette.border,
        };
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(color)),
            area,
        );
        if enabled {
            app.view.debug_hits.push((area, button));
        }
    }
    let room = x.saturating_sub(title.x);
    let name = match room >= 15 {
        true => " RUN AND DEBUG",
        false => " DEBUG",
    };
    frame.render_widget(
        Line::styled(name, sidebar_title_style(focused)),
        Rect::new(title.x, title.y, room, 1),
    );

    app.view.sidebar_list = list;
    app.view.hover_lists.push(list);
    let rows = app.run_rows();
    let total = rows.len();
    let height = list.height as usize;
    let view = &mut app.run_view;
    view.selected = view.selected.min(total.saturating_sub(1));
    if view.selected < view.scroll {
        view.scroll = view.selected;
    } else if height > 0 && view.selected >= view.scroll + height {
        view.scroll = view.selected + 1 - height;
    }
    view.scroll = view.scroll.min(total.saturating_sub(height));
    let (selected, scroll) = (view.selected, view.scroll);

    let (_, _, reason) = app.dap.threads();
    let stopped = app.dap.state() == Some(State::Stopped);
    let chosen = app.dap.selected_frame();
    let root = app.workspace.root().to_path_buf();
    let dim = Style::new().fg(palette.border);
    let faint_red = theme::lerp(palette.bg, palette.diagnostic_error, 0.45);
    for (i, row) in rows.iter().enumerate().skip(scroll).take(height) {
        let area = Rect::new(list.x, list.y + (i - scroll) as u16, list.width, 1);
        let is_selected = i == selected;
        let label = |color| label_style(is_selected, focused, color);
        let (spans, decoration): (Vec<Span>, Option<Span>) = match row {
            RunRow::Header(section) => {
                let open = !app.run_view.folded.contains(section);
                let spans = vec![
                    Span::raw(" "),
                    Span::styled(
                        format!("{} {}", app.icons.chevron(open), section.title()),
                        Style::new().fg(palette.fg).add_modifier(Modifier::BOLD),
                    ),
                ];
                let decoration = match section {
                    RunSection::Breakpoints => {
                        let count: usize = app.run_breakpoint_count();
                        (count > 0).then(|| {
                            Span::styled(count.to_string(), Style::new().fg(palette.accent))
                        })
                    }
                    RunSection::CallStack => Some(Span::styled(
                        match stopped {
                            true => "PAUSED",
                            false => "RUNNING",
                        },
                        Style::new().fg(palette.accent),
                    )),
                    RunSection::Watch => {
                        let count = app.run_view.watches.len();
                        (count > 0).then(|| {
                            Span::styled(count.to_string(), Style::new().fg(palette.accent))
                        })
                    }
                    RunSection::Launch | RunSection::Variables => None,
                };
                (spans, decoration)
            }
            RunRow::Note(text) => (vec![Span::styled(format!("   {text}"), dim)], None),
            RunRow::Exception(id) => {
                let Some(entry) = app.exception_entry(id) else {
                    continue;
                };
                let (mark, color) = match entry.on {
                    true => ("[x] ", palette.diagnostic_error),
                    false => ("[ ] ", palette.border),
                };
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(mark, Style::new().fg(color)),
                    Span::styled(entry.label, label(palette.fg)),
                ];
                (spans, None)
            }
            RunRow::Loading { depth, .. } => {
                let indent = " ".repeat(5 + 2 * depth);
                (vec![Span::styled(format!("{indent}Loading…"), dim)], None)
            }
            RunRow::Value {
                key,
                depth,
                name,
                value,
                reference,
                page,
                ..
            } => {
                let indent = " ".repeat(3 + 2 * depth);
                let fold = match *reference != 0 {
                    true => format!("{} ", app.icons.chevron(app.value_open(key))),
                    false => "  ".into(),
                };
                let mut spans = vec![Span::raw(indent), Span::styled(fold, dim)];
                if *page {
                    // A page of an array's elements.
                    spans.push(Span::styled(name.clone(), dim));
                } else if *depth == 0 {
                    // A scope.
                    spans.push(Span::styled(
                        name.clone(),
                        label(palette.fg).add_modifier(Modifier::BOLD),
                    ));
                } else {
                    spans.push(Span::styled(name.clone(), label(palette.accent)));
                    spans.push(Span::styled(": ", dim));
                    spans.push(value_span(value, app.value_changed(key, value)));
                }
                (spans, None)
            }
            &RunRow::Watch(index) => {
                let expression = &app.run_view.watches[index];
                let key = app.watch_key(index).unwrap_or_default();
                let evaluated = app.dap.evaluated(expression);
                let fold = match evaluated {
                    Some(Ok(v)) if v.reference != 0 => {
                        format!("{} ", app.icons.chevron(app.value_open(&key)))
                    }
                    _ => "  ".into(),
                };
                let mut spans = vec![
                    Span::raw("   "),
                    Span::styled(fold, dim),
                    Span::styled(expression.clone(), label(palette.accent)),
                    Span::styled(": ", dim),
                ];
                spans.push(match evaluated {
                    Some(Ok(v)) => value_span(&v.value, app.value_changed(&key, &v.value)),
                    Some(Err(why)) => {
                        Span::styled(why.clone(), Style::new().fg(palette.diagnostic_error))
                    }
                    None if stopped => Span::styled("…", dim),
                    None => Span::styled("not available", dim),
                });
                (spans, None)
            }
            &RunRow::Launch(index) => {
                let Some(choice) = app.launch_label(index) else {
                    continue;
                };
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(
                        format!(
                            "{} ",
                            app.icons.debug_button(crate::app::DebugButton::Start)
                        ),
                        Style::new().fg(palette.git_added),
                    ),
                    Span::styled(choice, label(palette.fg)),
                    Span::styled(format!(" {}", app.launch_description(index)), dim),
                ];
                let f5 = (app.default_launch() == Some(index)).then(|| Span::styled("F5", dim));
                (spans, f5)
            }
            RunRow::Thread {
                id,
                name,
                stopped: here,
            } => {
                let hit = app.dap.stopped_thread() == Some(*id);
                let state = match (hit, reason) {
                    (true, Some(reason)) => format!("PAUSED ON {}", reason.to_uppercase()),
                    _ if stopped => "PAUSED".into(),
                    _ => "RUNNING".into(),
                };
                // Paused, a chevron: its frames shown or not.
                let chevron = match (stopped, *here || app.dap.thread_open(*id)) {
                    (false, _) => "  ",
                    (true, true) => "▾ ",
                    (true, false) => "▸ ",
                };
                let mut spans = vec![
                    Span::raw(" "),
                    Span::styled(chevron, dim),
                    Span::styled(name.clone(), label(palette.fg)),
                ];
                // What it stopped on: a panic's message.
                if hit && let Some(what) = app.pause_description() {
                    spans.push(Span::styled(
                        format!(" {what}"),
                        Style::new().fg(palette.diagnostic_error),
                    ));
                }
                (
                    spans,
                    Some(Span::styled(state, Style::new().fg(palette.accent))),
                )
            }
            &RunRow::Frame(_) | &RunRow::OtherFrame(..) => {
                let (f, index) = match *row {
                    RunRow::Frame(index) => (app.dap.frames().get(index), Some(index)),
                    RunRow::OtherFrame(thread, index) => (
                        app.dap
                            .thread_frames(thread)
                            .and_then(|r| r.ok())
                            .and_then(|f| f.get(index)),
                        None,
                    ),
                    _ => (None, None),
                };
                let Some(f) = f else {
                    continue;
                };
                let color = match (f.faint, index.is_some() && index == chosen) {
                    (_, true) => palette.emphasis,
                    (true, false) => palette.border,
                    (false, false) => palette.fg,
                };
                let mut style = label(color);
                if index.is_some() && index == chosen {
                    style = style.add_modifier(Modifier::BOLD);
                }
                let spans = vec![Span::raw("     "), Span::styled(f.name.clone(), style)];
                let place = f.path.as_ref().map(|path| {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                    Span::styled(format!("{}:{}", name.unwrap_or_default(), f.line + 1), dim)
                });
                (spans, place)
            }
            RunRow::Breakpoint(path, index) => {
                let Some(b) = app.run_breakpoint(path, *index) else {
                    continue;
                };
                let icon_color = match (b.enabled, app.breakpoint_placed(path, b.line)) {
                    (false, _) => palette.border,
                    (true, Some(false)) => faint_red,
                    (true, _) => palette.diagnostic_error,
                };
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = path
                    .parent()
                    .and_then(|p| p.strip_prefix(&root).ok())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let text_color = match b.enabled {
                    true => palette.fg,
                    false => palette.border,
                };
                let mut spans = vec![
                    Span::raw("   "),
                    Span::styled(
                        format!("{} ", app.icons.breakpoint(b)),
                        Style::new().fg(icon_color),
                    ),
                    Span::styled(name, label(text_color)),
                ];
                if !folder.is_empty() {
                    spans.push(Span::styled(format!(" {folder}"), dim));
                }
                let what = [&b.log_message, &b.condition, &b.hit_condition]
                    .into_iter()
                    .find(|s| !s.is_empty());
                if let Some(what) = what {
                    spans.push(Span::styled(format!(" {what}"), dim));
                }
                let line = Span::styled((b.line + 1).to_string(), Style::new().fg(palette.accent));
                (spans, Some(line))
            }
        };
        render_row(frame, area, spans, decoration);
        if is_selected && focused {
            underline_row(frame.buffer_mut(), area);
        }
    }
}

/// A value: changed since the last stop in the warning color, bold.
fn value_span(value: &str, changed: bool) -> Span<'static> {
    let palette = theme::palette();
    let style = match changed {
        true => Style::new()
            .fg(palette.diagnostic_warning)
            .add_modifier(Modifier::BOLD),
        false => Style::new().fg(palette.fg),
    };
    Span::styled(value.to_string(), style)
}

/// `spans` from the left, cut short of `decoration`, which ends a column
/// short of the right edge.
fn render_row(frame: &mut Frame, area: Rect, spans: Vec<Span>, decoration: Option<Span>) {
    let width = decoration
        .as_ref()
        .map_or(0, |d| d.content.width() as u16 + 1)
        .min(area.width);
    let label = Rect::new(area.x, area.y, area.width - width, 1);
    frame.render_widget(Line::from(spans), label);
    if let Some(decoration) = decoration {
        let rect = Rect::new(label.right(), area.y, width.saturating_sub(1), 1);
        frame.render_widget(Line::from(decoration), rect);
    }
}
