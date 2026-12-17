//! Merge conflicts in an editor: the sides' colors and the actions over
//! each conflict.

use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};
use unicode_width::UnicodeWidthStr;

use crate::{editor::Editor, minimap, text, theme};

/// Merge conflict colors: current teal, incoming blue, base grey.
const CONFLICT_CURRENT: Color = Color::Rgb(0x40, 0xc8, 0xae);

const CONFLICT_INCOMING: Color = Color::Rgb(0x40, 0xa6, 0xff);

const CONFLICT_BASE: Color = Color::Rgb(0x60, 0x60, 0x60);

/// A conflict line's color: current (with `<<<<<<<`) or incoming (with
/// `>>>>>>>`).
fn conflict_side_color(conflict: &crate::editor::Conflict, line: usize) -> Option<Color> {
    if line == conflict.start || conflict.current().contains(&line) {
        Some(CONFLICT_CURRENT)
    } else if line == conflict.end || conflict.incoming().contains(&line) {
        Some(CONFLICT_INCOMING)
    } else {
        None
    }
}

/// Conflict sides in the minimap.
pub(super) fn conflict_minimap_marks(
    conflicts: &[crate::editor::Conflict],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    let mut marks = Vec::new();
    for conflict in conflicts {
        for line in conflict.start.max(lines.start)..=conflict.end.min(lines.end.saturating_sub(1))
        {
            if let Some(color) = conflict_side_color(conflict, line) {
                marks.push(minimap::Mark {
                    line,
                    from: 0,
                    to: usize::from(minimap::WIDTH) * 8,
                    color,
                });
            }
        }
    }
    marks
}

/// Conflicts in the scrollbar: current teal, incoming blue.
pub(super) fn paint_conflict_scrollbar(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    conflicts: &[crate::editor::Conflict],
    mark: &str,
) {
    if bar.is_empty() || total == 0 {
        return;
    }
    let row_of = |line: usize| (line * bar.height as usize / total).min(bar.height as usize - 1);
    for conflict in conflicts {
        for line in conflict.start..=conflict.end {
            let Some(color) = conflict_side_color(conflict, line) else {
                continue;
            };
            let cell = &mut buf[(bar.x, bar.y + row_of(line) as u16)];
            cell.set_symbol(mark);
            cell.fg = color;
        }
    }
}

/// Tints conflicts: markers at half, sides at a fifth.
pub(super) fn paint_conflicts(
    buf: &mut Buffer,
    ed: &Editor,
    conflicts: &[crate::editor::Conflict],
    text: Rect,
) {
    let tint_of = |line: usize| {
        let c = conflicts.iter().find(|c| c.contains(line))?;
        Some(if line == c.start {
            (CONFLICT_CURRENT, 0.5)
        } else if line == c.end {
            (CONFLICT_INCOMING, 0.5)
        } else if Some(line) == c.base {
            (CONFLICT_BASE, 0.5)
        } else if c.current().contains(&line) {
            (CONFLICT_CURRENT, 0.2)
        } else if c.incoming().contains(&line) {
            (CONFLICT_INCOMING, 0.2)
        } else if c.base_lines().contains(&line) {
            (CONFLICT_BASE, 0.2)
        } else {
            // The `=======` line.
            return None;
        })
    };
    if conflicts.is_empty() {
        return;
    }
    for (i, row) in ed.view_rows().iter().enumerate() {
        let Some((color, alpha)) = tint_of(row.line) else {
            continue;
        };
        let y = text.y + i as u16;
        if y >= text.bottom() {
            break;
        }
        let palette = theme::palette();
        let marks = [
            palette.selection,
            palette.find_match,
            palette.word_highlight,
        ];
        for x in text.left()..text.right() {
            let cell = &mut buf[(x, y)];
            // Selection and matches show through.
            if marks.contains(&cell.bg) {
                continue;
            }
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => palette.bg,
            };
            cell.set_bg(theme::lerp(background, color, alpha));
        }
    }
}

/// Faint labels after conflict markers, and CodeLens actions after `<<<<<<<`.
/// Returns each action's area.
pub(super) fn render_conflict_actions(
    buf: &mut Buffer,
    ed: &Editor,
    conflicts: &[crate::editor::Conflict],
    text: Rect,
) -> Vec<(Rect, usize, crate::editor::ConflictAction)> {
    use crate::editor::{ConflictAction, Resolution};
    let faint = Style::new().fg(theme::lerp(theme::palette().bg, theme::palette().fg, 0.6));
    let link = Style::new().fg(theme::palette().info);
    let mut hits = Vec::new();
    // Writes after `line`'s end plus `gap`; returns where.
    let mut put = |line: usize, offset: usize, label: &str, style: Style| -> Option<Rect> {
        let end = text::vcol_of(ed.buffer.line_chars(line), ed.buffer.line_len(line));
        let (row, x) = ed.cell_of(line, end + offset)?;
        let x = text.x + x as u16;
        let y = text.y + row as u16;
        if y >= text.bottom() || x >= text.right() {
            return None;
        }
        let width = (label.width() as u16).min(text.right() - x);
        let rect = Rect::new(x, y, width, 1);
        buf.set_stringn(x, y, label, width as usize, style);
        Some(rect)
    };
    let full = [
        "Accept Current Change",
        "Accept Incoming Change",
        "Accept Both Changes",
        "Compare Changes",
    ];
    let short = [
        "Accept Current",
        "Accept Incoming",
        "Accept Both",
        "Compare",
    ];
    let actions = [
        ConflictAction::Accept(Resolution::Current),
        ConflictAction::Accept(Resolution::Incoming),
        ConflictAction::Accept(Resolution::Both),
        ConflictAction::Compare,
    ];
    // Actions width, ` | ` separated.
    let width = |labels: &[&str]| labels.iter().map(|l| l.width() + 3).sum::<usize>() - 3;
    let tag = "(Current Change)";
    for conflict in conflicts {
        put(conflict.end, 1, "(Incoming Change)", faint);
        // What fits: full labels, short ones, or without the tag.
        let end = text::vcol_of(
            ed.buffer.line_chars(conflict.start),
            ed.buffer.line_len(conflict.start),
        );
        let room = (text.width as usize).saturating_sub(end.saturating_sub(ed.scroll_vcol()) + 1);
        let (labels, tagged) = if tag.width() + 3 + width(&full) <= room {
            (full, true)
        } else if tag.width() + 3 + width(&short) <= room {
            (short, true)
        } else {
            (short, false)
        };
        let mut offset = 1;
        if tagged {
            put(conflict.start, offset, tag, faint);
            offset += tag.width() + 3;
        }
        for (i, (label, action)) in labels.into_iter().zip(actions).enumerate() {
            if i > 0 {
                put(conflict.start, offset, "|", faint);
                offset += 2;
            }
            if let Some(rect) = put(conflict.start, offset, label, link) {
                hits.push((rect, conflict.start, action));
            }
            offset += label.width() + 1;
        }
    }
    hits
}
