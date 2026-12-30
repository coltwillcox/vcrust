//! One line's highlighting: runs of styles, code brackets and their pair
//! colors.

use super::*;

/// Highlights a line, advancing `state`: runs and code bracket columns. `None`
/// on grammar failure.
pub(super) fn highlight_line(
    state: &mut LineState,
    rope: &Rope,
    line: usize,
    palette: usize,
) -> Option<(Vec<Run>, Vec<usize>)> {
    let slice = rope.line(line);
    let mut chars = slice.len_chars();
    // Without its break: `\r\n`, `\n` or `\r`.
    if chars > 0 && matches!(slice.char(chars - 1), '\n' | '\r') {
        chars -= 1;
        if chars > 0 && slice.char(chars) == '\n' && slice.char(chars - 1) == '\r' {
            chars -= 1;
        }
    }
    if chars > MAX_LINE_CHARS {
        let run = Run {
            len: chars,
            style: Style::new(),
        };
        return Some((vec![run], Vec::new()));
    }
    let mut text: String = slice.chars().take(chars).collect();
    text.push('\n');
    let ops = state.parse.parse_line(&text, state.grammars.set()).ok()?;

    let mut runs: Vec<Run> = Vec::new();
    let mut push = |len: usize, style: Style| match runs.last_mut() {
        Some(last) if last.style == style => last.len += len,
        _ if len > 0 => runs.push(Run { len, style }),
        _ => {}
    };

    let mut brackets = Vec::new();
    let mut col = 0;
    let line_end = text.len() - 1;
    let todo_highlights = crate::settings::current().todo_highlights;
    let mut pos = 0;
    let end_op = (line_end, ScopeStackOp::Noop);
    for (at, op) in ops.iter().chain(std::iter::once(&end_op)) {
        let at = (*at).min(line_end);
        if at > pos {
            let segment = &text[pos..at];
            let styler = &STYLERS[palette];
            let style = to_style(styler.style_mod_for_stack(state.scopes.as_slice()));
            let in_text = state
                .scopes
                .as_slice()
                .iter()
                .any(|scope| SCOPES.iter().any(|prefix| prefix.is_prefix_of(*scope)));
            let in_comment = in_text
                && todo_highlights
                && state
                    .scopes
                    .as_slice()
                    .iter()
                    .any(|scope| SCOPES[1].is_prefix_of(*scope));
            if in_comment {
                // TODO, FIXME, HACK and XXX in the accent color.
                let len = segment.chars().count();
                let tag = style
                    .fg(PALETTES[palette].accent)
                    .add_modifier(Modifier::BOLD);
                let mut at = 0;
                for (start, tag_len) in crate::todos::words(segment) {
                    push(start - at, style);
                    push(tag_len, tag);
                    at = start + tag_len;
                }
                push(len - at, style);
                col += len;
            } else if in_text {
                let len = segment.chars().count();
                push(len, style);
                col += len;
            } else {
                for c in segment.chars() {
                    if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') {
                        brackets.push(col);
                    }
                    push(
                        1,
                        bracket_style(c, &mut state.depth, style, PALETTES[palette]),
                    );
                    col += 1;
                }
            }
            pos = at;
        }
        state.scopes.apply(op).ok()?;
    }
    Some((runs, brackets))
}

/// Colors `()`, `[]`, `{}` by depth.
fn bracket_style(c: char, depth: &mut usize, style: Style, palette: &Palette) -> Style {
    let colors = &palette.brackets;
    match c {
        '(' | '[' | '{' => {
            let color = colors[*depth % colors.len()];
            *depth += 1;
            style.fg(color)
        }
        ')' | ']' | '}' => match depth.checked_sub(1) {
            Some(d) => {
                *depth = d;
                style.fg(colors[d % colors.len()])
            }
            None => style.fg(palette.bracket_unexpected),
        },
        _ => style,
    }
}
