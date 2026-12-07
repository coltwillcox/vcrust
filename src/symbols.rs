//! A document's symbols, as its language server lists them: the functions,
//! types, fields... each with where it is and what is inside it. They make
//! the breadcrumbs past the file, the Outline view and `Ctrl+Shift+O`.

use serde_json::Value;

use crate::{
    editor::Editor,
    lsp::{self, PosEncoding},
};

/// A symbol, its children inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    pub name: String,
    /// A function's signature, a field's type...
    pub detail: String,
    /// LSP's `SymbolKind`.
    pub kind: u64,
    /// Where all of it is, as lines and char columns.
    pub start: (usize, usize),
    pub end: (usize, usize),
    /// Where its name is: where going to it puts the cursor.
    pub at: (usize, usize),
    pub children: Vec<Symbol>,
}

impl Symbol {
    fn contains(&self, at: (usize, usize)) -> bool {
        self.start <= at && at <= self.end
    }
}

/// The symbols of a `textDocument/documentSymbol` answer, in `ed`: a tree
/// of `DocumentSymbol`s, or `SymbolInformation`s (flat, each naming its
/// container) nested by where they are.
pub fn parse(result: &Value, ed: &Editor, encoding: PosEncoding) -> Vec<Symbol> {
    let Some(list) = result.as_array() else {
        return Vec::new();
    };
    let place = |position: &Value| lsp::char_position(ed, position, encoding);
    fn tree(value: &Value, place: &dyn Fn(&Value) -> (usize, usize)) -> Symbol {
        let range = &value["range"];
        let selection = value.get("selectionRange").unwrap_or(range);
        let mut children: Vec<Symbol> = value["children"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|child| tree(child, place))
            .collect();
        children.sort_by_key(|s| s.start);
        Symbol {
            name: value["name"].as_str().unwrap_or_default().to_string(),
            detail: value["detail"].as_str().unwrap_or_default().to_string(),
            kind: value["kind"].as_u64().unwrap_or(13),
            start: place(&range["start"]),
            end: place(&range["end"]),
            at: place(&selection["start"]),
            children,
        }
    }
    let flat = list
        .first()
        .is_some_and(|first| first.get("location").is_some());
    let mut symbols: Vec<Symbol> = list
        .iter()
        .map(|value| {
            if flat {
                let range = &value["location"]["range"];
                Symbol {
                    name: value["name"].as_str().unwrap_or_default().to_string(),
                    detail: String::new(),
                    kind: value["kind"].as_u64().unwrap_or(13),
                    start: place(&range["start"]),
                    end: place(&range["end"]),
                    at: place(&range["start"]),
                    children: Vec::new(),
                }
            } else {
                tree(value, &place)
            }
        })
        .collect();
    symbols.sort_by_key(|s| s.start);
    if flat { nest(symbols) } else { symbols }
}

/// Flat symbols (sorted by start) nested: each inside the last one that
/// contains it.
fn nest(flat: Vec<Symbol>) -> Vec<Symbol> {
    fn insert(into: &mut Vec<Symbol>, symbol: Symbol) {
        match into.last_mut() {
            Some(last) if last.contains(symbol.start) && last.end >= symbol.end => {
                insert(&mut last.children, symbol)
            }
            _ => into.push(symbol),
        }
    }
    let mut tree = Vec::new();
    for symbol in flat {
        insert(&mut tree, symbol);
    }
    tree
}

/// The symbols containing `at`, outermost first.
pub fn path_at(symbols: &[Symbol], at: (usize, usize)) -> Vec<&Symbol> {
    let mut path = Vec::new();
    let mut level = symbols;
    while let Some(symbol) = level.iter().rev().find(|s| s.contains(at)) {
        path.push(symbol);
        level = &symbol.children;
    }
    path
}

/// Every symbol, depth first, with its depth.
pub fn flatten(symbols: &[Symbol]) -> Vec<(usize, &Symbol)> {
    fn walk<'a>(symbols: &'a [Symbol], depth: usize, out: &mut Vec<(usize, &'a Symbol)>) {
        for symbol in symbols {
            out.push((depth, symbol));
            walk(&symbol.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(symbols, 0, &mut out);
    out
}

/// The same, each level in the order `compare` gives.
pub fn flatten_sorted(
    symbols: &[Symbol],
    compare: impl Fn(&Symbol, &Symbol) -> std::cmp::Ordering + Copy,
) -> Vec<(usize, &Symbol)> {
    fn walk<'a>(
        symbols: &'a [Symbol],
        depth: usize,
        compare: impl Fn(&Symbol, &Symbol) -> std::cmp::Ordering + Copy,
        out: &mut Vec<(usize, &'a Symbol)>,
    ) {
        let mut level: Vec<&Symbol> = symbols.iter().collect();
        level.sort_by(|a, b| compare(a, b));
        for symbol in level {
            out.push((depth, symbol));
            walk(&symbol.children, depth + 1, compare, out);
        }
    }
    let mut out = Vec::new();
    walk(symbols, 0, compare, &mut out);
    out
}

/// A `SymbolKind`'s name, as VS Code's Go to Symbol groups them.
pub fn kind_name(kind: u64) -> &'static str {
    match kind {
        1 => "file",
        2 => "module",
        3 => "namespace",
        4 => "package",
        5 => "class",
        6 => "method",
        7 => "property",
        8 => "field",
        9 => "constructor",
        10 => "enum",
        11 => "interface",
        12 => "function",
        13 => "variable",
        14 => "constant",
        15 => "string",
        16 => "number",
        17 => "boolean",
        18 => "array",
        19 => "object",
        20 => "key",
        21 => "null",
        22 => "enum member",
        23 => "struct",
        24 => "event",
        25 => "operator",
        26 => "type parameter",
        _ => "symbol",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::buffer::Buffer;

    fn range(sl: usize, sc: usize, el: usize, ec: usize) -> Value {
        json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}})
    }

    fn editor(text: &str) -> Editor {
        Editor::new(Buffer::from_str(text))
    }

    #[test]
    fn trees_and_flat_lists_nest_alike() {
        let ed = editor("struct A {\n    x: i32,\n}\nfn f() {}\n");
        let tree = json!([
            {"name": "A", "kind": 23, "range": range(0, 0, 2, 1), "selectionRange": range(0, 7, 0, 8),
             "children": [{"name": "x", "kind": 8, "detail": "i32", "range": range(1, 4, 1, 10), "selectionRange": range(1, 4, 1, 5)}]},
            {"name": "f", "kind": 12, "range": range(3, 0, 3, 9), "selectionRange": range(3, 3, 3, 4)},
        ]);
        let symbols = parse(&tree, &ed, PosEncoding::Utf16);
        let names: Vec<(usize, &str)> = flatten(&symbols)
            .iter()
            .map(|(d, s)| (*d, s.name.as_str()))
            .collect();
        assert_eq!(names, [(0, "A"), (1, "x"), (0, "f")]);
        assert_eq!(symbols[0].at, (0, 7));
        let chain: Vec<&str> = path_at(&symbols, (1, 6))
            .iter()
            .map(|s| s.name.as_str())
            .collect();
        assert_eq!(chain, ["A", "x"]);
        assert!(path_at(&symbols, (2, 5)).is_empty());

        let uri = "file:///a.rs";
        let flat = json!([
            {"name": "f", "kind": 12, "location": {"uri": uri, "range": range(3, 0, 3, 9)}},
            {"name": "A", "kind": 23, "location": {"uri": uri, "range": range(0, 0, 2, 1)}},
            {"name": "x", "kind": 8, "location": {"uri": uri, "range": range(1, 4, 1, 10)}, "containerName": "A"},
        ]);
        let symbols = parse(&flat, &ed, PosEncoding::Utf16);
        let names: Vec<(usize, &str)> = flatten(&symbols)
            .iter()
            .map(|(d, s)| (*d, s.name.as_str()))
            .collect();
        assert_eq!(names, [(0, "A"), (1, "x"), (0, "f")]);
    }
}
