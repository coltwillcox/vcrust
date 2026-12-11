//! The Markdown preview tab: its document rendered, wrapped to the tab,
//! scrolled by the keys and the wheel.

use std::rc::Rc;

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState},
};

use super::paint_background_glow;
use crate::{app::App, markdown, theme};

/// Text wider than this is hard to read.
const MAX_WIDTH: usize = 100;

/// A rendered document: its editor's address, revision, width and theme.
pub type MarkdownKey = (usize, u64, usize, usize);
pub type MarkdownCache = Vec<(MarkdownKey, Rc<markdown::Rendered>)>;

/// Draws `group`'s preview in `area`. Returns its line count.
pub(super) fn render_markdown(frame: &mut Frame, app: &mut App, group: usize, area: Rect) -> usize {
    let Some((ed, scroll)) = app.workspace.group_markdown(group) else {
        return 0;
    };
    paint_background_glow(frame.buffer_mut(), area);
    // A margin each side, the scrollbar right.
    let width = (area.width as usize).saturating_sub(4).min(MAX_WIDTH);
    let key = (
        std::ptr::from_ref(ed) as usize,
        ed.buffer.revision(),
        width,
        theme::index(),
    );
    let cache = &mut app.markdown_cache;
    let rendered = match cache.iter().find(|(k, _)| *k == key) {
        Some((_, rendered)) => Rc::clone(rendered),
        None => {
            let rendered = Rc::new(markdown::render_linked(&ed.buffer.contents(), width));
            // One per group at most.
            if cache.len() >= crate::workspace::MAX_GROUPS {
                cache.remove(0);
            }
            cache.push((key, Rc::clone(&rendered)));
            rendered
        }
    };
    let lines = &rendered.lines;
    let height = area.height as usize;
    let max = lines.len().saturating_sub(height);
    let scroll = scroll.min(max);
    app.workspace.set_markdown_scroll(group, scroll);

    let text = Rect::new(
        area.x + 2,
        area.y,
        (width as u16).min(area.width.saturating_sub(3)),
        area.height,
    );
    let shown: Vec<_> = lines.iter().skip(scroll).take(height).cloned().collect();
    let base = Style::new().fg(theme::palette().fg);
    frame.render_widget(Paragraph::new(shown).style(base), text);
    // Links, a wrapped one's pieces under one id.
    if super::links::enabled() {
        let buf = frame.buffer_mut();
        for spot in &rendered.links {
            let Some(row) = spot.line.checked_sub(scroll).filter(|&r| r < height) else {
                continue;
            };
            let y = text.y + row as u16;
            let id = format!("m{:x}", Rc::as_ptr(&spot.url).cast::<u8>() as usize);
            let from = text.x + spot.col as u16;
            let to = (from + spot.width as u16).min(text.right());
            for x in from..to {
                super::links::link_cell(&mut buf[(x, y)], &spot.url, &id);
            }
        }
    }
    if lines.len() > height {
        let bar = Rect::new(area.right().saturating_sub(1), area.y, 1, area.height);
        let mut state = ScrollbarState::new(max)
            .position(scroll)
            .viewport_content_length(height);
        let scrollbar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
            .begin_symbol(None)
            .end_symbol(None)
            .track_symbol(None)
            .thumb_symbol("▐")
            .thumb_style(Style::new().fg(theme::palette().scroll_thumb));
        frame.render_stateful_widget(scrollbar, bar, &mut state);
    }
    lines.len()
}
