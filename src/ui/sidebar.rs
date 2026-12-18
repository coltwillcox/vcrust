//! The activity bar and the sidebar's Explorer, Search and Bookmarks views.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Borders,
};
use unicode_width::UnicodeWidthStr;

use super::{
    gradient_spans, label_style, purple_border, render_list_row, sidebar_title_style, underline_row,
};
use super::{lsp, popups::render_field, scm_view::render_source_control};
use crate::{
    app::{App, Focus},
    find::Button,
    git::ChangeKind,
    icons::Activity,
    search::Row,
    theme,
};

use crate::layout::ActivityBarSize;

/// An activity bar entry: a view, the views that did not fit, or the gear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityHit {
    View(Activity),
    /// `⋯`: the views with no room, in a menu.
    More,
    Manage,
}

/// What the bar shows: each slot's first row and what is in it, the views
/// with no room, and the gear's slot's first row.
pub struct BarLayout {
    pub slots: Vec<(u16, ActivityHit)>,
    pub hidden: Vec<Activity>,
    pub gear: Option<u16>,
}

/// A view's slot's first row.
fn view_top(area: Rect, index: usize, bar: ActivityBarSize) -> u16 {
    area.y + index as u16 * bar.pitch
}

/// The bar's slots. The gear keeps the bar's last rows while a view's slot
/// fits above it too (it is the way to Settings); the views go above it,
/// each sharing an edge with the next. With no room for them all the last
/// slot is `⋯`, and the open view, were it past it, takes the slot before.
pub fn bar_layout(area: Rect, open: Option<Activity>) -> BarLayout {
    let bar = ActivityBarSize::current();
    let gear = manage_row(area).map(|row| row - bar.icon_row);
    let fits = |k: usize| match gear {
        _ if k == 0 => true,
        // The last view's slot down to the gear's top edge, which it shares.
        Some(gear) => view_top(area, k, bar) <= gear,
        // No gear: as many as show their icon.
        None => view_top(area, k - 1, bar) + bar.icon_row < area.bottom(),
    };
    let all = Activity::ALL;
    let room = (0..=all.len()).rev().find(|&k| fits(k)).unwrap_or(0);
    let mut shown: Vec<Activity> = match room >= all.len() {
        true => all.to_vec(),
        false => all[..room.saturating_sub(1)].to_vec(),
    };
    if room < all.len()
        && room >= 2
        && let Some(open) = open
        && !shown.contains(&open)
    {
        shown.pop();
        shown.push(open);
    }
    let hidden: Vec<Activity> = all.into_iter().filter(|a| !shown.contains(a)).collect();
    let mut slots: Vec<(u16, ActivityHit)> = shown
        .into_iter()
        .enumerate()
        .map(|(i, a)| (view_top(area, i, bar), ActivityHit::View(a)))
        .collect();
    if !hidden.is_empty() && room > 0 {
        slots.push((view_top(area, slots.len(), bar), ActivityHit::More));
    }
    BarLayout {
        slots,
        hidden,
        gear,
    }
}

/// The gear's row, in the middle of its slot (the bar's last rows), if
/// there is room for it and a view.
pub fn manage_row(area: Rect) -> Option<u16> {
    let bar = ActivityBarSize::current();
    let top = area.bottom().checked_sub(bar.slot)?;
    (top >= view_top(area, 1, bar)).then_some(top + bar.icon_row)
}

/// Activity bar entry at `at`, `open` the open view (which changes the
/// slots when they overflow).
pub fn activity_at(area: Rect, at: Position, open: Option<Activity>) -> Option<ActivityHit> {
    let layout = bar_layout(area, open);
    if let Some(top) = layout.gear
        && (top..area.bottom()).contains(&at.y)
    {
        return Some(ActivityHit::Manage);
    }
    let bar = ActivityBarSize::current();
    let offset = at.y.checked_sub(area.y)?;
    // A shared edge goes to the slot below; the last slot's bottom edge to it.
    let last = layout.slots.len().checked_sub(1)?;
    let index = match (offset / bar.pitch) as usize {
        i if i <= last => i,
        _ if offset < last as u16 * bar.pitch + bar.slot => last,
        _ => return None,
    };
    Some(layout.slots[index].1)
}

/// Active view icon yellow and boxed in the badge gradient, the one under the
/// mouse boxed in the border color, others magenta. Source Control shows its
/// change count at the icon's bottom-right corner, Bookmarks how many.
pub(super) fn render_activity_bar(frame: &mut Frame, app: &App, area: Rect) {
    let bar = ActivityBarSize::current();
    frame.render_widget(purple_border(Borders::RIGHT), area);
    let sidebar_shown = app.view.areas.sidebar.is_some();
    let layout = bar_layout(area, app.open_view());
    // Boxes go over the icons' rows, drawn after them: the hovered one's, the
    // gear's, then the open view's, whose colors win on a shared edge.
    let hover_top = match app.activity_hover {
        Some(ActivityHit::Manage) => layout.gear,
        Some(hit) => layout.slots.iter().find(|s| s.1 == hit).map(|s| s.0),
        None => None,
    };
    let mut gear_top = None;
    let mut active_top = None;
    // Gear: yellow and boxed while its menu is open, as an open view.
    if let Some(top) = layout.gear {
        let y = top + bar.icon_row;
        let open = app.menu.as_ref().is_some_and(|menu| menu.anchor.is_none());
        let style = if open {
            Style::new()
                .fg(theme::palette().emphasis)
                .add_modifier(Modifier::BOLD)
        } else if app.activity_hover == Some(ActivityHit::Manage) {
            Style::new().fg(theme::palette().fg)
        } else {
            Style::new().fg(theme::palette().accent)
        };
        let icon = Span::styled(app.icons.manage(), style);
        let line = Line::from(vec![Span::raw(" ".repeat(bar.icon_col as usize)), icon]);
        frame.render_widget(line, Rect::new(area.x, y, area.width.saturating_sub(1), 1));
        if bar.labels {
            render_activity_label(frame, area, y + 1, "Manage", style);
        }
        if open {
            gear_top = Some(top);
        }
    }
    // Source Control's change count and the bookmarks', drawn over the
    // boxes: their row may be the next view's top edge.
    let mut badges = Vec::new();
    let count_of = |activity| match activity {
        Activity::SourceControl => app.git.snapshot.change_count(),
        Activity::Bookmarks => app.bookmark_counts().0,
        Activity::Run => app.debugging() as usize,
        _ => 0,
    };
    for (i, &(top, hit)) in layout.slots.iter().enumerate() {
        let y = top + bar.icon_row;
        if y >= area.bottom() {
            break;
        }
        let active = sidebar_shown && hit == ActivityHit::View(app.sidebar_view);
        let hovered = app.activity_hover == Some(hit);
        let style = if active {
            Style::new()
                .fg(theme::palette().emphasis)
                .add_modifier(Modifier::BOLD)
        } else if hovered {
            Style::new().fg(theme::palette().fg)
        } else {
            Style::new().fg(theme::palette().accent)
        };
        // `⋯` marks a hidden view's badge with a dot.
        let (icon, label, badge) = match hit {
            ActivityHit::View(activity) => {
                let count = count_of(activity);
                let text = match count {
                    0 => None,
                    // Debugging: a dot.
                    _ if activity == Activity::Run => Some("●".to_owned()),
                    100.. => Some("99+".to_owned()),
                    n => Some(n.to_string()),
                };
                (app.icons.activity(activity), activity_label(activity), text)
            }
            _ => {
                let any = layout.hidden.iter().any(|&a| count_of(a) > 0);
                (app.icons.more(), "More", any.then(|| "●".to_owned()))
            }
        };
        let line = Line::from(vec![
            Span::raw(" ".repeat(bar.icon_col as usize)),
            Span::styled(icon, style),
        ]);
        frame.render_widget(line, Rect::new(area.x, y, area.width.saturating_sub(1), 1));
        if bar.labels {
            render_activity_label(frame, area, y + 1, label, style);
        }
        if active {
            active_top = Some(top);
        }

        if let Some(text) = badge
            && y + 1 < area.bottom()
        {
            // At the icon's bottom-right corner, moved left as far as it
            // must (short of a box's corner, set into its edge: its own, or
            // the view's below, which shares it); with labels under the icons,
            // beside it.
            let inner = area.width.saturating_sub(1);
            let below_open = !bar.labels
                && sidebar_shown
                && layout.slots.get(i + 1).map(|s| s.1)
                    == Some(ActivityHit::View(app.sidebar_view));
            let boxed = (active || below_open) && bar.slot >= 3;
            let end = if boxed {
                inner.saturating_sub(1)
            } else {
                inner
            };
            let width = (text.width() as u16).min(end);
            let (x, row) = if bar.labels {
                ((bar.icon_col + 2).min(end - width), y)
            } else {
                ((bar.icon_col + 1).min(end - width), y + 1)
            };
            badges.push((text, Rect::new(area.x + x, row, width, 1)));
        }
    }
    let buf = frame.buffer_mut();
    if let Some(top) = hover_top {
        render_activity_box(buf, area, top, bar, Some(theme::palette().border));
    }
    for top in [gear_top, active_top].into_iter().flatten() {
        render_activity_box(buf, area, top, bar, None);
    }
    for (text, rect) in badges {
        frame.render_widget(
            Line::from(gradient_spans(
                &text,
                &theme::palette().badge_gradient(),
                true,
            )),
            rect,
        );
    }
}

/// `label` centered on row `y` inside the box's sides, in `style` unbolded.
fn render_activity_label(frame: &mut Frame, area: Rect, y: u16, label: &str, style: Style) {
    if y >= area.bottom() {
        return;
    }
    let room = area.width.saturating_sub(2);
    let x = 1 + room.saturating_sub(label.width() as u16) / 2;
    frame.render_widget(
        Line::styled(label.to_string(), style.remove_modifier(Modifier::BOLD)),
        Rect::new(area.x + x, y, room.min(label.width() as u16), 1),
    );
}

/// The word under a view's icon in the wide bar.
fn activity_label(activity: Activity) -> &'static str {
    match activity {
        Activity::Explorer => "Files",
        Activity::Search => "Search",
        Activity::SourceControl => "Git",
        Activity::Outline => "Outline",
        Activity::Bookmarks => "Marks",
        Activity::Run => "Debug",
    }
}

/// A box around a whole slot from `top`: in `color`, or for the open view as
/// `vcrust.activeIconBorder` says ([`ActiveBorder`]). A slot too low
/// (compact) or cut off by the bar's end brackets the icon instead.
fn render_activity_box(
    buf: &mut ratatui::buffer::Buffer,
    area: Rect,
    top: u16,
    bar: ActivityBarSize,
    color: Option<ratatui::style::Color>,
) {
    let border = match color {
        Some(color) => ActiveBorder::Across(vec![color]),
        None => ActiveBorder::current(),
    };
    let (stops, clockwise) = match &border {
        ActiveBorder::None => return,
        ActiveBorder::Across(stops) => (stops.as_slice(), false),
        ActiveBorder::Clockwise(stops) => (stops.as_slice(), true),
    };
    let rect = Rect::new(area.x, top, area.width.saturating_sub(1), bar.slot);
    // Compact, or cut off by the bar's end: brackets round the icon.
    if bar.slot < 3 || rect.bottom() > area.bottom() {
        let y = top + bar.icon_row;
        if y < area.bottom() {
            for (i, (x, symbol)) in [(bar.icon_col - 1, "["), (bar.icon_col + 1, "]")]
                .into_iter()
                .enumerate()
            {
                buf[(area.x + x, y)]
                    .set_symbol(symbol)
                    .set_fg(theme::gradient(stops, i as f32));
            }
        }
        return;
    }
    if rect.width < 2 {
        return;
    }
    let set = super::border_set();
    let (w, h) = (rect.width, rect.height);
    // Clockwise: top, right, bottom, left.
    let mut cells = Vec::with_capacity(2 * (w + h) as usize);
    cells.extend((0..w).map(|x| (x, 0)));
    cells.extend((1..h).map(|y| (w - 1, y)));
    cells.extend((0..w - 1).rev().map(|x| (x, h - 1)));
    cells.extend((1..h - 1).rev().map(|y| (0, y)));
    let widest = (w - 1).max(1) as f32;
    let last = (cells.len() - 1).max(1) as f32;
    for (i, &(x, y)) in cells.iter().enumerate() {
        let symbol = match (x, y) {
            (0, 0) => set.top_left,
            (x, 0) if x == w - 1 => set.top_right,
            (0, y) if y == h - 1 => set.bottom_left,
            (x, y) if x == w - 1 && y == h - 1 => set.bottom_right,
            (_, 0) => set.horizontal_top,
            (_, y) if y == h - 1 => set.horizontal_bottom,
            (0, _) => set.vertical_left,
            _ => set.vertical_right,
        };
        // On a neighbor's edge (the gear's box), joined to it.
        let cell = &mut buf[(rect.x + x, rect.y + y)];
        let symbol = match (
            super::status::strokes(cell.symbol()),
            super::status::strokes(symbol),
        ) {
            (Some(old), Some(new)) => {
                super::status::stroke_symbol(std::array::from_fn(|k| old[k] || new[k]), &set)
            }
            _ => symbol,
        };
        let t = match clockwise {
            true => i as f32 / last,
            false => x as f32 / widest,
        };
        cell.set_symbol(symbol).set_fg(theme::gradient(stops, t));
    }
}

/// How the open view's box is drawn.
enum ActiveBorder {
    /// No box.
    None,
    /// A gradient from left to right.
    Across(Vec<ratatui::style::Color>),
    /// A gradient clockwise from the top-left corner.
    Clockwise(Vec<ratatui::style::Color>),
}

impl ActiveBorder {
    /// `vcrust.activeIconBorder`, in the theme's colors.
    fn current() -> Self {
        let palette = theme::palette();
        match crate::settings::current().active_icon_border.as_str() {
            "badge" => Self::Clockwise(palette.badge_gradient().to_vec()),
            "plain" => Self::Across(vec![palette.border]),
            "accent" => Self::Across(vec![palette.accent]),
            "none" => Self::None,
            // `gradient`: as the Synthwave x Fluoromachine CSS boxes it.
            _ => Self::Across(palette.border_gradient().to_vec()),
        }
    }
}

/// The Bookmarks view: each file with how many, under it each bookmark's
/// line number and text. Unfocused, it follows the cursor onto a bookmark.
fn render_bookmarks(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    let focused = app.focus == Focus::Sidebar;
    frame.render_widget(
        Line::styled(" BOOKMARKS", sidebar_title_style(focused)),
        title,
    );
    app.view.sidebar_list = list;
    let rows = app.bookmark_rows();
    if rows.is_empty() {
        frame.render_widget(
            ratatui::widgets::Paragraph::new(
                " No bookmarks yet: Ctrl+Alt+B marks the cursor's line.",
            )
            .style(Style::new().fg(theme::palette().border))
            .wrap(ratatui::widgets::Wrap { trim: false }),
            list,
        );
        return;
    }
    app.view.hover_lists.push(list);
    if !focused && let Some(row) = app.bookmark_cursor_row() {
        app.bookmark_list.selected = row;
    }
    let total = rows.len();
    let height = list.height as usize;
    let view = &mut app.bookmark_list;
    view.selected = view.selected.min(total - 1);
    if view.selected < view.scroll {
        view.scroll = view.selected;
    } else if height > 0 && view.selected >= view.scroll + height {
        view.scroll = view.selected + 1 - height;
    }
    view.scroll = view.scroll.min(total.saturating_sub(height));
    let (selected, scroll) = (view.selected, view.scroll);
    // Line numbers as wide as the widest.
    let width = rows
        .iter()
        .filter_map(|row| match row {
            crate::app::BookmarkRow::Mark(_, line) => Some((line + 1).to_string().len()),
            _ => None,
        })
        .max()
        .unwrap_or(1);
    let root = app.workspace.root().to_path_buf();
    let palette = theme::palette();
    for (i, row) in rows.iter().enumerate().skip(scroll).take(height) {
        let y = list.y + (i - scroll) as u16;
        let line_area = Rect::new(list.x, y, list.width, 1);
        let is_selected = i == selected;
        let (spans, decoration) = match row {
            crate::app::BookmarkRow::File(path, count) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = path
                    .parent()
                    .and_then(|p| p.strip_prefix(&root).ok())
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                let mut spans = vec![Span::raw(" ")];
                if let Some(icon) = app.icons.file(&name) {
                    spans.push(Span::styled(
                        format!("{} ", icon.glyph),
                        Style::new().fg(icon.color),
                    ));
                }
                spans.push(Span::styled(
                    name,
                    label_style(is_selected, focused, palette.fg),
                ));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(palette.border),
                    ));
                }
                if app.bookmark_file_gone(path) {
                    let style = Style::new().fg(palette.diagnostic_error);
                    spans.push(Span::styled(" deleted", style));
                }
                let count = Span::styled(count.to_string(), Style::new().fg(palette.accent));
                (spans, Some(count))
            }
            crate::app::BookmarkRow::Mark(path, line) => {
                let text = app.bookmark_text(path, *line);
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(
                        format!("{:>width$} ", line + 1),
                        Style::new().fg(palette.accent),
                    ),
                    Span::styled(
                        text.trim().to_string(),
                        label_style(is_selected, focused, palette.fg),
                    ),
                ];
                (spans, None)
            }
        };
        render_list_row(frame, line_area, spans, decoration);
        if is_selected && focused {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}

pub(super) fn render_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = purple_border(Borders::RIGHT);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match app.sidebar_view {
        Activity::SourceControl => render_source_control(frame, app, inner),
        Activity::Search => render_search(frame, app, inner),
        Activity::Outline => lsp::render_outline(frame, app, inner),
        Activity::Bookmarks => render_bookmarks(frame, app, inner),
        Activity::Run => super::run_view::render_run(frame, app, inner),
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
    app.view.hover_lists.push(tree);

    let focused = app.focus == Focus::Sidebar;
    let icons = app.icons;
    frame.render_widget(
        Line::styled(" EXPLORER", sidebar_title_style(focused)),
        title,
    );
    // New File, New Folder, Collapse.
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
        // Indent guides.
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

        // Git colors names; ignored ones are grey.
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
        // Drop target highlight.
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
        // Selected row: yellow label, gradient underline.
        if is_selected && focused {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}

/// The Search view: query with toggles, count, then files with their matches.
fn render_search(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, input, replace_row, info, list] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::from(app.search.replacing)),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    app.view.sidebar_list = list;
    app.view.hover_lists.push(list);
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

    // Refresh, Clear and Collapse All; faint when inactive.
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

    // The chevron showing the replace input, then the query with toggles at
    // its right end.
    let chevron = Rect::new(input.x, input.y, 1, 1 + replace_row.height);
    frame.render_widget(
        Span::styled(
            icons.chevron(search.replacing),
            Style::new().fg(theme::palette().fg),
        ),
        Rect::new(input.x, input.y, 1, 1),
    );
    app.view.search_hits.push((chevron, Button::ToggleReplace));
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
        input.x + 2,
        input.y,
        input.width.saturating_sub(3 + toggles_width),
        1,
    );
    let input_style = Style::new().bg(theme::lerp(
        theme::palette().bg,
        theme::palette().border,
        0.15,
    ));
    frame.buffer_mut().set_style(
        Rect::new(input.x + 2, input.y, input.width.saturating_sub(2), 1),
        input_style,
    );
    let in_input = focused && search.in_input && !(search.replacing && search.in_replace);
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

    // The replacement, with Replace All at its right end.
    if search.replacing && replace_row.height > 0 {
        let label = icons.find_button(Button::ReplaceAll);
        let button_width = label.width() as u16 + 1;
        let field = Rect::new(
            replace_row.x + 2,
            replace_row.y,
            replace_row.width.saturating_sub(3 + button_width),
            1,
        );
        frame.buffer_mut().set_style(
            Rect::new(
                replace_row.x + 2,
                replace_row.y,
                replace_row.width.saturating_sub(2),
                1,
            ),
            input_style,
        );
        let in_replace = focused && search.in_input && search.in_replace;
        if search.replacement.text.is_empty() {
            frame.render_widget(
                Span::styled("Replace", Style::new().fg(theme::palette().border)),
                field,
            );
            if in_replace {
                frame.set_cursor_position((field.x, field.y));
            }
        } else {
            render_field(frame, &search.replacement, field, in_replace);
        }
        app.view.search_hits.push((field, Button::ReplaceInput));
        let has_results = !search.results().is_empty();
        let color = if has_results {
            theme::palette().fg
        } else {
            theme::palette().border
        };
        let area =
            Rect::new(field.right(), replace_row.y, button_width, 1).intersection(replace_row);
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(color)),
            area,
        );
        app.view.search_hits.push((area, Button::ReplaceAll));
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
    // The row with replace buttons: the selected one, focused or not.
    let replacer = search.replacer();
    let button_row = search.selected_index().filter(|_| replacer.is_some());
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
                let button = if button_row == Some(i) {
                    icons.find_button(Button::ReplaceAll)
                } else {
                    ""
                };
                let button_width = if button.is_empty() {
                    0
                } else {
                    button.width() as u16 + 2
                };
                let [label, button_area, badge, _] = Layout::horizontal([
                    Constraint::Fill(1),
                    Constraint::Length(button_width),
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
                if !button.is_empty() {
                    render_replace_button(frame, button, button_area);
                    app.view
                        .search_replace
                        .push((button_area, crate::search::Scope::File(f)));
                }
            }
            Row::Match(f, m) => {
                let Some((_, found)) = search.row_match(row) else {
                    continue;
                };
                let indent = 5;
                let button = if button_row == Some(i) {
                    icons.find_button(Button::ReplaceOne)
                } else {
                    ""
                };
                let button_width = if button.is_empty() {
                    0
                } else {
                    button.width() as u16 + 2
                };
                let room = line_area.width.saturating_sub(indent + 1 + button_width) as usize;
                // What the match turns into, for the preview.
                let with = replacer.as_ref().and_then(|replacer| {
                    replacer
                        .line(&found.text)
                        .into_iter()
                        .find(|(range, _)| *range == found.range)
                        .map(|(_, with)| with)
                });
                let spans = match_spans(
                    &found.text,
                    found.range.clone(),
                    room,
                    is_selected,
                    with.as_deref(),
                );
                let mut line = vec![Span::raw(" ".repeat(indent as usize))];
                line.extend(spans);
                frame.render_widget(Line::from(line), line_area);
                if !button.is_empty() {
                    let area = Rect::new(
                        line_area.right().saturating_sub(button_width + 1),
                        y,
                        button_width,
                        1,
                    );
                    render_replace_button(frame, button, area);
                    app.view
                        .search_replace
                        .push((area, crate::search::Scope::Match(f, m)));
                }
            }
        }
        if is_selected {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}

/// A replace button on a search row.
fn render_replace_button(frame: &mut Frame, icon: &str, area: Rect) {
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
}

/// A match line fitted to `room`: leading whitespace dropped, start cut with
/// `…` if the match would be too far right, match tinted. With a replacement,
/// the match is struck through and the replacement follows it.
fn match_spans(
    text: &str,
    range: std::ops::Range<usize>,
    room: usize,
    selected: bool,
    replacement: Option<&str>,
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
    // Cut only if needed.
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
    // Appends chars while they fit.
    let mut put = |piece_chars: &[char], style: Style, spans: &mut Vec<Span<'static>>| {
        let mut piece = String::new();
        for &c in piece_chars {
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
    let part = |from: usize, to: usize| &chars[from.min(chars.len())..to.clamp(from, chars.len())];
    put(part(start, range.start), base, &mut spans);
    match replacement {
        Some(with) => {
            let removed = Style::new()
                .fg(theme::palette().fg)
                .bg(theme::palette().diff_removed)
                .add_modifier(Modifier::CROSSED_OUT);
            let inserted = Style::new()
                .fg(theme::palette().fg)
                .bg(theme::palette().diff_inserted);
            put(part(range.start, range.end), removed, &mut spans);
            let with: Vec<char> = with.chars().filter(|c| !c.is_control()).collect();
            put(&with, inserted, &mut spans);
        }
        None => put(part(range.start, range.end), hit, &mut spans),
    }
    put(part(range.end, chars.len()), base, &mut spans);
    spans
}
