use std::time::Duration;

use super::*;

fn highlight(name: &str, text: &str) -> (Highlighter, Buffer) {
    let buffer = Buffer::from_str(text);
    let mut hl = Highlighter::new(Some(Path::new(name)), "");
    let deadline = Instant::now() + Duration::from_secs(10);
    assert!(hl.highlight_until(&buffer, usize::MAX, deadline));
    (hl, buffer)
}

/// Highlights to `end` as frames would, a worker taking the long way.
fn highlight_in_frames(hl: &mut Highlighter, buffer: &Buffer, end: usize) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let frame = Instant::now() + Duration::from_millis(15);
        let done = hl.highlight_until(buffer, end, frame);
        if done && hl.job.is_none() && hl.lines.len() >= end.min(buffer.len_lines()) {
            return;
        }
        assert!(Instant::now() < deadline, "highlighting never finished");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Rust of `lines` lines, a block comment and a raw string crossing many.
fn long_rust(lines: usize) -> String {
    let mut text = String::new();
    for i in 0..lines / 4 {
        match i % 50 {
            10 => text.push_str("/* a comment\n   across\n   lines */\nfn f() {}\n"),
            20 => text.push_str("let s = r#\"raw\n{ not code }\n\"#;\nlet t = (1, [2]);\n"),
            _ => text.push_str(&format!(
                "fn f{i}(x: u32) -> u32 {{\n    // {i}\n    x + \"{i}\".len() as u32\n}}\n"
            )),
        }
    }
    text
}

/// Fresh highlighting of `buffer`, all of it.
fn fresh(buffer: &Buffer) -> Highlighter {
    let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
    let deadline = Instant::now() + Duration::from_secs(20);
    assert!(hl.highlight_here(buffer.rope(), buffer.len_lines(), deadline));
    hl
}

/// Takes `buffer`'s edits as the editor does, and highlights it all.
fn catch_up(hl: &mut Highlighter, buffer: &mut Buffer) {
    if let Some((from, tail)) = buffer.take_changed() {
        hl.edited(from, tail, buffer.len_lines());
    }
    let end = buffer.len_lines();
    let deadline = Instant::now() + Duration::from_secs(20);
    while !hl.highlight_until(buffer, end, deadline) || hl.lines.len() < end {
        assert!(Instant::now() < deadline, "highlighting never finished");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Same runs, code brackets and checkpoint states as fresh highlighting.
fn assert_as_fresh(hl: &Highlighter, buffer: &Buffer, what: &str) {
    let fresh = fresh(buffer);
    assert_eq!(hl.lines.len(), fresh.lines.len(), "{what}");
    for line in 0..fresh.lines.len() {
        assert_eq!(hl.line(line), fresh.line(line), "{what}: line {line}");
        assert_eq!(
            hl.code_brackets(line),
            fresh.code_brackets(line),
            "{what}: line {line}"
        );
    }
    // One pass, stopping at each checkpoint to compare.
    let mut probe = Highlighter::new(Some(Path::new("a.rs")), "");
    let far = Instant::now() + Duration::from_secs(20);
    for (at, state) in &hl.checkpoints {
        probe.highlight_here(buffer.rope(), *at, far);
        assert!(
            probe.next.as_ref() == Some(state),
            "{what}: checkpoint at {at}"
        );
    }
    assert!(hl.next == fresh.next, "{what}: next");
}

#[test]
fn typing_rehighlights_only_up_to_where_the_old_highlighting_resumes() {
    let mut buffer = Buffer::from_str(&long_rust(2000));
    let mut hl = fresh(&buffer);
    let before = hl.parsed;
    let at = buffer.char_idx(1000, 3);
    buffer.insert(at, "x");
    catch_up(&mut hl, &mut buffer);
    let parsed = hl.parsed - before;
    assert!(
        parsed <= 2 * CHECKPOINT_LINES,
        "{parsed} lines highlighted again"
    );
    assert_as_fresh(&hl, &buffer, "a char typed");

    // A new line moves the rest down a line, its highlighting with it.
    let before = hl.parsed;
    buffer.insert(at, "\n");
    catch_up(&mut hl, &mut buffer);
    assert!(hl.parsed - before <= 2 * CHECKPOINT_LINES);
    assert_as_fresh(&hl, &buffer, "a line added");
    let before = hl.parsed;
    buffer.remove(at..buffer.char_idx(1003, 0));
    catch_up(&mut hl, &mut buffer);
    assert!(hl.parsed - before <= 2 * CHECKPOINT_LINES);
    assert_as_fresh(&hl, &buffer, "lines removed");
}

#[test]
fn an_edit_that_changes_what_follows_rehighlights_it_all() {
    let mut buffer = Buffer::from_str(&long_rust(400));
    let mut hl = fresh(&buffer);
    let at = buffer.char_idx(100, 0);
    buffer.insert(at, "/*");
    catch_up(&mut hl, &mut buffer);
    assert_as_fresh(&hl, &buffer, "a comment opened");
    buffer.remove(at..at + 2);
    catch_up(&mut hl, &mut buffer);
    assert_as_fresh(&hl, &buffer, "and closed");
}

#[test]
fn random_edits_highlight_as_fresh() {
    // Edits that change the parser's state, between ones that don't.
    const PIECES: &[&str] = &[
        "x",
        "\n",
        "\n\n",
        "/*",
        "*/",
        "\"",
        "r#\"",
        "\"#",
        "{",
        "}",
        "// c",
        " ",
        "\r\n",
        "\r",
        "fn g() {\n}\n",
    ];
    let mut seed: u64 = 0x5eed;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut buffer = Buffer::from_str(&long_rust(200));
    let mut hl = fresh(&buffer);
    for round in 0..60 {
        // Sometimes several edits between frames, as multiple carets make.
        for _ in 0..1 + next(3) {
            let len = buffer.len_chars();
            let at = next(len + 1);
            if next(3) == 0 && at < len {
                buffer.remove(at..(at + 1 + next(40)).min(len));
            } else {
                buffer.insert(at, PIECES[next(PIECES.len())]);
            }
        }
        catch_up(&mut hl, &mut buffer);
        assert_as_fresh(&hl, &buffer, &format!("round {round}"));
    }
}

#[test]
fn a_worker_highlights_far_ahead_as_on_the_spot() {
    let text = long_rust(4000);
    let buffer = Buffer::from_str(&text);
    let end = buffer.len_lines();
    let mut here = Highlighter::new(Some(Path::new("a.rs")), "");
    assert!(here.highlight_here(buffer.rope(), end, Instant::now() + Duration::from_secs(20)));

    let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
    // Far ahead: left to a worker, no frame waits for it.
    assert!(hl.highlight_until(&buffer, end, Instant::now()));
    assert!(hl.job.is_some());
    highlight_in_frames(&mut hl, &buffer, end);
    assert_eq!(hl.lines.len(), here.lines.len());
    for line in 0..end {
        assert_eq!(hl.line(line), here.line(line), "line {line}");
        assert_eq!(
            hl.code_brackets(line),
            here.code_brackets(line),
            "line {line}"
        );
    }
    assert_eq!(hl.checkpoints.len(), here.checkpoints.len());
}

#[test]
fn an_edit_stops_the_worker_and_highlighting_starts_again_from_it() {
    let text = long_rust(4000);
    let mut buffer = Buffer::from_str(&text);
    let end = buffer.len_lines();
    let mut hl = Highlighter::new(Some(Path::new("a.rs")), "");
    assert!(hl.highlight_until(&buffer, end, Instant::now()));
    // An edit early on opens a block comment over the rest.
    buffer.insert(buffer.char_idx(5, 0), "/*");
    hl.invalidate_from(5);
    assert!(hl.job.is_none(), "stopped");
    highlight_in_frames(&mut hl, &buffer, end + 1);

    let mut here = Highlighter::new(Some(Path::new("a.rs")), "");
    let lines = buffer.len_lines();
    assert!(here.highlight_here(
        buffer.rope(),
        lines,
        Instant::now() + Duration::from_secs(20)
    ));
    for line in 0..lines {
        assert_eq!(hl.line(line), here.line(line), "line {line}");
    }
}

/// Style per char of a line.
fn styles(hl: &Highlighter, line: usize) -> Vec<Style> {
    hl.line(line)
        .unwrap()
        .iter()
        .flat_map(|run| std::iter::repeat_n(run.style, run.len))
        .collect()
}

#[test]
fn token_colors_are_the_palettes() {
    let mut palette = theme::SYNTHWAVE.clone();
    palette.comment = Color::Rgb(1, 2, 3);
    let styler_theme = token_theme(&palette);
    let styler = highlighting::Highlighter::new(&styler_theme);
    let scopes = ScopeStack::from_str("source.rust comment.line").unwrap();
    let style = to_style(styler.style_mod_for_stack(scopes.as_slice()));
    assert_eq!(style.fg, Some(Color::Rgb(1, 2, 3)));
}

#[test]
fn another_theme_styles_the_lines_again() {
    let (mut hl, buffer) = highlight("a.rs", "// one\nfn two() {}\n");
    assert_eq!(hl.lines.len(), 3);
    // Pretend another palette.
    hl.palette = usize::MAX;
    hl.lines[0].clear();
    let deadline = Instant::now() + Duration::from_secs(10);
    assert!(hl.highlight_until(&buffer, 1, deadline));
    assert_eq!(hl.palette, theme::index());
    assert!(
        styles(&hl, 0)
            .iter()
            .all(|s| s.fg == Some(theme::palette().comment))
    );
}

#[test]
fn picks_grammars_by_name_extension_and_first_line() {
    let name = |path: &str, first: &str| {
        Highlighter::new(Some(Path::new(path)), first)
            .syntax_name()
            .map(str::to_owned)
    };
    assert_eq!(name("main.rs", "").as_deref(), Some("Rust"));
    assert_eq!(name("Cargo.toml", "").as_deref(), Some("TOML"));
    assert_eq!(name("Makefile", "").as_deref(), Some("Makefile"));
    assert_eq!(
        name("run", "#!/bin/bash").as_deref(),
        Some("Bourne Again Shell (bash)")
    );
    assert_eq!(name("notes.txt", ""), None, "plain text is not highlighted");
}

#[test]
fn rust_tokens_get_theme_colors() {
    let (hl, buffer) = highlight("a.rs", "// hi\nfn main() { let s = \"x\"; }\n");
    let comment = styles(&hl, 0);
    assert_eq!(comment.len(), buffer.line_len(0));
    assert!(
        comment
            .iter()
            .all(|s| s.fg == Some(theme::palette().comment))
    );

    let code = styles(&hl, 1);
    assert_eq!(code.len(), buffer.line_len(1), "runs cover the line");
    assert_eq!(code[0].fg, Some(theme::palette().keyword), "fn");
    assert_eq!(code[3].fg, Some(theme::palette().function), "main");
    assert!(code[3].add_modifier.contains(Modifier::ITALIC));
    let quote = "fn main() { let s = ".len();
    assert_eq!(code[quote].fg, Some(theme::palette().border), "string");
}

#[test]
fn brackets_colored_by_depth_outside_strings() {
    let (hl, _) = highlight("a.rs", "f(a[0], \"(\");\n}\n");
    let s = styles(&hl, 0);
    assert_eq!(s[1].fg, Some(theme::palette().brackets[0]), "(");
    assert_eq!(s[3].fg, Some(theme::palette().brackets[1]), "[");
    assert_eq!(s[5].fg, Some(theme::palette().brackets[1]), "]");
    assert_eq!(s[9].fg, Some(theme::palette().border), "( inside a string");
    assert_eq!(s[11].fg, Some(theme::palette().brackets[0]), ")");
    assert_eq!(
        styles(&hl, 1)[0].fg,
        Some(theme::palette().bracket_unexpected)
    );
}

#[test]
fn edits_rehighlight_from_the_changed_line() {
    let (mut hl, mut buffer) = highlight("a.rs", "let a = 1;\nlet b = 2;\n");
    buffer.insert(0, "/* ");
    hl.invalidate_from(buffer.take_changed().unwrap().0);
    assert!(hl.line(0).is_none() && hl.line(1).is_none());
    assert!(hl.next.is_some(), "resumes from the first checkpoint");
    let deadline = Instant::now() + Duration::from_secs(10);
    hl.highlight_until(&buffer, 3, deadline);
    assert!(
        styles(&hl, 1)
            .iter()
            .all(|s| s.fg == Some(theme::palette().comment)),
        "the opened block comment runs on"
    );
}

#[test]
fn invalidation_resumes_from_the_checkpoint_before_the_edit() {
    let text = "let a = 1;\n".repeat(40);
    let (mut hl, mut buffer) = highlight("a.rs", &text);
    assert_eq!(hl.checkpoints.len(), 3, "lines 0, 16 and 32");
    let at = buffer.char_idx(20, 0);
    buffer.insert(at, "/* ");
    hl.invalidate_from(buffer.take_changed().unwrap().0);
    assert_eq!(hl.lines.len(), 16);
    assert_eq!(hl.checkpoints.len(), 2);
    let deadline = Instant::now() + Duration::from_secs(10);
    assert!(hl.highlight_until(&buffer, 41, deadline));
    assert!(
        styles(&hl, 19)
            .iter()
            .any(|s| s.fg == Some(theme::palette().keyword))
    );
    assert!(
        styles(&hl, 21)
            .iter()
            .all(|s| s.fg == Some(theme::palette().comment))
    );
}

/// The style of the first `what` on `line` of Blood `text`.
fn blood_style(text: &str, line: usize, what: &str) -> Style {
    let (hl, buffer) = highlight("a.blood", text);
    let chars: String = buffer.line_chars(line).collect();
    let byte = chars
        .find(what)
        .unwrap_or_else(|| panic!("{what} in {chars}"));
    let col = chars[..byte].chars().count();
    let mut at = 0;
    for run in hl.line(line).unwrap() {
        at += run.len;
        if col < at {
            return run.style;
        }
    }
    panic!("no run at {col} of {chars}");
}

#[test]
fn blood_is_highlighted() {
    let p = PALETTES[theme::index()];
    let fg = |text: &str, what: &str| blood_style(text, 0, what).fg;
    assert_eq!(
        Highlighter::new(Some(Path::new("a.blood")), "").syntax_name(),
        Some("Blood")
    );
    assert_eq!(
        fg("pub fn Line.total(l: Line) -> u64 {", "fn"),
        Some(p.keyword)
    );
    assert_eq!(
        fg("pub fn Line.total(l: Line) -> u64 {", "pub"),
        Some(p.keyword)
    );
    assert_eq!(
        fg("pub fn Line.total(l: Line) -> u64 {", "total"),
        Some(p.function)
    );
    assert_eq!(
        fg("pub fn Line.total(l: Line) -> u64 {", "u64"),
        Some(p.constant)
    );
    assert_eq!(
        fg("fn f() needs { S } fails { E } {", "fails"),
        Some(p.keyword)
    );
    assert_eq!(fg("fn app.Line.total()", "Line"), Some(p.constant));
    assert_eq!(fg("fn app.Line.total()", "total"), Some(p.function));
    assert_eq!(fg("/// Doc `x`", "Doc"), Some(p.comment));
    assert_eq!(fg("#!/usr/bin/env blood", "env"), Some(p.comment));
    assert_eq!(fg("test \"adds\" {", "test"), Some(p.keyword));
    assert_eq!(fg("@derive(Copy)", "derive"), Some(p.function));
    for number in ["1_000u64", "0xFFu8", "0b101", "1.5e-3", "2f64"] {
        assert_eq!(fg(&format!("let x = {number}"), number), Some(p.constant));
    }
    for text in ["'\\''", "'('", "b\"$a\"", "r#\"a\"b\"#"] {
        assert_eq!(
            fg(&format!("let x = {text}"), text),
            Some(p.string),
            "{text}"
        );
    }
    // Names, though keywords elsewhere.
    for (text, what) in [
        ("let from = 1", "from"),
        ("f(x.type, y)", "type"),
        ("test.run()", "test"),
        ("let x = r#if", "r#if"),
        ("let iffy = 1", "iffy"),
    ] {
        assert_ne!(fg(text, what), Some(p.keyword), "{text}");
    }
    // In a range, still one.
    assert_eq!(fg("for i in 0..match x", "match"), Some(p.keyword));
}

#[test]
fn blood_strings_hold_code() {
    let p = PALETTES[theme::index()];
    let text = r#"let s = "a $name ${f({ 1 }, "in ${x}")} $$b (" + [2]"#;
    let fg = |what: &str| blood_style(text, 0, what).fg;
    assert_eq!(fg("a $"), Some(p.string));
    assert_eq!(fg("$name"), Some(p.constant));
    assert_eq!(fg("f("), Some(p.constant), "a call");
    assert_eq!(fg("1"), Some(p.constant));
    assert_eq!(fg("in $"), Some(p.string));
    assert_eq!(
        fg("b ("),
        Some(p.string),
        "after the braces, the string again"
    );
    // Code's brackets, not the string's own.
    let (hl, _) = highlight("a.blood", text);
    let cols: Vec<usize> = hl.code_brackets(0).unwrap().to_vec();
    let chars: Vec<char> = text.chars().collect();
    let found: String = cols.iter().map(|&col| chars[col]).collect();
    assert_eq!(found, "{({}{})}[]", "{cols:?}");

    // Raw: neither escapes nor `$`; blocks and plain strings cross lines.
    assert_eq!(blood_style("r\"a\\\" + 1", 0, "1").fg, Some(p.constant));
    let block = "let s = \"\"\"\n  a \"q\" $x\n  \"\"\"\nlet t = 1\n";
    assert_eq!(blood_style(block, 1, "q").fg, Some(p.string));
    assert_eq!(blood_style(block, 3, "let").fg, Some(p.keyword));
    let plain = "let s = \"a\nb\"\nlet t = 1\n";
    assert_eq!(blood_style(plain, 1, "b").fg, Some(p.string));
    assert_eq!(blood_style(plain, 2, "let").fg, Some(p.keyword));

    // An edit closing a block string sooner: all below follows.
    let mut buffer = Buffer::from_str(block);
    let mut hl = Highlighter::new(Some(Path::new("a.blood")), "");
    catch_up(&mut hl, &mut buffer);
    buffer.insert(buffer.char_idx(1, 0), "\"\"\" + ");
    catch_up(&mut hl, &mut buffer);
    let (anew, _) = highlight("a.blood", &buffer.contents());
    for line in 0..buffer.len_lines() {
        assert_eq!(hl.line(line), anew.line(line), "line {line}");
    }

    // In a Markdown fence too.
    assert!(Highlighter::code("blood", "let x = 1").is_some());
}
