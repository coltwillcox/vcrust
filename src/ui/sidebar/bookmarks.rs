//! The Bookmarks view.

use super::*;

/// The Bookmarks view: each file with how many, under it each bookmark's
/// line number and text. Unfocused, it follows the cursor onto a bookmark.
pub(super) fn render_bookmarks(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, list] = Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(inner);
    let focused = app.focus == Focus::Sidebar;
    frame.render_widget(
        Line::styled(" BOOKMARKS", sidebar_title_style(focused)),
        title,
    );
    app.view.sidebar_list = list;
    let rows = app.bookmark_rows();
    if rows.is_empty() {
        frame.render_widget(
            ratatui::widgets::Paragraph::new(
                " No bookmarks yet: Ctrl+Alt+B marks the cursor's line.",
            )
            .style(Style::new().fg(theme::palette().border))
            .wrap(ratatui::widgets::Wrap { trim: false }),
            list,
        );
        return;
    }
    app.view.hover_lists.push(list);
    if !focused && let Some(row) = app.bookmark_cursor_row() {
        app.bookmark_list.selected = row;
    }
    let total = rows.len();
    let height = list.height as usize;
    let view = &mut app.bookmark_list;
    view.selected = view.selected.min(total - 1);
    if view.selected < view.scroll {
        view.scroll = view.selected;
    } else if height > 0 && view.selected >= view.scroll + height {
        view.scroll = view.selected + 1 - height;
    }
    view.scroll = view.scroll.min(total.saturating_sub(height));
    let (selected, scroll) = (view.selected, view.scroll);
    // Line numbers as wide as the widest.
    let width = rows
        .iter()
        .filter_map(|row| match row {
            crate::app::BookmarkRow::Mark(_, line) => Some((line + 1).to_string().len()),
            _ => None,
        })
        .max()
        .unwrap_or(1);
    let root = app.workspace.root().to_path_buf();
    let palette = theme::palette();
    for (i, row) in rows.iter().enumerate().skip(scroll).take(height) {
        let y = list.y + (i - scroll) as u16;
        let line_area = Rect::new(list.x, y, list.width, 1);
        let is_selected = i == selected;
        let (spans, decoration) = match row {
            crate::app::BookmarkRow::File(path, count) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let folder = path
                    .parent()
                    .and_then(|p| p.strip_prefix(&root).ok())
                    .map(|p| p.display().to_string())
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
                    label_style(is_selected, focused, palette.fg),
                ));
                if !folder.is_empty() {
                    spans.push(Span::styled(
                        format!(" {folder}"),
                        Style::new().fg(palette.border),
                    ));
                }
                if app.bookmark_file_gone(path) {
                    let style = Style::new().fg(palette.diagnostic_error);
                    spans.push(Span::styled(" deleted", style));
                }
                let count = Span::styled(count.to_string(), Style::new().fg(palette.accent));
                (spans, Some(count))
            }
            crate::app::BookmarkRow::Mark(path, line) => {
                let text = app.bookmark_text(path, *line);
                let spans = vec![
                    Span::raw("   "),
                    Span::styled(
                        format!("{:>width$} ", line + 1),
                        Style::new().fg(palette.accent),
                    ),
                    Span::styled(
                        text.trim().to_string(),
                        label_style(is_selected, focused, palette.fg),
                    ),
                ];
                (spans, None)
            }
        };
        render_list_row(frame, line_area, spans, decoration);
        if is_selected && focused {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}
