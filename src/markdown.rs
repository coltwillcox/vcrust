//! Markdown preview: CommonMark (pulldown-cmark) drawn as styled lines wrapped
//! to a width. Headings, emphasis, links, lists and task lists, quotes, code
//! blocks highlighted by their language, tables and rules in the theme's
//! colors; HTML shows its text, an image its alt text.

use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};
use std::rc::Rc;

use unicode_width::UnicodeWidthStr;

use crate::{syntax::Highlighter, theme};

/// Where a link goes, for the terminal to open: a link's destination or a URL
/// in the text.
type Link = Option<Rc<str>>;

/// Text in one style, in a link or not.
type Segment = (String, Style, Link);

/// The document's lines, and where links are in them.
pub struct Rendered {
    pub lines: Vec<Line<'static>>,
    pub links: Vec<LinkSpot>,
    /// Each heading's anchor (`#install`, without the `#`) and line.
    pub headings: Vec<(String, usize)>,
}

impl Rendered {
    /// The line of the heading `#anchor` names, as GitHub names them.
    pub fn heading_line(&self, anchor: &str) -> Option<usize> {
        let anchor = anchor.to_lowercase();
        self.headings
            .iter()
            .find(|(name, _)| *name == anchor)
            .map(|&(_, line)| line)
    }
}

/// A heading's anchor as GitHub makes it: lowercase, spaces to hyphens,
/// other punctuation dropped.
fn anchor_of(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// A link's piece on one line: its cells from `col`, `width` wide. A link
/// wrapped over lines has a piece on each, the same `url` shared.
pub struct LinkSpot {
    pub line: usize,
    pub col: usize,
    pub width: usize,
    pub url: Rc<str>,
}

/// What a line is nested in, outermost first.
enum Container {
    Quote,
    /// A list item: its marker (`• `, `1. `) shows on its first line only.
    Item {
        marker: String,
        marked: bool,
    },
}

#[derive(Default)]
struct Table {
    alignments: Vec<Alignment>,
    rows: Vec<Vec<Vec<Segment>>>,
    /// Rows in the head.
    head: usize,
}

struct Renderer {
    width: usize,
    out: Vec<Line<'static>>,
    /// The paragraph, heading or cell being read.
    inline: Vec<Segment>,
    /// The link being read, if it goes somewhere a terminal opens.
    link: Link,
    links: Vec<LinkSpot>,
    headings: Vec<(String, usize)>,
    /// Emphasis, strong, links... nested.
    styles: Vec<Style>,
    containers: Vec<Container>,
    /// Open lists: the next number of an ordered one.
    lists: Vec<Option<u64>>,
    heading: Option<HeadingLevel>,
    code: Option<(String, String)>,
    html: Option<String>,
    table: Option<Table>,
}

/// `text` as lines `width` cells wide at most.
#[cfg(test)]
pub fn render(text: &str, width: usize) -> Vec<Line<'static>> {
    render_linked(text, width).lines
}

/// `text` as lines `width` cells wide at most, with its links.
pub fn render_linked(text: &str, width: usize) -> Rendered {
    let mut renderer = Renderer {
        width: width.max(8),
        out: Vec::new(),
        inline: Vec::new(),
        link: None,
        links: Vec::new(),
        headings: Vec::new(),
        styles: Vec::new(),
        containers: Vec::new(),
        lists: Vec::new(),
        heading: None,
        code: None,
        html: None,
        table: None,
    };
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(text, options) {
        renderer.event(event);
    }
    renderer.flush();
    Rendered {
        lines: renderer.out,
        links: renderer.links,
        headings: renderer.headings,
    }
}

impl Renderer {
    fn event(&mut self, event: Event) {
        let palette = theme::palette();
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => match (&mut self.code, &mut self.html) {
                (Some((_, code)), _) => code.push_str(&text),
                (_, Some(html)) => html.push_str(&text),
                _ => self.push_text(&text, self.style()),
            },
            Event::Code(code) => {
                let code_style = Style::new().fg(palette.string).bg(code_background());
                self.push_text(&code, code_style);
            }
            Event::Html(html) => match &mut self.html {
                Some(block) => block.push_str(&html),
                None => self.html = Some(html.to_string()),
            },
            Event::InlineHtml(html) => {
                let tag = html.to_ascii_lowercase();
                if tag.starts_with("<br") {
                    self.push("\n", self.style());
                }
            }
            Event::SoftBreak => self.push(" ", self.style()),
            Event::HardBreak => self.push("\n", self.style()),
            Event::Rule => {
                self.flush();
                self.gap();
                let rule = "─".repeat(self.room());
                self.line(
                    vec![Span::styled(rule, Style::new().fg(palette.border))],
                    true,
                );
            }
            Event::TaskListMarker(done) => {
                let (mark, color) = if done {
                    ("☑ ", palette.git_added)
                } else {
                    ("☐ ", palette.muted)
                };
                self.push(mark, Style::new().fg(color));
            }
            _ => {}
        }
    }

    fn start(&mut self, tag: Tag) {
        let palette = theme::palette();
        match tag {
            Tag::Paragraph => {
                self.flush();
                self.gap();
            }
            Tag::Heading { level, .. } => {
                self.flush();
                self.gap();
                self.heading = Some(level);
                self.styles.push(heading_style(level));
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.gap();
                self.containers.push(Container::Quote);
            }
            Tag::CodeBlock(kind) => {
                self.flush();
                self.gap();
                let language = match kind {
                    CodeBlockKind::Fenced(info) => info.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((language, String::new()));
            }
            Tag::HtmlBlock => {
                self.flush();
                self.gap();
            }
            Tag::List(start) => {
                self.flush();
                if self.lists.is_empty() {
                    self.gap();
                }
                self.lists.push(start);
            }
            Tag::Item => {
                self.flush();
                let depth = self.lists.len();
                let marker = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        *number += 1;
                        format!("{}. ", *number - 1)
                    }
                    _ => match depth {
                        1 => "• ".into(),
                        2 => "◦ ".into(),
                        _ => "▪ ".into(),
                    },
                };
                self.containers.push(Container::Item {
                    marker,
                    marked: false,
                });
            }
            Tag::Emphasis => self
                .styles
                .push(self.style().add_modifier(Modifier::ITALIC)),
            Tag::Strong => self.styles.push(self.style().add_modifier(Modifier::BOLD)),
            Tag::Strikethrough => self
                .styles
                .push(self.style().add_modifier(Modifier::CROSSED_OUT)),
            Tag::Link { dest_url, .. } => {
                // A URL, a path or a heading of this document (`#usage`); not
                // another scheme.
                let url =
                    crate::text::urls(&dest_url).first() == Some(&(0..dest_url.chars().count()));
                let path = !matches!(dest_url.as_ref(), "" | "#") && !dest_url.contains(':');
                self.link = (url || path).then(|| Rc::from(dest_url.as_ref()));
                self.styles.push(
                    self.style()
                        .fg(palette.info)
                        .add_modifier(Modifier::UNDERLINED),
                );
            }
            Tag::Image { .. } => {
                self.push("[", Style::new().fg(palette.muted));
                self.styles.push(
                    Style::new()
                        .fg(palette.muted)
                        .add_modifier(Modifier::ITALIC),
                );
            }
            Tag::Table(alignments) => {
                self.flush();
                self.gap();
                self.table = Some(Table {
                    alignments,
                    ..Table::default()
                });
            }
            Tag::TableHead | Tag::TableRow => {
                if let Some(table) = &mut self.table {
                    table.rows.push(Vec::new());
                }
            }
            Tag::TableCell => self.inline.clear(),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(level) => {
                // Repeated headings' anchors take `-1`, `-2`...
                let text: String = self.inline.iter().map(|(text, ..)| text.as_str()).collect();
                let base = anchor_of(&text);
                let mut anchor = base.clone();
                let mut n = 0;
                while self.headings.iter().any(|(name, _)| *name == anchor) {
                    n += 1;
                    anchor = format!("{base}-{n}");
                }
                self.headings.push((anchor, self.out.len()));
                self.flush();
                self.styles.pop();
                self.heading = None;
                let rule = match level {
                    HeadingLevel::H1 => "━",
                    HeadingLevel::H2 => "─",
                    _ => return,
                };
                let line = rule.repeat(self.room());
                let color = theme::palette().border;
                self.line(vec![Span::styled(line, Style::new().fg(color))], false);
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.containers.pop();
            }
            TagEnd::CodeBlock => {
                if let Some((language, code)) = self.code.take() {
                    self.code_block(&language, &code);
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    self.html_block(&html);
                }
            }
            TagEnd::List(_) => {
                self.flush();
                self.lists.pop();
            }
            TagEnd::Item => {
                self.flush();
                self.containers.pop();
            }
            TagEnd::Link => {
                self.link = None;
                self.styles.pop();
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Image => {
                self.styles.pop();
                self.push("]", Style::new().fg(theme::palette().muted));
            }
            TagEnd::TableCell => {
                let cell = std::mem::take(&mut self.inline);
                if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(cell);
                }
            }
            TagEnd::TableHead => {
                if let Some(table) = &mut self.table {
                    table.head = table.rows.len();
                }
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.table_lines(table);
                }
            }
            _ => {}
        }
    }

    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or_default()
    }

    /// Text in the current link, if any.
    fn push(&mut self, text: &str, style: Style) {
        self.push_linked(text, style, self.link.clone());
    }

    /// Text, its URLs linked when not in a link already.
    fn push_text(&mut self, text: &str, style: Style) {
        if self.link.is_some() {
            return self.push(text, style);
        }
        let chars: Vec<char> = text.chars().collect();
        let mut at = 0;
        for range in crate::text::urls(text) {
            let before: String = chars[at..range.start].iter().collect();
            let url: String = chars[range.clone()].iter().collect();
            self.push_linked(&before, style, None);
            self.push_linked(&url.clone(), style, Some(Rc::from(url)));
            at = range.end;
        }
        let rest: String = chars[at..].iter().collect();
        self.push_linked(&rest, style, None);
    }

    fn push_linked(&mut self, text: &str, style: Style, link: Link) {
        if text.is_empty() {
            return;
        }
        let same = |a: &Link, b: &Link| match (a, b) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        match self.inline.last_mut() {
            Some((last, last_style, last_link))
                if *last_style == style && same(last_link, &link) =>
            {
                last.push_str(text)
            }
            _ => self.inline.push((text.into(), style, link)),
        }
    }

    /// Cells left after the containers' prefixes.
    fn room(&self) -> usize {
        self.width.saturating_sub(self.prefix_width()).max(4)
    }

    /// The containers' prefixes' cells.
    fn prefix_width(&self) -> usize {
        self.containers
            .iter()
            .map(|c| match c {
                Container::Quote => 2,
                Container::Item { marker, .. } => marker.width(),
            })
            .sum()
    }

    /// The containers' prefix for the next line; `marked`: list markers
    /// show (the first line of an item).
    fn prefix(&mut self, marked: bool) -> Vec<Span<'static>> {
        let quote = Style::new().fg(theme::palette().comment);
        let marker = Style::new().fg(theme::palette().accent);
        self.containers
            .iter_mut()
            .map(|c| match c {
                Container::Quote => Span::styled("▎ ", quote),
                Container::Item {
                    marker: text,
                    marked: done,
                } if marked && !*done => {
                    *done = true;
                    Span::styled(text.clone(), marker)
                }
                Container::Item { marker: text, .. } => Span::raw(" ".repeat(text.width())),
            })
            .collect()
    }

    /// Adds a line behind the containers' prefix.
    fn line(&mut self, spans: Vec<Span<'static>>, marked: bool) {
        self.line_linked(spans.into_iter().map(|span| (span, None)).collect(), marked);
    }

    /// Adds a line behind the containers' prefix, noting where its links are.
    fn line_linked(&mut self, spans: Vec<(Span<'static>, Link)>, marked: bool) {
        let mut line = self.prefix(marked);
        let mut col: usize = line.iter().map(Span::width).sum();
        for (span, link) in spans {
            let width = span.width();
            if let Some(url) = link {
                self.links.push(LinkSpot {
                    line: self.out.len(),
                    col,
                    width,
                    url,
                });
            }
            col += width;
            line.push(span);
        }
        self.out.push(Line::from(line));
    }

    /// A blank line between blocks: not at the top, nor right after an item's
    /// marker would go.
    fn gap(&mut self) {
        let fresh_item = matches!(
            self.containers.last(),
            Some(Container::Item { marked: false, .. })
        );
        let blank = self.out.last().is_none_or(|line| line.width() == 0);
        if self.out.is_empty() || fresh_item || blank {
            return;
        }
        let prefix = self.prefix(false);
        let quotes = prefix
            .into_iter()
            .take_while(|span| span.content.trim() != "")
            .collect::<Vec<_>>();
        self.out.push(Line::from(quotes));
    }

    /// Wraps the inline text read so far into lines.
    fn flush(&mut self) {
        let inline = std::mem::take(&mut self.inline);
        if inline.iter().all(|(text, ..)| text.trim().is_empty()) {
            return;
        }
        for spans in wrap(&inline, self.room()) {
            self.line_linked(spans, true);
        }
    }

    fn code_block(&mut self, language: &str, code: &str) {
        let code = code
            .strip_suffix('\n')
            .unwrap_or(code)
            .replace('\t', "    ");
        let room = self.room();
        let background = code_background();
        let runs = Highlighter::code(language, &code);
        for (i, text) in code.split('\n').enumerate() {
            let mut spans = vec![Span::styled(" ", Style::new().bg(background))];
            let mut used = 1;
            let styled: Vec<(String, Style)> = match runs.as_ref().and_then(|runs| runs.get(i)) {
                Some(runs) => {
                    let mut chars = text.chars();
                    let mut styled: Vec<(String, Style)> = runs
                        .iter()
                        .map(|run| (chars.by_ref().take(run.len).collect(), run.style))
                        .collect();
                    styled.push((chars.collect(), Style::new()));
                    styled
                }
                None => vec![(text.into(), Style::new().fg(theme::palette().string))],
            };
            for (piece, style) in styled {
                let piece = truncate(&piece, room.saturating_sub(used));
                used += piece.width();
                spans.push(Span::styled(piece, style.bg(background)));
            }
            spans.push(Span::styled(
                " ".repeat(room.saturating_sub(used)),
                Style::new().bg(background),
            ));
            // URLs in the code, as far as they show (after its one-cell pad).
            let chars: Vec<char> = text.chars().collect();
            let cells = |chars: &[char]| chars.iter().collect::<String>().width();
            for range in crate::text::urls(text) {
                let col = 1 + cells(&chars[..range.start]);
                let width = cells(&chars[range.clone()]).min(room.saturating_sub(col));
                if width > 0 {
                    self.links.push(LinkSpot {
                        line: self.out.len(),
                        col: self.prefix_width() + col,
                        width,
                        url: Rc::from(chars[range].iter().collect::<String>()),
                    });
                }
            }
            self.line(spans, true);
        }
    }

    /// HTML as its text: `<br>` breaks, an image its alt text, a `<pre>` kept
    /// as it is.
    fn html_block(&mut self, html: &str) {
        let html = strip_comments(html);
        let pre = html.to_ascii_lowercase().contains("<pre");
        let mut text = String::new();
        let mut rest = html.as_str();
        while let Some(open) = rest.find('<') {
            text.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('>') else {
                break;
            };
            let tag = &rest[open..open + close + 1];
            let lower = tag.to_ascii_lowercase();
            if lower.starts_with("<br") || lower.starts_with("<p") || lower.starts_with("</p") {
                text.push('\n');
            } else if lower.starts_with("<img")
                && let Some(alt) = attribute(tag, "alt")
            {
                text.push_str(&format!("\n[{alt}]\n"));
            }
            rest = &rest[open + close + 1..];
        }
        text.push_str(rest);
        let text = decode_entities(&text);
        let muted = Style::new().fg(theme::palette().fg);
        for line in text.lines() {
            if pre {
                if !line.trim().is_empty() {
                    let line = truncate(line, self.room());
                    self.line(
                        vec![Span::styled(
                            line,
                            Style::new().fg(theme::palette().keyword),
                        )],
                        true,
                    );
                }
                continue;
            }
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let style = if line.starts_with('[') && line.ends_with(']') {
                Style::new()
                    .fg(theme::palette().muted)
                    .add_modifier(Modifier::ITALIC)
            } else {
                muted
            };
            for spans in wrap(&[(line.into(), style, None)], self.room()) {
                self.line_linked(spans, true);
            }
        }
    }

    fn table_lines(&mut self, table: Table) {
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let text = |cell: &[Segment]| cell.iter().map(|(t, ..)| t.as_str()).collect::<String>();
        let mut widths = vec![1; columns];
        for row in &table.rows {
            for (i, cell) in row.iter().enumerate() {
                widths[i] = widths[i].max(text(cell).width());
            }
        }
        // Too wide: the widest columns give way.
        let room = self.room().saturating_sub(3 * (columns - 1));
        while widths.iter().sum::<usize>() > room {
            let Some(widest) = (0..columns).max_by_key(|&i| widths[i]) else {
                break;
            };
            if widths[widest] <= 3 {
                break;
            }
            widths[widest] -= 1;
        }
        let border = Style::new().fg(theme::palette().border);
        for (r, row) in table.rows.iter().enumerate() {
            let mut spans = Vec::new();
            for (i, width) in widths.iter().enumerate() {
                if i > 0 {
                    spans.push(Span::styled(" │ ", border));
                }
                let cell = row.get(i).map_or(&[][..], Vec::as_slice);
                let mut used = 0;
                let mut cell_spans = Vec::new();
                for (piece, style, _) in cell {
                    let piece = truncate(piece, width.saturating_sub(used));
                    used += piece.width();
                    let style = if r < table.head {
                        style.add_modifier(Modifier::BOLD)
                    } else {
                        *style
                    };
                    cell_spans.push(Span::styled(piece, style));
                }
                let pad = width.saturating_sub(used);
                let (left, right) = match table.alignments.get(i) {
                    Some(Alignment::Right) => (pad, 0),
                    Some(Alignment::Center) => (pad / 2, pad - pad / 2),
                    _ => (0, pad),
                };
                spans.push(Span::raw(" ".repeat(left)));
                spans.extend(cell_spans);
                spans.push(Span::raw(" ".repeat(right)));
            }
            self.line(spans, true);
            if r + 1 == table.head {
                let rule: Vec<String> = widths.iter().map(|&w| "─".repeat(w)).collect();
                self.line(vec![Span::styled(rule.join("─┼─"), border)], true);
            }
        }
    }
}

fn heading_style(level: HeadingLevel) -> Style {
    let palette = theme::palette();
    let color = match level {
        HeadingLevel::H1 => palette.emphasis,
        HeadingLevel::H2 => palette.accent,
        HeadingLevel::H3 => palette.function,
        _ => palette.fg,
    };
    Style::new().fg(color).add_modifier(Modifier::BOLD)
}

/// Inline and block code's background.
fn code_background() -> ratatui::style::Color {
    let palette = theme::palette();
    theme::lerp(palette.bg, palette.border, 0.2)
}

/// Segments wrapped to `width`, broken at spaces (a word too long, anywhere)
/// and at `\n`.
fn wrap(segments: &[Segment], width: usize) -> Vec<Vec<(Span<'static>, Link)>> {
    let mut lines = Vec::new();
    let mut line: Vec<(Span<'static>, Link)> = Vec::new();
    let mut used = 0;
    // Words and the spaces between, each in its style and link.
    let mut tokens: Vec<(String, Style, Link)> = Vec::new();
    for (text, style, link) in segments {
        let mut word = String::new();
        for c in text.chars() {
            let boundary = c == ' ' || c == '\n';
            if boundary && !word.is_empty() {
                tokens.push((std::mem::take(&mut word), *style, link.clone()));
            }
            if boundary {
                tokens.push((c.to_string(), *style, link.clone()));
            } else {
                word.push(c);
            }
        }
        if !word.is_empty() {
            tokens.push((word, *style, link.clone()));
        }
    }
    let mut push = |line: &mut Vec<(Span<'static>, Link)>, used: &mut usize| {
        // No trailing spaces.
        while line.last().is_some_and(|(s, _)| s.content == " ") {
            line.pop();
        }
        lines.push(std::mem::take(line));
        *used = 0;
    };
    // The width of the word each token starts: pieces in other styles with no
    // space between (`**bold**,`) go to the next line together.
    let mut words = vec![0; tokens.len()];
    let mut rest = 0;
    for (i, (token, ..)) in tokens.iter().enumerate().rev() {
        rest = match token.as_str() {
            " " | "\n" => 0,
            piece => rest + piece.width(),
        };
        words[i] = rest;
    }
    let mut in_word = false;
    for ((token, style, link), word) in tokens.into_iter().zip(words) {
        let starts = !std::mem::replace(&mut in_word, token != " " && token != "\n");
        if starts && in_word && used > 0 && used + word > width && word <= width {
            push(&mut line, &mut used);
        }
        if token == "\n" {
            push(&mut line, &mut used);
            continue;
        }
        if token == " " {
            if used > 0 && used < width {
                line.push((Span::styled(" ", style), link));
                used += 1;
            }
            continue;
        }
        let mut token = token;
        loop {
            let w = token.width();
            if used + w <= width {
                used += w;
                line.push((Span::styled(token, style), link));
                break;
            }
            if used > 0 {
                push(&mut line, &mut used);
                continue;
            }
            // Longer than a line: split it.
            let head = truncate(&token, width);
            token = token[head.len()..].to_string();
            line.push((Span::styled(head, style), link.clone()));
            push(&mut line, &mut used);
            if token.is_empty() {
                break;
            }
        }
    }
    if !line.is_empty() {
        push(&mut line, &mut used);
    }
    lines
}

/// `text`'s start no wider than `width`, measured as a whole (as cells are),
/// which control chars and joined emoji make other than its chars' sum.
fn truncate(text: &str, width: usize) -> String {
    let mut end = 0;
    for (at, c) in text.char_indices() {
        let next = at + c.len_utf8();
        if text[..next].width() > width {
            break;
        }
        end = next;
    }
    text[..end].to_string()
}

fn strip_comments(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(start) = rest.find("<!--") {
        out.push_str(&rest[..start]);
        match rest[start..].find("-->") {
            Some(end) => rest = &rest[start + end + 3..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
}

/// `name="value"` in a tag.
fn attribute(tag: &str, name: &str) -> Option<String> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let end = tag[start..].find('"')?;
    Some(decode_entities(&tag[start..start + end]))
}

fn decode_entities(text: &str) -> String {
    text.replace("&nbsp;", "\u{a0}")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect()
    }

    #[test]
    fn blocks_render_wrapped_with_their_marks() {
        let text = "# Title\n\nSome *words* that wrap here.\n\n- one\n- two\n  1. nested\n\n> quoted\n\n---\n";
        let lines = render(text, 16);
        assert_eq!(
            plain(&lines),
            [
                "Title",
                "━━━━━━━━━━━━━━━━",
                "",
                "Some words that",
                "wrap here.",
                "",
                "• one",
                "• two",
                "  1. nested",
                "",
                "▎ quoted",
                "",
                "────────────────",
            ]
        );
        let words = &lines[3].spans;
        assert!(
            words
                .iter()
                .any(|s| s.content == "words" && s.style.add_modifier.contains(Modifier::ITALIC))
        );
    }

    #[test]
    fn narrow_table_cells_with_control_chars_fit() {
        // A NUL is no width as a char, one as text: the cell is cut to fit.
        let text = "| a |\0 b |\n|---|---|\n| 1 | 2 |\n";
        for width in 0..20 {
            let lines = plain(&render(text, width));
            assert!(!lines.is_empty(), "{width}");
        }
        assert_eq!(truncate("a\0b", 2), "a\0");
        assert_eq!(truncate("漢字", 3), "漢");
    }

    #[test]
    fn code_tables_and_html_render() {
        let text = "```rust\nfn main() {}\n```\n\n| Key | Action |\n|-----|-------:|\n| `a` | b |\n\n<p align=\"center\">\n  <img src=\"x.png\" alt=\"A shot\">\n  <br>\n  <sub>Caption &amp; more</sub>\n</p>\n";
        let lines = render(text, 30);
        let text = plain(&lines);
        assert!(text[0].starts_with(" fn main() {}"), "{text:?}");
        assert_eq!(
            text[0].width(),
            30,
            "the block's background spans the width"
        );
        assert!(lines[0].spans.len() > 3, "highlighted");
        assert!(text.contains(&"Key │ Action".to_string()), "{text:?}");
        assert!(text.contains(&"────┼───────".to_string()), "{text:?}");
        assert!(
            text.contains(&"a   │      b".to_string()),
            "right aligned: {text:?}"
        );
        assert!(text.contains(&"[A shot]".to_string()), "{text:?}");
        assert!(text.contains(&"Caption & more".to_string()), "{text:?}");
    }

    #[test]
    fn long_words_split_and_tasks_show_boxes() {
        let lines = render("- [x] done\n- [ ] todo\n\nabcdefghijklmnop\n", 10);
        assert_eq!(
            plain(&lines),
            ["• ☑ done", "• ☐ todo", "", "abcdefghij", "klmnop"]
        );
    }

    #[test]
    fn links_go_where_a_terminal_can_follow() {
        let text = "A [site](https://a.io/x) and [notes](docs/notes.md).\n\nBare https://example.com/a/long/path/to/somewhere here.\n";
        let rendered = render_linked(text, 24);
        let line_text = |i: usize| -> String {
            rendered.lines[i]
                .spans
                .iter()
                .map(|s| s.content.as_ref())
                .collect()
        };
        let piece = |spot: &LinkSpot| -> String {
            line_text(spot.line)
                .chars()
                .skip(spot.col)
                .take(spot.width)
                .collect()
        };
        let urls: Vec<&str> = rendered.links.iter().map(|l| l.url.as_ref()).collect();
        // A named link's text goes to its destination, a URL or a path.
        assert_eq!(urls[0], "https://a.io/x");
        assert_eq!(piece(&rendered.links[0]), "site");
        assert_eq!(urls[1], "docs/notes.md");
        assert_eq!(piece(&rendered.links[1]), "notes");
        // The bare URL, wrapped: each piece the whole of it, one shared.
        let bare: Vec<&LinkSpot> = rendered
            .links
            .iter()
            .filter(|l| l.url.as_ref() == "https://example.com/a/long/path/to/somewhere")
            .collect();
        assert!(bare.len() >= 2, "wrapped over lines");
        assert!(Rc::ptr_eq(&bare[0].url, &bare[1].url));
        let joined: String = bare.iter().map(|spot| piece(spot)).collect();
        assert_eq!(joined, "https://example.com/a/long/path/to/somewhere");
        // A heading of the document, by its anchor; not another scheme.
        let rendered = render_linked("# Top, here!\n\n[up](#top-here) [js](javascript:x)\n", 40);
        let urls: Vec<&str> = rendered.links.iter().map(|l| l.url.as_ref()).collect();
        assert_eq!(urls, ["#top-here"]);
        assert_eq!(rendered.heading_line("Top-Here"), Some(0));
        // In code, as far as it shows.
        let rendered = render_linked("```\ncurl https://a.io/x\n```\n", 40);
        let spot = &rendered.links[0];
        assert_eq!(spot.url.as_ref(), "https://a.io/x");
        let text: String = rendered.lines[spot.line]
            .spans
            .iter()
            .map(|s| s.content.as_ref())
            .collect();
        let shown: String = text.chars().skip(spot.col).take(spot.width).collect();
        assert_eq!(shown, "https://a.io/x");
    }

    #[test]
    fn a_word_in_several_styles_wraps_whole() {
        // The comma stays with the bold word, not alone on the next line.
        let lines = plain(&render("Some text **bold**, more\n", 14));
        assert_eq!(lines, ["Some text", "bold, more"]);
        // Longer than a line, it still splits.
        let lines = plain(&render("ab **cdefgh**ijklmnop\n", 8));
        assert_eq!(lines.concat().replace(' ', ""), "abcdefghijklmnop");
        assert!(lines.iter().all(|l| l.width() <= 8), "{lines:?}");
    }
}
