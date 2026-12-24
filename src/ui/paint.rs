//! Decorations painted over an editor's text: inlay hints, rulers, indent
//! guides, whitespace, brackets and matches.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use unicode_width::UnicodeWidthStr;

use crate::{editor::Editor, text, theme};

/// How far the line and column highlight's tint goes toward the border color.
const WASH: f32 = 0.12;

/// The line and column highlight's faint tint, over the cell's background
/// (the editor's glow, or the theme's where the terminal's shows).
pub(super) fn wash(cell: &mut ratatui::buffer::Cell) {
    let background = match cell.bg {
        Color::Rgb(..) => cell.bg,
        _ => theme::palette().bg,
    };
    cell.set_bg(theme::lerp(background, theme::palette().border, WASH));
}

/// Tints `start..end` with `color` at `alpha`. A break inside shows as one
/// tinted cell after the text.
pub(super) fn tint_range(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    start: crate::editor::Position,
    end: crate::editor::Position,
    (color, alpha): (Color, f32),
) {
    for line in visible.start.max(start.line)..visible.end.min(end.line + 1) {
        let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
        let from = if line == start.line {
            vcol(start.col)
        } else {
            0
        };
        let to = if line == end.line {
            vcol(end.col)
        } else {
            vcol(ed.buffer.line_len(line)) + 1
        };
        for v in from..to {
            let Some((row, x)) = ed.cell_of(line, v) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => theme::palette().bg,
            };
            cell.set_bg(theme::lerp(background, color, alpha));
        }
    }
}

/// Draws faded inlay hints, shifting each row's later cells right. Rows that
/// would overflow (and line `skip`) get none. Returns hint areas and the cells
/// they precede.
pub(super) fn paint_inlay_hints(
    buf: &mut Buffer,
    ed: &Editor,
    text: Rect,
    hints: &[crate::lsp::InlayHint],
    skip: Option<usize>,
) -> Vec<(Rect, usize)> {
    let rows = ed.view_rows();
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return Vec::new();
    };
    let (first, last) = (first.line, last.line);
    let from = hints.partition_point(|h| h.line < first);
    let lines = ed.buffer.len_lines();
    // Per row: cell and label.
    let mut by_row: std::collections::BTreeMap<usize, Vec<(usize, &crate::lsp::InlayHint)>> =
        Default::default();
    for hint in hints[from..].iter().take_while(|h| h.line <= last) {
        // A stale line's hints hide; swatches are the text's own.
        if (Some(hint.line) == skip && hint.swatch.is_none()) || hint.line >= lines {
            continue;
        }
        let col = hint.col.min(ed.buffer.line_len(hint.line));
        let vcol = text::vcol_of(ed.buffer.line_chars(hint.line), col);
        if let Some((row, x)) = ed.cell_of(hint.line, vcol) {
            by_row.entry(row).or_default().push((x, hint));
        }
    }
    let style = Style::new()
        .fg(theme::lerp(theme::palette().bg, theme::palette().fg, 0.5))
        .bg(theme::lerp(
            theme::palette().bg,
            theme::palette().border,
            0.2,
        ));
    let width = text.width as usize;
    let mut drawn = Vec::new();
    for (row, mut list) in by_row {
        let r = &rows[row];
        // A line's last row is open-ended.
        let end_vcol = if r.last {
            text::vcol_of(ed.buffer.line_chars(r.line), ed.buffer.line_len(r.line))
        } else {
            r.end_vcol
        };
        let end = (r.x + end_vcol.saturating_sub(r.vcol)).saturating_sub(ed.scroll_vcol());
        let total: usize = list.iter().map(|(_, hint)| hint.label.width()).sum();
        // Leave room for the cursor. Without it, only swatches, and not on
        // the cursor's line: elsewhere they may push text past the edge.
        if end + 1 + total > width {
            if r.line == ed.cursor().line {
                continue;
            }
            list.retain(|(_, hint)| hint.swatch.is_some());
        }
        list.sort_by_key(|&(x, _)| x);
        let y = text.y + row as u16;
        let cells: Vec<ratatui::buffer::Cell> = (0..text.width)
            .map(|x| buf[(text.x + x, y)].clone())
            .collect();
        let mut out = 0;
        let mut next = list.iter().peekable();
        let mut labels = Vec::new();
        for (x, cell) in cells.into_iter().enumerate() {
            while let Some(&&(at, hint)) = next.peek()
                && at == x
            {
                // A swatch's gap takes the background of the char it precedes.
                labels.push((out, x, hint, cell.bg));
                out += hint.label.width();
                next.next();
            }
            if out >= width {
                break;
            }
            buf[(text.x + out as u16, y)] = cell;
            out += 1;
        }
        for (at, x, hint, behind) in labels {
            let label = &hint.label;
            let rect = Rect::new(text.x + at as u16, y, label.width() as u16, 1);
            match hint.swatch {
                Some(color) => {
                    let gap = Style::new().bg(behind);
                    buf.set_stringn(rect.x, y, label, label.width(), gap);
                    let alpha = color.a as f32 / 255.0;
                    let shown = theme::lerp(
                        theme::palette().bg,
                        ratatui::style::Color::Rgb(color.r, color.g, color.b),
                        alpha,
                    );
                    buf[(rect.x, y)].set_bg(shown);
                }
                None => {
                    buf.set_stringn(rect.x, y, label, label.width(), style);
                }
            }
            drawn.push((rect, x));
        }
    }
    drawn
}

/// `editor.rulers`: a faint line down each ruler column, in blank cells.
pub(super) fn paint_rulers(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
) {
    let rulers = ed.settings().rulers.clone();
    let scroll_vcol = ed.scroll_vcol();
    let rows = (visible.end - visible.start).min(text.height as usize) as u16;
    for column in rulers {
        if column < scroll_vcol || column >= scroll_vcol + text.width as usize {
            continue;
        }
        let x = text.x + (column - scroll_vcol) as u16;
        for y in text.y..text.y + text.height.max(rows) {
            let cell = &mut buf[(x, y)];
            if cell.symbol() == " " {
                cell.set_symbol("│").set_fg(theme::palette().ruler);
            }
        }
    }
}

/// How far toward its bracket color a rainbow guide goes from the background:
/// faint, and brighter for the cursor's block.
const RAINBOW_GUIDE: f32 = 0.35;
const RAINBOW_GUIDE_ACTIVE: f32 = 0.7;

/// The color of the guide at indent `level` (`vcrust.rainbowIndentGuides`:
/// the bracket pair color of that depth, faded).
fn guide_color(level: usize, active: bool, rainbow: bool) -> ratatui::style::Color {
    let p = theme::palette();
    match (rainbow, active) {
        (true, _) => {
            let color = p.brackets[level % p.brackets.len()];
            let share = if active {
                RAINBOW_GUIDE_ACTIVE
            } else {
                RAINBOW_GUIDE
            };
            theme::lerp(p.bg, color, share)
        }
        (false, true) => p.indent_guide_active,
        (false, false) => p.indent_guide_text,
    }
}

/// Faint `│` per indent level in blank cells, through blank lines; brighter for
/// the cursor's block.
pub(super) fn paint_indent_guides(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
) {
    let active = ed.active_guide();
    let rainbow = ed.settings().rainbow_indent_guides;
    let tab = text::tab_size().max(1);
    for line in visible {
        let indent = ed.guide_indent(line);
        for column in (0..indent).step_by(text::tab_size()) {
            let Some((row, x)) = ed.cell_of(line, column) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            if cell.symbol() != " " {
                continue;
            }
            let is_active = active
                .as_ref()
                .is_some_and(|(at, lines)| *at == column && lines.contains(&line));
            let color = guide_color(column / tab, is_active, rainbow);
            cell.set_symbol("│").set_fg(color);
        }
    }
}

/// `editor.renderWhitespace`: faint `·` and `→` in the selection, at
/// boundaries, trailing, everywhere, or nowhere.
pub(super) fn paint_whitespace(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
) {
    let settings = ed.settings();
    let mode = settings.render_whitespace.as_str();
    let selection = ed.selection();
    // `none` and unknown values: nothing.
    match mode {
        "all" | "boundary" | "trailing" => {}
        "selection" if selection.is_some() => {}
        _ => return,
    }
    let color = theme::lerp(theme::palette().bg, theme::palette().border, 0.5);
    for line in visible {
        let chars: Vec<char> = ed
            .buffer
            .line_chars(line)
            .take(ed.buffer.line_len(line))
            .collect();
        let trailing = chars
            .iter()
            .rposition(|c| !c.is_whitespace())
            .map_or(0, |i| i + 1);
        let mut vcol = 0;
        for (col, &c) in chars.iter().enumerate() {
            let at = vcol;
            vcol += text::char_width(c, vcol);
            let glyph = match c {
                ' ' => "·",
                '\t' => "→",
                _ => continue,
            };
            let shown = match mode {
                "all" => true,
                "trailing" => col >= trailing,
                "boundary" => {
                    let word = |i: Option<usize>| {
                        i.and_then(|i| chars.get(i))
                            .is_some_and(|c| !c.is_whitespace())
                    };
                    c != ' ' || !(word(col.checked_sub(1)) && word(Some(col + 1)))
                }
                // `selection`.
                _ => selection.is_some_and(|(start, end)| {
                    let p = crate::editor::Position { line, col };
                    start <= p && p < end
                }),
            };
            if !shown {
                continue;
            }
            let Some((row, x)) = ed.cell_of(line, at) else {
                continue;
            };
            let cell = &mut buf[(text.x + x as u16, text.y + row as u16)];
            if cell.symbol() == " " {
                cell.set_symbol(glyph).set_fg(color);
            }
        }
    }
}

/// A char's highlight style, if its line is highlighted.
fn style_at(ed: &Editor, p: crate::editor::Position) -> Option<Style> {
    let mut at = 0;
    for run in ed.highlighter().line(p.line)? {
        if p.col < at + run.len {
            return Some(run.style);
        }
        at += run.len;
    }
    None
}

/// Tints the bracket pair at the cursor, and draws the enclosing pair's guide
/// in its color.
pub(super) fn paint_brackets(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
) {
    let vcol = |line: usize, col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
    let cell = |line: usize, vcol: usize| {
        let (row, x) = ed.cell_of(line, vcol).filter(|_| visible.contains(&line))?;
        Some((text.x + x as u16, text.y + row as u16))
    };

    if let Some((open, close)) = ed.enclosing_pair()
        && close.line > open.line + 1
    {
        let color = style_at(ed, open)
            .and_then(|style| style.fg)
            .unwrap_or(theme::palette().brackets[0]);
        let indent = ed
            .buffer
            .line_chars(open.line)
            .take_while(|c| c.is_whitespace())
            .count();
        let guide = vcol(close.line, close.col).min(vcol(open.line, indent));
        for line in open.line + 1..close.line {
            if let Some(at) = cell(line, guide)
                && buf[at].symbol() == " "
            {
                buf[at].set_symbol("│").set_fg(color);
            }
        }
    }

    if ed.settings().match_brackets == "never" {
        return;
    }
    if let Some((open, close)) = ed.bracket_pair() {
        for p in [open, close] {
            if let Some(at) = cell(p.line, vcol(p.line, p.col)) {
                let background = match buf[at].bg {
                    Color::Rgb(..) => buf[at].bg,
                    _ => theme::palette().bg,
                };
                buf[at].set_bg(theme::lerp(
                    background,
                    theme::palette().bracket_match,
                    theme::BRACKET_MATCH_ALPHA,
                ));
            }
        }
    }
}

pub(super) fn position(ed: &Editor, idx: usize) -> crate::editor::Position {
    let (line, col) = ed.buffer.line_col(idx);
    crate::editor::Position { line, col }
}

/// Tints visible find matches; the current one distinctly.
pub(super) fn paint_matches(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    matches: &[std::ops::Range<usize>],
    current: Option<usize>,
) {
    if visible.is_empty() {
        return;
    }
    let first = ed.buffer.char_idx(visible.start, 0);
    let last_line = visible.end - 1;
    let last = ed.buffer.char_idx(last_line, ed.buffer.line_len(last_line));
    let from = matches.partition_point(|m| m.end <= first);
    for (i, m) in matches.iter().enumerate().skip(from) {
        if m.start > last {
            break;
        }
        let tint = if current == Some(i) {
            (theme::palette().find_match, 1.0)
        } else {
            (theme::palette().find_highlight, theme::FIND_HIGHLIGHT_ALPHA)
        };
        let (start, end) = (position(ed, m.start), position(ed, m.end));
        tint_range(buf, ed, visible.clone(), text, start, end, tint);
    }
}

/// Tints visible occurrences of the word under the cursor.
pub(super) fn paint_occurrences(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    text: Rect,
    occurrences: &[std::ops::Range<usize>],
) {
    if visible.is_empty() {
        return;
    }
    let first = ed.buffer.char_idx(visible.start, 0);
    let from = occurrences.partition_point(|m| m.end <= first);
    let tint = (theme::palette().word_highlight, theme::WORD_HIGHLIGHT_ALPHA);
    for m in &occurrences[from..] {
        let (start, end) = (position(ed, m.start), position(ed, m.end));
        if start.line >= visible.end {
            break;
        }
        tint_range(buf, ed, visible.clone(), text, start, end, tint);
    }
}
