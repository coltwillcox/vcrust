//! The Explorer view: the file tree.

use super::*;

pub(super) fn render_explorer(frame: &mut Frame, app: &mut App, inner: Rect) {
    let [title, header, tree] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(inner);
    app.view.sidebar_list = tree;
    app.view.hover_lists.push(tree);

    let focused = app.focus == Focus::Sidebar;
    let icons = app.icons;
    frame.render_widget(
        Line::styled(" EXPLORER", sidebar_title_style(focused)),
        title,
    );
    // New File, New Folder, Collapse.
    let mut x = title.right().saturating_sub(1);
    for action in crate::explorer::Action::ALL.into_iter().rev() {
        let label = icons.explorer_action(action);
        let width = label.width() as u16 + 1;
        x = x.saturating_sub(width);
        if x <= title.x + 9 {
            break;
        }
        let area = Rect::new(x, title.y, width, 1);
        frame.render_widget(
            Span::styled(format!(" {label}"), Style::new().fg(theme::palette().fg)),
            area,
        );
        app.view.explorer_hits.push((area, action));
    }
    frame.render_widget(
        Line::styled(
            format!(
                " {} {}",
                icons.chevron(true),
                app.workspace.root_name().to_uppercase()
            ),
            Style::new()
                .fg(theme::palette().fg)
                .add_modifier(Modifier::BOLD),
        ),
        header,
    );

    let decorations = &app.git.snapshot.decorations;
    let explorer = &mut app.explorer;
    explorer.prepare_view(tree.height as usize);
    let selected = explorer.selected_index();
    let scroll = explorer.scroll();
    let rows = explorer.rows().iter().enumerate().skip(scroll);
    for (y, (i, row)) in (tree.y..tree.bottom()).zip(rows) {
        let entry = &row.entry;
        // Indent guides.
        let mut spans = vec![
            Span::raw(" "),
            Span::styled(
                "│ ".repeat(row.depth),
                Style::new().fg(theme::palette().indent_guide),
            ),
        ];
        let icon = if entry.is_dir {
            spans.push(Span::styled(
                format!("{} ", icons.chevron(row.expanded)),
                Style::new().fg(theme::palette().fg),
            ));
            icons.folder(row.expanded)
        } else {
            spans.push(Span::raw("  "));
            icons.file(&entry.name)
        };
        if let Some(icon) = icon {
            spans.push(Span::styled(
                format!("{} ", icon.glyph),
                Style::new().fg(icon.color),
            ));
        }

        // Git colors names; ignored ones are grey.
        let change = decorations.get(&entry.path).copied();
        let color = match change {
            Some(kind) => kind.color(),
            None if entry.ignored => theme::palette().muted,
            None => theme::palette().fg,
        };
        let is_selected = selected == Some(i);
        let mut name_style = label_style(is_selected, focused, color);
        if change == Some(ChangeKind::Deleted) {
            name_style = name_style.add_modifier(Modifier::CROSSED_OUT);
        }
        spans.push(Span::styled(entry.name.clone(), name_style));
        let decoration = change.map(|kind| {
            let mark = if entry.is_dir { "•" } else { kind.letter() };
            Span::styled(mark, Style::new().fg(kind.color()))
        });

        let line_area = Rect::new(tree.x, y, tree.width, 1);
        // Drop target highlight.
        if app.drop_target.as_ref() == Some(&entry.path) {
            frame.buffer_mut().set_style(
                line_area,
                Style::new().bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.45,
                )),
            );
        }
        render_list_row(frame, line_area, spans, decoration);
        // Selected row: yellow label, gradient underline.
        if is_selected && focused {
            underline_row(frame.buffer_mut(), line_area);
        }
    }
}
