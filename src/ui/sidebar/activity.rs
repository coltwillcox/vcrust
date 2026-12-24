//! The activity bar: its views, the views that did not fit, and the gear.

use super::*;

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
pub(in crate::ui) fn render_activity_bar(frame: &mut Frame, app: &App, area: Rect) {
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
    let set = crate::ui::border_set();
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
            crate::ui::status::strokes(cell.symbol()),
            crate::ui::status::strokes(symbol),
        ) {
            (Some(old), Some(new)) => {
                crate::ui::status::stroke_symbol(std::array::from_fn(|k| old[k] || new[k]), &set)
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
