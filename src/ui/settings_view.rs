//! The Settings editor: search box, settings.json link, and the settings by
//! group.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Block,
};
use unicode_width::UnicodeWidthStr;

use super::popups::render_field;
use crate::{
    app::{App, settings_tab::SettingsHits},
    settings::{self, Kind, SPECS},
    settings_editor::{Row, input_text, invalid, modified, servers_text},
    theme,
};

/// A line of the list.
#[derive(Clone, Copy)]
enum Item {
    Heading(settings::Group),
    Title(usize),
    /// Why settings.json's value is wrong: its `n`th wrapped line.
    Problem(usize, usize),
    /// The setting's description: its `n`th wrapped line.
    Description(usize, usize),
    Control(usize),
    /// The heading of the keys VCRust doesn't use.
    Unused,
    Unknown(usize),
    Gap,
}

/// Draws the editor in `area`.
pub(super) fn render_settings(frame: &mut Frame, app: &mut App, area: Rect, focused: bool) {
    let current = app.scope_settings();
    let workspace_keys = app.workspace_keys.clone();
    let editor = &mut app.settings_editor;
    let mut hits = SettingsHits {
        area,
        ..SettingsHits::default()
    };
    if area.height < 5 || area.width < 24 {
        app.view.settings = hits;
        return;
    }
    editor.selected_spec(&current);
    let x = area.x + 1;
    let width = area.width - 2;
    let list_focused = focused && !editor.in_search;

    let found = editor.shown(&current).len();
    let count = match found {
        0 => "No Settings Found".to_string(),
        1 => "1 Setting Found".to_string(),
        n => format!("{n} Settings Found"),
    };
    let count_width = count.width() as u16 + 2;
    let search = Rect::new(x, area.y, width.saturating_sub(count_width), 1);
    hits.search = search;
    frame.render_widget(
        Block::new().style(Style::new().bg(theme::palette().surface)),
        search,
    );
    let input = Rect::new(search.x + 1, search.y, search.width.saturating_sub(2), 1);
    let typing = focused && editor.in_search && editor.editing.is_none();
    if editor.search.text.is_empty() {
        frame.render_widget(
            Span::styled("Search settings", Style::new().fg(theme::palette().border)),
            input,
        );
        if typing {
            frame.set_cursor_position((input.x, input.y));
        }
    } else {
        render_field(frame, &editor.search, input, typing);
    }
    frame.render_widget(
        Line::styled(count, Style::new().fg(theme::palette().border)).right_aligned(),
        Rect::new(search.right(), area.y, width - search.width, 1),
    );

    // User | Workspace
    let mut tab_x = x;
    for (i, (scope, name)) in [
        (settings::File::User, "User"),
        (settings::File::Workspace, "Workspace"),
    ]
    .into_iter()
    .enumerate()
    {
        let style = if editor.scope == scope {
            Style::new()
                .fg(theme::palette().emphasis)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else {
            Style::new().fg(theme::palette().muted)
        };
        let tab = Rect::new(tab_x, area.y + 1, name.width() as u16, 1).intersection(area);
        hits.scopes[i] = tab;
        frame.render_widget(Span::styled(name, style), tab);
        tab_x = tab.right() + 2;
    }
    let link_text = format!("Edit in {}", editor.scope.label());
    let link_x = tab_x + 1;
    let link = Rect::new(
        link_x,
        area.y + 1,
        (link_text.width() as u16).min((x + width).saturating_sub(link_x)),
        1,
    );
    hits.link = link;
    frame.render_widget(
        Span::styled(
            link_text,
            Style::new()
                .fg(theme::palette().info)
                .add_modifier(Modifier::UNDERLINED),
        ),
        link,
    );
    let modified_count = editor.modified_specs(&current).len();
    let reset_x = link.right() + 3;
    // Shorter when narrow.
    let reset_text = [
        format!("Reset {modified_count} Modified"),
        format!("Reset {modified_count}"),
    ]
    .into_iter()
    .find(|text| reset_x + text.width() as u16 <= x + width);
    if modified_count > 0
        && let Some(reset_text) = reset_text
    {
        let reset = Rect::new(reset_x, area.y + 1, reset_text.width() as u16, 1);
        hits.reset = reset;
        frame.render_widget(
            Span::styled(
                reset_text,
                Style::new()
                    .fg(theme::palette().info)
                    .add_modifier(Modifier::UNDERLINED),
            ),
            reset,
        );
    }
    let rule = "─".repeat(area.width as usize);
    frame.render_widget(
        Span::styled(rule, Style::new().fg(theme::palette().border)),
        Rect::new(area.x, area.y + 2, area.width, 1),
    );

    let list = Rect::new(area.x, area.y + 3, area.width, area.height - 3);
    let content_width = width.saturating_sub(2) as usize;
    let mut items = Vec::new();
    for row in editor.rows(&current) {
        match row {
            Row::Group(group) => items.extend([Item::Heading(group), Item::Gap]),
            Row::Setting(i) => {
                items.push(Item::Title(i));
                if let Some(why) = invalid(&SPECS[i], &current) {
                    let lines = wrap(why, content_width).len();
                    items.extend((0..lines).map(|n| Item::Problem(i, n)));
                }
                let lines = wrap(SPECS[i].description, content_width).len();
                items.extend((0..lines).map(|n| Item::Description(i, n)));
                items.extend([Item::Control(i), Item::Gap]);
            }
            Row::Unused => items.extend([Item::Unused, Item::Gap]),
            Row::Unknown(i) => items.push(Item::Unknown(i)),
        }
    }
    if items.is_empty() {
        frame.render_widget(
            Span::styled(
                " No settings match the search",
                Style::new().fg(theme::palette().border),
            ),
            list,
        );
        app.view.settings = hits;
        return;
    }
    let height = list.height as usize;
    if editor.follow
        && let Some(first) = items
            .iter()
            .position(|item| matches!(item, Item::Title(i) if *i == editor.selected))
    {
        // Show the group heading above its first item.
        let top = match first.checked_sub(2).map(|i| items[i]) {
            Some(Item::Heading(_)) => first - 2,
            _ => first,
        };
        // Down to its control: title, any problem, description.
        let end = items[first..]
            .iter()
            .position(|item| matches!(item, Item::Control(_)))
            .map_or(first + 1, |at| first + at + 1);
        if top < editor.scroll {
            editor.scroll = top;
        } else if end > editor.scroll + height {
            editor.scroll = end - height.min(end);
        }
    }
    editor.scroll = editor.scroll.min(items.len().saturating_sub(height));

    let content = x + 2;
    let content_width = width.saturating_sub(2);
    // Lines wrapped once per setting, not once per row.
    let mut wrapped: Option<(usize, bool, Vec<String>)> = None;
    let mut wrapped_line = |index: usize, problem: bool, n: usize| -> String {
        if !wrapped
            .as_ref()
            .is_some_and(|(i, p, _)| *i == index && *p == problem)
        {
            let text = if problem {
                invalid(&SPECS[index], &current)
                    .map(|why| why.to_string())
                    .unwrap_or_default()
            } else {
                SPECS[index].description.to_string()
            };
            wrapped = Some((index, problem, wrap(&text, content_width as usize)));
        }
        let lines = &wrapped.as_ref().unwrap().2;
        lines.get(n).cloned().unwrap_or_default()
    };
    for (y, item) in (list.y..list.bottom()).zip(items.iter().skip(editor.scroll)) {
        let line = Rect::new(content, y, content_width, 1);
        let index = match *item {
            Item::Heading(group) => {
                let heading = Rect::new(x, y, (group.title().width() as u16).min(width), 1);
                frame.render_widget(
                    Span::styled(
                        group.title(),
                        Style::new()
                            .fg(theme::palette().emphasis)
                            .add_modifier(Modifier::BOLD),
                    ),
                    heading,
                );
                hits.headings.push((heading, group));
                continue;
            }
            Item::Gap => continue,
            Item::Unused => {
                let spans = vec![
                    Span::styled(
                        "Not Used by VCRust",
                        Style::new()
                            .fg(theme::palette().emphasis)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        "  set in settings.json, kept there; click one to go to it",
                        Style::new().fg(theme::palette().muted),
                    ),
                ];
                frame.render_widget(Line::from(spans), Rect::new(x, y, width, 1));
                continue;
            }
            Item::Unknown(i) => {
                let key = current.unknown[i].clone();
                let at = Rect::new(content, y, (key.width() as u16).min(content_width), 1);
                frame.render_widget(
                    Span::styled(
                        key.clone(),
                        Style::new()
                            .fg(theme::palette().info)
                            .add_modifier(Modifier::UNDERLINED),
                    ),
                    at,
                );
                hits.unknown.push((at, key));
                continue;
            }
            Item::Title(i) | Item::Problem(i, _) | Item::Description(i, _) | Item::Control(i) => i,
        };
        let spec = &SPECS[index];
        let selected = index == editor.selected && !editor.in_search;
        if selected {
            frame.render_widget(
                Block::new().style(Style::new().bg(theme::palette().surface)),
                Rect::new(area.x, y, area.width, 1),
            );
            frame.render_widget(
                Span::styled("▎", Style::new().fg(theme::palette().accent)),
                Rect::new(area.x, y, 1, 1),
            );
        }
        let mut control = Rect::default();
        match *item {
            Item::Title(_) => {
                let mut spans = vec![
                    Span::styled(
                        spec.title,
                        Style::new()
                            .fg(theme::palette().fg)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  {}", spec.key),
                        Style::new().fg(theme::palette().border),
                    ),
                ];
                if invalid(spec, &current).is_some() {
                    spans.push(Span::styled(
                        "  • Invalid",
                        Style::new().fg(theme::palette().error),
                    ));
                } else if modified(spec, &current) {
                    spans.push(Span::styled(
                        "  • Modified",
                        Style::new().fg(theme::palette().info),
                    ));
                }
                if editor.scope == settings::File::User
                    && workspace_keys.iter().any(|key| key == spec.key)
                {
                    spans.push(Span::styled(
                        "  • Workspace overrides",
                        Style::new().fg(theme::palette().git_modified),
                    ));
                }
                frame.render_widget(Line::from(spans), line);
            }
            Item::Problem(_, n) => {
                frame.render_widget(
                    Span::styled(
                        wrapped_line(index, true, n),
                        Style::new().fg(theme::palette().error),
                    ),
                    line,
                );
            }
            Item::Description(_, n) => {
                frame.render_widget(
                    Span::styled(
                        wrapped_line(index, false, n),
                        Style::new().fg(theme::palette().muted),
                    ),
                    line,
                );
            }
            Item::Control(_) => {
                let value = (spec.get)(&current);
                let editing = editor.editing.as_ref().filter(|_| index == editor.selected);
                control = match (spec.kind, editing) {
                    (Kind::Flag | Kind::Switch { .. }, _) => {
                        let on = spec.kind.is_on(&value);
                        let (mark, label, color) = if on {
                            ("[x]", " On", theme::palette().info)
                        } else {
                            ("[ ]", " Off", theme::palette().border)
                        };
                        let spans = vec![
                            Span::styled(mark, Style::new().fg(color).add_modifier(Modifier::BOLD)),
                            Span::styled(label, Style::new().fg(theme::palette().fg)),
                        ];
                        draw(frame, spans, line)
                    }
                    (Kind::Choice(_), _) => {
                        let arrow = Style::new().fg(theme::palette().accent);
                        let spans = vec![
                            Span::styled("‹ ", arrow),
                            // `\n` as typed in JSON.
                            Span::styled(
                                input_text(&value).escape_debug().to_string(),
                                Style::new().fg(theme::palette().emphasis),
                            ),
                            Span::styled(" ›", arrow),
                        ];
                        draw(frame, spans, line)
                    }
                    (_, Some(field)) => {
                        let box_width = (field.text.width() as u16 + 3).max(12).min(content_width);
                        let input = Rect::new(content, y, box_width, 1);
                        frame.render_widget(
                            Block::new().style(
                                Style::new()
                                    .bg(theme::palette().surface)
                                    .fg(theme::palette().fg),
                            ),
                            input,
                        );
                        let inner = Rect::new(content + 1, y, box_width.saturating_sub(2), 1);
                        render_field(frame, field, inner, focused);
                        if let Some(why) = &editor.invalid {
                            frame.render_widget(
                                Span::styled(
                                    format!(" {why}"),
                                    Style::new().fg(theme::palette().error),
                                ),
                                Rect::new(
                                    input.right(),
                                    y,
                                    line.right().saturating_sub(input.right()),
                                    1,
                                ),
                            );
                        }
                        input
                    }
                    (_, None) => {
                        let text = match spec.kind {
                            Kind::Servers => servers_text(&value),
                            _ => input_text(&value),
                        };
                        let (text, color) = if text.is_empty() {
                            ("none".to_string(), theme::palette().border)
                        } else {
                            (text, theme::palette().fg)
                        };
                        let padded = format!(" {text:<8} ");
                        let spans = vec![Span::styled(
                            padded,
                            Style::new().fg(color).bg(theme::palette().surface),
                        )];
                        draw(frame, spans, line)
                    }
                };
                // Key hints for the selected item.
                if selected && list_focused && editor.invalid.is_none() {
                    let mut hint = match (spec.kind, editor.editing.is_some()) {
                        (Kind::Flag | Kind::Switch { .. }, _) => "Space: turn on or off",
                        (Kind::Choice(_), _) => "← →: choose",
                        (Kind::Servers, _) => "Enter: edit in settings.json",
                        (_, true) => "Enter: set · Esc: cancel",
                        (_, false) => "Enter: type a value",
                    }
                    .to_string();
                    if modified(spec, &current) && editor.editing.is_none() {
                        hint.push_str(" · Del: reset");
                    }
                    let hint_width = hint.width() as u16;
                    if control.right() + 2 + hint_width <= line.right() {
                        frame.render_widget(
                            Span::styled(hint, Style::new().fg(theme::palette().border)),
                            Rect::new(line.right() - hint_width, y, hint_width, 1),
                        );
                    }
                }
            }
            Item::Heading(_) | Item::Gap | Item::Unused | Item::Unknown(_) => {}
        }
        hits.settings
            .push((Rect::new(area.x, y, area.width, 1), index, control));
    }
    app.view.settings = hits;
}

/// Draws `spans` at the start of `line`; returns where.
fn draw(frame: &mut Frame, spans: Vec<Span>, line: Rect) -> Rect {
    let width = spans
        .iter()
        .map(|s| s.width() as u16)
        .sum::<u16>()
        .min(line.width);
    let at = Rect::new(line.x, line.y, width, 1);
    frame.render_widget(Line::from(spans), at);
    at
}

/// `text` in lines of at most `width` columns, broken between words; a word
/// wider than a line is split. At least one line.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let room = width.saturating_sub(line.width());
            if word.width() < room || (line.is_empty() && word.width() <= width) {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(word);
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // Too wide for any line: split it.
            for c in word.chars() {
                let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                if line.width() + w > width && !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                line.push(c);
            }
        }
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn text_wraps_between_words_and_splits_a_word_too_wide() {
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("one two three", 8), ["one two", "three"]);
        assert_eq!(wrap("short", 20), ["short"]);
        assert_eq!(wrap("", 20), [""]);
        assert_eq!(wrap("a abcdefghij b", 4), ["a", "abcd", "efgh", "ij b"]);
        assert_eq!(wrap("fits\nnext", 20), ["fits", "next"]);
        // Wide chars count two columns.
        assert_eq!(wrap("日本語 ok", 6), ["日本語", "ok"]);
    }
}
