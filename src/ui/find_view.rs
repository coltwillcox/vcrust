//! The find widget over an editor.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::Span,
    widgets::{Borders, Clear},
};
use unicode_width::UnicodeWidthStr;

use super::{popups::render_field, purple_border};
use crate::{
    app::App,
    field::Field,
    find::{Button, Input},
    theme,
};

/// The find widget at the editor's top right: input with toggles, count,
/// previous, next, close; the replace row below when shown, toggled by the left
/// chevron.
pub(super) fn render_find(frame: &mut Frame, app: &mut App, region: Rect) {
    let icons = app.icons;
    let Some(ed) = app.workspace.active() else {
        return;
    };
    let find = &mut app.find;
    let count = if find.invalid {
        "Bad regex".to_string()
    } else {
        find.count(ed)
    };
    let has_matches = !find.matches(ed).is_empty();
    let hits = &mut app.view.find_hits;

    let rows = 1 + find.replacing as u16;
    let width = region.width.min(54);
    let rect = Rect::new(
        region.right() - width,
        region.y,
        width,
        (rows + 2).min(region.height),
    );
    if rect.width < 12 || rect.height < 3 {
        return;
    }
    super::shadow::cast(rect);
    frame.render_widget(Clear, rect);
    super::mark_box(rect);
    let block = purple_border(Borders::ALL)
        .style(Style::new().bg(theme::palette().bg).fg(theme::palette().fg));
    let inner = block.inner(rect);
    frame.render_widget(block, rect);

    // Toggles, count and arrows right of the input.
    let toggles = [
        (Button::Case, find.options.case),
        (Button::Word, find.options.word),
        (Button::Regex, find.options.regex),
    ];
    let label_width = |b: Button| icons.find_button(b).width() as u16 + 1;
    let toggles_width: u16 = toggles.iter().map(|&(b, _)| label_width(b)).sum();
    const COUNT_WIDTH: u16 = 13;
    let arrows = [Button::Previous, Button::Next, Button::Close];
    let arrows_width: u16 = arrows.iter().map(|&b| label_width(b)).sum::<u16>() + 1;
    let field_width = inner
        .width
        .saturating_sub(2 + toggles_width + COUNT_WIDTH + arrows_width)
        .max(4);

    let chevron = Rect::new(inner.x, inner.y, 2, inner.height);
    frame.render_widget(
        Span::styled(
            icons.chevron(find.replacing),
            Style::new().fg(theme::palette().fg),
        ),
        Rect::new(inner.x, inner.y, 1, 1),
    );
    hits.push((chevron, Button::ToggleReplace));

    let input_style = Style::new().bg(theme::lerp(
        theme::palette().bg,
        theme::palette().border,
        0.15,
    ));
    let mut draw_input = |frame: &mut Frame, y: u16, field: &Field, which: Input, placeholder| {
        let area = Rect::new(inner.x + 2, y, field_width, 1).intersection(inner);
        frame.buffer_mut().set_style(area, input_style);
        let focused = find.focused && find.input == Some(which);
        if field.text.is_empty() {
            frame.render_widget(
                Span::styled(placeholder, Style::new().fg(theme::palette().border)),
                area,
            );
            if focused {
                frame.set_cursor_position((area.x, area.y));
            }
        } else {
            render_field(frame, field, area, focused);
        }
        let button = match which {
            Input::Find => Button::FindInput,
            Input::Replace => Button::ReplaceInput,
        };
        hits.push((area, button));
        area.right()
    };

    // A space, then the label.
    let button = |frame: &mut Frame, x: &mut u16, y: u16, b: Button, style: Style| {
        let label = icons.find_button(b);
        let area = Rect::new(*x, y, label.width() as u16 + 1, 1).intersection(inner);
        frame.render_widget(Span::styled(format!(" {label}"), style), area);
        *x = area.right();
        (area, b)
    };

    let mut x = draw_input(frame, inner.y, &find.query, Input::Find, "Find");
    let mut row_hits = Vec::new();
    for (b, on) in toggles {
        let style = if on {
            Style::new()
                .fg(theme::palette().emphasis)
                .bg(theme::lerp(
                    theme::palette().bg,
                    theme::palette().border,
                    0.45,
                ))
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(theme::palette().fg)
        };
        row_hits.push(button(frame, &mut x, inner.y, b, style));
    }
    let count_style = if !has_matches && !find.query.text.is_empty() {
        Style::new().fg(theme::palette().error)
    } else {
        Style::new().fg(theme::palette().fg)
    };
    let count_area = Rect::new(x, inner.y, COUNT_WIDTH, 1).intersection(inner);
    frame.render_widget(Span::styled(format!("  {count}"), count_style), count_area);
    x = count_area.right();
    let arrow_style = Style::new().fg(if has_matches {
        theme::palette().fg
    } else {
        theme::palette().border
    });
    for b in arrows {
        let style = if b == Button::Close {
            Style::new().fg(theme::palette().fg)
        } else {
            arrow_style
        };
        row_hits.push(button(frame, &mut x, inner.y, b, style));
    }

    if find.replacing && inner.height > 1 {
        let y = inner.y + 1;
        let mut x = draw_input(frame, y, &find.replacement, Input::Replace, "Replace");
        for b in [Button::ReplaceOne, Button::ReplaceAll] {
            row_hits.push(button(frame, &mut x, y, b, arrow_style));
        }
    }
    hits.extend(row_hits);
}
