//! The breadcrumbs under the tabs: the active file's folders and name.

use super::*;

/// Clickable breadcrumbs for the active file: folders purple, file white with
/// icon.
pub(super) fn render_breadcrumbs(frame: &mut Frame, app: &mut App, area: Rect, group: usize) {
    let Some(path) = app
        .workspace
        .group_editor(group)
        .and_then(|ed| ed.buffer.path())
    else {
        return;
    };
    let root = app.workspace.root();
    let (mut current, relative) = match path.strip_prefix(root) {
        Ok(relative) => (root.to_path_buf(), relative),
        Err(_) => (PathBuf::new(), path),
    };
    let components: Vec<_> = relative.components().collect();

    let mut x = area.x + 1;
    for (n, component) in components.iter().enumerate() {
        current.push(component);
        let text = component.as_os_str().to_string_lossy();
        // Hide Windows' `\\?\` prefix.
        let text = text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned();
        let last = n + 1 == components.len();

        let mut spans = Vec::new();
        if last {
            if let Some(icon) = app.icons.file(&text) {
                spans.push(Span::styled(
                    format!("{} ", icon.glyph),
                    Style::new().fg(icon.color),
                ));
            }
            spans.push(Span::styled(text, Style::new().fg(theme::palette().fg)));
        } else {
            spans.push(Span::styled(text, Style::new().fg(theme::palette().border)));
        }

        if x >= area.right() {
            break;
        }
        let width = span_width(&spans).min(area.right() - x);
        let crumb = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), crumb);
        app.view.breadcrumbs.push((crumb, current.clone()));
        x += width;

        if !last && x < area.right() {
            let separator = Rect::new(x, area.y, 3.min(area.right() - x), 1);
            frame.render_widget(
                Span::styled(" › ", Style::new().fg(theme::palette().border)),
                separator,
            );
            x += separator.width;
        }
    }

    // Then the symbols at the cursor.
    let Some(ed) = app.workspace.group_editor(group) else {
        return;
    };
    let cursor = ed.cursor();
    let Some(symbols) = app.doc_symbols(path) else {
        return;
    };
    let mut crumbs = Vec::new();
    for symbol in crate::symbols::path_at(symbols, (cursor.line, cursor.col)) {
        let (glyph, color) = lsp::symbol_icon(app.icons, symbol.kind);
        let spans = vec![
            Span::styled(" › ", Style::new().fg(theme::palette().border)),
            Span::styled(format!("{glyph} "), Style::new().fg(color)),
            Span::styled(symbol.name.clone(), Style::new().fg(theme::palette().fg)),
        ];
        crumbs.push((spans, symbol.at));
    }
    for (spans, at) in crumbs {
        if x >= area.right() {
            break;
        }
        let width = span_width(&spans).min(area.right() - x);
        let crumb = Rect::new(x, area.y, width, 1);
        frame.render_widget(Line::from(spans), crumb);
        app.view.symbol_crumbs.push((crumb, group, at));
        x += width;
    }
}
