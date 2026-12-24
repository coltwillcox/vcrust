//! Language server UI: diagnostic squiggles and marks, completion and signature
//! popups, and the Problems view.

use ratatui::{
    Frame,
    buffer::Buffer,
    layout::{Constraint, Layout, Position, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Borders, Clear, Paragraph},
};
use unicode_width::UnicodeWidthStr;

use super::{hit_spans, purple_border};
use crate::{
    app::{App, COMPLETION_ROWS, Focus, ProblemRow},
    editor::Editor,
    lsp::{Diagnostic, Severity},
    minimap, text, theme,
};

/// VS Code's `editorError.foreground` and kin.
pub fn severity_color(severity: Severity) -> Color {
    match severity {
        Severity::Error => theme::palette().diagnostic_error,
        Severity::Warning => theme::palette().diagnostic_warning,
        Severity::Information => theme::palette().diagnostic_info,
        Severity::Hint => theme::palette().diagnostic_hint,
    }
}

/// Underlines diagnostics in their color (empty ones: the next cell), most
/// severe on top.
pub fn paint_diagnostics(
    buf: &mut Buffer,
    ed: &Editor,
    visible: std::ops::Range<usize>,
    area: Rect,
    diagnostics: &[Diagnostic],
) {
    let mut sorted: Vec<&Diagnostic> = diagnostics.iter().collect();
    // Hints are not marked.
    sorted.retain(|d| d.severity != Severity::Hint);
    sorted.sort_by_key(|d| std::cmp::Reverse(d.severity));
    for d in sorted {
        let color = severity_color(d.severity);
        let first = d.start.0.max(visible.start);
        let last = d.end.0.min(visible.end.saturating_sub(1));
        for line in first..=last {
            if line >= ed.buffer.len_lines() || !visible.contains(&line) {
                continue;
            }
            let len = ed.buffer.line_len(line);
            let from = if line == d.start.0 { d.start.1 } else { 0 };
            let to = if line == d.end.0 { d.end.1 } else { len };
            let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(line), col);
            let (from, to) = (vcol(from), vcol(to));
            let to = to.max(from + 1);
            for v in from..to {
                let Some((row, x)) = ed.cell_of(line, v) else {
                    continue;
                };
                let (x, y) = (area.x + x as u16, area.y + row as u16);
                let cell = &mut buf[(x, y)];
                super::undercurl::underline(cell, x, y, color);
                // Without colored underlines, blank cells show the color.
                if cell.symbol() == " " {
                    cell.fg = color;
                }
            }
        }
    }
}

/// Diagnostic marks in the minimap.
pub fn minimap_marks(
    ed: &Editor,
    diagnostics: &[Diagnostic],
    lines: std::ops::Range<usize>,
) -> Vec<minimap::Mark> {
    let mut marks: Vec<minimap::Mark> = diagnostics
        .iter()
        .filter(|d| d.severity <= Severity::Warning && lines.contains(&d.start.0))
        .filter(|d| d.start.0 < ed.buffer.len_lines())
        .map(|d| {
            let vcol = |col: usize| text::vcol_of(ed.buffer.line_chars(d.start.0), col);
            let to = if d.end.0 == d.start.0 {
                d.end.1
            } else {
                ed.buffer.line_len(d.start.0)
            };
            minimap::Mark {
                line: d.start.0,
                from: vcol(d.start.1),
                to: vcol(to).max(vcol(d.start.1) + 1),
                color: severity_color(d.severity),
            }
        })
        .collect();
    marks.sort_by_key(|m| m.line);
    marks
}

/// Error and warning marks in the scrollbar.
pub fn paint_scrollbar_marks(
    buf: &mut Buffer,
    bar: Rect,
    total: usize,
    diagnostics: &[Diagnostic],
    mark: &str,
) {
    if bar.is_empty() || total == 0 {
        return;
    }
    let mut sorted: Vec<&Diagnostic> = diagnostics
        .iter()
        .filter(|d| d.severity <= Severity::Warning)
        .collect();
    sorted.sort_by_key(|d| std::cmp::Reverse(d.severity));
    for d in sorted {
        let row = (d.start.0 * bar.height as usize / total).min(bar.height as usize - 1);
        let cell = &mut buf[(bar.x, bar.y + row as u16)];
        cell.set_symbol(mark);
        cell.fg = severity_color(d.severity);
    }
}

/// A `CompletionItemKind`'s icon and color.
fn kind_icon(app: &App, kind: u64) -> (&'static str, Color) {
    let purple = theme::readable(Color::Rgb(0xb1, 0x80, 0xd7));
    let blue = theme::readable(Color::Rgb(0x75, 0xbe, 0xff));
    let orange = theme::readable(Color::Rgb(0xee, 0x9d, 0x28));
    let nerd = app.icons == crate::icons::IconSet::Nerd;
    let (glyph, plain, color) = match kind {
        2..=4 => ("\u{ea8c}", "f", purple), // method, function, constructor
        5 => ("\u{eb5f}", "·", blue),       // field
        6 => ("\u{ea88}", "v", blue),       // variable
        7 => ("\u{eb5b}", "C", orange),     // class
        8 => ("\u{eb61}", "I", blue),       // interface
        9 => ("\u{ea8b}", "M", theme::palette().fg), // module
        10 => ("\u{eb65}", "·", theme::palette().fg), // property
        13 => ("\u{ea95}", "E", orange),    // enum
        14 => ("\u{eb62}", "k", theme::palette().fg), // keyword
        15 => ("\u{eb66}", "s", theme::palette().fg), // snippet
        20 => ("\u{eb5e}", "e", blue),      // enum member
        21 => ("\u{eb5d}", "c", blue),      // constant
        22 => ("\u{ea91}", "S", orange),    // struct
        25 => ("\u{ea92}", "T", theme::palette().fg), // type parameter
        _ => ("\u{ea93}", "a", theme::palette().fg), // text and the rest
    };
    (if nerd { glyph } else { plain }, color)
}

/// The completion popup, below the cursor (above near the bottom).
pub fn render_completion(frame: &mut Frame, app: &App) {
    let (Some(completion), Some(cursor)) = (&app.completion, app.view.cursor_cell) else {
        return;
    };
    // Over its own file alone, as one the cursor left by a click or a
    // command is closed at the next key.
    if !app.workspace.active().is_some_and(|ed| {
        ed.buffer.path() == Some(completion.path.as_path())
            && completion.line < ed.buffer.len_lines()
    }) {
        return;
    }
    let screen = frame.area();
    let rows = completion.shown.len().min(COMPLETION_ROWS) as u16;
    let widest = (0..completion.shown.len())
        .filter_map(|i| completion.item(i))
        .map(|item| item.label.width() + item.detail.width().min(30) + 6)
        .max()
        .unwrap_or(20)
        .clamp(20, 70) as u16;
    let width = (widest + 2).min(screen.width);
    let height = rows + 2;
    // Aligned to the word's start.
    let back = app
        .workspace
        .active()
        .map_or(0, |ed| ed.cursor().col.saturating_sub(completion.col)) as u16;
    let x = cursor
        .x
        .saturating_sub(back + 2)
        .min(screen.right().saturating_sub(width));
    let y = if cursor.y + 1 + height <= screen.bottom().saturating_sub(1) {
        cursor.y + 1
    } else {
        cursor.y.saturating_sub(height)
    };
    let rect = Rect::new(x, y, width, height);
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let typed: String = app
        .workspace
        .active()
        .map(|ed| {
            let cursor = ed.cursor();
            ed.buffer
                .line_chars(completion.line)
                .skip(completion.col)
                .take(cursor.col.saturating_sub(completion.col))
                .collect()
        })
        .unwrap_or_default();
    let hit = Style::new()
        .fg(theme::palette().info)
        .add_modifier(Modifier::BOLD);
    for (row, i) in (completion.scroll..completion.shown.len())
        .take(COMPLETION_ROWS)
        .enumerate()
    {
        let Some(item) = completion.item(i) else {
            continue;
        };
        let y = inner.y + row as u16;
        let line = Rect::new(inner.x, y, inner.width, 1);
        let selected = i == completion.selected;
        let base = if selected {
            Style::new()
                .fg(theme::palette().emphasis)
                .bg(theme::palette().surface)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().fg)
        };
        if selected {
            frame
                .buffer_mut()
                .set_style(line, Style::new().bg(theme::palette().surface));
        }
        let (icon, color) = kind_icon(app, item.kind);
        let hits = crate::quick::score_path(&typed, &item.label)
            .map(|(_, hits)| hits)
            .unwrap_or_default();
        let mut spans = vec![Span::styled(format!(" {icon} "), Style::new().fg(color))];
        spans.extend(hit_spans(
            &item.label,
            &hits,
            base,
            hit.bg(base.bg.unwrap_or(theme::palette().bg)),
        ));
        frame.render_widget(Line::from(spans), line);
        if !item.detail.is_empty() {
            let detail: String = item.detail.chars().take(30).collect();
            let w = detail.width() as u16 + 1;
            let used = item.label.width() as u16 + 5;
            if used + w <= inner.width {
                let at = Rect::new(inner.right() - w, y, w, 1);
                frame.render_widget(
                    Span::styled(detail, Style::new().fg(theme::palette().border)),
                    at,
                );
            }
        }
    }
}

/// The signature popup above the cursor line: active parameter bold, first doc
/// paragraph.
pub fn render_signature(frame: &mut Frame, app: &App) {
    let (Some(signature), Some(cursor)) = (&app.signature, app.view.cursor_cell) else {
        return;
    };
    if !app
        .workspace
        .active()
        .is_some_and(|ed| ed.buffer.path() == Some(signature.path.as_path()))
    {
        return;
    }
    let screen = frame.area();
    let mut lines = vec![signature.label.clone()];
    if !signature.documentation.is_empty() {
        lines.extend(crate::app::wrap_lines(&signature.documentation, 70, 3));
    }
    let widest = lines.iter().map(|l| l.width()).max().unwrap_or(0) as u16;
    let width = (widest + 4).min(screen.width);
    let height = lines.len() as u16 + 2;
    let x = cursor.x.min(screen.right().saturating_sub(width));
    let y = if cursor.y > height {
        cursor.y - height
    } else {
        cursor.y + 1
    };
    let rect = Rect::new(x, y, width, height);
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);
    let label: Vec<char> = signature.label.chars().collect();
    // A backwards range marks no parameter.
    let active = signature
        .active
        .clone()
        .filter(|range| range.start <= range.end)
        .unwrap_or(0..0);
    let part = |range: std::ops::Range<usize>| -> String {
        label[range.start.min(label.len())..range.end.min(label.len())]
            .iter()
            .collect()
    };
    let mut first = vec![Span::raw(" "), Span::raw(part(0..active.start))];
    first.push(Span::styled(
        part(active.clone()),
        Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
    ));
    first.push(Span::raw(part(active.end..label.len())));
    let mut text = vec![Line::from(first)];
    text.extend(
        lines[1..]
            .iter()
            .map(|l| Line::styled(format!(" {l}"), Style::new().fg(theme::palette().border))),
    );
    frame.render_widget(Paragraph::new(text), inner);
}

/// The Problems view: files with counts, then problems with icon, message,
/// source and position.
pub fn render_problems(frame: &mut Frame, app: &mut App, area: Rect) {
    app.view.problem_rows.clear();
    let rows = app.problem_rows();
    if rows.is_empty() {
        let text = if app.problems_filtered_out() {
            " No results found with provided filter criteria."
        } else {
            " No problems have been detected in the workspace."
        };
        frame.render_widget(
            Span::styled(text, Style::new().fg(theme::palette().border)),
            area,
        );
        return;
    }
    let selected = app.panel.problem_selected;
    let focused = app.focus == crate::app::Focus::Terminal;
    // Keep the selection in view.
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, ProblemRow::Problem { index, .. } if *index == selected))
        .unwrap_or(0);
    let height = area.height as usize;
    let mut scroll = app.panel.problem_scroll;
    if !app.panel.problem_follow {
        scroll = scroll.min(rows.len().saturating_sub(height));
    } else if selected_row < scroll {
        scroll = selected_row.saturating_sub(1);
    } else if selected_row >= scroll + height {
        scroll = selected_row + 1 - height;
    }
    let root = app.workspace.root().to_path_buf();
    let mut hits = Vec::new();
    for (y, row) in (area.y..area.bottom()).zip(rows.iter().skip(scroll)) {
        let line = Rect::new(area.x, y, area.width, 1);
        match row {
            ProblemRow::File { path, count } => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = path
                    .parent()
                    .map(|p| p.strip_prefix(&root).unwrap_or(p).display().to_string())
                    .unwrap_or_default();
                let mut spans = vec![Span::raw(" ")];
                if let Some(icon) = app.icons.file(&name) {
                    spans.push(Span::styled(
                        format!("{} ", icon.glyph),
                        Style::new().fg(icon.color),
                    ));
                }
                spans.push(Span::styled(
                    name,
                    Style::new()
                        .fg(theme::palette().fg)
                        .add_modifier(Modifier::BOLD),
                ));
                spans.push(Span::styled(
                    format!(" {folder} "),
                    Style::new().fg(theme::palette().border),
                ));
                spans.extend(super::gradient_spans(
                    &format!(" {count} "),
                    &theme::palette().badge_gradient(),
                    true,
                ));
                frame.render_widget(Line::from(spans), line);
            }
            ProblemRow::Problem { diagnostic, index } => {
                let is_selected = *index == selected;
                // TODO tags in the accent color, as in the text.
                let color = match diagnostic.source == crate::todos::SOURCE {
                    true => theme::palette().accent,
                    false => severity_color(diagnostic.severity),
                };
                let icon = match (app.icons, diagnostic.severity) {
                    (crate::icons::IconSet::Nerd, Severity::Error) => "\u{ea87}",
                    (crate::icons::IconSet::Nerd, Severity::Warning) => "\u{ea6c}",
                    (crate::icons::IconSet::Nerd, _) => "\u{ea74}",
                    (_, Severity::Error) => "⊗",
                    (_, Severity::Warning) => "⚠",
                    _ => "ⓘ",
                };
                let message = diagnostic.message.lines().next().unwrap_or_default();
                let label = if is_selected {
                    Style::new().fg(theme::palette().emphasis)
                } else {
                    Style::new().fg(theme::palette().fg)
                };
                let mut source = diagnostic.source.clone();
                if !diagnostic.code.is_empty() {
                    source.push_str(&format!("({})", diagnostic.code));
                }
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(format!("{icon} "), Style::new().fg(color)),
                    Span::styled(message.to_string(), label),
                    Span::styled(
                        format!(
                            "  {source} [Ln {}, Col {}]",
                            diagnostic.start.0 + 1,
                            diagnostic.start.1 + 1
                        ),
                        Style::new().fg(theme::palette().border),
                    ),
                ];
                frame.render_widget(Line::from(spans), line);
                if is_selected && focused {
                    super::underline_row(frame.buffer_mut(), line);
                }
                hits.push((line, *index));
            }
        }
    }
    app.panel.problem_scroll = scroll;
    app.view.problem_rows = hits;
}

/// The cursor's cell, where popups anchor.
pub fn cursor_cell(ed: &Editor, text_area: Rect) -> Option<Position> {
    let (row, cell) = ed.cell_of(ed.cursor().line, ed.cursor_vcol())?;
    if row >= text_area.height as usize || cell > text_area.width as usize {
        return None;
    }
    Some(Position::new(
        text_area.x + cell as u16,
        text_area.y + row as u16,
    ))
}

/// A `SymbolKind`'s icon and color.
pub fn symbol_icon(icons: crate::icons::IconSet, kind: u64) -> (&'static str, Color) {
    let purple = theme::readable(Color::Rgb(0xb1, 0x80, 0xd7));
    let blue = theme::readable(Color::Rgb(0x75, 0xbe, 0xff));
    let orange = theme::readable(Color::Rgb(0xee, 0x9d, 0x28));
    let (glyph, plain, color) = match kind {
        2..=4 => ("\u{ea8b}", "M", theme::palette().fg), // module, namespace, package
        5 => ("\u{eb5b}", "C", orange),                  // class
        6 | 9 | 12 => ("\u{ea8c}", "f", purple),         // method, constructor, function
        7 => ("\u{eb65}", "p", theme::palette().fg),     // property
        8 => ("\u{eb5f}", "·", blue),                    // field
        10 => ("\u{ea95}", "E", orange),                 // enum
        11 => ("\u{eb61}", "I", blue),                   // interface
        14 => ("\u{eb5d}", "c", blue),                   // constant
        22 => ("\u{eb5e}", "e", blue),                   // enum member
        23 => ("\u{ea91}", "S", orange),                 // struct
        26 => ("\u{ea92}", "T", theme::palette().fg),    // type parameter
        _ => ("\u{ea88}", "v", blue),                    // variable and the rest
    };
    if icons == crate::icons::IconSet::Nerd {
        (glyph, color)
    } else {
        (plain, color)
    }
}

/// The Outline header buttons: sort order (click cycles) and Follow Cursor.
fn render_outline_buttons(frame: &mut Frame, app: &mut App, title: Rect) {
    let sort = match app.outline.sort {
        crate::app::OutlineSort::Position => "Position",
        crate::app::OutlineSort::Name => "Name",
        crate::app::OutlineSort::Category => "Category",
    };
    let follow_color = if app.outline.follow_cursor {
        theme::palette().info
    } else {
        theme::lerp(theme::palette().bg, theme::palette().border, 0.5)
    };
    let mut x = title.right();
    for (text, color, follow) in [
        (" ◎ ".to_string(), follow_color, true),
        (format!(" ⇅ {sort}"), theme::palette().fg, false),
    ] {
        let width = text.width() as u16;
        // The title gets room first.
        if x < title.x + 9 + width {
            return;
        }
        x -= width;
        let rect = Rect::new(x, title.y, width, 1);
        frame.render_widget(Span::styled(text, Style::new().fg(color)), rect);
        app.view.outline_hits.push((rect, follow));
    }
}

pub fn render_outline(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    let focused = app.focus == Focus::Sidebar;
    let title_style = if focused {
        Style::new()
            .fg(theme::palette().emphasis)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::new().fg(theme::palette().accent)
    };
    frame.render_widget(Line::styled(" OUTLINE", title_style), title);
    render_outline_buttons(frame, app, title);
    app.view.sidebar_list = list;

    let empty = match app.workspace.active() {
        None => Some("The active editor cannot provide outline information.".to_string()),
        Some(ed) => match ed.buffer.path() {
            None => Some("Save the file to see its outline.".to_string()),
            Some(path) if app.doc_symbols(path).is_none() && !app.lsp.has_server(path) => {
                let language = crate::language::language_name(path);
                Some(format!(
                    "No language server for {language} gives an outline."
                ))
            }
            Some(path) => match app.doc_symbols(path) {
                None => Some("Loading document symbols...".to_string()),
                Some([]) => Some("No symbols found in document.".to_string()),
                Some(_) => None,
            },
        },
    };
    if let Some(empty) = empty {
        frame.render_widget(
            Paragraph::new(format!(" {empty}"))
                .style(Style::new().fg(theme::palette().border))
                .wrap(ratatui::widgets::Wrap { trim: false }),
            list,
        );
        return;
    }
    app.view.hover_lists.push(list);

    let total = app.outline_rows().len();
    if !focused
        && app.outline.follow_cursor
        && let Some(row) = app.outline_cursor_row()
    {
        app.outline.selected = row;
    }
    let outline = &mut app.outline;
    outline.selected = outline.selected.min(total.saturating_sub(1));
    let height = list.height as usize;
    if outline.selected < outline.scroll {
        outline.scroll = outline.selected;
    } else if height > 0 && outline.selected >= outline.scroll + height {
        outline.scroll = outline.selected + 1 - height;
    }
    outline.scroll = outline.scroll.min(total.saturating_sub(height));
    let (selected, scroll) = (outline.selected, outline.scroll);

    let rows = app.outline_rows();
    for (i, (depth, symbol)) in rows.iter().enumerate().skip(scroll).take(height) {
        let y = list.y + (i - scroll) as u16;
        let (glyph, color) = symbol_icon(app.icons, symbol.kind);
        let is_selected = i == selected;
        let name_style = match (is_selected, focused) {
            (true, true) => Style::new()
                .fg(theme::palette().emphasis)
                .add_modifier(Modifier::BOLD),
            (true, false) => Style::new().fg(theme::palette().emphasis),
            (false, _) => Style::new().fg(theme::palette().fg),
        };
        let mut spans = vec![
            Span::raw(" ".repeat(1 + depth * 2)),
            Span::styled(format!("{glyph} "), Style::new().fg(color)),
            Span::styled(symbol.name.clone(), name_style),
        ];
        if let Some(detail) = symbol.detail.lines().next().filter(|d| !d.is_empty()) {
            spans.push(Span::styled(
                format!(" {detail}"),
                Style::new().fg(theme::palette().border),
            ));
        }
        let row = Rect::new(list.x, y, list.width, 1);
        if is_selected && focused {
            frame.buffer_mut().set_style(
                row,
                Style::new().bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.25,
                )),
            );
        }
        frame.render_widget(Line::from(spans), row);
    }
}
