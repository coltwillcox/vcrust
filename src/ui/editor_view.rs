//! A text editor: gutter, text, sticky scroll, scrollbar and minimap.

use std::time::Instant;

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::conflict_view::{
    conflict_minimap_marks, paint_conflict_scrollbar, paint_conflicts, render_conflict_actions,
};
use super::lsp;
use super::paint::{
    paint_brackets, paint_indent_guides, paint_inlay_hints, paint_matches, paint_occurrences,
    paint_rulers, paint_whitespace, position, tint_range, wash,
};
use super::{HIGHLIGHT_BUDGET, paint_background_glow, underline_row};
use crate::{
    editor::Editor,
    git::LineMarker,
    minimap,
    scrollbar::{self, Axis, Bar, Look},
    text, theme,
};

/// Where a document was drawn.
pub(super) struct DrawnEditor {
    /// Line numbers plus text.
    pub(super) body: Rect,
    pub(super) text: Rect,
    pub(super) minimap: Rect,
    pub(super) minimap_top: usize,
    /// Visible lines await highlighting.
    pub(super) highlight_pending: bool,
    /// Each sticky line's row and line number.
    pub(super) sticky: Vec<(Rect, usize)>,
    /// Conflict actions: area, `<<<<<<<` line, action.
    pub(super) conflict_actions: Vec<(Rect, usize, crate::editor::ConflictAction)>,
    /// Blame area.
    pub(super) blame: Option<Rect>,
    /// Lightbulb area.
    pub(super) lightbulb: Option<Rect>,
    /// Inlay hint areas.
    pub(super) inlays: Vec<Rect>,
    /// Code lens titles: where, and which lens.
    pub(super) lenses: Vec<(Rect, usize)>,
    /// Gliding to a new scroll: redraw for its next frame.
    pub(super) gliding: bool,
    /// The scrollbars drawn: where, what they show, and which way.
    pub(super) scrollbars: Vec<(Rect, Bar, Axis)>,
}

/// Find matches and the current index.
pub(super) type Found<'a> = Option<(&'a [std::ops::Range<usize>], Option<usize>)>;

/// Editor overlays: find matches, blame, diagnostics, chevron icons.
pub(super) struct EditorExtras<'a> {
    pub(super) found: Found<'a>,
    pub(super) blame: Option<&'a str>,
    pub(super) diagnostics: &'a [crate::lsp::Diagnostic],
    /// The line whose breakpoint cell the mouse is over.
    pub(super) breakpoint_hint: Option<usize>,
    /// The line the debugged program is stopped on.
    pub(super) stopped: Option<usize>,
    /// The line of the frame chosen in the Call Stack, when not the one
    /// stopped on.
    pub(super) chosen: Option<usize>,
    /// While debugging, what the adapter made of the breakpoints.
    pub(super) placed: Option<&'a [crate::dap::Placed]>,
    /// TODO tags, for the minimap and the scrollbar.
    pub(super) todos: &'a [crate::lsp::Diagnostic],
    pub(super) icons: crate::icons::IconSet,
    /// The cursor line has code actions.
    pub(super) lightbulb: bool,
    /// Inlay hints, and a line to skip.
    pub(super) hints: Option<(&'a [crate::lsp::InlayHint], Option<usize>)>,
    /// The server's color swatches.
    pub(super) colors: &'a [crate::lsp::InlayHint],
    /// Zen mode: the text alone, no line numbers, minimap or scrollbar.
    pub(super) zen: bool,
}

/// Chars of a line searched for color literals.
const SWATCH_SCAN_CHARS: usize = 4096;

/// Visible lines' inlay hints with color swatches (`editor.colorDecorators`):
/// the literals found in the text, and the server's elsewhere, in text order.
fn with_swatches(
    ed: &Editor,
    lines: std::ops::Range<usize>,
    hints: &[crate::lsp::InlayHint],
    server: &[crate::lsp::InlayHint],
) -> Vec<crate::lsp::InlayHint> {
    let in_view = |list: &[crate::lsp::InlayHint]| {
        let from = list.partition_point(|h| h.line < lines.start);
        let to = list.partition_point(|h| h.line < lines.end);
        list[from..to].to_vec()
    };
    let mut out = in_view(hints);
    if !ed.settings().color_decorators {
        return out;
    }
    // `#123` is an issue number in prose.
    let bare_digits = !matches!(ed.language(), "Markdown" | "Plain Text" | "Git Commit");
    let mut found = Vec::new();
    for line in lines.clone().filter(|&l| l < ed.buffer.len_lines()) {
        let text: String = ed.buffer.line_chars(line).take(SWATCH_SCAN_CHARS).collect();
        for (col, color) in crate::colors::line_colors(&text, bare_digits) {
            found.push(crate::lsp::InlayHint::swatch(line, col, color));
        }
    }
    let mut theirs = in_view(server);
    theirs.retain(|s| !found.iter().any(|f| (f.line, f.col) == (s.line, s.col)));
    out.extend(found);
    out.extend(theirs);
    out.sort_by_key(|h| (h.line, h.col));
    out
}

/// Code lens rows: each line's lens titles, `|` between, at its indent, dim
/// as VS Code's. Returns each title's area and lens.
fn paint_code_lenses(
    buf: &mut Buffer,
    ed: &Editor,
    rows: &[crate::editor::Row],
    text: Rect,
) -> Vec<(Rect, usize)> {
    let mut hits = Vec::new();
    let lenses = ed.code_lenses();
    if lenses.is_empty() {
        return hits;
    }
    let palette = theme::palette();
    let dim = Style::new().fg(theme::lerp(palette.bg, palette.fg, 0.55));
    let bar = Style::new().fg(theme::lerp(palette.bg, palette.border, 0.8));
    for (i, row) in rows.iter().enumerate().filter(|(_, row)| row.lens) {
        let y = text.y + i as u16;
        if y >= text.bottom() {
            break;
        }
        let indent = ed
            .buffer
            .line_chars(row.line)
            .take_while(|c| *c == ' ' || *c == '\t')
            .count();
        let vcol = text::vcol_of(ed.buffer.line_chars(row.line), indent);
        let mut x = text.x + vcol.saturating_sub(ed.scroll_vcol()) as u16;
        let from = lenses.partition_point(|lens| lens.line < row.line);
        let titled = lenses[from..]
            .iter()
            .enumerate()
            .take_while(|(_, lens)| lens.line == row.line)
            .filter_map(|(k, lens)| Some((from + k, lens.title.as_deref()?)))
            .filter(|(_, title)| !title.is_empty());
        for (n, (index, title)) in titled.enumerate() {
            if n > 0 {
                if x + 3 > text.right() {
                    break;
                }
                buf.set_string(x, y, " | ", bar);
                x += 3;
            }
            let room = text.right().saturating_sub(x);
            let width = (title.width() as u16).min(room);
            if width == 0 {
                break;
            }
            let (end, _) = buf.set_stringn(x, y, title, width as usize, dim);
            hits.push((Rect::new(x, y, end - x, 1), index));
            x = end;
        }
    }
    hits
}

/// Draws a document: line numbers, text, minimap (if room) and scrollbar.
pub(super) fn render_editor(
    frame: &mut Frame,
    ed: &mut Editor,
    area: Rect,
    focused: bool,
    extras: EditorExtras,
) -> DrawnEditor {
    let EditorExtras {
        found,
        blame,
        diagnostics,
        breakpoint_hint,
        stopped,
        chosen,
        placed,
        todos,
        icons,
        lightbulb,
        hints,
        colors,
        zen,
    } = extras;
    let inner = area;

    paint_background_glow(frame.buffer_mut(), inner);

    let buffer_lines = ed.buffer.len_lines();
    // Padded line numbers, then chevrons and a space.
    let line_numbers = match zen {
        true => LineNumbers::Off,
        false => LineNumbers::of(ed),
    };
    let gutter_width = match line_numbers {
        LineNumbers::Off => 4,
        _ => buffer_lines.to_string().len() as u16 + 4,
    };
    let settings = ed.settings();
    let vertical_look = Look::of(&settings, Axis::Vertical);
    let horizontal_look = Look::of(&settings, Axis::Horizontal);
    let vertical_room = if zen { 0 } else { vertical_look.show.room() };
    let [body, scrollbar] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(vertical_room)]).areas(inner);
    let room = gutter_width + minimap::MIN_TEXT_WIDTH + minimap::WIDTH;
    let minimap_on = settings.minimap && !ed.buffer.is_large() && !zen;
    let (body, minimap_area) = if minimap_on && body.width >= room {
        let [body, minimap_area] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(minimap::WIDTH)])
                .areas(body);
        (body, minimap_area)
    } else {
        (body, Rect::default())
    };
    // Large files aren't wrapped; wrapped text doesn't scroll sideways, so
    // has no horizontal bar.
    let wrap = settings.wrap_width().filter(|_| !ed.buffer.is_large());
    ed.set_wrap(wrap);
    let horizontal_room = if zen || wrap.is_some() {
        0
    } else {
        horizontal_look.show.room()
    };
    let [body, bottom] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(horizontal_room)]).areas(body);
    let [gutter, text] =
        Layout::horizontal([Constraint::Length(gutter_width), Constraint::Fill(1)]).areas(body);
    let hscrollbar = Rect::new(text.x, bottom.y, text.width, bottom.height);
    ed.prepare_view(text.width as usize, text.height as usize);
    // Zero-size text area: nothing to paint.
    if text.is_empty() {
        return DrawnEditor {
            body,
            text,
            minimap: Rect::default(),
            minimap_top: 0,
            highlight_pending: false,
            sticky: Vec::new(),
            conflict_actions: Vec::new(),
            blame: None,
            lightbulb: None,
            inlays: Vec::new(),
            lenses: Vec::new(),
            gliding: false,
            scrollbars: Vec::new(),
        };
    }
    let cursor = ed.cursor();
    let scroll_line = ed.shown_scroll_line();
    let scroll_vcol = ed.scroll_vcol();
    // Visible rows, folds skipped; `visible` spans their lines.
    let rows = ed.view_rows().to_vec();
    let visible = scroll_line..rows.last().map_or(scroll_line, |last| last.line + 1);

    // The minimap shows up to two lines per row; highlight those too.
    let minimap_top =
        minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line);
    let minimap_end = minimap_top + 2 * minimap_area.height as usize;
    let highlighted = ed.highlight(
        visible.end.max(minimap_end),
        Instant::now() + HIGHLIGHT_BUDGET,
    );

    // Gutter: git markers, then fold chevrons (bright when folded). Brackets
    // come after highlighting, which tells them from strings.
    let chevrons = !ed.buffer.is_large();
    let folding: Vec<Option<bool>> = rows
        .iter()
        .map(|row| {
            let i = row.line;
            if !chevrons || row.start > 0 || row.lens {
                None
            } else if ed.is_folded(i) {
                Some(true)
            } else {
                ed.fold_range(i).map(|_| false)
            }
        })
        .collect();
    let bookmarks = ed.bookmarks().to_vec();
    let breakpoints = ed.breakpoints().to_vec();
    let markers = ed.line_markers();
    let numbers: Vec<Line> = rows
        .iter()
        .zip(&folding)
        .map(|(row, folding)| {
            let i = row.line;
            let style = if i == cursor.line {
                Style::new()
                    .fg(theme::palette().emphasis)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(theme::palette().border)
            };
            let marker = match markers.get(i).copied().flatten() {
                _ if row.lens => Span::raw(" "),
                None => Span::raw(" "),
                Some(LineMarker::Added) => {
                    Span::styled("▎", Style::new().fg(theme::palette().gutter_added))
                }
                Some(LineMarker::Modified) => {
                    Span::styled("▎", Style::new().fg(theme::palette().gutter_modified))
                }
                Some(LineMarker::DeletedAbove) => {
                    Span::styled("▔", Style::new().fg(theme::palette().gutter_deleted))
                }
                Some(LineMarker::DeletedBelow) => {
                    Span::styled("▁", Style::new().fg(theme::palette().gutter_deleted))
                }
            };
            let chevron = match folding {
                Some(true) => Span::styled(
                    icons.chevron(false),
                    Style::new().fg(theme::palette().emphasis),
                ),
                Some(false) => Span::styled(
                    icons.chevron(true),
                    Style::new().fg(theme::lerp(
                        theme::palette().bg,
                        theme::palette().border,
                        0.7,
                    )),
                ),
                None => Span::raw(" "),
            };
            // Wrapped lines number their first row; relative numbers count from
            // the cursor line.
            let number = match line_numbers {
                _ if row.start > 0 || row.lens => String::new(),
                LineNumbers::Off => String::new(),
                LineNumbers::Relative if i != cursor.line => i.abs_diff(cursor.line).to_string(),
                _ => (i + 1).to_string(),
            };
            // A breakpoint, else a bookmark, in the cell the number's
            // padding always leaves; the mouse over it shows where one goes.
            let width = gutter_width as usize - 3;
            let first = row.start == 0 && !row.lens;
            let breakpoint = breakpoints
                .binary_search_by_key(&i, |b| b.line)
                .ok()
                .map(|at| &breakpoints[at])
                .filter(|_| first);
            let faint = theme::lerp(theme::palette().bg, theme::palette().diagnostic_error, 0.45);
            let mark = if first && stopped == Some(i) {
                Some(Span::styled(
                    "▶",
                    Style::new().fg(theme::palette().diagnostic_warning),
                ))
            } else if let Some(b) = breakpoint {
                // While debugging, one the adapter could not place is faint.
                let verified = placed
                    .is_none_or(|placed| placed.iter().any(|p| p.line == b.line && p.verified));
                let color = match (b.enabled, verified) {
                    (false, _) => theme::palette().border,
                    (true, false) => faint,
                    (true, true) => theme::palette().diagnostic_error,
                };
                Some(Span::styled(icons.breakpoint(b), Style::new().fg(color)))
            } else if first && breakpoint_hint == Some(i) {
                let hint = crate::editor::Breakpoint::at(i);
                Some(Span::styled(
                    icons.breakpoint(&hint),
                    Style::new().fg(faint),
                ))
            } else if first && bookmarks.binary_search(&i).is_ok() {
                Some(Span::styled(
                    icons.bookmark(),
                    Style::new().fg(theme::palette().accent),
                ))
            } else {
                None
            };
            let mut spans = match mark {
                Some(mark) => vec![
                    mark,
                    Span::styled(format!("{number:>w$}", w = width - 1), style),
                ],
                None => vec![Span::styled(format!("{number:>width$}"), style)],
            };
            spans.extend([marker, chevron, Span::raw(" ")]);
            Line::from(spans)
        })
        .collect();
    let lines: Vec<Line> = rows
        .iter()
        .map(|row| {
            let runs = ed.line_runs(row.line);
            let styles = runs
                .iter()
                .flat_map(|run| std::iter::repeat_n(run.style, run.len))
                .chain(std::iter::repeat(Style::new()));
            // Wrapped rows start at the indent.
            let mut spans = vec![Span::raw(" ".repeat(row.x))];
            spans.extend(
                text::visible_runs(
                    ed.buffer.line_chars(row.line).take(row.end).zip(styles),
                    row.vcol + scroll_vcol,
                    (text.width as usize).saturating_sub(row.x),
                )
                .into_iter()
                .map(|(content, style)| Span::styled(content, style)),
            );
            Line::from(spans)
        })
        .collect();

    frame.render_widget(Paragraph::new(numbers), gutter);
    frame.render_widget(Paragraph::new(lines), text);
    // `editor.renderLineHighlight`: every cursor's row, under everything
    // painted later. The column comes after inlay hints, which shift cells.
    let lit = focused || !settings.line_highlight_only_when_focus;
    let mode = settings.render_line_highlight.as_str();
    let line_mark = lit && matches!(mode, "line" | "all");
    let gutter_mark = lit && matches!(mode, "gutter" | "all");
    let row_tint = line_mark && settings.line_highlight_style == "background";
    let mut cursor_rows: Vec<u16> = std::iter::once(cursor)
        .chain(ed.carets().iter().map(|caret| caret.cursor))
        .filter_map(|at| {
            let vcol = text::vcol_of(ed.buffer.line_chars(at.line), at.col);
            let row = ed.cell_of(at.line, vcol).map(|(row, _)| row);
            row.or(ed.row_of(at.line))
        })
        .map(|row| text.y + row as u16)
        .collect();
    cursor_rows.sort_unstable();
    cursor_rows.dedup();
    {
        let buf = frame.buffer_mut();
        for &y in &cursor_rows {
            if row_tint {
                (text.x..text.right()).for_each(|x| wash(&mut buf[(x, y)]));
            }
            if gutter_mark {
                (gutter.x..gutter.right()).for_each(|x| wash(&mut buf[(x, y)]));
            }
        }
    }
    // The line the program is stopped on, tinted across; a caller's chosen
    // in the Call Stack, green.
    let palette = theme::palette();
    let tints = [
        (stopped, palette.diagnostic_warning, 0.22),
        (chosen, palette.git_added, 0.18),
    ];
    for (line, color, amount) in tints {
        let Some(line) = line else {
            continue;
        };
        let tint = theme::lerp(palette.bg, color, amount);
        let buf = frame.buffer_mut();
        for (y, row) in (text.y..text.bottom()).zip(&rows) {
            if row.line == line && !row.lens {
                for x in text.x..text.right() {
                    buf[(x, y)].bg = tint;
                }
            }
        }
    }
    let lenses = paint_code_lenses(frame.buffer_mut(), ed, &rows, text);
    let conflicts = ed.conflicts();
    paint_conflicts(frame.buffer_mut(), ed, &conflicts, text);
    // Folded lines end with `⋯`.
    for row in rows.iter().filter(|row| row.last) {
        let line = row.line;
        if !ed.is_folded(line) {
            continue;
        }
        let end = text::vcol_of(ed.buffer.line_chars(line), ed.buffer.line_len(line));
        if let Some((row, x)) = ed.cell_of(line, end)
            && x + 3 <= text.width as usize
        {
            frame.render_widget(
                Span::styled(
                    " ⋯ ",
                    Style::new().fg(theme::palette().fg).bg(theme::lerp(
                        theme::palette().bg,
                        theme::palette().border,
                        0.35,
                    )),
                ),
                Rect::new(text.x + x as u16, text.y + row as u16, 3, 1),
            );
        }
    }
    let carets = ed.carets().to_vec();
    let selections = ed
        .selection()
        .into_iter()
        .chain(carets.iter().filter_map(|caret| caret.selection()));
    for (start, end) in selections.collect::<Vec<_>>() {
        let tint = (theme::palette().selection, theme::SELECTION_ALPHA);
        tint_range(
            frame.buffer_mut(),
            ed,
            visible.clone(),
            text,
            start,
            end,
            tint,
        );
    }
    // Word highlight under find matches, which replace it in the minimap while
    // find is open.
    let occurrences = if ed.settings().occurrences_highlight == "off" {
        Vec::new()
    } else {
        // Where they are painted: the text and the minimap.
        let lines = visible.start.min(minimap_top)..visible.end.max(minimap_end);
        ed.word_occurrences(lines).to_vec()
    };
    paint_occurrences(frame.buffer_mut(), ed, visible.clone(), text, &occurrences);
    if let Some((matches, current)) = found {
        paint_matches(
            frame.buffer_mut(),
            ed,
            visible.clone(),
            text,
            matches,
            current,
        );
    }
    lsp::paint_diagnostics(frame.buffer_mut(), ed, visible.clone(), text, diagnostics);
    paint_whitespace(frame.buffer_mut(), ed, visible.clone(), text);
    paint_indent_guides(frame.buffer_mut(), ed, visible.clone(), text);
    paint_brackets(frame.buffer_mut(), ed, visible.clone(), text);
    super::links::link_editor(frame.buffer_mut(), ed, visible.clone(), text);
    // On top of the text's marks, which shift with it; rulers stay put.
    let (hints, skip) = hints.unwrap_or((&[], None));
    let marks = with_swatches(ed, visible.clone(), hints, colors);
    let inlays = paint_inlay_hints(frame.buffer_mut(), ed, text, &marks, skip);
    // Cell `x` of `row` shifted by preceding hints (a hint at `x` goes after
    // it, clear of the cursor).
    let shifted = |row: usize, x: usize| {
        let y = text.y + row as u16;
        let before: u16 = inlays
            .iter()
            .filter(|(r, at)| r.y == y && *at < x)
            .map(|(r, _)| r.width)
            .sum();
        x + before as usize
    };
    paint_rulers(frame.buffer_mut(), ed, visible.clone(), text);
    // `vcrust.columnHighlight`: straight down from the first cursor as drawn,
    // past hints before it; faint enough to show what is under it.
    let column = ed
        .cell_of(cursor.line, ed.cursor_vcol())
        .map(|(row, x)| shifted(row, x))
        .filter(|&x| x < text.width as usize);
    if lit
        && settings.column_highlight
        && let Some(x) = column
    {
        let buf = frame.buffer_mut();
        let x = text.x + x as u16;
        for y in text.y..text.bottom() {
            // Where it crosses a tinted row, once.
            if !(row_tint && cursor_rows.binary_search(&y).is_ok()) {
                wash(&mut buf[(x, y)]);
            }
        }
    }

    let bar = Bar::new(buffer_lines, text.height as usize, scroll_line);
    scrollbar::render(frame.buffer_mut(), scrollbar, bar, vertical_look);
    let mark = vertical_look.thumb.to_string();
    lsp::paint_scrollbar_marks(
        frame.buffer_mut(),
        scrollbar,
        buffer_lines,
        diagnostics,
        &mark,
    );
    paint_conflict_scrollbar(
        frame.buffer_mut(),
        scrollbar,
        buffer_lines,
        &conflicts,
        &mark,
    );
    paint_todo_scrollbar(frame.buffer_mut(), scrollbar, buffer_lines, todos, &mark);
    paint_breakpoint_scrollbar(
        frame.buffer_mut(),
        scrollbar,
        buffer_lines,
        ed.breakpoints(),
        &mark,
    );
    paint_bookmark_scrollbar(
        frame.buffer_mut(),
        scrollbar,
        buffer_lines,
        ed.bookmarks(),
        &mark,
    );
    let mut scrollbars = vec![(scrollbar, bar, Axis::Vertical)];
    if !hscrollbar.is_empty() {
        // As far as the wheel goes: the widest line shown, and a column past.
        let widest = rows
            .iter()
            .map(|r| ed.line_width(r.line))
            .max()
            .unwrap_or(0);
        let width = text.width as usize;
        let total = (widest + 1).max(scroll_vcol + width);
        let bar = Bar::new(total, width, scroll_vcol);
        scrollbar::render(frame.buffer_mut(), hscrollbar, bar, horizontal_look);
        scrollbars.push((hscrollbar, bar, Axis::Horizontal));
    }

    let mut blame_area = None;
    let mut lightbulb_area = None;
    let vcol = ed.cursor_vcol();
    let cursor_cell = ed
        .cell_of(cursor.line, vcol)
        .map(|(row, x)| (row, shifted(row, x)))
        .filter(|&(_, x)| x < text.width as usize);
    if line_mark && !row_tint {
        for &y in &cursor_rows {
            underline_row(frame.buffer_mut(), Rect::new(text.x, y, text.width, 1));
        }
    }
    if let Some(row) = cursor_cell.map(|(row, _)| row).or(ed.row_of(cursor.line)) {
        let row = text.y + row as u16;

        // Lightbulb in the gutter's first column.
        if lightbulb && gutter.width > 0 {
            let rect = Rect::new(gutter.x, row, 1, 1);
            frame.render_widget(
                Span::styled(
                    icons.lightbulb(),
                    Style::new().fg(theme::palette().emphasis),
                ),
                rect,
            );
            lightbulb_area = Some(rect);
        }

        // Blame, faded, three columns after the text.
        if let Some(blame) = blame {
            let end = text::vcol_of(
                ed.buffer.line_chars(cursor.line),
                ed.buffer.line_len(cursor.line),
            );
            if let Some((row, x)) = ed
                .cell_of(cursor.line, end + 3)
                .map(|(row, x)| (row, shifted(row, x)))
                .filter(|&(_, x)| x < text.width as usize)
            {
                let row = text.y + row as u16;
                let area = Rect::new(text.x + x as u16, row, text.width - x as u16, 1);
                let width = (blame.width() as u16).min(area.width);
                blame_area = Some(Rect::new(area.x, area.y, width, 1));
                frame.render_widget(
                    Span::styled(
                        blame,
                        Style::new()
                            .fg(theme::lerp(
                                theme::palette().bg,
                                theme::palette().border,
                                0.8,
                            ))
                            .add_modifier(Modifier::ITALIC),
                    ),
                    area,
                );
            }
        }

        if focused && let Some((_, x)) = cursor_cell {
            frame.set_cursor_position((text.x + x as u16, row));
        }
    }

    // The other carets, as reversed cells.
    for caret in &carets {
        let line = caret.cursor.line;
        let vcol = text::vcol_of(ed.buffer.line_chars(line), caret.cursor.col);
        if let Some((row, x)) = ed
            .cell_of(line, vcol)
            .map(|(row, x)| (row, shifted(row, x)))
            .filter(|&(_, x)| x < text.width as usize)
            && let Some(cell) = frame
                .buffer_mut()
                .cell_mut((text.x + x as u16, text.y + row as u16))
        {
            cell.modifier.insert(Modifier::REVERSED);
        }
    }

    // Over the blame, which marker lines don't need.
    let conflict_actions = render_conflict_actions(frame.buffer_mut(), ed, &conflicts, text);

    // Over the rows above the cursor, never covering it.
    let sticky = if ed.settings().sticky_scroll {
        let cursor_row = cursor_cell
            .map(|(row, _)| row)
            .or(ed.row_of(cursor.line))
            .unwrap_or(usize::MAX);
        let max = STICKY_MAX.min(text.height as usize / 3).min(cursor_row);
        let lines = ed.sticky_lines(max);
        render_sticky(frame.buffer_mut(), ed, &lines, body, gutter_width, icons)
    } else {
        Vec::new()
    };

    let minimap_top = if minimap_area.is_empty() {
        0
    } else {
        let top = minimap::top_line(buffer_lines, 2 * minimap_area.height as usize, scroll_line);
        let lines = top..top + 2 * minimap_area.height as usize;
        let mut marks = match found {
            Some((matches, _)) => {
                minimap_marks(ed, matches, lines.clone(), theme::palette().minimap_find)
            }
            None => minimap_marks(
                ed,
                &occurrences,
                lines.clone(),
                theme::palette().minimap_occurrence,
            ),
        };
        marks.extend(lsp::minimap_marks(ed, diagnostics, lines.clone()));
        marks.extend(conflict_minimap_marks(&conflicts, lines.clone()));
        marks.extend(todo_minimap_marks(todos, lines.clone()));
        marks.extend(breakpoint_minimap_marks(ed.breakpoints(), lines.clone()));
        marks.extend(bookmark_minimap_marks(ed.bookmarks(), lines.clone()));
        // Last, so nothing covers them.
        marks.extend(git_minimap_marks(ed.line_markers(), lines));
        marks.sort_by_key(|mark| mark.line);
        minimap::render(frame.buffer_mut(), minimap_area, ed, &marks)
    };

    DrawnEditor {
        body,
        text,
        minimap: minimap_area,
        minimap_top,
        highlight_pending: !highlighted,
        sticky,
        conflict_actions,
        blame: blame_area,
        lightbulb: lightbulb_area,
        inlays: inlays.into_iter().map(|(rect, _)| rect).collect(),
        lenses,
        gliding: ed.glide_wait().is_some(),
        scrollbars,
    }
}

/// Git changes in the minimap: a bar in its first column, in the gutter's
/// colors, as VS Code draws them.
/// Breakpoints at the minimap's left edge, in red (off: dim).
fn breakpoint_minimap_marks(
    breakpoints: &[crate::editor::Breakpoint],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    breakpoints
        .iter()
        .filter(|b| lines.contains(&b.line))
        .map(|b| minimap::Mark {
            line: b.line,
            from: 0,
            to: 2,
            color: breakpoint_color(b),
        })
        .collect()
}

/// Breakpoints in the scrollbar.
fn paint_breakpoint_scrollbar(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    breakpoints: &[crate::editor::Breakpoint],
    mark: &str,
) {
    if bar.is_empty() || total == 0 {
        return;
    }
    for b in breakpoints {
        let row = (b.line * bar.height as usize / total).min(bar.height as usize - 1);
        let cell = &mut buf[(bar.x, bar.y + row as u16)];
        cell.set_symbol(mark);
        cell.fg = breakpoint_color(b);
    }
}

/// Red, or dim when off.
fn breakpoint_color(b: &crate::editor::Breakpoint) -> ratatui::style::Color {
    match b.enabled {
        true => theme::palette().diagnostic_error,
        false => theme::palette().border,
    }
}

/// TODO tags in the minimap, over their words, in the accent color.
fn todo_minimap_marks(
    todos: &[crate::lsp::Diagnostic],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    todos
        .iter()
        .filter(|tag| lines.contains(&tag.start.0))
        .map(|tag| minimap::Mark {
            line: tag.start.0,
            from: tag.start.1,
            to: tag.end.1,
            color: theme::palette().accent,
        })
        .collect()
}

/// TODO tags in the scrollbar.
fn paint_todo_scrollbar(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    todos: &[crate::lsp::Diagnostic],
    mark: &str,
) {
    let lines: Vec<usize> = todos.iter().map(|tag| tag.start.0).collect();
    paint_bookmark_scrollbar(buf, bar, total, &lines, mark);
}

/// Bookmarks at the minimap's right edge (git changes take its left).
fn bookmark_minimap_marks(
    bookmarks: &[usize],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    let width = usize::from(minimap::WIDTH) * minimap::COLS_PER_CELL;
    bookmarks
        .iter()
        .filter(|line| lines.contains(line))
        .map(|&line| minimap::Mark {
            line,
            from: width - minimap::COLS_PER_CELL,
            to: width,
            color: theme::palette().accent,
        })
        .collect()
}

/// Bookmarks in the scrollbar, in the accent color.
fn paint_bookmark_scrollbar(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    bookmarks: &[usize],
    mark: &str,
) {
    if bar.is_empty() || total == 0 {
        return;
    }
    for &line in bookmarks {
        let row = (line * bar.height as usize / total).min(bar.height as usize - 1);
        let cell = &mut buf[(bar.x, bar.y + row as u16)];
        cell.set_symbol(mark);
        cell.fg = theme::palette().accent;
    }
}

fn git_minimap_marks(
    markers: &[Option<LineMarker>],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    let palette = theme::palette();
    let lines = lines.start.min(markers.len())..lines.end.min(markers.len());
    markers[lines.clone()]
        .iter()
        .zip(lines)
        .filter_map(|(marker, line)| {
            let color = match (*marker)? {
                LineMarker::Added => palette.gutter_added,
                LineMarker::Modified => palette.gutter_modified,
                LineMarker::DeletedAbove | LineMarker::DeletedBelow => palette.gutter_deleted,
            };
            Some(minimap::Mark {
                line,
                from: 0,
                to: minimap::COLS_PER_CELL,
                color,
            })
        })
        .collect()
}

/// `editor.lineNumbers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineNumbers {
    On,
    Off,
    Relative,
}

impl LineNumbers {
    /// `ed`'s; unknown values mean on.
    fn of(ed: &Editor) -> Self {
        match ed.settings().line_numbers.as_str() {
            "off" => Self::Off,
            "relative" => Self::Relative,
            _ => Self::On,
        }
    }
}

/// `editor.stickyScroll.maxLineCount`.
const STICKY_MAX: usize = 5;

/// Draws sticky `lines` over `body`'s top rows on a raised background,
/// underlining the last if text continues. Returns each row and line.
fn render_sticky(
    buf: &mut Buffer,
    ed: &Editor,
    lines: &[usize],
    body: Rect,
    gutter_width: u16,
    icons: crate::icons::IconSet,
) -> Vec<(Rect, usize)> {
    let p = theme::palette();
    let text_width = body.width.saturating_sub(gutter_width) as usize;
    let mut drawn = Vec::new();
    let numbered = LineNumbers::of(ed) != LineNumbers::Off;
    for (i, &line) in lines.iter().enumerate() {
        let number = if numbered {
            (line + 1).to_string()
        } else {
            String::new()
        };
        let row = Rect::new(body.x, body.y + i as u16, body.width, 1);
        if row.y >= body.bottom() {
            break;
        }
        ratatui::widgets::Widget::render(Clear, row, buf);
        buf.set_style(row, Style::new().bg(p.surface).fg(p.fg));
        let runs = ed.line_runs(line);
        let styles = runs
            .iter()
            .flat_map(|run| std::iter::repeat_n(run.style, run.len))
            .chain(std::iter::repeat(Style::new()));
        let mut spans = vec![
            Span::styled(
                format!("{number:>w$}", w = gutter_width as usize - 3),
                Style::new().fg(p.border),
            ),
            Span::raw(" "),
            Span::styled(
                icons.chevron(true),
                Style::new().fg(theme::lerp(p.bg, p.border, 0.7)),
            ),
            Span::raw(" "),
        ];
        spans.extend(
            text::visible_runs(
                ed.buffer.line_chars(line).zip(styles),
                ed.scroll_vcol(),
                text_width,
            )
            .into_iter()
            .map(|(content, style)| Span::styled(content, style)),
        );
        ratatui::widgets::Widget::render(Line::from(spans), row, buf);
        if i + 1 == lines.len() {
            for x in row.left()..row.right() {
                buf[(x, row.y)].set_style(
                    Style::new()
                        .add_modifier(Modifier::UNDERLINED)
                        .underline_color(p.border),
                );
            }
        }
        drawn.push((row, line));
    }
    drawn
}

/// Matches on `lines` for the minimap, each on its start line.
pub(super) fn minimap_marks(
    ed: &Editor,
    matches: &[std::ops::Range<usize>],
    lines: std::ops::Range<usize>,
    color: Color,
) -> Vec<minimap::Mark> {
    let lines = lines.start..lines.end.min(ed.buffer.len_lines());
    if lines.is_empty() {
        return Vec::new();
    }
    let first = ed.buffer.char_idx(lines.start, 0);
    let from = matches.partition_point(|m| m.end <= first);
    let mut marks = Vec::new();
    for m in &matches[from..] {
        let start = position(ed, m.start);
        if start.line >= lines.end {
            break;
        }
        let end = position(ed, m.end);
        let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(start.line), col);
        let to = if end.line == start.line {
            end.col
        } else {
            ed.buffer.line_len(start.line)
        };
        marks.push(minimap::Mark {
            line: start.line,
            from: vcol(start.col),
            to: vcol(to).max(vcol(start.col) + 1),
            color,
        });
    }
    marks
}
