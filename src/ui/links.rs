//! Hyperlinks (OSC 8): a URL's cells each wrapped in the link, so every
//! character keeps its own style; the terminal joins cells with the same id
//! into one link and opens it on its own link click. `vcrust.hyperlinks`.

use std::num::NonZeroU16;

use ratatui::{
    buffer::{Buffer, Cell, CellDiffOption},
    layout::Rect,
    style::Modifier,
};
use unicode_width::UnicodeWidthStr;

use crate::{app::LinkTarget, editor::Editor, text};

/// Lines longer than this aren't searched for URLs every frame.
const LONGEST_LINE: usize = 4096;

const OPEN: &str = "\x1b]8;";
const CLOSE: &str = "\x1b]8;;\x1b\\";

pub fn enabled() -> bool {
    crate::settings::current().hyperlinks
}

/// Makes `cell` part of the link to `url`; `id` groups a link's cells. Not
/// a wide char's second cell, nor a cell already linked.
pub fn link_cell(cell: &mut Cell, url: &str, id: &str) {
    let symbol = cell.symbol();
    if symbol.is_empty() || symbol.starts_with(OPEN) || url.chars().any(char::is_control) {
        return;
    }
    let width = NonZeroU16::new(symbol.width().max(1) as u16).unwrap_or(NonZeroU16::MIN);
    let linked = format!("{OPEN}id={id};{url}\x1b\\{symbol}{CLOSE}");
    cell.set_symbol(&linked)
        .set_diff_option(CellDiffOption::ForcedWidth(width));
}

/// The link a cell is part of, if any.
pub fn url_of(cell: &Cell) -> Option<&str> {
    let rest = cell.symbol().strip_prefix(OPEN)?;
    let (_, rest) = rest.split_once(';')?;
    Some(rest.split_once("\x1b\\")?.0)
}

/// The text a cell shows, without its link.
#[cfg(test)]
pub fn shown(cell: &Cell) -> &str {
    let symbol = cell.symbol();
    match symbol.strip_prefix(OPEN) {
        Some(rest) => rest
            .split_once("\x1b\\")
            .and_then(|(_, shown)| shown.strip_suffix(CLOSE))
            .unwrap_or(symbol),
        None => symbol,
    }
}

/// URLs in the editor's visible lines, found in the whole line so one cut
/// off by scrolling still opens in full.
pub fn link_editor(buf: &mut Buffer, ed: &Editor, visible: std::ops::Range<usize>, area: Rect) {
    if !enabled() {
        return;
    }
    for line in visible {
        if line >= ed.buffer.len_lines() || ed.buffer.line_len(line) > LONGEST_LINE {
            continue;
        }
        let chars: Vec<char> = ed.buffer.line_chars(line).collect();
        let line_text: String = chars.iter().collect();
        for range in text::urls(&line_text) {
            let url: String = chars[range.clone()].iter().collect();
            let id = format!("e{line}x{}", range.start);
            for col in range {
                let vcol = text::vcol_of(chars.iter().copied(), col);
                let Some((row, x)) = ed.cell_of(line, vcol) else {
                    continue;
                };
                let (x, y) = (area.x + x as u16, area.y + row as u16);
                if x < area.right() && y < area.bottom() {
                    link_cell(&mut buf[(x, y)], &url, &id);
                }
            }
        }
    }
}

/// URLs written in `area`'s rows (a hover: not wrapped), found in the cells.
pub fn link_rows(buf: &mut Buffer, area: Rect) {
    if !enabled() {
        return;
    }
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        // Each char and the cell it is in.
        let mut row = String::new();
        let mut cells = Vec::new();
        for x in area.left()..area.right() {
            let symbol = buf[(x, y)].symbol();
            if symbol.starts_with(OPEN) {
                continue;
            }
            for c in symbol.chars() {
                row.push(c);
                cells.push(x);
            }
        }
        for range in text::urls(&row) {
            let url: String = row.chars().skip(range.start).take(range.len()).collect();
            let id = format!("r{y}x{}", cells[range.start]);
            let mut last = None;
            for &x in &cells[range] {
                if last != Some(x) {
                    link_cell(&mut buf[(x, y)], &url, &id);
                    last = Some(x);
                }
            }
        }
    }
}

/// Notes where the links drawn are, a run of cells to the same URL as one,
/// for Ctrl+click. After those a preview noted.
pub fn record(buf: &Buffer, links: &mut Vec<(Rect, LinkTarget, bool)>) {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        let mut run: Option<(u16, &str)> = None;
        for x in area.left()..=area.right() {
            let url = (x < area.right()).then(|| url_of(&buf[(x, y)])).flatten();
            match (run, url) {
                (Some((_, open)), Some(url)) if open == url => continue,
                _ => {}
            }
            if let Some((start, open)) = run.take() {
                let rect = Rect::new(start, y, x - start, 1);
                if !links.iter().any(|(r, ..)| r.intersects(rect)) {
                    links.push((rect, LinkTarget::Url(open.to_owned()), false));
                }
            }
            run = url.map(|url| (x, url));
        }
    }
}

/// The hovered link underlined, every piece of it (a wrapped one's rows):
/// wavy where the terminal draws that, else straight.
pub fn underline_hovered(buf: &mut Buffer, links: &[(Rect, LinkTarget, bool)], hovered: Rect) {
    let Some((_, target, _)) = links.iter().find(|(r, ..)| r.intersects(hovered)) else {
        return;
    };
    // Pieces of the same link on the rows next to those found.
    let mut pieces = vec![hovered];
    loop {
        let more: Vec<Rect> = links
            .iter()
            .filter(|(r, t, _)| t == target && !pieces.contains(r))
            .filter(|(r, ..)| pieces.iter().any(|p| p.y.abs_diff(r.y) == 1))
            .map(|(r, ..)| *r)
            .collect();
        if more.is_empty() {
            break;
        }
        pieces.extend(more);
    }
    let color = crate::theme::palette().info;
    let curly = curly_underlines();
    for piece in pieces {
        for x in piece.left()..piece.right().min(buf.area.right()) {
            let cell = &mut buf[(x, piece.y)];
            cell.modifier.insert(Modifier::UNDERLINED);
            cell.underline_color = color;
            let symbol = cell.symbol();
            if curly && !symbol.is_empty() && !symbol.starts_with(WAVY) {
                // Between the wavy style and back to the straight one the
                // backend set, so it knows the underline it left.
                let width = shown_width(cell);
                let wavy = format!("{WAVY}{symbol}{STRAIGHT}");
                cell.set_symbol(&wavy)
                    .set_diff_option(CellDiffOption::ForcedWidth(width));
            }
        }
    }
}

const WAVY: &str = "\x1b[4:3m";
const STRAIGHT: &str = "\x1b[4:1m";

/// A cell's width on screen, its link or wavy style aside.
fn shown_width(cell: &Cell) -> NonZeroU16 {
    match cell.diff_option {
        CellDiffOption::ForcedWidth(width) => width,
        _ => NonZeroU16::new(cell.symbol().width().max(1) as u16).unwrap_or(NonZeroU16::MIN),
    }
}

/// kitty, WezTerm and Ghostty draw `4:3` as a wavy line; others may read it
/// as underlined and italic, so they get the straight one. Not through
/// tmux.
fn curly_underlines() -> bool {
    static CURLY: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        let var = |name: &str| std::env::var(name).unwrap_or_default().to_lowercase();
        if std::env::var_os("TMUX").is_some() {
            return false;
        }
        std::env::var_os("KITTY_WINDOW_ID").is_some()
            || ["xterm-kitty", "wezterm", "xterm-ghostty"].contains(&var("TERM").as_str())
            || ["wezterm", "ghostty"].contains(&var("TERM_PROGRAM").as_str())
    });
    *CURLY
}

/// Cells written over since they were linked keep their forced width: put
/// back the plain one, so a wide char drawn there later is measured right.
pub fn unlink_overwritten(buf: &mut Buffer) {
    for cell in &mut buf.content {
        if matches!(cell.diff_option, CellDiffOption::ForcedWidth(_))
            && !cell.symbol().starts_with(OPEN)
        {
            cell.set_diff_option(CellDiffOption::None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width).map(|x| shown(&buf[(x, y)])).collect()
    }

    #[test]
    fn a_url_in_a_row_is_linked_cell_by_cell_keeping_its_text() {
        let area = Rect::new(0, 0, 40, 2);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "see https://a.io/x. ok", ratatui::style::Style::new());
        buf.set_string(0, 1, "plain", ratatui::style::Style::new());
        link_rows(&mut buf, area);
        assert_eq!(
            row(&buf, 0).trim_end(),
            "see https://a.io/x. ok",
            "the same text"
        );
        assert_eq!(url_of(&buf[(4, 0)]), Some("https://a.io/x"));
        assert_eq!(url_of(&buf[(17, 0)]), Some("https://a.io/x"));
        assert_eq!(url_of(&buf[(18, 0)]), None, "not the full stop");
        assert_eq!(url_of(&buf[(3, 0)]), None);
        assert_eq!(
            buf[(4, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::MIN)
        );
        // Linked once: again changes nothing.
        let before = buf.clone();
        link_rows(&mut buf, area);
        assert_eq!(buf, before);
    }

    #[test]
    fn a_linked_cell_written_over_gets_its_width_back() {
        let area = Rect::new(0, 0, 20, 1);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "http://a.io", ratatui::style::Style::new());
        link_rows(&mut buf, area);
        buf.set_string(0, 0, "界", ratatui::style::Style::new());
        unlink_overwritten(&mut buf);
        assert_eq!(buf[(0, 0)].diff_option, CellDiffOption::None);
        assert_eq!(
            buf[(3, 0)].diff_option,
            CellDiffOption::ForcedWidth(NonZeroU16::MIN),
            "still linked"
        );
    }

    #[test]
    fn the_hovered_link_is_underlined_on_every_row_it_wraps_over() {
        let area = Rect::new(0, 0, 20, 4);
        let mut buf = Buffer::empty(area);
        for y in 0..4 {
            buf.set_string(0, y, "xxxxxxxxxx", ratatui::style::Style::new());
        }
        let url = |u: &str| LinkTarget::Url(u.into());
        let links = vec![
            (Rect::new(5, 0, 5, 1), url("https://a.io"), true),
            (Rect::new(0, 1, 3, 1), url("https://a.io"), true),
            // The same URL again, apart: not this link.
            (Rect::new(0, 3, 4, 1), url("https://a.io"), true),
        ];
        underline_hovered(&mut buf, &links, Rect::new(0, 1, 3, 1));
        let underlined = |x: u16, y: u16| buf[(x, y)].modifier.contains(Modifier::UNDERLINED);
        assert!(underlined(5, 0) && underlined(9, 0), "its first row");
        assert!(underlined(0, 1) && underlined(2, 1), "its second");
        assert!(!underlined(4, 0) && !underlined(3, 1));
        assert!(!underlined(0, 3), "not another link");
        assert_eq!(buf[(0, 1)].underline_color, crate::theme::palette().info);
        // The text stays, wavy or not.
        let shown_text: String = (0..3)
            .map(|x| buf[(x, 1)].symbol().replace(WAVY, "").replace(STRAIGHT, ""))
            .collect();
        assert_eq!(shown_text, "xxx");
    }
}
