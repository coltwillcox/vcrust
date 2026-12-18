//! Parsers and text helpers on random and mutated input: no panics, and
//! search, diffs, encodings, LSP columns and URIs as plain versions have
//! them. Ignored, as it takes a while: `VCRUST_FUZZ_SEED` and
//! `VCRUST_FUZZ_STEPS` choose.

use std::panic::{AssertUnwindSafe, catch_unwind};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

const ATOMS: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    "(",
    ")",
    "\"",
    "'",
    ":",
    ",",
    "/",
    "*",
    "//",
    "/*",
    "*/",
    "\\",
    "\n",
    "\r\n",
    "\r",
    "\t",
    " ",
    "  ",
    "$",
    "${",
    "$1",
    "${1:",
    "${1|a,b|}",
    "${TM_FILENAME}",
    "#",
    "##",
    "- ",
    "* ",
    "1. ",
    "> ",
    "```",
    "`",
    "**",
    "_",
    "~~",
    "|",
    "---",
    "[x]",
    "<",
    ">",
    "&",
    "a",
    "b",
    "é",
    "漢",
    "😀",
    "\u{301}",
    "\u{200b}",
    "\u{feff}",
    "0",
    "9",
    "-1",
    "1e9",
    "true",
    "null",
    "#fff",
    "#12345678",
    "rgb(1,2,3)",
    "hsl(",
    "https://x.y/z",
    "http://",
    "(",
    "ctrl+",
    "shift+",
    "+",
    "++",
    "\x1b",
    "\x1b[",
    "6n",
    "?",
    "%",
    "\u{0}",
    "\u{7f}",
    "\u{ffff}",
    "\u{10ffff}",
    "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
];

const SEEDS: &[&str] = &[
    "{\n  // c\n  \"editor.tabSize\": 4,\n  \"[rust]\": {\"editor.tabSize\": 2},\n  \"a\": [1, {\"b\": null}],\n}\n",
    "# Title\n\nSome *em* **strong** `code` [link](http://x) ~~s~~\n\n- a\n  - b\n1. c\n\n> q\n\n```rust\nfn x() {}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n",
    "for ${1:i} in ${2|a,b,c|} {\n\t$0 ${TM_FILENAME/(.*)\\..*/$1/} \\$ ${3:${4:nested}}\n}",
    "[{\"key\": \"ctrl+shift+d\", \"command\": \"editor.action.x\", \"when\": \"editorFocus\"}, {\"key\": \"ctrl+k ctrl+c\", \"command\": \"-x\"}]",
    "{\"configurations\": [{\"name\": \"a\", \"type\": \"lldb\", \"request\": \"launch\", \"program\": \"${workspaceFolder}/${fileBasenameNoExtension}\", \"args\": [\"${file}\", \"${lineNumber}\", \"${env:HOME}\"], \"cargo\": {\"args\": [\"build\"]}}]}",
    "color: #ff0000; background: rgba(1, 2, 3, 0.5); hsl(120, 50%, 50%) #abc",
    "see https://example.com/a_(b)?q=1#f. and <http://x.y> or (https://z.w)",
];

fn random_text(rng: &mut Rng) -> String {
    let mut text = String::new();
    if rng.below(2) == 0 {
        // A seed, mutated.
        text = SEEDS[rng.below(SEEDS.len())].to_string();
        for _ in 0..rng.below(6) {
            let chars: Vec<char> = text.chars().collect();
            let at = rng.below(chars.len() + 1);
            let mut out: String = chars[..at].iter().collect();
            match rng.below(3) {
                0 => out.push_str(ATOMS[rng.below(ATOMS.len())]),
                1 => {}
                _ => out.push_str(
                    &chars[at..(at + rng.below(8)).min(chars.len())]
                        .iter()
                        .collect::<String>(),
                ),
            }
            let skip = if rng.below(2) == 0 { rng.below(4) } else { 0 };
            out.extend(chars[(at + skip).min(chars.len())..].iter());
            text = out;
        }
    } else {
        for _ in 0..rng.below(60) {
            text.push_str(ATOMS[rng.below(ATOMS.len())]);
        }
    }
    text
}

fn check(name: &str, input: &str, f: impl FnOnce()) -> bool {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(()) => true,
        Err(payload) => {
            let why = payload
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            eprintln!("PANIC {name}: {input:?}\n  WHY {why}");
            false
        }
    }
}

#[test]
#[ignore]
fn pure_functions_on_random_input() {
    let iterations: usize = std::env::var("VCRUST_FUZZ_STEPS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20000);
    std::panic::set_hook(Box::new(|_| {}));
    let seed: u64 = std::env::var("VCRUST_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut failures = 0;
    let root = std::path::Path::new("/r");
    let file = std::path::Path::new("/r/src/main.rs");
    for _ in 0..iterations {
        let text = random_text(&mut rng);
        let width = rng.below(90);
        let t = text.as_str();
        let mut ok = true;
        ok &= check("markdown::render", t, || {
            crate::markdown::render(t, width);
        });
        ok &= check("markdown::render_linked", t, || {
            crate::markdown::render_linked(t, width);
        });
        ok &= check("settings::parse", t, || {
            let _ = crate::settings::parse(t);
        });
        ok &= check("settings::strip_jsonc", t, || {
            crate::settings::strip_jsonc(t);
        });
        ok &= check("settings::language_block", t, || {
            crate::settings::language_block(t, "rust", "editor.tabSize");
        });
        ok &= check("settings::line_of", t, || {
            crate::settings::line_of(t, "editor.tabSize");
        });
        ok &= check("jsonc::set_member", t, || {
            let _ = crate::settings::jsonc::set_member(t, "editor.tabSize", Some("8"));
            let _ = crate::settings::jsonc::set_member(t, "a", None);
        });
        ok &= check("jsonc::set_nested", t, || {
            let _ = crate::settings::jsonc::set_nested(t, "[rust]", "editor.tabSize", Some("3"));
        });
        ok &= check("jsonc::member_start", t, || {
            crate::settings::jsonc::member_start(t, "a");
        });
        ok &= check("snippet::parse", t, || {
            crate::snippet::parse(t);
        });
        ok &= check("snippet::parse_file", t, || {
            crate::snippet::parse_file(t, Some("rust"));
        });
        ok &= check("keybindings::parse", t, || {
            let _ = crate::keybindings::Keybindings::parse(t);
        });
        ok &= check("Stroke::parse", t, || {
            crate::keybindings::Stroke::parse(t);
        });
        ok &= check("launch::parse_launch_json", t, || {
            let context = crate::dap::launch::Context {
                root,
                file: Some(file),
                line: Some(3),
            };
            let _ = crate::dap::launch::parse_launch_json(t, &context);
            let _ = crate::dap::launch::substitute_text(t, &context);
        });
        ok &= check("launch::parse_cargo_messages", t, || {
            crate::dap::launch::parse_cargo_messages(t);
        });
        ok &= check("colors::line_colors", t, || {
            crate::colors::line_colors(t, true);
        });
        ok &= check("text::urls", t, || {
            let n = t.chars().count();
            for r in crate::text::urls(t) {
                assert!(r.start < r.end && r.end <= n, "{r:?} of {n}");
            }
        });
        ok &= check("todos", t, || {
            crate::todos::words(t);
            crate::todos::scan(t, &["//", "#", "*"]);
            for line in t.lines() {
                crate::todos::find(line, &["//", "#"]);
            }
        });
        ok &= check("text::visible_text", t, || {
            crate::text::visible_text(t.chars(), width / 3, width);
            let v = crate::text::vcol_of(t.chars(), width);
            crate::text::col_at_vcol(t.chars(), v);
        });
        // A diff applied gives the new text.
        let other = random_text(&mut rng);
        ok &= check("diff::hunks", &format!("{t:?} -> {other:?}"), || {
            let hunks = crate::diff::hunks(t, &other);
            let old: Vec<&str> = t.split_inclusive('\n').collect();
            let new: Vec<&str> = other.split_inclusive('\n').collect();
            let mut out: Vec<&str> = Vec::new();
            let mut at = 0;
            for h in &hunks {
                out.extend(&old[at..h.old.start]);
                out.extend(&new[h.new.clone()]);
                at = h.old.end;
            }
            out.extend(&old[at.min(old.len())..]);
            assert_eq!(out, new);
            crate::diff::rows(&hunks, old.len(), new.len(), true);
            crate::diff::rows(&hunks, old.len(), new.len(), false);
        });
        // Encodings round trip what they can hold.
        ok &= check("encoding", t, || {
            use crate::buffer::Encoding;
            let t = t.trim_start_matches('\u{feff}');
            for encoding in Encoding::ALL {
                if let Ok(bytes) = encoding.encode(t) {
                    assert_eq!(encoding.decode(&bytes), t, "{encoding:?}");
                }
            }
            let bytes = t.as_bytes();
            Encoding::detect(bytes).decode(bytes);
        });
        // Search agrees with a plain scan.
        ok &= check("buffer search", t, || {
            // A buffer drops a leading BOM, the encoding's.
            let t = t.trim_start_matches('\u{feff}');
            let buffer = crate::buffer::Buffer::from_str(t);
            for needle in ["a", "\n", "漢😀", "{\"", "ab"] {
                assert_eq!(
                    buffer.contains(needle),
                    t.contains(needle),
                    "contains {needle:?}"
                );
                let naive: Vec<usize> = t
                    .match_indices(needle)
                    .map(|(b, _)| t[..b].chars().count())
                    .collect();
                let found: Vec<usize> = buffer
                    .find_all(needle, usize::MAX)
                    .iter()
                    .map(|r| r.start)
                    .collect();
                assert_eq!(found, naive, "find_all {needle:?}");
            }
            for line in 0..buffer.len_lines() {
                let len = buffer.line_len(line);
                assert_eq!(buffer.line_chars(line).count(), len);
            }
        });
        // LSP columns round trip.
        ok &= check("lsp columns", t, || {
            use crate::lsp::PosEncoding;
            for line in t.split('\n') {
                let n = line.chars().count();
                for encoding in [PosEncoding::Utf8, PosEncoding::Utf16, PosEncoding::Utf32] {
                    for col in 0..=n {
                        let units = crate::lsp::to_lsp_col(line.chars(), col, encoding);
                        assert_eq!(crate::lsp::from_lsp_col(line.chars(), units, encoding), col);
                    }
                }
            }
        });
        ok &= check("uri round trip", t, || {
            let name: String = t
                .chars()
                .filter(|c| *c != '/' && *c != '\0' && *c != '\\')
                .take(20)
                .collect();
            if name.is_empty() || name == "." || name == ".." {
                return;
            }
            let path = std::path::PathBuf::from(format!("/nonexistent-vcrust/{name}"));
            let uri = crate::lsp::path_to_uri(&path);
            assert_eq!(crate::lsp::uri_to_path(&uri), Some(path), "{uri}");
        });
        if !ok {
            failures += 1;
        }
    }
    let _ = std::panic::take_hook();
    assert_eq!(failures, 0);
}
