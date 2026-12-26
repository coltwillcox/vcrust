//! The Markdown preview tab: its document rendered, wrapped to the tab,
//! scrolled by the keys and the wheel.

use std::rc::Rc;

use ratatui::{Frame, layout::Rect, style::Style, widgets::Paragraph};

use super::paint_background_glow;
use crate::{
    app::{App, LinkTarget, ScrollbarHit},
    markdown,
    scrollbar::{self, Axis, Bar, Look},
    theme,
};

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
    // Relative links are to files beside the document.
    let folder = ed
        .buffer
        .path()
        .and_then(|path| path.parent())
        .unwrap_or(app.workspace.root())
        .to_path_buf();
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
    // Links, followed with a click: URLs by the system (and the terminal,
    // a wrapped one's pieces under one id), paths by VCRust.
    let hyperlinks = super::links::enabled();
    let buf = frame.buffer_mut();
    for spot in &rendered.links {
        let Some(row) = spot.line.checked_sub(scroll).filter(|&r| r < height) else {
            continue;
        };
        let y = text.y + row as u16;
        let from = text.x + spot.col as u16;
        let to = (from + spot.width as u16).min(text.right());
        if from >= to {
            continue;
        }
        let url = crate::text::urls(&spot.url).first() == Some(&(0..spot.url.chars().count()));
        let target = if url {
            if hyperlinks {
                let id = format!("m{:x}", Rc::as_ptr(&spot.url).cast::<u8>() as usize);
                for x in from..to {
                    super::links::link_cell(&mut buf[(x, y)], &spot.url, &id);
                }
            }
            LinkTarget::Url(spot.url.to_string())
        } else if let Some(anchor) = spot.url.strip_prefix('#') {
            LinkTarget::Heading {
                group,
                anchor: anchor.to_string(),
                line: rendered.heading_line(anchor),
            }
        } else {
            LinkTarget::File(link_file(&folder, app.workspace.root(), &spot.url))
        };
        app.view
            .links
            .push((Rect::new(from, y, to - from, 1), target, true));
    }
    let look = Look::of(&crate::settings::current(), Axis::Vertical);
    let area = Rect::new(
        area.right().saturating_sub(1),
        area.y,
        look.show.room(),
        area.height,
    );
    let bar = Bar::new(lines.len(), height, scroll);
    scrollbar::render(frame.buffer_mut(), area, bar, look);
    app.view.scrollbars.push(ScrollbarHit {
        group,
        area,
        bar,
        axis: Axis::Vertical,
    });
    lines.len()
}

/// The file a link that isn't a URL names: beside the document, or from the
/// workspace's root when it starts with `/`, as GitHub and VS Code read
/// `/doc/a.md`.
fn link_file(folder: &std::path::Path, root: &std::path::Path, link: &str) -> std::path::PathBuf {
    let path = link_path(link);
    match path.strip_prefix("/") {
        Ok(from_root) => root.join(from_root),
        Err(_) => folder.join(path),
    }
}

/// A relative link's path: without its `#place` or `?query`, `%20` and the
/// like decoded.
fn link_path(link: &str) -> std::path::PathBuf {
    let path = link.split(['#', '?']).next().unwrap_or_default();
    let bytes = path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                decoded.push(byte);
                i += 3;
            }
            (byte, _) => {
                decoded.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned().into()
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_from_a_slash_start_at_the_workspace_root() {
        use std::path::Path;
        let (folder, root) = (Path::new("/w/doc"), Path::new("/w"));
        assert_eq!(
            super::link_file(folder, root, "a.md"),
            Path::new("/w/doc/a.md")
        );
        assert_eq!(
            super::link_file(folder, root, "/src/main.rs#L3"),
            Path::new("/w/src/main.rs")
        );
        assert_eq!(
            super::link_file(folder, root, "../b.md"),
            Path::new("/w/doc/../b.md")
        );
    }

    #[test]
    fn a_link_path_loses_its_place_and_is_decoded() {
        assert_eq!(
            super::link_path("doc/My%20Notes.md#setup"),
            std::path::PathBuf::from("doc/My Notes.md")
        );
        assert_eq!(
            super::link_path("a.md?raw=1"),
            std::path::PathBuf::from("a.md")
        );
        assert_eq!(super::link_path("100%"), std::path::PathBuf::from("100%"));
    }
}
