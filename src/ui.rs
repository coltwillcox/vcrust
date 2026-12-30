//! Workbench rendering: title bar, activity bar, sidebar, editor and status
//! bar.

use std::time::Duration;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders},
};

pub mod cassette;
mod conflict_view;
mod diff;
mod editor_view;
mod find_view;
mod graph_view;
mod group;
mod links;
mod location_peek_view;
mod lsp;
pub mod markdown_view;
mod paint;
mod panel;
mod popups;
mod run_view;
mod scm_view;
mod settings_view;
mod shadow;
mod sidebar;
mod status;
mod toasts;
mod undercurl;
mod zen;

#[cfg(test)]
pub use group::UNFOCUSED_DIM;
use group::render_editor_part;
use panel::render_panel;
use popups::{MenuPlace, render_about, render_hover, render_menu, render_prompt, render_quick};
pub use sidebar::{ActivityHit, activity_at, bar_layout, manage_row};
use sidebar::{render_activity_bar, render_sidebar};
use status::{render_outer_frame, render_status, render_status_border};
#[cfg(test)]
pub use undercurl::{SUPPORTED as UNDERCURL_SUPPORTED, unwaved};
pub use zen::FRAME as ZEN_FRAME;

use crate::{
    app::{App, Focus},
    layout::Areas,
    theme,
};

pub fn render(frame: &mut Frame, app: &mut App) {
    BOXES.with(|boxes| boxes.borrow_mut().clear());
    shadow::clear();
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg)),
        frame.area(),
    );

    app.end_zoom_if_left();
    let hidden;
    let layout = match app.zoomed {
        Some(_) => {
            hidden = app.layout.without_sidebar();
            &hidden
        }
        None => &app.layout,
    };
    let areas = match app.zen {
        true => zen::areas(frame.area()),
        false => {
            let settings = crate::settings::current();
            Areas::compute(
                frame.area(),
                layout,
                settings.outer_frame,
                settings.window_title,
            )
        }
    };
    app.view.search_hits.clear();
    app.view.search_actions.clear();
    app.view.search_replace.clear();
    app.view.scm_hits.clear();
    app.view.graph_list = Rect::default();
    app.view.hover_lists.clear();
    app.view.no_hover.clear();
    app.view.links.clear();
    app.view.graph_sash = Rect::default();
    app.view.graph_split = Rect::default();
    app.view.explorer_hits.clear();
    app.view.nav_arrows.clear();
    app.view.debug_hits.clear();
    app.view.outline_hits.clear();
    app.view.diff_hits.clear();
    app.view.diff_buttons.clear();
    app.view.peek_buttons.clear();
    app.view.sticky.clear();
    app.view.conflict_actions.clear();
    app.view.blame = None;
    app.view.lightbulb = None;
    app.view.inlays.clear();
    app.view.code_lenses.clear();
    app.view.line_stage_buttons.clear();
    app.view.block_buttons.clear();
    app.view.settings = Default::default();
    app.view.peek = Rect::default();
    app.view.location_peek = Rect::default();
    app.view.location_peek_hits.clear();
    app.view.location_peek_spinning = false;
    app.view.cursor_cell = None;
    if areas.sidebar.is_none() && app.focus == Focus::Sidebar {
        app.focus = Focus::Editor;
    }
    app.view.areas = areas;

    if app.zen {
        let screen = frame.area();
        zen::glow(frame.buffer_mut(), screen);
    } else {
        render_activity_bar(frame, app, areas.activity_bar);
    }
    match areas.sidebar {
        Some(sidebar) => {
            render_sidebar(frame, app, sidebar);
            highlight_hovered_row(frame.buffer_mut(), app);
        }
        None => app.view.sidebar_list = Rect::default(),
    }
    if app.focus == Focus::Terminal && !app.panel.visible {
        app.focus = Focus::Editor;
    }
    // A zoomed group hides the panel; a maximized panel the editors.
    let (editor, panel) = if !app.panel.visible || app.zoomed.is_some() || app.zen {
        (areas.editor, None)
    } else if app.panel.maximized {
        (Rect::default(), Some(areas.editor))
    } else {
        crate::layout::split_panel(areas.editor, app.panel.height)
    };
    render_editor_part(frame, app, editor);
    app.view.zen_grid = app.zen && render_zen_grid(frame, app);
    group::render_tab_drop(frame, app);
    app.view.panel_tabs.clear();
    app.view.panel_buttons.clear();
    app.view.panel_views.clear();
    app.view.problem_rows.clear();
    match panel {
        Some(panel) => render_panel(frame, app, panel),
        None => {
            app.view.panel = Rect::default();
            app.view.panel_screen = Rect::default();
        }
    }
    if !app.zen {
        render_status_border(frame, &areas);
        render_status(frame, app, areas.status);
        // Drawn around everything, joined to inner lines, under popups.
        if let Some(area) = areas.frame {
            render_outer_frame(frame.buffer_mut(), area);
        }
        if crate::settings::current().window_title {
            render_title(frame, app, &areas);
        }
    }
    toasts::render_toasts(frame, app, &areas);
    if app.focus == Focus::Editor && app.prompt.is_none() && app.quick.is_none() {
        lsp::render_signature(frame, app);
        lsp::render_completion(frame, app);
    }
    app.view.prompt = Rect::default();
    app.view.prompt_rows.clear();
    if let Some(prompt) = &app.prompt {
        let (rect, rows) = render_prompt(frame, prompt, areas.editor);
        app.view.prompt = rect;
        app.view.prompt_rows = rows;
    }
    app.view.quick_list = Rect::default();
    if app.quick.is_some() {
        render_quick(frame, app, areas.editor);
    }
    app.view.about = Rect::default();
    app.view.about_buttons.clear();
    if app.about.is_some() {
        render_about(frame, app);
    }
    app.view.menu = Rect::default();
    if let Some(menu) = &app.menu {
        match (menu.anchor, manage_row(areas.activity_bar)) {
            (Some(at), _) => render_menu(frame, app, MenuPlace::At(at)),
            (None, Some(row)) => render_menu(frame, app, MenuPlace::Gear(areas.activity_bar, row)),
            // No gear, no gear menu.
            (None, None) => app.menu = None,
        }
    }
    render_hover(frame, app);
    let boxes = BOXES.with(|boxes| std::mem::take(&mut *boxes.borrow_mut()));
    join_boxes(frame.buffer_mut(), &boxes);
    // After joining, which knows workbench lines by their color.
    shadow::paint(frame.buffer_mut(), &boxes);
    links::unlink_overwritten(frame.buffer_mut());
    links::record(frame.buffer_mut(), &mut app.view.links);
    if let Some(hovered) = app.link_hover {
        links::underline_hovered(frame.buffer_mut(), &app.view.links, hovered);
    }
    undercurl::apply(frame.buffer_mut());
    strip_emoji_presentation(frame.buffer_mut());

    // Use the terminal's own background.
    if crate::settings::current().terminal_background {
        let bg = theme::palette().bg;
        for cell in &mut frame.buffer_mut().content {
            if cell.bg == bg {
                cell.bg = Color::Reset;
            }
        }
    }
    if !theme::truecolor_supported() {
        for cell in &mut frame.buffer_mut().content {
            cell.fg = theme::to_ansi256(cell.fg);
            cell.bg = theme::to_ansi256(cell.bg);
            cell.underline_color = theme::to_ansi256(cell.underline_color);
        }
    }
}

thread_local! {
    /// This frame's popup boxes, to join to the lines behind them.
    static BOXES: std::cell::RefCell<Vec<Rect>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A popup, hover or notification box drawn at `rect` this frame.
pub(super) fn mark_box(rect: Rect) {
    BOXES.with(|boxes| boxes.borrow_mut().push(rect));
}

/// Joins each box marked this frame to the workbench lines that run into it
/// (the sidebar's edge, the tab border, lines between groups, the outer
/// frame), so they look to pass behind it rather than stop short: a line
/// from above meets the top edge as `┬`, one from the left the left edge as
/// `┤`. Only lines in the border color, not text or indent guides.
fn join_boxes(buf: &mut ratatui::buffer::Buffer, boxes: &[Rect]) {
    let border = theme::palette().border;
    let set = border_set();
    let area = buf.area;
    for rect in boxes {
        let rect = rect.intersection(area);
        if rect.width < 2 || rect.height < 2 {
            continue;
        }
        let (left, right) = (rect.left(), rect.right() - 1);
        let (top, bottom) = (rect.top(), rect.bottom() - 1);
        let ring = (left..=right)
            .flat_map(|x| [(x, top), (x, bottom)])
            .chain((top + 1..bottom).flat_map(|y| [(left, y), (right, y)]));
        for (x, y) in ring {
            let Some(mut strokes) = status::strokes(buf[(x, y)].symbol()) else {
                continue;
            };
            // [up, down, left, right]: the neighbor outside, and the stroke
            // it must have toward the box.
            let outside = [
                (y == top).then(|| y.checked_sub(1).map(|y| ((x, y), 1))),
                (y == bottom).then(|| Some(((x, y + 1), 0))),
                (x == left).then(|| x.checked_sub(1).map(|x| ((x, y), 3))),
                (x == right).then(|| Some(((x + 1, y), 2))),
            ];
            let mut joined = false;
            for (stroke, neighbor) in outside.into_iter().enumerate() {
                let Some(Some((at, toward))) = neighbor else {
                    continue;
                };
                if !area.contains(at.into()) {
                    continue;
                }
                let cell = &buf[at];
                if cell.fg == border
                    && status::strokes(cell.symbol()).is_some_and(|s| s[toward])
                    && !strokes[stroke]
                {
                    strokes[stroke] = true;
                    joined = true;
                }
            }
            if joined {
                buf[(x, y)].set_symbol(status::stroke_symbol(strokes, &set));
            }
        }
    }
}

/// Emoji drawn as text: VS16 (U+FE0F, emoji presentation) left out of every
/// cell. Terminals disagree on how wide `⚠️` is, and ratatui rewrites the cell
/// after one without moving the cursor, which kitty has already moved past:
/// the rest of the row then lands a column right, over the scrollbar and the
/// frame. Without it the symbol is as wide everywhere; a cell it no longer
/// covers is the blank ratatui left there.
fn strip_emoji_presentation(buf: &mut ratatui::buffer::Buffer) {
    for cell in &mut buf.content {
        if cell.symbol().contains(crate::text::VS16) {
            let symbol = cell.symbol().replace(crate::text::VS16, "");
            cell.set_symbol(&symbol);
        }
    }
}

/// The logo as one gradient, "VCR" (and anything before it) as one step, each
/// later letter a step further.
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
            let color = theme::gradient(
                &theme::palette().logo_gradient(),
                step as f32 / steps as f32,
            );
            Span::styled(
                c.to_string(),
                Style::new().fg(color).add_modifier(Modifier::BOLD),
            )
        })
        .collect()
}

/// One span per char along a gradient, as foreground or (with black text)
/// background.
fn gradient_spans(text: &str, stops: &[Color], as_bg: bool) -> Vec<Span<'static>> {
    let n = text.chars().count().max(2) - 1;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            let color = theme::gradient(stops, i as f32 / n as f32);
            let style = if as_bg {
                Style::new().fg(theme::palette().bg).bg(color)
            } else {
                Style::new().fg(color)
            };
            Span::styled(c.to_string(), style.add_modifier(Modifier::BOLD))
        })
        .collect()
}

fn purple_border(borders: Borders) -> Block<'static> {
    let kind = if rounded() {
        ratatui::widgets::BorderType::Rounded
    } else {
        ratatui::widgets::BorderType::Plain
    };
    Block::new()
        .borders(borders)
        .border_type(kind)
        .border_style(Style::new().fg(theme::palette().border))
}

/// `vcrust.roundedCorners`: boxes' corners `╭╮╰╯` rather than `┌┐└┘`.
fn rounded() -> bool {
    crate::settings::current().rounded_corners
}

/// The box-drawing set for boxes drawn by hand.
fn border_set() -> ratatui::symbols::border::Set<'static> {
    if rounded() {
        ratatui::symbols::border::ROUNDED
    } else {
        ratatui::symbols::border::PLAIN
    }
}

/// The logo, the back and forward arrows, and the window title `file - folder
/// - app`, on the outer frame's top edge when framed.
fn render_title(frame: &mut Frame, app: &mut App, areas: &Areas) {
    let area = match areas.frame {
        Some(_) => Rect {
            x: areas.title.x + 1,
            width: areas.title.width.saturating_sub(2),
            ..areas.title
        },
        None => areas.title,
    };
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

    let caption = Line::styled(
        format!(" {} ", parts.join(" - ")),
        Style::new().fg(theme::palette().border),
    );
    let mut left = Line::from(logo_spans(" ▶ VCRUST "));
    let logo_width = left.width() as u16;
    // `← → `, if they fit; dim with nowhere to go.
    if logo_width + 4 <= area.width {
        for (i, (arrow, forward)) in [("← ", false), ("→ ", true)].into_iter().enumerate() {
            let color = match app.navigation.can_go(forward) {
                true => theme::palette().fg,
                false => theme::palette().muted,
            };
            left.push_span(Span::styled(arrow, Style::new().fg(color)));
            let rect = Rect::new(area.x + logo_width + 2 * i as u16, area.y, 2, 1);
            app.view.nav_arrows.push((rect, forward));
        }
    }
    // Centered, or where the arrows end, cut at the right.
    let start = (area.width.saturating_sub(caption.width() as u16) / 2).max(left.width() as u16);
    let room = Rect {
        x: area.x + start.min(area.width),
        width: area.width.saturating_sub(start),
        ..area
    };
    frame.render_widget(caption, room);
    frame.render_widget(left, area);
}

fn sidebar_title_style(focused: bool) -> Style {
    if focused {
        Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::palette().accent)
    }
}

/// Row label style: yellow when selected, else `color`.
fn label_style(selected: bool, focused: bool, color: Color) -> Style {
    match (selected, focused) {
        (true, true) => Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD),
        (true, false) => Style::new().fg(theme::palette().emphasis),
        (false, _) => Style::new().fg(color),
    }
}

/// Draws `spans` on a row with a git status letter (or folder dot) at the
/// right.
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

fn span_width(spans: &[Span]) -> u16 {
    spans.iter().map(|s| s.width() as u16).sum()
}

/// `text` with chars at `hits` in `hit` style.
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

/// Highlighting time per draw; the rest draws plain and colors later.
const HIGHLIGHT_BUDGET: Duration = Duration::from_millis(15);

/// Time between a spinner's frames.
pub const SPINNER_FRAME: Duration = Duration::from_millis(80);

/// The spinner's frame now (`vcrust.spinners`), turning with the clock; the
/// first held with `workbench.reduceMotion`.
fn spinner() -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    if cassette::still() {
        return FRAMES[0];
    }
    let elapsed = START.get_or_init(std::time::Instant::now).elapsed();
    FRAMES[(elapsed.as_millis() / SPINNER_FRAME.as_millis()) as usize % FRAMES.len()]
}

/// Zen mode's grid below the text's last row (`vcrust.zenGrid`); none for
/// other tabs.
fn render_zen_grid(frame: &mut Frame, app: &App) -> bool {
    let text = app.view.editor_text;
    let on = crate::settings::current().zen_grid;
    let Some(ed) = app.workspace.active().filter(|_| on && !text.is_empty()) else {
        return false;
    };
    let top = text.y + ed.view_rows().len() as u16 + 1;
    let screen = frame.area();
    zen::render_grid(frame.buffer_mut(), screen, top)
}

/// Fades the editor background to plum over the bottom third.
fn paint_background_glow(buf: &mut Buffer, area: Rect) {
    // Flat theme or terminal background: skip.
    if !theme::palette().glow || crate::settings::current().terminal_background {
        return;
    }
    let height = area.height.max(1) as f32;
    for dy in 0..area.height {
        let pos = (dy as f32 + 0.5) / height;
        if pos < theme::GLOW_START {
            continue;
        }
        let t = (pos - theme::GLOW_START) / (1.0 - theme::GLOW_START);
        let color = theme::gradient(&[theme::palette().bg, theme::palette().surface], t);
        buf.set_style(
            Rect::new(area.x, area.y + dy, area.width, 1),
            Style::new().bg(color),
        );
    }
}

/// An underline standing in for the theme's gradient row border.
/// The sidebar row under the mouse, as Quick Open's selected one: on the
/// border color, text in that color turned white to stay readable. Not a
/// blank row past a list's end.
fn highlight_hovered_row(buf: &mut Buffer, app: &App) {
    let Some(row) = app.sidebar_hover else {
        return;
    };
    // Lists move as views change: only where one still is, not on a heading.
    let at = row.as_position();
    if !app.view.hover_lists.iter().any(|list| list.contains(at))
        || app.view.no_hover.iter().any(|heading| heading.contains(at))
    {
        return;
    }
    let row = row.intersection(buf.area);
    if (row.left()..row.right()).all(|x| buf[(x, row.y)].symbol().trim().is_empty()) {
        return;
    }
    let palette = theme::palette();
    for x in row.left()..row.right() {
        let cell = &mut buf[(x, row.y)];
        if cell.fg == palette.border {
            cell.set_fg(palette.fg);
        }
        cell.set_bg(palette.border);
    }
}

fn underline_row(buf: &mut Buffer, row: Rect) {
    let n = row.width.max(2) - 1;
    for dx in 0..row.width {
        let color = theme::gradient(&theme::palette().border_gradient(), dx as f32 / n as f32);
        buf[(row.x + dx, row.y)].set_style(
            Style::new()
                .add_modifier(Modifier::UNDERLINED)
                .underline_color(color),
        );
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
            colors[..5].iter().all(|&c| c == theme::palette().info),
            "▶, space, V, C, R"
        );
        // Even steps from cyan.
        assert_eq!(
            colors[5],
            theme::gradient(&theme::palette().logo_gradient(), 1.0 / 3.0)
        );
        assert_eq!(
            colors[6],
            theme::gradient(&theme::palette().logo_gradient(), 2.0 / 3.0)
        );
        assert_eq!(colors[7], theme::palette().highlight);
        // Trailing space doesn't stretch the gradient.
        let padded: Vec<Color> = logo_spans(" ▶ VCRUST ")
            .iter()
            .map(|span| span.style.fg.unwrap())
            .collect();
        assert_eq!(padded[8], theme::palette().highlight, "T");
    }
}
