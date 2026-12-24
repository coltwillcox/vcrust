//! Inlay hints and color swatches, from servers' answers.

use super::*;

/// An inlay hint: a type or parameter name, or a color's swatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlayHint {
    /// Before this char.
    pub line: usize,
    pub col: usize,
    /// Text, with requested padding.
    pub label: String,
    /// A color swatch rather than text.
    pub swatch: Option<crate::colors::Rgba>,
}

impl InlayHint {
    /// A swatch of `color` before `line`, `col`.
    pub fn swatch(line: usize, col: usize, color: crate::colors::Rgba) -> Self {
        Self {
            line,
            col,
            label: "  ".into(),
            swatch: Some(color),
        }
    }
}

/// Swatches from `textDocument/documentColor`, in text order.
pub fn document_colors_of(ed: &Editor, result: &Value, encoding: PosEncoding) -> Vec<InlayHint> {
    let mut swatches: Vec<InlayHint> = result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|info| {
            let (line, col) = char_position(ed, &info["range"]["start"], encoding);
            let c = &info["color"];
            let unit = |key: &str| c[key].as_f64();
            let color = crate::colors::Rgba::from_unit(
                unit("red")?,
                unit("green")?,
                unit("blue")?,
                unit("alpha").unwrap_or(1.0),
            );
            Some(InlayHint::swatch(line, col, color))
        })
        .collect();
    swatches.sort_by_key(|h| (h.line, h.col));
    swatches
}

/// Hints from `textDocument/inlayHint`, in text order.
pub fn inlay_hints_of(ed: &Editor, result: &Value, encoding: PosEncoding) -> Vec<InlayHint> {
    let mut hints: Vec<InlayHint> = result
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|hint| {
            let (line, col) = char_position(ed, &hint["position"], encoding);
            let text: String = match &hint["label"] {
                Value::String(text) => text.clone(),
                Value::Array(parts) => parts.iter().filter_map(|p| p["value"].as_str()).collect(),
                _ => return None,
            };
            // First line only.
            let text = text.lines().next().unwrap_or_default().trim().to_owned();
            if text.is_empty() {
                return None;
            }
            let pad = |key: &str| {
                if hint[key].as_bool() == Some(true) {
                    " "
                } else {
                    ""
                }
            };
            let label = format!("{}{text}{}", pad("paddingLeft"), pad("paddingRight"));
            Some(InlayHint {
                line,
                col,
                label,
                swatch: None,
            })
        })
        .collect();
    hints.sort_by_key(|h| (h.line, h.col));
    hints
}
