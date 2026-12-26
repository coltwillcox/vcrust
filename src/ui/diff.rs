//! The diff editor and the peek at a change.

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Borders, Clear},
};
use unicode_width::UnicodeWidthStr;

use super::{HIGHLIGHT_BUDGET, paint_background_glow, purple_border, underline_row};
use crate::{
    app::{App, BlockAction, BlockButton, DiffHit, LineStage, PeekButton, ScrollbarHit},
    diff::{DiffDoc, DiffKind, Row as DiffRow},
    editor::{Editor, Position},
    find::Button,
    icons::GitAction,
    scrollbar::{self, Axis, Bar, Look},
    text, theme,
};

/// A diff tab: side by side with filler for missing lines, or inline. The
/// working tree side is the live editor, cursor and selection included.
pub(super) fn render_diff(
    frame: &mut Frame,
    app: &mut App,
    group: usize,
    area: Rect,
    focused: bool,
) {
    paint_background_glow(frame.buffer_mut(), area);
    let Some(kind) = app.workspace.group_diff(group) else {
        return;
    };
    let Some(path) = app.workspace.group_diff_path(group) else {
        return;
    };
    // `diffEditor.useInlineViewWhenSpaceIsLimited`.
    let inline = app.diff_inline || area.width < 70;
    let snapshot = &app.git.snapshot;
    let (head, index) = (
        text_in(&snapshot.heads, &path),
        text_in(&snapshot.bases, &path),
    );
    // Read when the commit diff opened.
    let commit = match kind {
        DiffKind::Commit(id) => app.commit_texts.get(&(path.clone(), id)),
        _ => None,
    };
    let doc = app.diffs.entry((path.clone(), kind)).or_default();
    let mut hit = DiffHit {
        group,
        area,
        ..DiffHit::default()
    };
    let mut pending = false;
    let mut drawn_bar = None;
    // Working tree rows stage, staged ones unstage; others have no buttons.
    let unstage = match kind {
        DiffKind::WorkingTree => Some(false),
        DiffKind::Staged => Some(true),
        DiffKind::Commit(_) | DiffKind::Conflicts => None,
    };
    let mut buttons = Vec::new();
    // The block under the mouse gets Stage / Revert (or Unstage) Block.
    let hovered_block = app
        .diff_block_hover
        .filter(|&(g, _)| g == group)
        .map(|(_, block)| block);
    let icons = app.icons;
    let mut blocks = Vec::new();
    let mut draw = |ed: &mut Editor| {
        match kind {
            DiffKind::WorkingTree => {
                let ed = &*ed;
                doc.update(ed.git_base().unwrap_or(""), None, ed, &path, inline);
            }
            DiffKind::Staged => doc.update(head, Some(index), ed, &path, inline),
            DiffKind::Commit(_) => {
                let (old, new) = commit.map_or(("", ""), |(old, new)| (old, new));
                doc.update(old, Some(new), ed, &path, inline);
            }
            DiffKind::Conflicts => {
                use crate::editor::Resolution;
                let (old, new) = (
                    ed.text_resolved(Resolution::Current),
                    ed.text_resolved(Resolution::Incoming),
                );
                doc.update(&old, Some(&new), ed, &path, inline);
            }
        }
        let look = Look::of(&crate::settings::current(), Axis::Vertical);
        let [body, scrollbar] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(look.show.room())])
                .areas(area);
        let height = body.height as usize;
        doc.height = height;

        // Only the working tree side is editable.
        let editable = kind == DiffKind::WorkingTree;
        let cursor = ed.cursor();
        if editable {
            follow_cursor(doc, cursor, height);
        }
        let shown: Vec<DiffRow> = doc
            .rows
            .iter()
            .skip(doc.scroll)
            .take(height)
            .copied()
            .collect();
        // A column for the rows' `+` / `−`.
        let (actions, body) = match unstage {
            Some(_) if body.width > 20 => {
                let [actions, rest] =
                    Layout::horizontal([Constraint::Length(2), Constraint::Fill(1)]).areas(body);
                (actions, rest)
            }
            _ => (Rect::default(), body),
        };
        let columns = Columns::new(frame.buffer_mut(), doc, ed, body, inline);
        doc.width = columns.new_text.width as usize;
        let scroll_vcol = if editable {
            ed.set_wrap(None);
            ed.prepare_view(columns.new_text.width as usize, height);
            ed.scroll_vcol()
        } else {
            doc.scroll_vcol
        };
        pending = !highlight_rows(doc, ed, &shown);

        let painter = RowPainter {
            doc,
            ed,
            columns,
            scroll_vcol,
            cursor_line: editable.then_some(cursor.line),
            selection: ed.selection().filter(|_| editable),
        };
        // A read-only diff's selected rows (Unstage Selected Ranges).
        let selected_rows = doc.selected_rows().filter(|_| !editable);
        let first_row = doc.scroll;
        let buf = frame.buffer_mut();
        for (i, row) in shown.iter().enumerate() {
            let y = body.y + i as u16;
            if inline {
                painter.inline_row(buf, y, row);
                if row.new.is_some() {
                    hit_line(&mut hit, i, row.new);
                }
            } else {
                painter.side_by_side_row(buf, y, row);
                hit_line(&mut hit, i, row.new);
            }
            painter.selection_row(buf, y, row);
            if selected_rows
                .as_ref()
                .is_some_and(|rows| rows.contains(&(first_row + i)))
            {
                tint_selected(buf, Rect::new(body.x, y, body.width, 1));
            }
            if let Some(unstage) = unstage.filter(|_| row.changed && !actions.is_empty()) {
                let button = Rect::new(actions.x, y, 1, 1);
                let sign = if unstage { "−" } else { "+" };
                buf[(button.x, y)].set_symbol(sign).set_style(
                    Style::new()
                        .fg(theme::palette().emphasis)
                        .add_modifier(Modifier::BOLD),
                );
                let stage = LineStage {
                    group,
                    row: first_row + i,
                    unstage,
                };
                buttons.push((button, stage));
            }
        }
        if let (Some(block), Some(unstage)) = (hovered_block, unstage)
            && let Some(rows) = doc.block_rows(block)
        {
            // On its first row in view.
            let top = (*rows.start()).max(doc.scroll);
            if top <= *rows.end() && top < doc.scroll + height {
                let y = body.y + (top - doc.scroll) as u16;
                let actions = match unstage {
                    true => &[BlockAction::Unstage][..],
                    false => &[BlockAction::Stage, BlockAction::Revert],
                };
                let style = Style::new().fg(theme::palette().emphasis).bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.6,
                ));
                let mut right = body.right();
                for &action in actions.iter().rev() {
                    let icon = match action {
                        BlockAction::Stage => icons.git(GitAction::Stage),
                        BlockAction::Revert => icons.git(GitAction::Discard),
                        BlockAction::Unstage => icons.git(GitAction::Unstage),
                    };
                    let text = format!(" {icon} {} ", action.label());
                    let width = text.width() as u16;
                    if right < body.x + width + 1 {
                        break;
                    }
                    right -= width;
                    buf.set_string(right, y, &text, style);
                    let rect = Rect::new(right, y, width, 1);
                    blocks.push((
                        rect,
                        BlockButton {
                            group,
                            block,
                            action,
                        },
                    ));
                    right -= 1;
                }
            }
        }

        let bar = Bar::new(doc.rows.len(), height, doc.scroll);
        scrollbar::render(frame.buffer_mut(), scrollbar, bar, look);
        drawn_bar = Some((scrollbar, bar));

        // Cursor on the new side.
        let new_text = columns.new_text;
        if editable && let Some(i) = shown.iter().position(|r| r.new == Some(cursor.line)) {
            let y = body.y + i as u16;
            underline_row(
                frame.buffer_mut(),
                Rect::new(new_text.x, y, new_text.width, 1),
            );
            let vcol = ed.cursor_vcol();
            if focused && (scroll_vcol..scroll_vcol + new_text.width as usize).contains(&vcol) {
                frame.set_cursor_position((new_text.x + (vcol - scroll_vcol) as u16, y));
            }
        }
        hit.text = new_text;
    };
    // A commit's file needn't be open: an empty editor stands in.
    if matches!(kind, DiffKind::Commit(_)) {
        draw(&mut Editor::new(crate::buffer::Buffer::from_str("")));
    } else {
        app.workspace.with_group(group, draw);
    }
    app.view.highlight_pending |= pending;
    app.view.diff_hits.push(hit);
    app.view.line_stage_buttons.extend(buttons);
    app.view.block_buttons.extend(blocks);
    if let Some((area, bar)) = drawn_bar {
        app.view.scrollbars.push(ScrollbarHit {
            group,
            area,
            bar,
            axis: Axis::Vertical,
        });
    }
}

/// Follows cursor moves: a step past an edge scrolls a row; a jump centers at a
/// third.
fn follow_cursor(doc: &mut DiffDoc, cursor: Position, height: usize) {
    if doc.last_cursor == Some((cursor.line, cursor.col)) {
        return;
    }
    doc.last_cursor = Some((cursor.line, cursor.col));
    let Some(row) = doc.row_of(cursor.line) else {
        return;
    };
    let bottom = doc.scroll + height;
    if row + 1 == doc.scroll {
        doc.scroll = row;
    } else if row == bottom {
        doc.scroll += 1;
    } else if row < doc.scroll || row > bottom {
        doc.scroll = row.saturating_sub(height / 3);
    }
}

/// Column layout. Inline shares one gutter (old, then new number) and one text
/// column.
#[derive(Clone, Copy)]
struct Columns {
    old_gutter: Rect,
    old_text: Rect,
    new_gutter: Rect,
    new_text: Rect,
    old_digits: u16,
    new_digits: u16,
}

impl Columns {
    /// Side by side also draws the divider.
    fn new(buf: &mut Buffer, doc: &DiffDoc, ed: &Editor, body: Rect, inline: bool) -> Self {
        let old_lines = doc.old.as_ref().map_or(1, |s| s.buffer.len_lines());
        let new_lines = match &doc.new {
            Some(side) => side.buffer.len_lines(),
            None => ed.buffer.len_lines(),
        };
        let digits = |n: usize| n.to_string().len() as u16;
        let (old_digits, new_digits) = (digits(old_lines), digits(new_lines));
        if inline {
            let gutter = old_digits + new_digits + 4;
            let [gutter, text] =
                Layout::horizontal([Constraint::Length(gutter), Constraint::Fill(1)]).areas(body);
            return Self {
                old_gutter: gutter,
                old_text: text,
                new_gutter: gutter,
                new_text: text,
                old_digits,
                new_digits,
            };
        }
        let [left, separator, right] = Layout::horizontal([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Fill(1),
        ])
        .areas(body);
        for y in separator.y..separator.bottom() {
            buf[(separator.x, y)]
                .set_symbol("│")
                .set_fg(theme::palette().border);
        }
        let [old_gutter, old_text] =
            Layout::horizontal([Constraint::Length(old_digits + 2), Constraint::Fill(1)])
                .areas(left);
        let [new_gutter, new_text] =
            Layout::horizontal([Constraint::Length(new_digits + 2), Constraint::Fill(1)])
                .areas(right);
        Self {
            old_gutter,
            old_text,
            new_gutter,
            new_text,
            old_digits,
            new_digits,
        }
    }
}

/// Highlights both sides up to the shown rows, for a few ms. Returns whether
/// done.
fn highlight_rows(doc: &mut DiffDoc, ed: &mut Editor, shown: &[DiffRow]) -> bool {
    let deadline = Instant::now() + HIGHLIGHT_BUDGET;
    let end = |line: fn(&DiffRow) -> Option<usize>| {
        shown.iter().filter_map(line).max().map_or(0, |l| l + 1)
    };
    let (old_end, new_end) = (end(|r| r.old), end(|r| r.new));
    let mut done = true;
    if let Some(side) = &mut doc.old {
        done &= side.highlight(old_end, deadline);
    }
    done &= match &mut doc.new {
        Some(side) => side.highlight(new_end, deadline),
        None => ed.highlight(new_end, deadline),
    };
    done
}

/// Draws diff rows once highlighted.
struct RowPainter<'a> {
    doc: &'a DiffDoc,
    ed: &'a Editor,
    columns: Columns,
    scroll_vcol: usize,
    /// Cursor line, when the new side is the editor.
    cursor_line: Option<usize>,
    selection: Option<(Position, Position)>,
}

impl RowPainter<'_> {
    /// Emphasize the cursor's line number on the new side.
    fn number_style(&self, line: usize, new: bool) -> Style {
        if new && self.cursor_line == Some(line) {
            Style::new()
                .fg(theme::palette().emphasis)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().border)
        }
    }

    /// Draws `line` of the new or old side into `rect`.
    fn draw_line(&self, buf: &mut Buffer, new: bool, line: usize, rect: Rect) {
        if new {
            draw_diff_line(
                buf,
                self.ed,
                self.doc.new.as_ref(),
                line,
                rect,
                self.scroll_vcol,
            );
        } else if let Some(side) = &self.doc.old {
            draw_side_line(buf, side, line, rect, self.scroll_vcol);
        }
    }

    /// Inline: both numbers, `-` or `+`, the line.
    fn inline_row(&self, buf: &mut Buffer, y: u16, row: &DiffRow) {
        let Columns {
            old_gutter,
            old_text,
            old_digits,
            new_digits,
            ..
        } = self.columns;
        let (new, line, bg, sign) = match (row.old, row.new) {
            (Some(old), None) => (false, old, Some(theme::palette().diff_removed), "-"),
            (_, Some(new)) if row.changed => (true, new, Some(theme::palette().diff_inserted), "+"),
            (_, Some(new)) => (true, new, None, " "),
            (None, None) => return,
        };
        let old_number = row.old.map(|l| (l + 1).to_string()).unwrap_or_default();
        let new_number = row.new.map(|l| (l + 1).to_string()).unwrap_or_default();
        buf.set_string(
            old_gutter.x,
            y,
            format!(
                "{old_number:>o$} {new_number:>n$} {sign} ",
                o = old_digits as usize,
                n = new_digits as usize
            ),
            self.number_style(line, new),
        );
        let rect = Rect::new(old_text.x, y, old_text.width, 1);
        self.draw_line(buf, new, line, rect);
        if let Some(bg) = bg {
            let whole = Rect::new(old_gutter.x, y, old_gutter.width + rect.width, 1);
            tint_row(buf, whole, bg);
        }
    }

    /// Side by side: number and line per side, or hatched filler.
    fn side_by_side_row(&self, buf: &mut Buffer, y: u16, row: &DiffRow) {
        let c = self.columns;
        for (new, gutter, text, line) in [
            (false, c.old_gutter, c.old_text, row.old),
            (true, c.new_gutter, c.new_text, row.new),
        ] {
            let whole = Rect::new(gutter.x, y, gutter.width + text.width, 1);
            let Some(line) = line else {
                buf.set_string(
                    whole.x,
                    y,
                    "╱".repeat(whole.width as usize),
                    Style::new().fg(theme::palette().diff_filler),
                );
                continue;
            };
            buf.set_string(
                gutter.x,
                y,
                format!("{:>w$} ", line + 1, w = gutter.width as usize - 1),
                self.number_style(line, new),
            );
            self.draw_line(buf, new, line, Rect::new(text.x, y, text.width, 1));
            if row.changed {
                let bg = if new {
                    theme::palette().diff_inserted
                } else {
                    theme::palette().diff_removed
                };
                tint_row(buf, whole, bg);
            }
        }
    }

    /// Selection on working tree lines.
    fn selection_row(&self, buf: &mut Buffer, y: u16, row: &DiffRow) {
        let (Some((start, end)), Some(line)) = (self.selection, row.new) else {
            return;
        };
        if !(start.line..=end.line).contains(&line) {
            return;
        }
        let ed = self.ed;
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
        let (scroll_vcol, new_text) = (self.scroll_vcol, self.columns.new_text);
        for v in from.max(scroll_vcol)..to.min(scroll_vcol + new_text.width as usize) {
            let cell = &mut buf[(new_text.x + (v - scroll_vcol) as u16, y)];
            let background = match cell.bg {
                Color::Rgb(..) => cell.bg,
                _ => theme::palette().bg,
            };
            cell.set_bg(theme::lerp(
                background,
                theme::palette().selection,
                theme::SELECTION_ALPHA,
            ));
        }
    }
}

/// Selection's tint over `row`, its colors kept.
fn tint_selected(buf: &mut Buffer, row: Rect) {
    for x in row.left()..row.right() {
        let cell = &mut buf[(x, row.y)];
        let background = match cell.bg {
            Color::Rgb(..) => cell.bg,
            _ => theme::palette().bg,
        };
        cell.set_bg(theme::lerp(
            background,
            theme::palette().selection,
            theme::SELECTION_ALPHA,
        ));
    }
}

/// A file's text in a snapshot; empty if absent.
fn text_in<'a>(
    texts: &'a std::collections::HashMap<PathBuf, Option<String>>,
    path: &Path,
) -> &'a str {
    texts.get(path).and_then(|t| t.as_deref()).unwrap_or("")
}

/// Records the new line on a row, for clicks.
fn hit_line(hit: &mut DiffHit, row: usize, line: Option<usize>) {
    if hit.lines.len() <= row {
        hit.lines.resize(row + 1, None);
    }
    hit.lines[row] = line;
}

/// A new side line: the editor's, or the index's when staged.
fn draw_diff_line(
    buf: &mut Buffer,
    ed: &Editor,
    index: Option<&crate::diff::Side>,
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    match index {
        Some(side) => draw_side_line(buf, side, line, rect, scroll_vcol),
        None => draw_code(
            buf,
            &ed.buffer,
            &ed.line_runs(line),
            line,
            rect,
            scroll_vcol,
        ),
    }
}

fn draw_side_line(
    buf: &mut Buffer,
    side: &crate::diff::Side,
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    let runs = side.highlighter.line(line).unwrap_or_default();
    draw_code(buf, &side.buffer, runs, line, rect, scroll_vcol);
}

/// Draws a highlighted line into a one-row `rect`.
fn draw_code(
    buf: &mut Buffer,
    buffer: &crate::buffer::Buffer,
    runs: &[crate::syntax::Run],
    line: usize,
    rect: Rect,
    scroll_vcol: usize,
) {
    let styles = runs
        .iter()
        .flat_map(|run| std::iter::repeat_n(run.style, run.len))
        .chain(std::iter::repeat(Style::new()));
    let spans: Vec<Span> = text::visible_runs(
        buffer.line_chars(line).zip(styles),
        scroll_vcol,
        rect.width as usize,
    )
    .into_iter()
    .map(|(content, style)| Span::styled(content, style))
    .collect();
    buf.set_line(rect.x, rect.y, &Line::from(spans), rect.width);
}

fn tint_row(buf: &mut Buffer, row: Rect, bg: Color) {
    for x in row.x..row.right() {
        buf[(x, row.y)].set_bg(bg);
    }
}

/// The change peek (gutter click): removed and added lines, the change number,
/// and stage, revert, previous and next buttons. `None` if the change is gone;
/// draws nothing when off screen.
pub(super) fn render_peek(
    frame: &mut Frame,
    icons: crate::icons::IconSet,
    peek: &crate::app::Peek,
    ed: &Editor,
    body: Rect,
    text: Rect,
) -> Option<(Rect, Vec<(Rect, PeekButton)>)> {
    if ed.buffer.path() != Some(peek.path.as_path()) {
        return None;
    }
    let hunks = ed.change_hunks();
    let hunk = hunks.get(peek.hunk)?;
    let lines = ed.buffer.len_lines();
    let last = if hunk.new.is_empty() {
        hunk.new.start.min(lines - 1)
    } else {
        hunk.new.end - 1
    };
    let Some(last_row) = ed.last_row_of(last).filter(|_| text.height >= 5) else {
        return Some((Rect::default(), Vec::new()));
    };

    let base = ed.git_base().unwrap_or("");
    // Lines as the hunks count them: a lone `\r` breaks one too, and no
    // break goes to the terminal.
    let old: Vec<&str> = crate::diff::unbroken_lines(base).collect();
    let mut rows: Vec<(String, Color)> = Vec::new();
    for line in hunk.old.clone() {
        let content = old.get(line).copied().unwrap_or("");
        rows.push((format!("- {content}"), theme::palette().diff_removed));
    }
    for line in hunk.new.clone() {
        let content: String = ed.buffer.line_chars(line).collect();
        rows.push((format!("+ {content}"), theme::palette().diff_inserted));
    }
    let height = (rows.len() as u16 + 2).min(text.height / 2).max(3);
    let below = text.y + last_row as u16 + 1;
    let y = if below + height <= text.bottom() {
        below
    } else {
        // No room below: above.
        (below - 1).saturating_sub(height).max(text.y)
    };
    // Covering the line numbers too.
    let area = Rect::new(body.x, y, body.width, height);
    frame.render_widget(Clear, area);
    super::mark_box(area);
    let title = format!(
        " {}: {} of {} changes ",
        ed.buffer.name(),
        peek.hunk + 1,
        hunks.len()
    );
    let block = purple_border(Borders::TOP | Borders::BOTTOM)
        .title(Span::styled(
            title,
            Style::new()
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::new().bg(theme::palette().bg));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let buf = frame.buffer_mut();
    for (i, (content, bg)) in rows.iter().take(inner.height as usize).enumerate() {
        let y = inner.y + i as u16;
        let shown: String =
            text::visible_runs(content.chars().map(|c| (c, ())), 0, inner.width as usize)
                .into_iter()
                .map(|(part, ())| part)
                .collect();
        buf.set_string(inner.x, y, shown, Style::new().fg(theme::palette().fg));
        tint_row(buf, Rect::new(inner.x, y, inner.width, 1), *bg);
    }

    let mut buttons = Vec::new();
    let mut right = area.right().saturating_sub(1);
    for (button, icon) in [
        (PeekButton::Close, icons.find_button(Button::Close)),
        (PeekButton::Next, icons.find_button(Button::Next)),
        (PeekButton::Previous, icons.find_button(Button::Previous)),
        (PeekButton::Revert, icons.git(GitAction::Discard)),
        (PeekButton::Stage, icons.git(GitAction::Stage)),
    ] {
        let width = icon.width() as u16 + 2;
        right = right.saturating_sub(width);
        let rect = Rect::new(right, area.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {icon} "), Style::new().fg(theme::palette().info)),
            rect,
        );
        buttons.push((rect, button));
    }
    Some((area, buttons))
}
