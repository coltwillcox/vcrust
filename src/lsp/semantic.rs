//! Semantic tokens as servers send them: the legend naming token types and
//! modifiers, and the relative five-number encoding, decoded to char columns.

use std::ops::Range;

use serde_json::Value;

use super::PosEncoding;
use crate::editor::Editor;

/// The server's names for token types and modifiers, by index.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Legend {
    pub types: Vec<String>,
    pub modifiers: Vec<String>,
}

impl Legend {
    /// From a `semanticTokensProvider` capability.
    pub fn of(provider: &Value) -> Self {
        let names = |key: &str| {
            provider["legend"][key]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|name| name.as_str().map(String::from))
                .collect()
        };
        Self {
            types: names("tokenTypes"),
            modifiers: names("tokenModifiers"),
        }
    }

    /// The type `kind` names, if any.
    pub fn kind(&self, kind: u32) -> Option<&str> {
        self.types.get(kind as usize).map(String::as_str)
    }

    /// Whether `modifiers` has the one called `name`.
    pub fn has(&self, modifiers: u32, name: &str) -> bool {
        self.modifiers
            .iter()
            .take(32)
            .position(|m| m == name)
            .is_some_and(|bit| modifiers & (1 << bit) != 0)
    }
}

/// A token on a line: its chars, type and modifier bits, as the legend has
/// them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticToken {
    pub cols: Range<usize>,
    pub kind: u32,
    pub modifiers: u32,
}

/// A `SemanticTokens` result's tokens in `ed`, by line (one list per line of
/// the text). Tokens past the text, or empty, are left out.
pub fn semantic_tokens_of(
    ed: &Editor,
    result: &Value,
    encoding: PosEncoding,
) -> Vec<Vec<SemanticToken>> {
    let lines = ed.buffer.len_lines();
    let numbers: Vec<u64> = result["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|n| n.as_u64().unwrap_or(0))
        .collect();
    decode(
        &numbers,
        lines,
        |line| ed.buffer.line_chars(line).collect(),
        encoding,
    )
}

/// Decodes `data` for a text of `lines` lines, `text` giving each line's
/// chars.
fn decode(
    data: &[u64],
    lines: usize,
    text: impl Fn(usize) -> Vec<char>,
    encoding: PosEncoding,
) -> Vec<Vec<SemanticToken>> {
    let mut tokens = vec![Vec::new(); lines];
    let (mut line, mut start) = (0usize, 0usize);
    // The line whose chars are at hand.
    let mut chars: Option<(usize, Vec<char>)> = None;
    // On that line, the last token's start: its units and char. Tokens come
    // in order, so each line is walked once, not from its start per token
    // (seconds on a minified line of thousands).
    let mut walked = (0usize, 0usize);
    for group in data.as_chunks::<5>().0 {
        let [delta_line, delta_start, length, kind, modifiers] =
            [0, 1, 2, 3, 4].map(|i| usize::try_from(group[i]).unwrap_or(usize::MAX));
        if delta_line > 0 {
            line = line.saturating_add(delta_line);
            start = delta_start;
        } else {
            start = start.saturating_add(delta_start);
        }
        if line >= lines {
            break;
        }
        if chars.as_ref().is_none_or(|(at, _)| *at != line) {
            chars = Some((line, text(line)));
            walked = (0, 0);
        }
        let Some((_, content)) = &chars else {
            continue;
        };
        // From `from` (units, char), on to `units`, as `from_lsp_col` counts.
        let walk = |(mut at, mut col): (usize, usize), units: usize| {
            while at < units
                && let Some(&c) = content.get(col)
            {
                at += encoding.width(c);
                col += 1;
            }
            (at, col)
        };
        walked = walk(walked, start);
        let (_, end) = walk(walked, start.saturating_add(length));
        let cols = walked.1..end;
        if cols.is_empty() {
            continue;
        }
        tokens[line].push(SemanticToken {
            cols,
            kind: u32::try_from(kind).unwrap_or(u32::MAX),
            modifiers: u32::try_from(modifiers).unwrap_or(0),
        });
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(cols: Range<usize>, kind: u32, modifiers: u32) -> SemanticToken {
        SemanticToken {
            cols,
            kind,
            modifiers,
        }
    }

    fn decoded(text: &str, data: &[u64]) -> Vec<Vec<SemanticToken>> {
        let lines: Vec<Vec<char>> = text.split('\n').map(|l| l.chars().collect()).collect();
        decode(
            data,
            lines.len(),
            |line| lines[line].clone(),
            PosEncoding::Utf16,
        )
    }

    #[test]
    fn positions_are_relative_to_the_token_before() {
        let text = "let mut x = y;\nfoo(x);";
        let data = [0, 8, 1, 0, 1, 0, 4, 1, 0, 0, 1, 0, 3, 2, 0, 0, 4, 1, 0, 1];
        assert_eq!(
            decoded(text, &data),
            [
                vec![token(8..9, 0, 1), token(12..13, 0, 0)],
                vec![token(0..3, 2, 0), token(4..5, 0, 1)],
            ]
        );
    }

    #[test]
    fn columns_count_utf16_units() {
        // The emoji is two UTF-16 units, one char.
        let text = "s(\"😀\"); x";
        assert_eq!(decoded(text, &[0, 8, 1, 0, 0]), [vec![token(7..8, 0, 0)]]);
    }

    #[test]
    fn tokens_past_the_text_or_empty_are_left_out_and_a_cut_answer_is_safe() {
        let text = "ab\ncd";
        let data = [0, 0, 0, 1, 0, 1, 0, 2, 1, 0, 5, 0, 1, 1, 0, 9, 9];
        assert_eq!(decoded(text, &data), [vec![], vec![token(0..2, 1, 0)]]);
        assert_eq!(decoded(text, &[u64::MAX, 0, 1, 0, 0]), [vec![], vec![]]);
    }

    #[test]
    fn a_long_line_of_tokens_decodes_each_in_place() {
        // A minified line: an emoji (two units) every token, each found
        // walking on from the last.
        let text = "😀b+".repeat(5_000);
        let mut data = vec![0, 0, 3, 0, 0];
        for _ in 1..5_000 {
            data.extend([0, 4, 3, 0, 0]);
        }
        let tokens = &decoded(&text, &data)[0];
        assert_eq!(tokens.len(), 5_000);
        assert_eq!(tokens[0], token(0..2, 0, 0));
        assert_eq!(tokens[4_999], token(14_997..14_999, 0, 0));
    }

    #[test]
    fn the_legend_names_types_and_modifier_bits() {
        let provider = serde_json::json!({"legend": {
            "tokenTypes": ["variable", "macro"],
            "tokenModifiers": ["declaration", "mutable"],
        }});
        let legend = Legend::of(&provider);
        assert_eq!(legend.kind(1), Some("macro"));
        assert_eq!(legend.kind(7), None);
        assert!(legend.has(0b10, "mutable"));
        assert!(!legend.has(0b01, "mutable"));
        assert!(!legend.has(0b11, "unsafe"));
    }
}
