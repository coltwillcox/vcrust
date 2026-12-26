//! The status bar and the frame drawn around the workbench.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
};
use unicode_width::UnicodeWidthStr;

use super::{gradient_spans, span_width};
use crate::{
    app::{App, StatusItem},
    layout::Areas,
    text, theme,
};

/// The line above the status bar, joined to the vertical borders.
pub(super) fn render_status_border(frame: &mut Frame, areas: &Areas) {
    let row = areas.status_border;
    let style = Style::new().fg(theme::palette().border);
    frame.render_widget(Line::styled("─".repeat(row.width as usize), style), row);
    let joints = [Some(areas.activity_bar), areas.sidebar]
        .into_iter()
        .flatten()
        .filter(|part| part.width > 0)
        .map(|part| part.right() - 1);
    for x in joints {
        frame.render_widget(Span::styled("┴", style), Rect::new(x, row.y, 1, 1));
    }
}

/// A box-drawing symbol's strokes (up, down, left, right); `None` otherwise.
pub(super) fn strokes(symbol: &str) -> Option<[bool; 4]> {
    Some(match symbol {
        "─" => [false, false, true, true],
        "│" => [true, true, false, false],
        "┌" | "╭" => [false, true, false, true],
        "┐" | "╮" => [false, true, true, false],
        "└" | "╰" => [true, false, false, true],
        "┘" | "╯" => [true, false, true, false],
        "├" => [true, true, false, true],
        "┤" => [true, true, true, false],
        "┬" => [false, true, true, true],
        "┴" => [true, false, true, true],
        "┼" => [true, true, true, true],
        _ => return None,
    })
}

/// The box-drawing symbol with these strokes; corners from `set`.
pub(super) fn stroke_symbol(
    strokes: [bool; 4],
    set: &ratatui::symbols::border::Set<'static>,
) -> &'static str {
    match strokes {
        [true, true, false, false] => "│",
        [false, true, false, true] => set.top_left,
        [false, true, true, false] => set.top_right,
        [true, false, false, true] => set.bottom_left,
        [true, false, true, false] => set.bottom_right,
        [true, true, false, true] => "├",
        [true, true, true, false] => "┤",
        [false, true, true, true] => "┬",
        [true, false, true, true] => "┴",
        [true, true, true, true] => "┼",
        _ => "─",
    }
}

/// `vcrust.outerFrame`: a border around `area`, joined to workbench borders
/// (not to text) that reach it.
pub(super) fn render_outer_frame(buf: &mut Buffer, area: Rect) {
    if area.width < 2 || area.height < 2 {
        return;
    }
    let border = theme::palette().border;
    // Corners as `vcrust.roundedCorners` says; joints stay square.
    let set = super::border_set();
    let (left, right) = (area.left(), area.right() - 1);
    let (top, bottom) = (area.top(), area.bottom() - 1);
    // Whether the workbench line at `at` reaches toward the frame.
    let reaches = |buf: &Buffer, at: (u16, u16), stroke: usize| {
        let cell = &buf[at];
        cell.fg == border && strokes(cell.symbol()).is_some_and(|s| s[stroke])
    };
    let ring = (left..=right)
        .flat_map(|x| [(x, top), (x, bottom)])
        .chain((top + 1..bottom).flat_map(|y| [(left, y), (right, y)]));
    let mut symbols = Vec::new();
    for (x, y) in ring {
        // [up, down, left, right]: along the edge, plus in to a line.
        let mut s = [false; 4];
        if x == left || x == right {
            s[0] = y > top;
            s[1] = y < bottom;
        }
        if y == top || y == bottom {
            s[2] = x > left;
            s[3] = x < right;
        }
        let inside = (left < x && x < right) || (top < y && y < bottom);
        if inside {
            if y == top && top + 1 < bottom {
                s[1] |= reaches(buf, (x, top + 1), 0);
            }
            if y == bottom && bottom > top + 1 {
                s[0] |= reaches(buf, (x, bottom - 1), 1);
            }
            if x == left && left + 1 < right {
                s[3] |= reaches(buf, (left + 1, y), 2);
            }
            if x == right && right > left + 1 {
                s[2] |= reaches(buf, (right - 1, y), 3);
            }
        }
        symbols.push(((x, y), stroke_symbol(s, &set)));
    }
    for (at, symbol) in symbols {
        buf[at].set_symbol(symbol).set_fg(border);
    }
}

/// Status bar: PLAY/REC (PAUSE in the background) badge and messages on the left; position, indentation,
/// encoding, line endings and language on the right. Clicking the line endings
/// converts them.
pub(super) fn render_status(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.status_items.clear();
    // `vcrust.spinners`: one before a running push, pull or fetch and a busy
    // language server.
    let spinners = crate::settings::current().spinners;
    app.view.spinning = false;
    let active = app.workspace.active();

    let badge = if app.paused() {
        " ❚❚ PAUSE "
    } else if let Some(flash) = app.tape_flash() {
        flash.badge()
    } else if active.is_some_and(|ed| ed.buffer.is_dirty()) {
        " ● REC "
    } else {
        " ▶ PLAY "
    };
    let badge_width = (badge.width() as u16).min(area.width);
    app.view
        .status_items
        .push((Rect::new(area.x, area.y, badge_width, 1), StatusItem::Badge));
    let mut left = gradient_spans(badge, &theme::palette().badge_gradient(), true);
    left.push(Span::raw(" "));
    // Branch (opens the picker) and sync counts: `2↓ 1↑`.
    if let Some(branch) = &app.git.snapshot.branch {
        let x = area.x + span_width(&left);
        let label = format!("{} {branch}", app.icons.branch());
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Branch));
        left.push(Span::styled(
            label,
            Style::new().fg(theme::palette().accent),
        ));
        left.push(Span::raw(" "));
        if let Some(upstream) = &app.git.snapshot.upstream {
            let mut label = app.icons.sync().to_string();
            if upstream.ahead + upstream.behind > 0 {
                label.push_str(&format!(" {}↓ {}↑", upstream.behind, upstream.ahead));
            }
            let x = area.x + span_width(&left);
            let width = (label.width() as u16).min(area.right().saturating_sub(x));
            app.view
                .status_items
                .push((Rect::new(x, area.y, width, 1), StatusItem::Sync));
            left.push(Span::styled(label, Style::new().fg(theme::palette().info)));
            left.push(Span::raw(" "));
        } else if app.git.snapshot.publishable {
            // Unpublished branch.
            let label = format!("{} Publish", app.icons.cloud());
            let x = area.x + span_width(&left);
            let width = (label.width() as u16).min(area.right().saturating_sub(x));
            app.view
                .status_items
                .push((Rect::new(x, area.y, width, 1), StatusItem::Publish));
            left.push(Span::styled(label, Style::new().fg(theme::palette().info)));
            left.push(Span::raw(" "));
        }
        left.push(Span::raw(" "));
    }
    // Errors and warnings.
    if app.lsp.active() {
        let (errors, warnings) = app.lsp.counts();
        let (error, warning) = match app.icons {
            crate::icons::IconSet::Nerd => ("\u{ea87}", "\u{ea6c}"),
            crate::icons::IconSet::Plain => ("⊗", "⚠"),
        };
        let x = area.x + span_width(&left);
        let spans = [
            Span::styled(
                format!("{error} {errors}"),
                Style::new().fg(theme::palette().diagnostic_error),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{warning} {warnings}"),
                Style::new().fg(theme::palette().diagnostic_warning),
            ),
        ];
        let width = span_width(&spans).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Problems));
        left.extend(spans);
        left.push(Span::raw("  "));
    }
    // Conflicts; clicking goes to the next.
    let conflicts = active.map_or(0, |ed| ed.conflicts().len());
    if conflicts > 0 {
        let noun = if conflicts == 1 {
            "conflict"
        } else {
            "conflicts"
        };
        let label = format!("⇄ {conflicts} {noun}");
        let x = area.x + span_width(&left);
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Conflicts));
        left.push(Span::styled(
            label,
            Style::new().fg(theme::palette().git_conflict),
        ));
        left.push(Span::raw("  "));
    }
    // Bookmarks: this file's of all; clicking opens their view.
    let (total, here) = app.bookmark_counts();
    if total > 0 {
        let label = format!("{} {here}/{total}", app.icons.bookmark());
        let x = area.x + span_width(&left);
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Bookmarks));
        left.push(Span::styled(
            label,
            Style::new().fg(theme::palette().accent),
        ));
        left.push(Span::raw("  "));
    }
    // The cursor line's blame, when it goes here; a click opens the commit.
    if crate::settings::current().blame_in_status_bar()
        && let Some(blame) = app.blame_text()
    {
        let label = blame.to_owned();
        let x = area.x + span_width(&left);
        let width = (label.width() as u16).min(area.right().saturating_sub(x));
        app.view
            .status_items
            .push((Rect::new(x, area.y, width, 1), StatusItem::Blame));
        left.push(Span::styled(
            label,
            Style::new()
                .fg(theme::palette().border)
                .add_modifier(ratatui::style::Modifier::ITALIC),
        ));
        left.push(Span::raw("  "));
    }
    // Idle hints; clicks run them (except quit).
    let mut hints = Vec::new();
    if spinners && let Some(progress) = app.remote_progress {
        app.view.spinning = !crate::ui::cassette::still();
        left.push(Span::styled(
            format!("{} {progress}", super::spinner()),
            Style::new().fg(theme::palette().emphasis),
        ));
        // Another message since: after it.
        if app.message.as_deref().is_some_and(|msg| msg != progress) {
            left.push(Span::raw("  "));
        }
    }
    let message = app
        .message
        .as_ref()
        .filter(|msg| !spinners || app.remote_progress != Some(msg.as_str()));
    match message {
        Some(msg) => left.push(Span::styled(
            msg.clone(),
            Style::new().fg(theme::palette().emphasis),
        )),
        // `vcrust.keyHints`: three keys, drawn anew each run; a click runs
        // one (but quit). Unbound ones are passed over. Not beside a git
        // spinner, which says what is going on.
        None if crate::settings::current().key_hints
            && !(spinners && app.remote_progress.is_some()) =>
        {
            let faint = Style::new().fg(theme::palette().border);
            let parts = app
                .key_hints
                .iter()
                .filter_map(|&(command, words)| {
                    let key = command.key_label();
                    (!key.is_empty()).then(|| (format!("{key} {words}"), command))
                })
                .take(3);
            for (i, (text, command)) in parts.enumerate() {
                if i > 0 {
                    left.push(Span::styled(" · ", faint));
                }
                let x = area.x + span_width(&left);
                if command != crate::commands::Command::Quit {
                    hints.push((Rect::new(x, area.y, text.width() as u16, 1), command));
                }
                left.push(Span::styled(text, faint));
            }
        }
        None => {}
    }

    let mut items: Vec<(String, Option<StatusItem>)> = Vec::new();
    if let Some(progress) = app.lsp.progress() {
        let mut progress: String = progress.chars().take(48).collect();
        if spinners {
            app.view.spinning = !crate::ui::cassette::still();
            progress = format!("{} {progress}", super::spinner());
        }
        items.push((progress, Some(StatusItem::Progress)));
    }
    if let Some(ed) = active {
        if ed.buffer.is_large() {
            items.push(("Large File: Read-only".into(), None));
        }
        let cursor = ed.cursor();
        let carets = ed.carets();
        // As VS Code: with several carets, their count.
        let mut position = match carets.len() {
            0 => format!("Ln {}, Col {}", cursor.line + 1, ed.cursor_vcol() + 1),
            n => format!("{} selections", n + 1),
        };
        let idx = |p: crate::editor::Position| ed.buffer.char_idx(p.line, p.col);
        let selected = ed.selected_chars()
            + carets
                .iter()
                .filter_map(|caret| caret.selection())
                .map(|(start, end)| idx(end) - idx(start))
                .sum::<usize>();
        if selected > 0 {
            position.push_str(&format!(" ({selected} selected)"));
        }
        items.push((position, Some(StatusItem::Position)));
        // Spaces or tab, and the size.
        let indentation = if ed.indents_with_spaces() {
            "Spaces"
        } else {
            "Tab Size"
        };
        items.push((
            format!("{indentation}: {}", text::tab_size()),
            Some(StatusItem::Indentation),
        ));
        items.push((
            ed.buffer.encoding().label().into(),
            Some(StatusItem::Encoding),
        ));
        items.push((
            ed.buffer.line_ending().label().into(),
            Some(StatusItem::LineEnding),
        ));
        items.push((ed.language().into(), Some(StatusItem::Language)));
    }

    // The bell, with a count while there are unseen notifications.
    let unseen = app.notifications.unseen(app.message.as_deref());
    let bell = app.icons.bell(unseen > 0);
    let bell = match unseen {
        0 => bell.to_string(),
        n => format!("{bell} {n}"),
    };
    items.push((bell, Some(StatusItem::Notifications)));

    // Two spaces apart, one at the right edge.
    let width: u16 = items.iter().map(|(text, _)| text.width() as u16 + 2).sum();
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(width)]).areas(area);

    // Separate areas so long messages clip.
    frame.render_widget(Line::from(left), left_area);
    for (rect, command) in hints {
        let rect = rect.intersection(left_area);
        if !rect.is_empty() {
            app.view.status_items.push((rect, StatusItem::Run(command)));
        }
    }
    let mut x = right_area.x + 1;
    for (text, item) in items {
        let item_area = Rect::new(x, area.y, text.width() as u16, 1).intersection(right_area);
        if let Some(item) = item {
            app.view.status_items.push((item_area, item));
        }
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::palette().accent)),
            item_area,
        );
        x = item_area.right() + 2;
    }
}
