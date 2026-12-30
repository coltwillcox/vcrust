//! A group's tab bar, and where a dragged tab would land.

use super::*;

/// Where a dragged tab would land: a bar where it goes among the tabs, and the
/// group it moves into (or the half a split takes) tinted, as the explorer's
/// drop folder.
pub(in crate::ui) fn render_tab_drop(frame: &mut Frame, app: &App) {
    let Some(drop) = app.tab_drop else {
        return;
    };
    let palette = theme::palette();
    let tint = Style::new().bg(theme::lerp(palette.bg, palette.border, 0.45));
    let view = &app.view;
    let buf = frame.buffer_mut();
    match drop {
        TabDrop::Tabs { group, index } => {
            let Some(bar) = view.tab_bars.iter().find(|b| b.group == group) else {
                return;
            };
            let tabs: Vec<_> = view.tabs.iter().filter(|t| t.group == group).collect();
            let x = match tabs.iter().find(|t| t.index == index) {
                Some(tab) => Some(tab.area.x),
                None => tabs
                    .iter()
                    .find(|t| t.index + 1 == index)
                    .map(|t| t.area.right().saturating_sub(1)),
            };
            if let Some(x) = x.filter(|&x| x < bar.area.right()) {
                buf[(x, bar.area.y)].set_symbol("▌").set_fg(palette.accent);
            }
            // From another group: that one tinted below its tabs.
            let from = app.tab_drag.map(|(from, ..)| from);
            if from != Some(group)
                && let Some(hit) = view.groups.get(group)
            {
                let below = Rect::new(
                    hit.area.x,
                    bar.area.bottom(),
                    hit.area.width,
                    hit.area.bottom().saturating_sub(bar.area.bottom()),
                );
                buf.set_style(below, tint);
            }
        }
        TabDrop::Split {
            group,
            after,
            stacked,
        } => {
            let Some(area) = view.groups.get(group).map(|hit| hit.area) else {
                return;
            };
            let half = match (stacked, after) {
                (false, false) => Rect::new(area.x, area.y, area.width / 2, area.height),
                (false, true) => Rect::new(
                    area.x + area.width / 2,
                    area.y,
                    area.width - area.width / 2,
                    area.height,
                ),
                (true, false) => Rect::new(area.x, area.y, area.width, area.height / 2),
                (true, true) => Rect::new(
                    area.x,
                    area.y + area.height / 2,
                    area.width,
                    area.height - area.height / 2,
                ),
            };
            buf.set_style(half, tint);
        }
    }
}

/// Tab labels: file name, plus dimmed parent when names clash.
fn tab_labels(app: &App, group: usize) -> Vec<(String, Option<String>)> {
    let all = app.workspace.docs();
    let docs: Vec<Option<&crate::editor::Editor>> = app
        .workspace
        .group_tabs(group)
        .into_iter()
        .map(|doc| doc.map(|doc| &all[doc]))
        .collect();
    // No document: a commit file, a Markdown preview or Settings.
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
                (None, None) => match app.workspace.tab_markdown(group, tab) {
                    Some(doc) => format!("Preview {}", all[doc].buffer.name()),
                    None => "Settings".into(),
                },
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
            // Diff tab: `main.rs (Working Tree)`.
            let name = match app.workspace.tab_diff(group, tab) {
                Some(kind) => format!("{name} ({})", kind.label()),
                None => name.clone(),
            };
            (name, description)
        })
        .collect()
}

/// The tab bar: the active tab bold behind a tape marker, `▶` or `●` while
/// unsaved as the status bar's badge, between separators in the badge
/// gradient's colors; purple separators, a dot for unsaved tabs.
/// Where a tab bar drew its separators and the active tab.
#[derive(Default)]
pub(super) struct DrawnTabs {
    separators: Vec<u16>,
    active: Option<Rect>,
}

/// `vcrust.tabBorder`: a line under the tabs, the separators joined to it,
/// open under the active tab as a folder's front tab.
pub(super) fn render_tab_border(buf: &mut ratatui::buffer::Buffer, row: Rect, drawn: &DrawnTabs) {
    let border = theme::palette().border;
    let set = crate::ui::border_set();
    let y = row.y;
    for x in row.left()..row.right() {
        buf[(x, y)].set_symbol("─").set_fg(border);
    }
    let gap = drawn.active.map(|tab| tab.left()..tab.right());
    for &x in &drawn.separators {
        let (up, left, right) = match &gap {
            // Left of the active tab: the line comes from the left only.
            Some(gap) if x + 1 == gap.start => (true, true, false),
            Some(gap) if x == gap.end => (true, false, true),
            _ => (true, true, true),
        };
        buf[(x, y)].set_symbol(crate::ui::status::stroke_symbol(
            [up, false, left, right],
            &set,
        ));
    }
    if let Some(gap) = gap {
        for x in gap.filter(|&x| x < row.right()) {
            buf[(x, y)].set_symbol(" ");
        }
    }
}

/// A tab border's ends joined to the lines it meets: the sidebar's edge and
/// the lines between groups (the outer frame joins itself).
pub(super) fn join_tab_borders(buf: &mut ratatui::buffer::Buffer, borders: &[Rect]) {
    let set = crate::ui::border_set();
    let area = buf.area;
    for row in borders {
        // [up, down, left, right]: the line comes from the right of the cell
        // left of it, and from the left of the cell right of it, where it
        // isn't open (the active tab at that end).
        let ends = [
            row.x.checked_sub(1).map(|x| (x, 3, row.x, 2)),
            Some((row.right(), 2, row.right().saturating_sub(1), 3))
                .filter(|&(x, ..)| x < area.right()),
        ];
        for (x, stroke, line, reaching) in ends.into_iter().flatten() {
            if !area.contains((x, row.y).into()) || row.is_empty() {
                continue;
            }
            let reaches = crate::ui::status::strokes(buf[(line, row.y)].symbol())
                .is_some_and(|strokes| strokes[reaching]);
            if !reaches {
                continue;
            }
            let cell = &mut buf[(x, row.y)];
            if let Some(mut strokes) = crate::ui::status::strokes(cell.symbol())
                && (strokes[0] || strokes[1])
            {
                strokes[stroke] = true;
                cell.set_symbol(crate::ui::status::stroke_symbol(strokes, &set));
            }
        }
    }
}

pub(super) fn render_tabs(frame: &mut Frame, app: &mut App, area: Rect, group: usize) -> DrawnTabs {
    let mut drawn = DrawnTabs::default();
    // Split button at the right end.
    let area = if area.width > 12 {
        let label = app.icons.split();
        let width = label.width() as u16 + 2;
        let button = Rect::new(area.right() - width, area.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label} "), Style::new().fg(theme::palette().fg)),
            button,
        );
        app.view.split_buttons.push((button, group));
        let mut right = button.x;
        // Back and forward, dim with nowhere to go: by the split button, so
        // they stay put as the tabs change. Few cells: the tabs keep them.
        if area.width > 24 {
            for forward in [true, false] {
                let label = app.icons.nav_arrow(forward);
                let color = match app.navigation.can_go(forward) {
                    true => theme::palette().fg,
                    false => theme::palette().muted,
                };
                let width = label.width() as u16 + 2;
                right -= width;
                let rect = Rect::new(right, area.y, width, 1);
                frame.render_widget(
                    Span::styled(format!(" {label} "), Style::new().fg(color)),
                    rect,
                );
                app.view.nav_arrows.push((rect, group, forward));
            }
        }
        // Diff buttons, right to left: inline, open file, next and previous
        // change; history for tracked files.
        let editor = app.workspace.group_editor(group);
        let mut kinds = Vec::new();
        if app.workspace.group_diff(group).is_some() {
            kinds.extend([
                DiffButton::ToggleInline,
                DiffButton::OpenFile,
                DiffButton::NextChange,
                DiffButton::PreviousChange,
            ]);
        } else if app.workspace.group_markdown(group).is_some() {
            kinds.push(DiffButton::PreviewSource);
        } else {
            if editor.is_some_and(|ed| ed.language() == "Markdown") {
                kinds.push(DiffButton::Preview);
            }
            if app.git.has_repo() && editor.is_some_and(|ed| ed.git_base().is_some()) {
                kinds.push(DiffButton::History);
            }
        }
        {
            for kind in kinds {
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
        // Tabs end at the buttons.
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
        let dirty = doc.is_some_and(|doc| doc.buffer.is_dirty());
        // The active tab's marker: lit in the focused group, quiet in others.
        let mut spans = vec![match is_active {
            true => Span::styled(
                if dirty { "●" } else { "▶" },
                Style::new().fg(match focused_group {
                    true => theme::palette().emphasis,
                    false => theme::palette().border,
                }),
            ),
            false => Span::raw(" "),
        }];
        // A commit file or a preview: the file's icon; Settings: the gear.
        let file = app.workspace.tab_commit(group, i).is_some()
            || app.workspace.tab_markdown(group, i).is_some();
        if doc.is_none() && !file {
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
        } else if crate::settings::current().dim_inactive_tabs {
            Style::new().fg(dimmed_tab_color())
        } else {
            Style::new().fg(theme::palette().fg)
        };
        // Previews in italics.
        if app.workspace.tab_preview(group, i) {
            name_style = name_style.add_modifier(Modifier::ITALIC);
        }
        // Deleted: struck through.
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
        // The active tab's marker shows it unsaved: its close button stays.
        spans.push(match (dirty, is_active) {
            (_, true) => Span::styled("×", Style::new().fg(theme::palette().fg)),
            (true, false) => Span::styled("●", Style::new().fg(theme::palette().accent)),
            (false, false) => Span::raw(" "),
        });
        spans.push(Span::raw(" "));
        tabs.push((spans, close_offset));
    }

    // Scroll to show the active tab, unless the wheel moved since. `single`
    // shows only the active one: the others take no room.
    let single = crate::settings::current().show_tabs == "single";
    let widths: Vec<u16> = tabs
        .iter()
        .enumerate()
        .map(|(i, (spans, _))| match single && active != Some(i) {
            true => 0,
            false => span_width(spans) + 1,
        })
        .collect();
    // Overflowing: arrows at both ends.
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
    let shown = |i: &(usize, _)| !single || active == Some(i.0);
    for (i, (spans, close_offset)) in tabs.into_iter().enumerate().skip(first).filter(shown) {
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
        if active == Some(i) {
            drawn.active = Some(tab_area);
        }
        // `vcrust.activeTabGradient`: underlined as the sidebar's selected row.
        if focused_group && active == Some(i) && crate::settings::current().active_tab_gradient {
            crate::ui::underline_row(frame.buffer_mut(), tab_area);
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
            drawn.separators.push(x);
            x += 1;
        }
    }
    // Bright when tabs are hidden that way.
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
    drawn
}

/// `vcrust.dimInactiveTabs`: the text color faded toward the background, or
/// the quiet border color where colors can't be mixed.
fn dimmed_tab_color() -> ratatui::style::Color {
    let palette = theme::palette();
    match theme::lerp(palette.fg, palette.bg, 0.45) {
        color if color == palette.fg => palette.border,
        color => color,
    }
}
