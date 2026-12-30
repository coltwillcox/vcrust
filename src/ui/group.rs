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

mod breadcrumbs;
mod tabs;
mod welcome;

use breadcrumbs::*;
pub(super) use tabs::render_tab_drop;
use tabs::*;
use welcome::*;

pub(super) fn render_editor_part(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.tabs.clear();
    app.view.tab_bars.clear();
    app.view.breadcrumbs.clear();
    app.view.symbol_crumbs.clear();
    app.view.groups.clear();
    app.view.markdown_pages.clear();
    app.view.split_buttons.clear();
    app.view.nav_arrows.clear();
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

    let blame = app
        .blame_text()
        .filter(|_| !crate::settings::current().blame_in_status_bar())
        .map(str::to_owned);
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
            app.view.location_peek_spinning = drawn.spinning;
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
