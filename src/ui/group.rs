//! Editor groups: tabs, breadcrumbs, the welcome page and what each tab
//! shows.

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use unicode_width::UnicodeWidthStr;

use super::{
    cassette,
    diff::{render_diff, render_peek},
    editor_view::{EditorExtras, render_editor},
    find_view::render_find,
    location_peek_view::render_location_peek,
    logo_spans, lsp, markdown_view, settings_view, span_width,
};
use crate::{
    app::{App, DiffButton, Focus, TabHit},
    app::{GroupHit, ScrollbarHit},
    theme,
    workspace::TabDrop,
};

pub(super) fn render_editor_part(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.tabs.clear();
    app.view.tab_bars.clear();
    app.view.breadcrumbs.clear();
    app.view.symbol_crumbs.clear();
    app.view.groups.clear();
    app.view.markdown_pages.clear();
    app.view.split_buttons.clear();
    app.view.tab_borders.clear();
    app.view.scrollbars.clear();
    app.view.editor_body = Rect::default();
    app.view.editor_text = Rect::default();
    app.view.highlight_pending = false;
    app.view.minimap = Rect::default();
    app.view.find_hits.clear();
    // No tab open (Settings counts as one).
    app.view.welcome_animating = false;
    app.view.gliding = false;
    app.view.tapes.clear();
    // Under a maximized panel.
    if area.is_empty() {
        return;
    }
    if app.workspace.active_index().is_none() {
        if app.welcome_hidden {
            return;
        }
        return render_welcome(frame, app, area);
    }
    app.welcome_since = None;
    app.welcome_hidden = false;
    app.tabs_drawn = true;

    // Zoomed: the focused group alone (the others' hits empty, so indices
    // still match groups).
    let focused = app.workspace.focused_group();
    if app.zoomed.is_some() || app.zen {
        for group in 0..app.workspace.group_count() {
            if group == focused {
                render_group(frame, app, group, area);
            } else {
                app.view.groups.push(GroupHit::default());
            }
        }
        set_focused_hit(app, focused);
        join_tab_borders(frame.buffer_mut(), &app.view.tab_borders);
        return;
    }
    // Groups side by side or stacked, divided by a line.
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
    set_focused_hit(app, focused);
    join_tab_borders(frame.buffer_mut(), &app.view.tab_borders);
}

/// The focused group's editor areas, for the editor's mouse and keys.
fn set_focused_hit(app: &mut App, focused: usize) {
    if let Some(hit) = app.view.groups.get(focused).copied() {
        app.view.editor_body = hit.body;
        app.view.editor_text = hit.text;
        app.view.minimap = hit.minimap;
        app.view.minimap_top = hit.minimap_top;
    }
}

/// How far `vcrust.dimUnfocusedGroups` blends text toward the background.
pub const UNFOCUSED_DIM: f32 = 0.3;

/// An editor group: tabs, breadcrumbs, editor. Only the focused group shows
/// find and the cursor; with `vcrust.dimUnfocusedGroups`, the others are
/// dimmed below their tabs (dimmed on their own).
fn render_group(frame: &mut Frame, app: &mut App, group: usize, area: Rect) {
    render_group_content(frame, app, group, area);
    if group != app.workspace.focused_group() && crate::settings::current().dim_unfocused_groups {
        let bar = tab_bar_height(app);
        let below = Rect {
            y: area.y + bar,
            height: area.height.saturating_sub(bar),
            ..area
        };
        dim_area(frame.buffer_mut(), below);
    }
}

/// Text in `area` blended toward each cell's background, which stays.
fn dim_area(buf: &mut ratatui::buffer::Buffer, area: Rect) {
    let palette = theme::palette();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let cell = &mut buf[(x, y)];
            let fg = match cell.fg {
                ratatui::style::Color::Reset => palette.fg,
                fg => fg,
            };
            let bg = match cell.bg {
                ratatui::style::Color::Rgb(..) => cell.bg,
                _ => palette.bg,
            };
            cell.fg = theme::lerp(fg, bg, UNFOCUSED_DIM);
        }
    }
}

/// Rows of a group's tab bar: none with `workbench.editor.showTabs` `none`
/// or in Zen mode; with `vcrust.tabBorder`, the line under the tabs too.
fn tab_bar_height(app: &App) -> u16 {
    let settings = crate::settings::current();
    match settings.show_tabs != "none" && !app.zen {
        true => 1 + u16::from(settings.tab_border),
        false => 0,
    }
}

fn render_group_content(frame: &mut Frame, app: &mut App, group: usize, area: Rect) {
    // `workbench.editor.showTabs`: none hides the bar. Zen mode hides it and
    // the breadcrumbs.
    let bar = tab_bar_height(app);
    let [tabs, breadcrumbs, body] = Layout::vertical([
        Constraint::Length(bar),
        Constraint::Length(u16::from(!app.zen)),
        Constraint::Fill(1),
    ])
    .areas(area);
    if !tabs.is_empty() {
        let [row, border] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(tabs);
        let drawn = render_tabs(frame, app, row, group);
        if !border.is_empty() {
            render_tab_border(frame.buffer_mut(), border, &drawn);
            app.view.tab_borders.push(border);
        }
    }
    // Settings: no breadcrumbs.
    if app.workspace.group_shows_settings(group) {
        let focused = group == app.workspace.focused_group() && app.focus == Focus::Editor;
        settings_view::render_settings(frame, app, breadcrumbs.union(body), focused);
        app.view.groups.push(GroupHit {
            area,
            ..GroupHit::default()
        });
        return;
    }
    // A Markdown preview: the document rendered, no breadcrumbs.
    if app.workspace.group_markdown(group).is_some() {
        let body = breadcrumbs.union(body);
        let lines = markdown_view::render_markdown(frame, app, group, body);
        app.view
            .markdown_pages
            .push((group, body.height as usize, lines));
        app.view.groups.push(GroupHit {
            area,
            ..GroupHit::default()
        });
        return;
    }
    if !breadcrumbs.is_empty() {
        render_breadcrumbs(frame, app, breadcrumbs, group);
    }

    if let Some(kind) = app.workspace.group_diff(group) {
        let focused = group == app.workspace.focused_group() && app.focus == Focus::Editor;
        render_diff(frame, app, group, body, focused);
        // Working tree diff clicks place the cursor via diff rows; staged diffs
        // show none. No gutter hit area.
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
        let document_colors = &app.document_colors;
        let todos = &app.todos;
        let dap = &app.dap;
        let drawn = app.workspace.with_group(group, |ed| {
            let diagnostics = ed.buffer.path().map_or(&[][..], |p| lsp.diagnostics(p));
            let todos = ed
                .buffer
                .path()
                .and_then(|p| todos.get(p))
                .map_or(&[][..], Vec::as_slice);
            let extras = EditorExtras {
                found: None,
                blame: None,
                diagnostics,
                breakpoint_hint: None,
                stopped: dap
                    .frame()
                    .filter(|f| f.path.is_some() && f.path.as_deref() == ed.buffer.path())
                    .map(|f| f.line),
                chosen: dap
                    .chosen_frame()
                    .filter(|f| f.path.is_some() && f.path.as_deref() == ed.buffer.path())
                    .map(|f| f.line),
                placed: ed.buffer.path().and_then(|p| dap.placed(p)),
                todos,
                icons,
                lightbulb: false,
                hints: crate::app::hints_for(inlay_hints, ed),
                colors: crate::app::colors_for(document_colors, ed),
                zen: false,
            };
            render_editor(frame, ed, body, false, extras)
        });
        if let Some(drawn) = drawn {
            app.view.highlight_pending |= drawn.highlight_pending;
            app.view.gliding |= drawn.gliding;
            app.view
                .sticky
                .extend(drawn.sticky.iter().map(|&(row, line)| (row, group, line)));
            app.view.conflict_actions.extend(
                drawn
                    .conflict_actions
                    .iter()
                    .map(|&(rect, line, action)| (rect, group, line, action)),
            );
            app.view
                .scrollbars
                .extend(
                    drawn
                        .scrollbars
                        .iter()
                        .map(|&(area, bar, axis)| ScrollbarHit {
                            group,
                            area,
                            bar,
                            axis,
                        }),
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
    // Find takes its own rows above the text, so it never covers a match.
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
    let focused_group = app.workspace.focused_group();
    if let Some(ed) = app.workspace.active_mut() {
        let found = if find.visible {
            let current = find.current(ed);
            Some((find.matches(ed), current))
        } else {
            None
        };
        let diagnostics = ed.buffer.path().map_or(&[][..], |p| app.lsp.diagnostics(p));
        let todos = ed
            .buffer
            .path()
            .and_then(|p| app.todos.get(p))
            .map_or(&[][..], Vec::as_slice);
        let extras = EditorExtras {
            found,
            blame: blame.as_deref(),
            diagnostics,
            breakpoint_hint: app.breakpoint_hover,
            stopped: app
                .dap
                .frame()
                .filter(|f| f.path.is_some() && f.path.as_deref() == ed.buffer.path())
                .map(|f| f.line),
            chosen: app
                .dap
                .chosen_frame()
                .filter(|f| f.path.is_some() && f.path.as_deref() == ed.buffer.path())
                .map(|f| f.line),
            placed: ed.buffer.path().and_then(|p| app.dap.placed(p)),
            todos,
            icons: app.icons,
            lightbulb,
            hints: crate::app::hints_for(&app.inlay_hints, ed),
            colors: crate::app::colors_for(&app.document_colors, ed),
            zen: app.zen,
        };
        let drawn = render_editor(frame, ed, body, focused, extras);
        app.view.highlight_pending |= drawn.highlight_pending;
        app.view.gliding |= drawn.gliding;
        app.view
            .sticky
            .extend(drawn.sticky.iter().map(|&(row, line)| (row, group, line)));
        app.view.lightbulb = drawn.lightbulb;
        app.view.inlays.extend(&drawn.inlays);
        app.view.code_lenses.extend(
            drawn
                .lenses
                .iter()
                .map(|&(rect, index)| (rect, group, index)),
        );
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
        if let Some(peek) = &mut app.location_peek
            && group == focused_group
            && let Some(drawn) =
                render_location_peek(frame, app.icons, peek, ed, drawn.body, drawn.text)
        {
            app.view.location_peek = drawn.area;
            app.view.location_peek_hits = drawn.hits;
            app.view.highlight_pending |= drawn.pending;
        }
        app.view
            .scrollbars
            .extend(
                drawn
                    .scrollbars
                    .iter()
                    .map(|&(area, bar, axis)| ScrollbarHit {
                        group,
                        area,
                        bar,
                        axis,
                    }),
            );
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

/// Where a dragged tab would land: a bar where it goes among the tabs, and the
/// group it moves into (or the half a split takes) tinted, as the explorer's
/// drop folder.
pub(super) fn render_tab_drop(frame: &mut Frame, app: &App) {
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
struct DrawnTabs {
    separators: Vec<u16>,
    active: Option<Rect>,
}

/// `vcrust.tabBorder`: a line under the tabs, the separators joined to it,
/// open under the active tab as a folder's front tab.
fn render_tab_border(buf: &mut ratatui::buffer::Buffer, row: Rect, drawn: &DrawnTabs) {
    let border = theme::palette().border;
    let set = super::border_set();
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
        buf[(x, y)].set_symbol(super::status::stroke_symbol([up, false, left, right], &set));
    }
    if let Some(gap) = gap {
        for x in gap.filter(|&x| x < row.right()) {
            buf[(x, y)].set_symbol(" ");
        }
    }
}

/// A tab border's ends joined to the lines it meets: the sidebar's edge and
/// the lines between groups (the outer frame joins itself).
fn join_tab_borders(buf: &mut ratatui::buffer::Buffer, borders: &[Rect]) {
    let set = super::border_set();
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
            let reaches = super::status::strokes(buf[(line, row.y)].symbol())
                .is_some_and(|strokes| strokes[reaching]);
            if !reaches {
                continue;
            }
            let cell = &mut buf[(x, row.y)];
            if let Some(mut strokes) = super::status::strokes(cell.symbol())
                && (strokes[0] || strokes[1])
            {
                strokes[stroke] = true;
                cell.set_symbol(super::status::stroke_symbol(strokes, &set));
            }
        }
    }
}

fn render_tabs(frame: &mut Frame, app: &mut App, area: Rect, group: usize) -> DrawnTabs {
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
        // Diff buttons, right to left: inline, open file, next and previous
        // change; history for tracked files.
        let mut right = button.x;
        // Right to left.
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
            super::underline_row(frame.buffer_mut(), tab_area);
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

/// Clickable breadcrumbs for the active file: folders purple, file white with
/// icon.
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
        // Hide Windows' `\\?\` prefix.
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

    // Then the symbols at the cursor.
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

/// No tab open: the cassette (or logo) over the start keys.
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
    // Read the shelf when the page appears; after the last tab closed, eject:
    // the cassette slides in (`vcrust.ejectAnimation`).
    if app.welcome_since.is_none() {
        app.welcome_recent = app.recent_folders();
        app.welcome_slid = std::mem::take(&mut app.tabs_drawn)
            && crate::settings::current().eject_animation
            && !cassette::still();
    }
    let shown = app
        .welcome_recent
        .len()
        .min(crate::settings::current().recent_folders as usize);
    let since = *app.welcome_since.get_or_insert_with(Instant::now);
    // By room: cassette over shelf, beside it, logo over it, cassette alone,
    // logo alone.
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
    // Art and shelf positions.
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
        // Still: rewound.
        let still = cassette::still();
        let elapsed = since.elapsed();
        let tape = cassette::Tape::at(if still {
            Duration::ZERO
        } else {
            cassette::tape_time(elapsed, app.welcome_slid)
        });
        match cassette::slide_left(elapsed).filter(|_| app.welcome_slid) {
            // From just above the editor down to its place.
            Some(left) => {
                let way = top.y - area.y + ch;
                let up = (way as f32 * left).round() as u16;
                cassette::render_clipped(frame.buffer_mut(), (art_x, top.y), up, tape, area);
            }
            None => cassette::render(frame.buffer_mut(), (art_x, top.y), tape),
        }
        app.view.welcome_animating = !still;
    }
    frame.render_widget(Paragraph::new(keys).centered(), below);
}
