//! Editing: typing, saving, the cursor and mouse in the text, and what the
//! editor draws around it.

use super::*;

#[test]
fn typing_edits_the_text_and_ctrl_z_takes_it_back() {
    let mut fx = Fixture::new("typing", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.type_text("// ");
    assert!(fx.text().starts_with("// fn main()"));
    assert_eq!(fx.cursor(), (0, 3));
    assert!(
        fx.screen().contains("● REC"),
        "the badge shows unsaved changes"
    );
    fx.ctrl('z');
    assert_eq!(fx.text(), RUST);
    assert!(fx.screen().contains("◀◀ REW"), "the badge rewinds");
    // The flash over.
    fx.app.tape_flash = None;
    assert!(
        fx.screen().contains("▶ PLAY"),
        "undone back to the saved text"
    );
}

#[test]
fn redo_and_the_ends_of_the_file_flash_the_badge() {
    let mut fx = Fixture::new("tape-flash", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.type_text("x");
    fx.ctrl('z');
    fx.ctrl('y');
    assert!(fx.screen().contains("▶▶ FF"), "redo fast-forwards");
    fx.key(KeyCode::Home, KeyModifiers::CONTROL);
    assert!(fx.screen().contains("◀◀ REW"));
    fx.key(KeyCode::End, KeyModifiers::CONTROL);
    assert!(fx.screen().contains("▶▶ FF"));
    // Nothing left to redo: no flash.
    fx.app.tape_flash = None;
    fx.ctrl('y');
    assert!(fx.screen().contains("● REC"));
    crate::settings::apply(crate::settings::Settings {
        tape_flash: false,
        ..Default::default()
    });
    fx.ctrl('z');
    assert!(fx.screen().contains("▶ PLAY"), "vcrust.tapeFlash off");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn ctrl_s_saves_and_ctrl_k_s_saves_all() {
    let mut fx = Fixture::new("save", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.type_text("1");
    fx.ctrl('s');
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "1a\n");
    assert!(!fx.app.workspace.any_dirty());

    fx.type_text("2");
    fx.open("b.txt");
    fx.type_text("3");
    fx.ctrl('k');
    fx.press(KeyCode::Char('s'));
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "12a\n");
    assert_eq!(fs::read_to_string(fx.path("b.txt")).unwrap(), "3b\n");
    assert!(!fx.app.workspace.any_dirty());
}

#[test]
fn unsaved_changes_ask_before_a_tab_closes_or_the_app_quits() {
    let mut fx = Fixture::new("unsaved", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.type_text("x");
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 1);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .contains("unsaved changes")
    );
    fx.ctrl('q');
    assert!(!fx.app.should_quit);
    assert!(fx.screen().contains("Save before quitting? a.txt"));
    fx.press(KeyCode::Esc);
    assert!(!fx.app.should_quit && fx.app.prompt.is_none());

    fx.ctrl('w');
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 0, "closed the second time");
    fx.ctrl('q');
    assert!(fx.app.should_quit, "nothing unsaved: quits at once");
}

#[test]
fn the_wheel_scrolls_sideways() {
    let long = format!("start{}finish", "-".repeat(150));
    let mut fx = Fixture::new("sideways", &[("a.txt", &format!("{long}\n"))]);
    fx.open("a.txt");
    assert!(fx.screen().contains("start"));
    let text = fx.app.view.groups[0].text;
    let at = Position::new(text.x + 5, text.y + 1);
    // Shift+wheel scrolls sideways.
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::ScrollDown,
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::SHIFT,
    }));
    let screen = fx.screen();
    assert!(!screen.contains("start"), "{screen}");
    assert_eq!(fx.cursor(), (0, 0), "the cursor stays");
    for _ in 0..40 {
        fx.mouse(MouseEventKind::ScrollRight, at);
    }
    let screen = fx.screen();
    assert!(screen.contains("finish"), "the end shows:\n{screen}");
    for _ in 0..40 {
        fx.mouse(MouseEventKind::ScrollLeft, at);
    }
    assert!(fx.screen().contains("start"));
}

#[test]
fn alt_z_wraps_long_lines() {
    let long = format!("    {}end", "word ".repeat(40));
    let mut fx = Fixture::new("wrap", &[("a.txt", &format!("{long}\nnext\n"))]);
    fx.open("a.txt");
    let screen = fx.screen();
    assert!(!screen.contains("end"), "cut at the edge:\n{screen}");

    fx.key(KeyCode::Char('z'), KeyModifiers::ALT);
    assert_eq!(crate::settings::current().word_wrap, "on");
    let file = fx.app.settings_path.clone().unwrap();
    assert!(
        fs::read_to_string(&file)
            .unwrap()
            .contains(r#""editor.wordWrap": "on""#)
    );
    let screen = fx.screen();
    assert!(screen.contains("end"), "all of it shows:\n{screen}");
    // One number per line; continuation rows indent.
    let text = fx.app.view.groups[0].text;
    let row = |screen: &str, y: u16| screen.lines().nth(y as usize).unwrap().to_string();
    let first = row(&screen, text.y);
    let second = row(&screen, text.y + 1);
    assert!(first.contains(" 1 "), "{first}");
    assert!(
        !second.contains(" 1 ") && !second.contains(" 2 "),
        "{second}"
    );
    let x = text.x as usize;
    assert_eq!(second.chars().skip(x).take(5).collect::<String>(), "    w");

    // Down moves a row, not a line.
    fx.press(KeyCode::Down);
    assert_eq!(fx.cursor().0, 0, "still the long line");
    fx.key(KeyCode::Char('z'), KeyModifiers::ALT);
    assert_eq!(crate::settings::current().word_wrap, "off");
    let screen = fx.screen();
    assert!(!screen.contains("end"), "cut again:\n{screen}");
}

#[test]
fn clicks_in_the_text_place_the_cursor_and_select() {
    let mut fx = Fixture::new("click", &[("main.rs", RUST)]);
    fx.open("main.rs");
    let screen = fx.screen();
    let at = find_on(&screen, "let b").unwrap();
    fx.click(at);
    assert_eq!(fx.cursor(), (2, 4));
    assert_eq!(fx.app.workspace.active().unwrap().selection(), None);

    // Second press on the same cell selects the word.
    fx.click(at);
    let selection = fx.app.workspace.active().unwrap().selection().unwrap();
    assert_eq!(
        (
            (selection.0.line, selection.0.col),
            (selection.1.line, selection.1.col)
        ),
        ((2, 4), (2, 7))
    );

    // Dragging selects.
    let end = find_on(&screen, "println").unwrap();
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(at.x + 1, at.y),
    );
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), end);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), end);
    let selection = fx.app.workspace.active().unwrap().selection().unwrap();
    assert_eq!((selection.0.line, selection.1.line), (2, 3));
    assert_eq!(fx.cursor(), (3, 4));
}

#[test]
fn multiple_cursors_from_keys_and_alt_click() {
    let mut fx = Fixture::new("carets", &[("a.txt", "let x = x + 1;\nfoo\nbar\n")]);
    fx.open("a.txt");

    // Ctrl+D: the word, then its next match; typing goes to both.
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.ctrl('d');
    fx.ctrl('d');
    fx.ctrl('d');
    let screen = fx.screen();
    assert!(screen.contains("2 selections (2 selected)"), "{screen}");
    fx.type_text("y");
    assert_eq!(fx.line(0), "let y = y + 1;");
    fx.ctrl('z');
    assert_eq!(fx.line(0), "let x = x + 1;");
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    assert!(fx.app.workspace.active().unwrap().carets().is_empty());

    // Ctrl+Alt+Down and Alt+click add carets, drawn as reversed cells.
    fx.key(KeyCode::Home, KeyModifiers::CONTROL);
    fx.press(KeyCode::Down);
    fx.key(KeyCode::Down, KeyModifiers::CONTROL | KeyModifiers::ALT);
    fx.draw();
    let text = fx.app.view.editor_text;
    let cell = fx.cell_at(Position::new(text.x, text.y + 1));
    assert!(
        cell.modifier.contains(ratatui::style::Modifier::REVERSED),
        "{cell:?}"
    );
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: text.x + 4,
        row: text.y,
        modifiers: KeyModifiers::ALT,
    }));
    fx.type_text("-");
    assert_eq!(fx.text(), "let -x = x + 1;\n-foo\n-bar\n");

    // Ctrl+X takes a line from each; Ctrl+V gives each its line back.
    fx.key(KeyCode::Left, KeyModifiers::SHIFT);
    fx.ctrl('x');
    assert_eq!(fx.text(), "let x = x + 1;\nfoo\nbar\n");
    fx.press(KeyCode::End);
    fx.ctrl('v');
    assert_eq!(fx.text(), "let x = x + 1;-\nfoo-\nbar-\n");
}

#[test]
fn the_minimap_marks_git_changes_and_rulers() {
    let mut fx = Fixture::new("minimap-marks", &[("a.txt", "a\nnew\nb\n")]);
    fx.open("a.txt");
    fx.set_git_base("a.txt", "a\nb\n");
    settings::apply(settings::Settings {
        rulers: vec![16],
        ..Default::default()
    });
    fx.draw();
    let map = fx.app.view.minimap;
    assert!(!map.is_empty());
    let palette = crate::theme::palette();
    // Line 2 (added) is the first row's lower half, in the first column.
    let first = fx.cell_at(Position::new(map.x, map.y));
    assert_eq!(first.bg, palette.gutter_added, "{first:?}");
    assert_ne!(first.fg, palette.gutter_added, "line 1 is unchanged");
    // Column 16 is the third cell: the ruler, the lines being short.
    let ruler = fx.cell_at(Position::new(map.x + 2, map.y + 1));
    let past = fx.cell_at(Position::new(map.x + 3, map.y + 1));
    let faint = crate::theme::lerp(past.fg, palette.ruler, 0.35);
    assert_eq!((ruler.fg, ruler.bg), (faint, faint), "{ruler:?}");
}

#[test]
fn the_minimap_can_be_drawn_in_dots() {
    // Line 1 fills a cell's left half, line 2 the next cell, line 3 is
    // added.
    let mut fx = Fixture::new("minimap-dots", &[("a.txt", "ab\n        cdefghij\nnew\n")]);
    fx.open("a.txt");
    fx.set_git_base("a.txt", "ab\n        cdefghij\n");
    settings::apply(settings::Settings {
        minimap_style: "dots".into(),
        ..Default::default()
    });
    // Off the words, whose occurrences would be marked.
    fx.app.workspace.active_mut().unwrap().go_to(3, 0);
    fx.draw();
    let map = fx.app.view.minimap;
    let symbol = |x, y| {
        fx.cell_at(Position::new(map.x + x, map.y + y))
            .symbol()
            .to_string()
    };
    // A line on the top row of dots, the next on the third.
    assert_eq!(symbol(0, 0), "⠁");
    assert_eq!(symbol(1, 0), "⠤");
    // A mark fills its cells, in its color.
    let added = fx.cell_at(Position::new(map.x, map.y + 1));
    assert_eq!(added.symbol(), "⠉");
    assert_eq!(added.fg, crate::theme::palette().gutter_added);
    assert_eq!(symbol(5, 0), "⠀", "blank past the text");
    settings::apply(settings::Settings::default());
}

/// The focused group's vertical scrollbar.
fn scrollbar(fx: &Fixture) -> crate::app::ScrollbarHit {
    scrollbar_along(fx, crate::scrollbar::Axis::Vertical).unwrap()
}

/// The focused group's scrollbar along `axis`, if drawn.
fn scrollbar_along(fx: &Fixture, axis: crate::scrollbar::Axis) -> Option<crate::app::ScrollbarHit> {
    let group = fx.app.workspace.focused_group();
    fx.app
        .view
        .scrollbars
        .iter()
        .find(|hit| hit.group == group && hit.axis == axis && !hit.area.is_empty())
        .copied()
}

#[test]
fn the_horizontal_scrollbar_scrolls_sideways() {
    use crate::scrollbar::Axis;
    let long = format!("{}end\nshort\n", "x".repeat(300));
    let mut fx = Fixture::new("hscrollbar", &[("a.txt", &long)]);
    fx.open("a.txt");
    fx.draw();
    let hit = scrollbar_along(&fx, Axis::Horizontal).expect("a row under the text");
    let text = fx.app.view.editor_text;
    assert_eq!((hit.area.x, hit.area.width), (text.x, text.width));
    assert_eq!(hit.area.y, text.bottom(), "right under the text");
    assert_eq!(
        fx.cell_at(Position::new(hit.area.x, hit.area.y)).symbol(),
        "━"
    );

    // Dragged to the right end: the end of the long line shows.
    let ends = (
        Position::new(hit.area.x, hit.area.y),
        Position::new(hit.area.right() + 3, hit.area.y),
    );
    fx.mouse(MouseEventKind::Down(MouseButton::Left), ends.0);
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), ends.1);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), ends.1);
    let vcol = fx.app.workspace.active().unwrap().scroll_vcol();
    assert_eq!(vcol, hit.bar.max_position());
    assert!(fx.screen().contains("xxend"));
    assert_eq!(fx.cursor(), (0, 0), "the cursor stays");

    // Wrapped text doesn't scroll sideways: no bar.
    crate::settings::apply(crate::settings::Settings {
        word_wrap: "on".into(),
        ..Default::default()
    });
    fx.draw();
    assert!(scrollbar_along(&fx, Axis::Horizontal).is_none());
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn scrollbars_can_be_hidden_always_shown_and_restyled() {
    use crate::scrollbar::Axis;
    let long: String = (0..200).map(|i| format!("{i}\n")).collect();
    let mut fx = Fixture::new(
        "scrollbar-options",
        &[("a.txt", "short\n"), ("b.txt", &long)],
    );
    fx.open("a.txt");
    fx.draw();
    let text = fx.app.view.editor_text;
    // Auto: room kept, nothing to scroll, so no thumb.
    let auto = scrollbar_along(&fx, Axis::Vertical).unwrap();
    assert_eq!(
        fx.cell_at(Position::new(auto.area.x, auto.area.y)).symbol(),
        " "
    );

    // Hidden: the text takes the column and the row.
    crate::settings::apply(crate::settings::Settings {
        scrollbar_vertical: "hidden".into(),
        scrollbar_horizontal: "hidden".into(),
        ..Default::default()
    });
    fx.draw();
    assert!(scrollbar_along(&fx, Axis::Vertical).is_none());
    assert!(scrollbar_along(&fx, Axis::Horizontal).is_none());
    let wider = fx.app.view.editor_text;
    assert_eq!(
        (wider.width, wider.height),
        (text.width + 1, text.height + 1)
    );

    // Visible, in the block style: the track, the thumb over all of it.
    crate::settings::apply(crate::settings::Settings {
        scrollbar_vertical: "visible".into(),
        scrollbar_horizontal: "visible".into(),
        scrollbar_style: "block".into(),
        ..Default::default()
    });
    fx.draw();
    let vertical = scrollbar_along(&fx, Axis::Vertical).unwrap();
    let horizontal = scrollbar_along(&fx, Axis::Horizontal).unwrap();
    for y in vertical.area.top()..vertical.area.bottom() {
        assert_eq!(fx.cell_at(Position::new(vertical.area.x, y)).symbol(), "▐");
    }
    let row = horizontal.area.y;
    assert_eq!(
        fx.cell_at(Position::new(horizontal.area.x, row)).symbol(),
        "▄"
    );
    assert_eq!(
        fx.cell_at(Position::new(horizontal.area.right() - 1, row))
            .symbol(),
        "▄"
    );

    // Own characters: the track shows past a thumb that doesn't fill it.
    fx.open("b.txt");
    crate::settings::apply(crate::settings::Settings {
        scrollbar_vertical: "visible".into(),
        scrollbar_characters: "#.".into(),
        ..Default::default()
    });
    fx.draw();
    let vertical = scrollbar_along(&fx, Axis::Vertical).unwrap();
    let column: String = (vertical.area.top()..vertical.area.bottom())
        .map(|y| {
            fx.cell_at(Position::new(vertical.area.x, y))
                .symbol()
                .to_string()
        })
        .collect();
    assert!(column.starts_with('#') && column.ends_with('.'), "{column}");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn dragging_the_scrollbar_thumb_scrolls_the_editor() {
    let text: String = (0..500).map(|i| format!("line {i}\n")).collect();
    let mut fx = Fixture::new("scrollbar-drag", &[("a.txt", &text)]);
    fx.open("a.txt");
    fx.draw();
    let hit = scrollbar(&fx);
    let scroll = |fx: &Fixture| fx.app.workspace.active().unwrap().scroll_line();
    let thumb = hit.bar.thumb(hit.area.height as usize);
    assert_eq!(thumb.start, 0);
    let cell = fx.cell_at(Position::new(hit.area.x, hit.area.y));
    assert_eq!(cell.symbol(), "┃");

    // Grabbed at its top and dragged to the bottom: the last line shows.
    let x = hit.area.x;
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(x, hit.area.y),
    );
    assert_eq!(scroll(&fx), 0, "grabbing doesn't move it");
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(x, hit.area.bottom() - 1),
    );
    fx.mouse(
        MouseEventKind::Up(MouseButton::Left),
        Position::new(x, hit.area.bottom() - 1),
    );
    assert_eq!(scroll(&fx), hit.bar.max_position());
    assert_eq!(fx.cursor(), (0, 0), "the cursor stays");
    fx.draw();
    let thumb = scrollbar(&fx).bar.thumb(hit.area.height as usize);
    assert_eq!(
        thumb.end, hit.area.height as usize,
        "the thumb at the bottom"
    );

    // A press on the track jumps the thumb's middle there.
    let middle = hit.area.y + hit.area.height / 2;
    fx.click(Position::new(x, middle));
    fx.draw();
    let hit = scrollbar(&fx);
    let thumb = hit.bar.thumb(hit.area.height as usize);
    assert!(
        thumb.contains(&((middle - hit.area.y) as usize)),
        "{thumb:?}"
    );
    let max = hit.bar.max_position();
    assert!(
        (max / 3..2 * max / 3).contains(&scroll(&fx)),
        "{}",
        scroll(&fx)
    );
}

#[test]
fn dragging_a_previews_scrollbar_scrolls_it() {
    let text: String = (0..300).map(|i| format!("Paragraph {i}.\n\n")).collect();
    let mut fx = Fixture::new("scrollbar-preview", &[("a.md", &text)]);
    fx.open("a.md");
    fx.app
        .run_command(crate::commands::Command::MarkdownPreview);
    fx.draw();
    let hit = scrollbar(&fx);
    assert!(hit.bar.overflows());
    let group = fx.app.workspace.focused_group();
    let (top, bottom) = (
        Position::new(hit.area.x, hit.area.y),
        Position::new(hit.area.x, hit.area.bottom() + 5),
    );
    fx.mouse(MouseEventKind::Down(MouseButton::Left), top);
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), bottom);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), bottom);
    let scroll = fx.app.workspace.group_markdown(group).unwrap().1;
    assert_eq!(scroll, hit.bar.max_position());
}

/// An `impl` with a `fn` of `body` lines, then closers.
fn nested_rust(body: usize) -> String {
    let mut text = String::from("impl A {\n    fn b() {\n");
    for i in 0..body {
        text.push_str(&format!("        let x{i} = {i};\n"));
    }
    text.push_str("    }\n}\n");
    text
}

#[test]
fn the_blocks_scrolled_past_stick_at_the_top() {
    let mut fx = Fixture::new("sticky", &[("a.rs", &nested_rust(60))]);
    fx.open("a.rs");
    // Shown once at the cursor, then scrolled.
    fx.draw();
    fx.app.workspace.active_mut().unwrap().scroll_to(20);
    let screen = fx.screen();
    let text = fx.app.view.editor_text;
    let row = |y: u16| screen.lines().nth(y as usize).unwrap().to_string();
    assert!(
        row(text.y).contains("1 ") && row(text.y).contains("impl A {"),
        "{screen}"
    );
    assert!(row(text.y + 1).contains("fn b() {"), "{screen}");
    assert!(
        row(text.y + 2).contains("let x20 = 20;"),
        "under them, the view goes on\n{screen}"
    );
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0, 1]);

    // Clicking one goes there, line at top.
    fx.click(Position::new(text.x + 6, text.y + 1));
    assert_eq!(fx.cursor(), (1, 4));
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 1);

    // A block's closing line scrolling up removes it.
    fx.draw();
    fx.app.workspace.active_mut().unwrap().scroll_to(61);
    fx.draw();
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0], "the fn's `}}` is on the second row");

    // Off.
    fx.app
        .set_setting("editor.stickyScroll.enabled", Some(false.into()));
    fx.app.workspace.active_mut().unwrap().scroll_to(20);
    let screen = fx.screen();
    assert!(fx.app.view.sticky.is_empty());
    assert!(!screen.contains("impl A {"), "{screen}");
}

#[test]
fn the_cursor_is_never_under_a_sticky_line() {
    let mut fx = Fixture::new("sticky-cursor", &[("a.rs", &nested_rust(60))]);
    fx.open("a.rs");
    fx.draw();
    let ed = fx.app.workspace.active_mut().unwrap();
    ed.go_to(30, 0);
    ed.scroll_to(30);
    fx.draw();
    assert!(fx.app.view.sticky.is_empty(), "the cursor on the top row");
    fx.app.workspace.active_mut().unwrap().go_to(31, 0);
    fx.draw();
    let rows: Vec<usize> = fx
        .app
        .view
        .sticky
        .iter()
        .map(|&(_, _, line)| line)
        .collect();
    assert_eq!(rows, [0], "only the row above the cursor's");
}

#[test]
fn line_numbers_can_be_relative_or_off() {
    let mut fx = Fixture::new("line-numbers", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    let screen = fx.screen();
    assert!(find_on(&screen, "4   │   println!").is_some(), "{screen}");

    fx.app
        .set_setting("editor.lineNumbers", Some("relative".into()));
    let screen = fx.screen();
    // Relative numbers; the cursor line keeps its own.
    assert!(find_on(&screen, "2 ▾ fn main() {").is_some(), "{screen}");
    assert!(find_on(&screen, "3   │   let b = 2;").is_some(), "{screen}");
    assert!(find_on(&screen, "1   │   println!").is_some(), "{screen}");

    fx.app.set_setting("editor.lineNumbers", Some("off".into()));
    let screen = fx.screen();
    let row = find_on(&screen, "fn main() {").unwrap();
    let text = fx.app.view.editor_text;
    assert_eq!(row.x, text.x, "{screen}");
    assert_eq!(
        text.x - fx.app.view.editor_body.x,
        4,
        "no numbers, but the markers and chevrons"
    );
}

#[test]
fn whitespace_shows_as_set() {
    let mut fx = Fixture::new("whitespace", &[("a.txt", "a  b c \n\tx\n")]);
    fx.open("a.txt");
    let row = |fx: &mut Fixture, line: usize| {
        let screen = fx.screen();
        let text = fx.app.view.editor_text;
        let row: String = screen
            .lines()
            .nth(text.y as usize + line)
            .unwrap()
            .chars()
            .skip(text.x as usize)
            .take(8)
            .collect();
        row.trim_end().to_string()
    };
    // None by default, even selected.
    fx.ctrl('a');
    assert_eq!(row(&mut fx, 0), "a  b c");
    fx.app
        .set_setting("editor.renderWhitespace", Some("selection".into()));
    assert_eq!(row(&mut fx, 0), "a··b·c·");
    assert_eq!(row(&mut fx, 1), "→   x");
    fx.press(KeyCode::Right);
    assert_eq!(row(&mut fx, 0), "a  b c", "none without a selection");

    // Where no `→`, the indent guide shows.
    for (mode, first, second) in [
        ("all", "a··b·c·", "→   x"),
        ("boundary", "a··b c·", "→   x"),
        ("trailing", "a  b c·", "│   x"),
        ("none", "a  b c", "│   x"),
    ] {
        fx.app
            .set_setting("editor.renderWhitespace", Some(mode.into()));
        assert_eq!(row(&mut fx, 0), first, "{mode}");
        assert_eq!(row(&mut fx, 1), second, "{mode}");
    }
}

#[test]
fn a_right_click_in_the_text_opens_the_editors_menu() {
    let mut fx = Fixture::new("editor-menu", &[("a.txt", "one two\nthree\n")]);
    fx.open("a.txt");
    let screen = fx.screen();
    let three = find_on(&screen, "three").unwrap();

    // Cursor moves to the click; the menu opens there.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), three);
    assert_eq!(fx.cursor(), (1, 0));
    let menu = fx.app.menu.as_ref().expect("the editor's menu");
    assert_eq!(menu.anchor, Some((three.x, three.y + 1)));
    let screen = fx.screen();
    for item in [
        "Go to Definition",
        "Rename Symbol",
        "Cut",
        "Paste",
        "Command Palette...",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    // Items run commands: Copy, then Paste.
    fx.press(KeyCode::Esc);
    fx.key(KeyCode::Char('a'), KeyModifiers::CONTROL);
    let one = find_on(&fx.screen(), "one").unwrap();
    fx.mouse(MouseEventKind::Down(MouseButton::Right), one);
    assert_eq!(
        fx.app.workspace.active().unwrap().selected_chars(),
        14,
        "kept"
    );
    let screen = fx.screen();
    let copy = find_on(&screen, " Copy ").unwrap();
    fx.click(Position::new(copy.x + 1, copy.y));
    assert!(fx.app.menu.is_none());
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "one two\nthree\n");

    // Shift+F10: at the cursor.
    fx.press(KeyCode::Right);
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.as_ref().unwrap().anchor.is_some());
}

#[test]
fn the_new_chord_keys_run_their_commands() {
    let Some(mut fx) = Fixture::with_git("chord-keys", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let chord = |fx: &mut Fixture, code: KeyCode, modifiers: KeyModifiers| {
        fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
        fx.key(code, modifiers);
    };
    let ctrl = KeyModifiers::CONTROL;
    fx.open("a.txt");

    // Minimap and blame settings.
    let (minimap, blame) = (settings::current().minimap, settings::current().blame);
    chord(&mut fx, KeyCode::Char('m'), ctrl);
    chord(&mut fx, KeyCode::Char('b'), ctrl);
    assert_eq!(settings::current().minimap, !minimap);
    assert_eq!(settings::current().blame, !blame);

    // Ctrl+K Ctrl+D: changes.
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    fx.app.refresh_git();
    // settings.json is a change too: find a.txt's.
    let a_changed = |app: &App| {
        app.git
            .snapshot
            .unstaged
            .iter()
            .any(|c| c.path.ends_with("a.txt"))
    };
    fx.wait_until("the change", a_changed);
    fx.wait_until("the base", |app| {
        app.workspace
            .active()
            .is_some_and(|ed| ed.git_base().is_some())
    });
    chord(&mut fx, KeyCode::Char('d'), ctrl);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));

    // Ctrl+K Ctrl+Enter commits with the message.
    assert!(Fixture::git(&root, &["add", "a.txt"]));
    fx.app.refresh_git();
    fx.wait_until("staged", |app| app.git.snapshot.staged.len() == 1);
    fx.app.scm.message = crate::field::Field::new("Second");
    chord(&mut fx, KeyCode::Enter, ctrl);
    fx.wait_until("the commit", |app| app.git.snapshot.staged.is_empty());
    let out = Process::new("git")
        .args(["log", "-1", "--format=%s"])
        .current_dir(&root)
        .output();
    assert_eq!(
        String::from_utf8_lossy(&out.unwrap().stdout).trim(),
        "Second"
    );

    // Ctrl+K Ctrl+C compares conflict sides.
    fs::write(fx.path("c.txt"), "<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n").unwrap();
    fx.open("c.txt");
    chord(&mut fx, KeyCode::Char('c'), ctrl);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::Conflicts));

    // Ctrl+K Ctrl+Shift+Up pushes.
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(&root, &["init", "-q", "--bare", bare_path]));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "c\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Third"]));
    fx.app.refresh_git();
    fx.wait_until("ahead", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 1)
    });
    chord(&mut fx, KeyCode::Up, ctrl | KeyModifiers::SHIFT);
    fx.wait_until("the push", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 0)
    });
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn ctrl_alt_shift_selects_by_word_and_to_the_file_edges() {
    // kitty keeps Ctrl+Shift+arrows and Home / End for its tabs and scrolling.
    let mut fx = Fixture::new("kitty-select", &[("a.txt", "one two three\nfour\n")]);
    fx.open("a.txt");
    let mods = KeyModifiers::CONTROL | KeyModifiers::ALT | KeyModifiers::SHIFT;
    let selected = |fx: &Fixture| fx.app.workspace.active().unwrap().selected_text();

    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.key(KeyCode::Right, mods);
    assert_eq!(selected(&fx).as_deref(), Some("two"));
    fx.key(KeyCode::Right, mods);
    assert_eq!(selected(&fx).as_deref(), Some("two three"));
    fx.key(KeyCode::Left, mods);
    assert_eq!(selected(&fx).as_deref(), Some("two "));

    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.key(KeyCode::End, mods);
    assert_eq!(selected(&fx).as_deref(), Some("two three\nfour\n"));
    fx.app.workspace.active_mut().unwrap().go_to(1, 2);
    fx.key(KeyCode::Home, mods);
    assert_eq!(selected(&fx).as_deref(), Some("one two three\nfo"));
}

#[test]
fn match_brackets_never_leaves_the_pair_untinted() {
    let mut fx = Fixture::new("match-brackets", &[("a.txt", "+-(a)\n")]);
    fx.open("a.txt");
    fx.press(KeyCode::Right);
    fx.press(KeyCode::Right);
    let at = find_on(&fx.screen(), "+-(a)").unwrap();
    let bg = |fx: &Fixture, i: u16| fx.cell_at(Position::new(at.x + i, at.y)).bg;
    assert_ne!(bg(&fx, 2), bg(&fx, 0), "tinted by default");
    assert_ne!(bg(&fx, 4), bg(&fx, 0));
    settings::apply(settings::Settings {
        match_brackets: "never".into(),
        ..Default::default()
    });
    fx.draw();
    assert_eq!(bg(&fx, 2), bg(&fx, 0));
    assert_eq!(bg(&fx, 4), bg(&fx, 0));
    settings::apply(settings::Settings::default());
}

#[test]
fn occurrences_highlight_off_tints_no_other_word() {
    let mut fx = Fixture::new("occurrences", &[("a.txt", "abc + abc\n")]);
    fx.open("a.txt");
    let at = find_on(&fx.screen(), "abc + abc").unwrap();
    let bg = |fx: &Fixture, i: u16| fx.cell_at(Position::new(at.x + i, at.y)).bg;
    assert_ne!(bg(&fx, 6), bg(&fx, 4), "the other abc tinted");
    settings::apply(settings::Settings {
        occurrences_highlight: "off".into(),
        ..Default::default()
    });
    fx.draw();
    assert_eq!(bg(&fx, 6), bg(&fx, 4));
    settings::apply(settings::Settings::default());
}

#[test]
fn a_language_can_have_its_own_settings() {
    let long = format!("{}end\n", "word ".repeat(40));
    let mut fx = Fixture::new("by-language", &[("a.md", &long), ("a.txt", &long)]);
    fs::write(
        fx.app.settings_path.clone().unwrap(),
        r#"{"[markdown]": {"editor.wordWrap": "on", "editor.lineNumbers": "off"}}"#,
    )
    .unwrap();
    fx.app.load_settings();
    fx.open("a.md");
    let first_row = |screen: &str| {
        let row = screen.lines().find(|l| l.contains("word")).unwrap();
        row.to_string()
    };
    let screen = fx.screen();
    assert!(screen.contains("end"), "wrapped:\n{screen}");
    assert!(!first_row(&screen).contains(" 1 "), "no numbers:\n{screen}");
    fx.open("a.txt");
    let screen = fx.screen();
    assert!(!screen.contains("end"), "not wrapped:\n{screen}");
    assert!(first_row(&screen).contains(" 1 "), "{screen}");
}

#[test]
fn rainbow_indent_guides_take_the_bracket_colors_by_depth() {
    let text = "fn a() {\n    if x {\n        if y {\n            z();\n        }\n    }\n}\n";
    let mut fx = Fixture::new("rainbow", &[("a.rs", text)]);
    fx.open("a.rs");
    // The guides' colors on `z();`'s row, left to right.
    let guides = |fx: &mut Fixture| -> Vec<ratatui::style::Color> {
        let screen = fx.screen();
        let (x, y) = find_on(&screen, "z();").map(|p| (p.x, p.y)).expect(&screen);
        let buffer = fx.terminal.backend().buffer();
        (x - 12..x)
            .filter(|&cx| buffer[(cx, y)].symbol() == "│")
            .map(|cx| buffer[(cx, y)].fg)
            .collect()
    };
    let p = crate::theme::palette();
    let plain = guides(&mut fx);
    assert_eq!(plain.len(), 3);
    assert!(
        plain
            .iter()
            .all(|&c| c == p.indent_guide_text || c == p.indent_guide_active)
    );

    settings::apply(settings::Settings {
        rainbow_indent_guides: true,
        ..Default::default()
    });
    let rainbow = guides(&mut fx);
    assert_eq!(rainbow.len(), 3);
    let faint = |i: usize| crate::theme::lerp(p.bg, p.brackets[i], 0.35);
    assert_eq!(rainbow[1..], [faint(1), faint(2)], "orchid, then blue");
    assert_ne!(rainbow[0], rainbow[1], "a color per depth");
    settings::apply(settings::Settings::default());
}

#[test]
fn the_badge_pauses_while_the_terminal_is_in_the_background() {
    let mut fx = Fixture::new("pause", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    assert!(fx.screen().contains("▶ PLAY"));
    // Redrawn when focus goes and comes back.
    assert!(fx.app.handle(AppEvent::Input(Event::FocusLost)).unwrap());
    let screen = fx.screen();
    assert!(screen.contains("❚❚ PAUSE"), "{screen}");
    assert!(!screen.contains("▶ PLAY"));
    assert!(fx.app.handle(AppEvent::Input(Event::FocusGained)).unwrap());
    assert!(fx.screen().contains("▶ PLAY"));
    // Unsaved: REC again on return.
    fx.type_text("x");
    fx.app.handle(AppEvent::Input(Event::FocusLost)).unwrap();
    assert!(fx.screen().contains("❚❚ PAUSE"));
    fx.app.handle(AppEvent::Input(Event::FocusGained)).unwrap();
    assert!(fx.screen().contains("● REC"));
    // `vcrust.pauseBadge` off.
    crate::settings::apply(crate::settings::Settings {
        pause_badge: false,
        ..Default::default()
    });
    fx.app.handle(AppEvent::Input(Event::FocusLost)).unwrap();
    assert!(fx.screen().contains("● REC"), "vcrust.pauseBadge off");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn urls_in_the_editor_and_the_preview_are_terminal_links() {
    let far = format!("{}https://example.com/far", " ".repeat(120));
    let mut fx = Fixture::new(
        "hyperlinks",
        &[
            (
                "a.txt",
                &format!("go to https://example.com/a now\n{far}\n"),
            ),
            (
                "b.md",
                "Read [the docs](https://docs.example/x) or [here](x.md).\n",
            ),
        ],
    );
    fx.open("a.txt");
    fx.draw();
    let text = fx.app.view.editor_text;
    // The cells of a link, with where they go.
    let links = |fx: &Fixture, y: u16| -> Vec<(u16, String)> {
        let buffer = fx.terminal.backend().buffer();
        (text.left()..text.right())
            .filter_map(|x| {
                let symbol = buffer[(x, y)].symbol();
                let rest = symbol.strip_prefix("\x1b]8;id=")?;
                let url = rest.split_once(';')?.1.split_once("\x1b\\")?.0;
                Some((x, url.to_owned()))
            })
            .collect()
    };
    let first = links(&fx, text.y);
    assert_eq!(first.len(), "https://example.com/a".len());
    assert!(first.iter().all(|(_, url)| url == "https://example.com/a"));
    assert_eq!(first[0].0, text.x + 6, "from its first char");

    // Scrolled so only its start shows, at the right edge: still the
    // whole URL.
    let columns = 120 + 5 - text.width as isize;
    fx.app
        .workspace
        .active_mut()
        .unwrap()
        .scroll_sideways(columns, Some(far.len()));
    fx.draw();
    let cut = links(&fx, text.y + 1);
    assert_eq!(cut.len(), 5, "{cut:?}");
    assert!(cut.iter().all(|(_, url)| url == "https://example.com/far"));

    // Off: plain text.
    crate::settings::apply(crate::settings::Settings {
        hyperlinks: false,
        ..Default::default()
    });
    fx.draw();
    assert!(links(&fx, text.y + 1).is_empty());
    crate::settings::apply(crate::settings::Settings::default());

    // The preview: a named link's text goes to its destination.
    fx.open("b.md");
    fx.app
        .run_command(crate::commands::Command::MarkdownPreview);
    let screen = fx.screen();
    let buffer = fx.terminal.backend().buffer();
    let linked: Vec<String> = buffer
        .content
        .iter()
        .filter_map(|cell| {
            let rest = cell.symbol().strip_prefix("\x1b]8;id=")?;
            Some(rest.split_once(';')?.1.split_once("\x1b\\")?.0.to_owned())
        })
        .collect();
    assert_eq!(linked.len(), "the docs".len(), "{screen}");
    assert!(linked.iter().all(|url| url == "https://docs.example/x"));
}

#[test]
fn links_are_followed_with_ctrl_click_and_in_a_preview_with_a_click() {
    let mut fx = Fixture::new(
        "follow-links",
        &[
            ("a.txt", "see https://example.com/a here\n"),
            (
                "doc/b.md",
                "Go [home](https://home.example) or [c](c%20d.md#top), [gone](x.md)\n\n```\nhttps://code.example/z\n```\n",
            ),
            ("doc/c d.md", "# C\n"),
        ],
    );
    let opened = || crate::opener::OPENED.with(|o| std::mem::take(&mut *o.borrow_mut()));
    opened();
    fx.open("a.txt");
    let screen = fx.screen();
    let url = find_on(&screen, "https://example.com/a").expect(&screen);
    let press = |fx: &mut Fixture, at: Position, modifiers: KeyModifiers| {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            fx.event(Event::Mouse(MouseEvent {
                kind,
                column: at.x,
                row: at.y,
                modifiers,
            }));
        }
    };
    // In the editor a click places the cursor; Ctrl+click opens.
    press(&mut fx, url, KeyModifiers::NONE);
    assert!(opened().is_empty());
    press(
        &mut fx,
        Position::new(url.x + 3, url.y),
        KeyModifiers::CONTROL,
    );
    assert_eq!(opened(), ["https://example.com/a"]);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Opening https://example.com/a")
    );

    // In the preview a click follows a link: a URL, one in code, a file.
    fx.open("doc/b.md");
    fx.app
        .run_command(crate::commands::Command::MarkdownPreview);
    let screen = fx.screen();
    press(
        &mut fx,
        find_on(&screen, "home").expect(&screen),
        KeyModifiers::NONE,
    );
    assert_eq!(opened(), ["https://home.example"]);
    press(
        &mut fx,
        find_on(&screen, "https://code").expect(&screen),
        KeyModifiers::NONE,
    );
    assert_eq!(opened(), ["https://code.example/z"]);
    press(
        &mut fx,
        find_on(&screen, "gone").expect(&screen),
        KeyModifiers::NONE,
    );
    // In the system's spelling (`doc\x.md` on Windows).
    let missing = std::path::Path::new("doc").join("x.md");
    assert_eq!(
        fx.app.message,
        Some(format!("{} doesn't exist", missing.display()))
    );
    let c = find_on(&screen, " c,").map(|p| Position::new(p.x + 1, p.y));
    press(&mut fx, c.expect(&screen), KeyModifiers::NONE);
    assert!(opened().is_empty(), "a file opens in VCRust");
    assert!(fx.app.workspace.markdown_active(), "previewed");
    let screen = fx.screen();
    assert!(screen.contains("c d.md"), "{screen}");
}

#[test]
fn a_link_is_underlined_while_ctrl_is_held_over_it() {
    let mut fx = Fixture::new(
        "link-hover",
        &[("a.txt", "cursor here\n\nsee https://example.com/a here\n")],
    );
    fx.open("a.txt");
    // Off the cursor's line, which is underlined.
    let screen = fx.screen();
    let url = find_on(&screen, "https://example.com/a").expect(&screen);
    let mut move_to = |at: Position, modifiers: KeyModifiers| {
        fx.event(Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column: at.x,
            row: at.y,
            modifiers,
        }));
        fx.draw();
        fx.terminal.backend().buffer()[url].modifier
    };
    let underlined = ratatui::style::Modifier::UNDERLINED;
    assert!(
        !move_to(url, KeyModifiers::NONE).contains(underlined),
        "not without Ctrl"
    );
    let over = Position::new(url.x + 5, url.y);
    assert!(
        move_to(over, KeyModifiers::CONTROL).contains(underlined),
        "the whole link"
    );
    assert!(
        !move_to(over, KeyModifiers::NONE).contains(underlined),
        "Ctrl let go"
    );
    let off = Position::new(url.x - 2, url.y);
    move_to(over, KeyModifiers::CONTROL);
    assert!(
        !move_to(off, KeyModifiers::CONTROL).contains(underlined),
        "off it"
    );
    // Turned off.
    crate::settings::apply(crate::settings::Settings {
        link_underline: false,
        ..Default::default()
    });
    let underlined_off = move_to(over, KeyModifiers::CONTROL).contains(underlined);
    crate::settings::apply(crate::settings::Settings::default());
    assert!(!underlined_off, "not when turned off");
}

#[test]
fn ctrl_alone_underlines_the_link_the_mouse_rests_on() {
    use ratatui::crossterm::event::{KeyEventKind, KeyEventState, ModifierKeyCode};
    let mut fx = Fixture::new(
        "link-ctrl",
        &[("a.txt", "x\n\nsee https://example.com/a here\n")],
    );
    fx.open("a.txt");
    let screen = fx.screen();
    let url = find_on(&screen, "https://example.com/a").expect(&screen);
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: url.x + 4,
        row: url.y,
        modifiers: KeyModifiers::NONE,
    }));
    let mut ctrl = |kind: KeyEventKind| {
        let key = KeyEvent::new_with_kind(
            KeyCode::Modifier(ModifierKeyCode::LeftControl),
            KeyModifiers::CONTROL,
            kind,
        );
        let redraw = fx.app.handle(AppEvent::Input(Event::Key(key))).unwrap();
        fx.draw();
        let underlined = fx.terminal.backend().buffer()[url]
            .modifier
            .contains(ratatui::style::Modifier::UNDERLINED);
        (redraw, underlined)
    };
    assert_eq!(
        ctrl(KeyEventKind::Press),
        (true, true),
        "pressed: underlined"
    );
    assert_eq!(ctrl(KeyEventKind::Repeat), (false, true), "held");
    assert_eq!(ctrl(KeyEventKind::Release), (true, false), "let go");
    // Shift alone does nothing; a letter with Caps Lock on, as the "all
    // keys" mode reports it, types a capital.
    let shift = KeyEvent::new(
        KeyCode::Modifier(ModifierKeyCode::LeftShift),
        KeyModifiers::SHIFT,
    );
    assert!(!fx.app.handle(AppEvent::Input(Event::Key(shift))).unwrap());
    let mut a = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
    a.state = KeyEventState::CAPS_LOCK;
    fx.event(Event::Key(a));
    assert!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .buffer
            .text()
            .starts_with("Ax")
    );
}

#[test]
fn emoji_with_vs16_are_drawn_as_text_one_width_everywhere() {
    let text = "> \u{26A0}\u{FE0F}x **WARNING** \u{26A0}\u{FE0F}\n";
    let mut fx = Fixture::new("vs16", &[("a.md", text)]);
    fx.open("a.md");
    let has_vs16 = |fx: &Fixture| {
        let buffer = fx.terminal.backend().buffer();
        buffer
            .content
            .iter()
            .any(|c| c.symbol().contains('\u{FE0F}'))
    };
    // In the editor the selector takes no cell, as the editor counts it.
    let screen = fx.screen();
    assert!(
        screen.contains("> \u{26A0}x **WARNING** \u{26A0}"),
        "{screen}"
    );
    assert!(!has_vs16(&fx));
    // Nor anywhere else: the preview's lines are left as they wrapped.
    fx.app
        .run_command(crate::commands::Command::MarkdownPreview);
    let screen = fx.screen();
    assert!(screen.contains('\u{26A0}'), "{screen}");
    assert!(!has_vs16(&fx));
}

#[test]
fn column_selection_by_keys_shift_alt_and_the_middle_button() {
    let mut fx = Fixture::new(
        "column-select",
        &[("a.txt", "abcdef\nab\nabcdef\nabcdef\n")],
    );
    fx.open("a.txt");
    fx.draw();
    let mods = KeyModifiers::CONTROL | KeyModifiers::SHIFT | KeyModifiers::ALT;
    // Ctrl+Shift+Alt+Down twice, Right twice, from (0, 2).
    fx.app.workspace.active_mut().unwrap().go_to(0, 2);
    fx.key(KeyCode::Down, mods);
    fx.key(KeyCode::Down, mods);
    fx.key(KeyCode::Right, mods);
    fx.key(KeyCode::Right, mods);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.carets().len(), 2, "a caret per line");
    assert_eq!(ed.selected_text().as_deref(), Some("cd"));
    // Typing replaces each part; the short line gets it at its end.
    fx.type_text("X");
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.contents(),
        "abXef\nabX\nabXef\nabcdef\n"
    );
    fx.press(KeyCode::Esc);

    // Shift+Alt+click: from the cursor to the click.
    let text = fx.app.view.editor_text;
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.draw();
    let event = |kind, x: u16, y: u16, modifiers| {
        Event::Mouse(MouseEvent {
            kind,
            column: text.x + x,
            row: text.y + y,
            modifiers,
        })
    };
    let shift_alt = KeyModifiers::SHIFT | KeyModifiers::ALT;
    fx.event(event(
        MouseEventKind::Down(MouseButton::Left),
        2,
        3,
        shift_alt,
    ));
    fx.event(event(
        MouseEventKind::Up(MouseButton::Left),
        2,
        3,
        shift_alt,
    ));
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.carets().len(), 3);
    assert_eq!((ed.cursor().line, ed.cursor().col), (3, 2));
    assert_eq!(ed.selected_text().as_deref(), Some("ab"));

    // A middle-button drag: from its press, past a line's end.
    let none = KeyModifiers::NONE;
    fx.event(event(MouseEventKind::Down(MouseButton::Middle), 1, 2, none));
    fx.event(event(MouseEventKind::Drag(MouseButton::Middle), 4, 1, none));
    fx.event(event(MouseEventKind::Up(MouseButton::Middle), 4, 1, none));
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.carets().len(), 1, "two lines");
    assert_eq!(
        (ed.cursor().line, ed.cursor().col),
        (1, 3),
        "`abX` ends short of the box"
    );
    // A plain drag afterwards selects as before.
    fx.event(event(MouseEventKind::Drag(MouseButton::Left), 0, 0, none));
    assert!(!fx.app.selecting_columns);
}

#[test]
fn bookmarks_mark_lines_and_lead_from_file_to_file() {
    let mut fx = Fixture::new(
        "bookmarks",
        &[("a.txt", "a0\na1\na2\na3\n"), ("b.txt", "b0\nb1\nb2\n")],
    );
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fx.open("b.txt");
    fx.app.workspace.active_mut().unwrap().go_to(1, 0);
    fx.key(KeyCode::Char('b'), ctrl_alt);
    // Closed, b.txt's bookmark stays with the app.
    fx.app.run_command(Command::CloseEditor);
    fx.open("a.txt");
    fx.app.workspace.active_mut().unwrap().go_to(2, 0);
    fx.key(KeyCode::Char('b'), ctrl_alt);
    assert_eq!(fx.app.workspace.active().unwrap().bookmarks(), [2]);
    assert!(
        fx.app.layout.sidebar_visible,
        "Ctrl+Alt+B is no longer the sidebar"
    );

    // In the gutter, the minimap's edge and the scrollbar.
    let screen = fx.screen();
    let glyph = fx.app.icons.bookmark();
    let row = screen.lines().find(|l| l.contains("a2")).unwrap();
    assert!(row.contains(&format!("{glyph}3 ")), "{row}");
    assert!(
        !screen
            .lines()
            .find(|l| l.contains("a1"))
            .unwrap()
            .contains(glyph)
    );

    // Ctrl+Alt+L: on into b.txt, opened, then round to a.txt; J goes back.
    let at = |fx: &Fixture| {
        let ed = fx.app.workspace.active().unwrap();
        let name = ed.buffer.path().unwrap().file_name().unwrap().to_owned();
        (name.into_string().unwrap(), ed.cursor().line)
    };
    fx.key(KeyCode::Char('l'), ctrl_alt);
    assert_eq!(at(&fx), ("b.txt".into(), 1));
    assert_eq!(
        fx.app.workspace.active().unwrap().bookmarks(),
        [1],
        "restored"
    );
    fx.key(KeyCode::Char('l'), ctrl_alt);
    assert_eq!(at(&fx), ("a.txt".into(), 2));
    fx.key(KeyCode::Char('j'), ctrl_alt);
    assert_eq!(at(&fx), ("b.txt".into(), 1));

    // Lines added above move it, in the app's copy too.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.press(KeyCode::Enter);
    fx.draw();
    fx.app.sync_lsp();
    assert_eq!(fx.app.bookmarks[&fx.path("b.txt")], [2]);

    // Kept in the session.
    let session = fx.app.session();
    assert_eq!(session.bookmarks.len(), 2);
    fx.app.bookmarks.clear();
    for ed in fx.app.workspace.docs_mut() {
        ed.set_bookmarks(Vec::new());
    }
    fx.app.apply_session(session);
    assert_eq!(fx.app.bookmarks[&fx.path("a.txt")], [2]);

    // Listed from all files, with their text; Enter goes there.
    fx.app.run_command(Command::ListBookmarks);
    let quick = fx.app.quick.as_ref().unwrap();
    let rows: Vec<(&str, &str)> = quick
        .items
        .iter()
        .map(|i| (i.label.as_str(), i.description.as_str()))
        .collect();
    assert_eq!(rows, [("a2", "a.txt:3"), ("b1", "b.txt:3")]);
    fx.press(KeyCode::Enter);
    assert_eq!(at(&fx), ("a.txt".into(), 2));

    // Cleared, the file's go.
    fx.app.run_command(Command::ClearBookmarks);
    assert!(!fx.app.bookmarks.contains_key(&fx.path("a.txt")));
    assert!(fx.app.bookmarks.contains_key(&fx.path("b.txt")));
}

#[test]
fn the_bookmarks_view_lists_them_by_file_and_the_status_bar_counts_them() {
    let mut fx = Fixture::new(
        "bookmark_view",
        &[("a.txt", "a0\na1\na2\n"), ("sub/b.txt", "b0\n  b1\nb2\n")],
    );
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fx.draw();
    assert!(
        !fx.app
            .view
            .status_items
            .iter()
            .any(|(_, i)| *i == StatusItem::Bookmarks)
    );
    // b.txt's is from the session: closed, its text comes from disk.
    let mut session = fx.app.session();
    session.bookmarks.insert(fx.path("sub/b.txt"), vec![1]);
    fx.app.apply_session(session);
    fx.open("a.txt");
    for line in [0, 2] {
        fx.app.workspace.active_mut().unwrap().go_to(line, 0);
        fx.key(KeyCode::Char('b'), ctrl_alt);
    }

    // The status bar: here of all; clicking opens the view on the cursor's.
    fx.draw();
    let (rect, _) = *fx
        .app
        .view
        .status_items
        .iter()
        .find(|(_, i)| *i == StatusItem::Bookmarks)
        .unwrap();
    let line = fx
        .screen()
        .lines()
        .nth(rect.y as usize)
        .unwrap()
        .to_string();
    let label: String = line
        .chars()
        .skip(rect.x as usize)
        .take(rect.width as usize)
        .collect();
    assert_eq!(label, format!("{} 2/3", fx.app.icons.bookmark()));
    fx.click(Position::new(rect.x, rect.y));
    assert_eq!(fx.app.sidebar_view, Activity::Bookmarks);
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert_eq!(fx.app.bookmark_list.selected, 2, "a.txt:3 at the cursor");

    let screen = fx.screen();
    let at = |text: &str| {
        screen
            .lines()
            .position(|l| l.contains(text))
            .unwrap_or_else(|| panic!("{text}\n{screen}"))
    };
    let top = at("BOOKMARKS");
    let rows: Vec<usize> = (top..top + 6).collect();
    for (row, (text, count)) in rows[1..].iter().zip([
        ("a.txt ", Some("2")),
        ("1 a0", None),
        ("3 a2", None),
        ("b.txt sub", Some("1")),
        ("2 b1", None),
    ]) {
        let line = screen.lines().nth(*row).unwrap();
        let view = line.split('│').nth(2).unwrap().trim_end();
        assert!(view.contains(text), "{text}\n{screen}");
        assert!(view.ends_with(count.unwrap_or(&text[2..])), "{view}");
    }

    // The activity bar's badge: how many in all.
    let icon = screen
        .lines()
        .position(|l| l.starts_with("││ B ││"))
        .unwrap();
    let badge: String = screen
        .lines()
        .nth(icon + 1)
        .unwrap()
        .chars()
        .take(6)
        .collect();
    assert!(badge.contains('3'), "{badge}\n{screen}");

    // Clicking a closed file's bookmark opens it there.
    let list = fx.app.view.sidebar_list;
    fx.click(Position::new(list.x + 4, rows[5] as u16));
    let ed = fx.app.workspace.active().unwrap();
    assert!(ed.buffer.path().unwrap().ends_with("sub/b.txt"));
    assert_eq!(ed.cursor().line, 1);

    // Delete: a bookmark, then a whole file's.
    fx.app.run_command(Command::ShowBookmarks);
    fx.app.bookmark_list.selected = 2;
    fx.press(KeyCode::Delete);
    assert_eq!(fx.app.bookmarks[&fx.path("a.txt")], [0]);
    fx.app.bookmark_list.selected = 2;
    fx.press(KeyCode::Delete);
    assert!(!fx.app.bookmarks.contains_key(&fx.path("sub/b.txt")));
    assert!(
        fx.app.workspace.active().unwrap().bookmarks().is_empty(),
        "open b.txt's too"
    );
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let ed = fx.app.workspace.active().unwrap();
    assert!(ed.buffer.path().unwrap().ends_with("a.txt"));
    assert_eq!((ed.cursor().line, fx.app.focus), (0, Focus::Editor));
}

#[test]
fn a_bookmark_rows_menu_goes_copies_and_removes() {
    let mut fx = Fixture::new(
        "bookmark_menu",
        &[("a.txt", "a0\na1\na2\n"), ("sub/b.txt", "b0\nb1\n")],
    );
    let mut session = fx.app.session();
    session.bookmarks.insert(fx.path("a.txt"), vec![0, 2]);
    session.bookmarks.insert(fx.path("sub/b.txt"), vec![1]);
    fx.app.apply_session(session);
    fx.app.run_command(Command::ShowBookmarks);
    fx.draw();
    let list = fx.app.view.sidebar_list;
    let row = |i: u16| Position::new(list.x + 4, list.y + i);
    let menu = |fx: &Fixture| -> Vec<String> {
        let menu = fx.app.menu.as_ref().expect("a menu");
        (0..menu.entries.len())
            .filter_map(|i| menu.command(i).map(|c| c.title().to_string()))
            .collect()
    };

    // A bookmark's: Copy Location copies relative:line.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), row(4));
    assert_eq!(fx.app.bookmark_list.selected, 4);
    assert!(menu(&fx).contains(&"Bookmarks: Copy Location".to_string()));
    let screen = fx.screen();
    assert!(
        screen.contains("Remove Bookmark ") && screen.contains("Clear Bookmarks from All Files"),
        "{screen}"
    );
    let copy = find_on(&screen, "Copy Location").unwrap();
    fx.click(Position::new(copy.x + 1, copy.y));
    assert!(fx.app.menu.is_none());
    // Relative, with the platform's separator, as Copy Relative Path.
    let location = format!("{}:2", std::path::Path::new("sub").join("b.txt").display());
    assert_eq!(fx.app.clipboard.paste().unwrap().text, location);

    // A file's: goes to its first, removes all of its.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), row(0));
    let screen = fx.screen();
    assert!(
        screen.contains("Go to First Bookmark") && screen.contains("Remove Bookmarks in File"),
        "{screen}"
    );
    let remove = find_on(&screen, "Remove Bookmarks in File").unwrap();
    fx.click(Position::new(remove.x + 1, remove.y));
    assert!(!fx.app.bookmarks.contains_key(&fx.path("a.txt")));

    // Keys: Shift+F10 opens it; Ctrl+Enter beside a.txt.
    fx.open("a.txt");
    fx.app.focus = Focus::Sidebar;
    fx.app.bookmark_list.selected = 1;
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.is_some());
    fx.press(KeyCode::Esc);
    fx.key(KeyCode::Enter, KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.group_count(), 2);
    let ed = fx.app.workspace.active().unwrap();
    assert!(ed.buffer.path().unwrap().ends_with("sub/b.txt"));
    assert_eq!((ed.cursor().line, fx.app.focus), (1, Focus::Editor));

    // Clear from All Files, open ones too.
    fx.app.run_command(Command::ClearAllBookmarks);
    assert!(fx.app.bookmarks.is_empty());
    assert!(fx.app.workspace.active().unwrap().bookmarks().is_empty());
}

#[test]
fn bookmarks_follow_every_cursors_edit_and_their_files() {
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let mut fx = Fixture::new(
        "bookmark_follow",
        &[
            ("a.txt", "a0\na1\na2\na3\na4\n"),
            ("b.txt", "b0\nb1\n"),
            ("gone.txt", "g0\ng1\n"),
        ],
    );
    // Lines opened at three lines' starts: each mark moves past those above.
    fx.open("a.txt");
    let ed = fx.app.workspace.active_mut().unwrap();
    ed.set_bookmarks(vec![1, 3]);
    ed.go_to(1, 0);
    ed.add_caret_vertical(false);
    ed.add_caret_vertical(false);
    fx.press(KeyCode::Enter);
    fx.draw();
    assert_eq!(fx.text(), "a0\n\na1\n\na2\n\na3\na4\n");
    assert_eq!(fx.app.workspace.active().unwrap().bookmarks(), [2, 6]);

    // Renamed in the explorer, open or closed: the bookmarks go along.
    let mut session = fx.app.session();
    session.bookmarks.insert(fx.path("b.txt"), vec![1]);
    session.bookmarks.insert(fx.path("gone.txt"), vec![1]);
    fx.app.apply_session(session);
    for (from, to) in [("a.txt", "c.txt"), ("b.txt", "d.txt")] {
        let done = fx.app.file_ops.rename(&fx.path(from), &fx.path(to));
        fx.app.apply_file_op(done, "rename");
    }
    fx.app.sync_lsp();
    let names = |fx: &Fixture| -> Vec<String> {
        let names = fx.app.bookmarks.keys().map(|p| p.file_name().unwrap());
        names.map(|n| n.to_string_lossy().into_owned()).collect()
    };
    assert_eq!(names(&fx), ["c.txt", "d.txt", "gone.txt"]);
    assert_eq!(fx.app.bookmarks[&fx.path("d.txt")], [1]);

    // Deleted in the explorer, closed: its bookmarks go with it.
    let done = fx.app.file_ops.trash(&fx.path("d.txt"));
    fx.app.apply_file_op(done, "delete");
    assert!(!fx.app.bookmarks.contains_key(&fx.path("d.txt")));

    // Deleted elsewhere: kept, marked, but not gone to (no empty new file).
    std::fs::remove_file(fx.path("gone.txt")).unwrap();
    fx.app.workspace.active_mut().unwrap().go_to(9, 0);
    let at = |fx: &mut Fixture| {
        fx.key(KeyCode::Char('l'), ctrl_alt);
        let ed = fx.app.workspace.active().unwrap();
        ed.buffer.path().unwrap().file_name().unwrap().to_owned()
    };
    assert_eq!(at(&mut fx), "c.txt", "round, past gone.txt");
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 2);
    fx.app.run_command(Command::ShowBookmarks);
    fx.draw();
    assert!(fx.screen().contains("gone.txt deleted"), "{}", fx.screen());
    let row = fx
        .app
        .bookmark_rows()
        .iter()
        .position(|r| r.path().ends_with("gone.txt"));
    fx.app.bookmark_list.selected = row.unwrap() + 1;
    fx.press(KeyCode::Enter);
    assert!(!fx.path("gone.txt").exists());
    assert_eq!(fx.app.focus, Focus::Sidebar, "stayed");
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .contains("no longer exists")
    );

    // An untitled file's count too.
    fx.app.run_command(Command::NewFile);
    fx.key(KeyCode::Char('b'), ctrl_alt);
    fx.app.sync_lsp();
    assert_eq!(
        fx.app.bookmark_counts(),
        (4, 1),
        "c.txt 2, gone.txt 1, untitled 1"
    );
}

#[test]
fn todo_tags_are_highlighted_marked_and_listed_in_problems() {
    let mut fx = Fixture::new(
        "todos",
        &[
            (
                "a.rs",
                "// TODO: tidy\nfn main() {} // FIXME later\nlet TODO = 1;\n",
            ),
            ("b.py", "x = 1  # HACK here\n"),
        ],
    );
    // The workspace, closed files too.
    let b = fx.path("b.py");
    fx.wait_until("the scan", |app| app.todos.contains_key(&b));

    // In the editor, the comment's tag in the accent color; code named
    // TODO stays as it is.
    fx.open("a.rs");
    let screen = fx.screen();
    let tag = find_on(&screen, "TODO: tidy").expect(&screen);
    let cell = fx.cell_at(tag);
    assert_eq!(cell.fg, crate::theme::palette().accent);
    assert!(cell.modifier.contains(ratatui::style::Modifier::BOLD));
    let code = find_on(&screen, "TODO = 1").unwrap();
    assert_ne!(fx.cell_at(code).fg, crate::theme::palette().accent);

    // Marked in the minimap (line 1 the first row's upper half, line 2 its
    // lower) and in the scrollbar.
    let accent = crate::theme::palette().accent;
    let map = fx.app.view.minimap;
    let row: Vec<_> = (map.x..map.right())
        .map(|x| fx.cell_at(Position::new(x, map.y)).clone())
        .collect();
    assert!(row.iter().any(|cell| cell.fg == accent), "{row:?}");
    assert!(row.iter().any(|cell| cell.bg == accent), "{row:?}");
    let bar = scrollbar(&fx).area;
    assert_eq!(fx.cell_at(Position::new(bar.x, bar.y)).fg, accent);

    // Problems lists them, as information from todo, filterable.
    fx.app.run_command(Command::ToggleProblems);
    let screen = fx.screen();
    for text in [
        "TODO: tidy",
        "FIXME: later",
        "HACK: here",
        "todo [Ln 2, Col 17]",
    ] {
        assert!(screen.contains(text), "{text}\n{screen}");
    }
    let listed: Vec<String> = fx
        .app
        .problem_rows()
        .iter()
        .filter_map(|row| match row {
            crate::app::ProblemRow::Problem { diagnostic, .. } => Some(diagnostic.message.clone()),
            crate::app::ProblemRow::File { .. } => None,
        })
        .collect();
    assert_eq!(
        listed,
        ["TODO: tidy", "FIXME: later", "HACK: here"],
        "not code named TODO"
    );
    fx.ctrl('f');
    fx.type_text("hack");
    let screen = fx.screen();
    assert!(
        screen.contains("HACK: here") && screen.contains("ⓘ 3"),
        "{screen}"
    );
    assert_eq!(fx.app.problem_rows().len(), 2, "b.py and its HACK");
    fx.press(KeyCode::Esc);

    // Typed in: listed as it is edited.
    fx.app.focus = Focus::Editor;
    fx.app.workspace.active_mut().unwrap().go_to(2, 13);
    fx.type_text(" // XXX check");
    fx.draw();
    let a = fx.path("a.rs");
    let messages = |fx: &Fixture, path: &PathBuf| -> Vec<String> {
        let tags = fx
            .app
            .todos
            .get(path)
            .map(Vec::as_slice)
            .unwrap_or_default();
        tags.iter().map(|tag| tag.message.clone()).collect()
    };
    assert_eq!(
        messages(&fx, &a),
        ["TODO: tidy", "FIXME: later", "XXX: check"]
    );

    // Changed on disk, not open: read again.
    fs::write(&b, "# nothing to do\n").unwrap();
    fx.app.todos_changed_on_disk(std::slice::from_ref(&b));
    assert!(messages(&fx, &b).is_empty());

    // Off: none, and the text as before.
    let mut settings = crate::settings::current().as_ref().clone();
    settings.todo_highlights = false;
    crate::settings::apply(settings);
    fx.app.scan_todos();
    fx.app.sync_lsp();
    assert!(fx.app.todos.is_empty());
    let screen = fx.screen();
    let tag = find_on(&screen, "TODO: tidy").expect(&screen);
    assert_ne!(fx.cell_at(tag).fg, crate::theme::palette().accent);
}

#[test]
fn the_mouse_finds_lines_deleted_since_the_last_draw() {
    // A burst of keys and clicks is handled before one draw: the rows drawn
    // last may show lines since deleted.
    let text: String = (0..40)
        .map(|i| format!("line {i} {}\n", "x".repeat(i)))
        .collect();
    let mut fx = Fixture::new("burst", &[("a.txt", &text)]);
    fx.open("a.txt");
    fx.draw();
    fx.ctrl('a');
    fx.type_text("y");
    let at = Position::new(70, 15);
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
        MouseEventKind::Down(MouseButton::Right),
        MouseEventKind::ScrollLeft,
        MouseEventKind::ScrollRight,
        MouseEventKind::Moved,
    ] {
        fx.mouse(kind, at);
    }
    fx.event(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::ALT,
    }));
    fx.app.show_hover();
    fx.draw();
    assert_eq!(fx.app.workspace.active().unwrap().invalid_position(), None);
}

#[test]
fn a_closed_file_s_todo_tags_come_from_disk_again() {
    let mut fx = Fixture::new("todos-closed", &[("a.rs", "fn a() {}\n")]);
    let path = fx.path("a.rs");
    fx.open("a.rs");
    fx.app.workspace.active_mut().unwrap().go_to(0, 9);
    fx.type_text(" // TODO unsaved");
    fx.app.sync_lsp();
    assert!(fx.app.todos.contains_key(&path));

    // Closed without saving: the edit's tag goes.
    fx.app
        .workspace
        .active_mut()
        .unwrap()
        .buffer
        .set_dirty(false);
    fx.app.run_command(Command::CloseEditor);
    assert!(fx.app.workspace.active().is_none());
    fx.app.sync_lsp();
    assert!(!fx.app.todos.contains_key(&path));

    // Changed on disk while closed: read again.
    fs::write(&path, "// FIXME on disk\n").unwrap();
    fx.app.todos_changed_on_disk(std::slice::from_ref(&path));
    let tags = fx.app.todos.get(&path).expect("the tag on disk");
    assert_eq!(tags[0].message, "FIXME: on disk");
}

#[test]
fn a_preview_s_heading_link_scrolls_to_its_heading() {
    let filler: String = (0..40).map(|i| format!("Para {i}.\n\n")).collect();
    let doc = format!(
        "# Top\n\nSee [usage](#usage-notes), [again](#usage-notes-1), [nowhere](#nope).\n\n{filler}## Usage notes!\n\nfirst\n\n## Usage notes\n\nsecond\n\n{filler}"
    );
    let mut fx = Fixture::new("preview-anchor", &[("a.md", &doc)]);
    fx.resize(100, 30);
    fx.open("a.md");
    fx.app
        .run_command(crate::commands::Command::MarkdownPreview);
    let screen = fx.screen();
    let click = |fx: &mut Fixture, at: Position| {
        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
        ] {
            fx.mouse(kind, at);
        }
    };
    click(&mut fx, find_on(&screen, "usage,").expect(&screen));
    let screen = fx.screen();
    let first = screen.lines().find(|l| l.contains("Usage notes"));
    assert!(
        first.is_some_and(|l| l.contains("Usage notes!")),
        "{screen}"
    );
    assert!(
        screen.contains("first") && !screen.contains("Top"),
        "{screen}"
    );

    fx.app.workspace.set_markdown_scroll(0, 0);
    let screen = fx.screen();
    click(&mut fx, find_on(&screen, "again").expect(&screen));
    let screen = fx.screen();
    assert!(
        screen.contains("second") && !screen.contains("first"),
        "{screen}"
    );

    fx.app.workspace.set_markdown_scroll(0, 0);
    let screen = fx.screen();
    click(&mut fx, find_on(&screen, "nowhere").expect(&screen));
    assert_eq!(
        fx.app.message.as_deref(),
        Some("No heading #nope in this document")
    );
}

#[test]
fn a_terminal_paste_goes_to_every_caret() {
    let mut fx = Fixture::new("paste-carets", &[("a.txt", "one\ntwo\nthree\n")]);
    fx.open("a.txt");
    fx.app
        .workspace
        .active_mut()
        .unwrap()
        .add_caret_vertical(false);
    fx.app
        .workspace
        .active_mut()
        .unwrap()
        .add_caret_vertical(false);
    // Each line its own: one per caret.
    fx.event(Event::Paste("A\nB\nC\n".into()));
    assert_eq!(fx.text(), "Aone\nBtwo\nCthree\n");
    // Otherwise the whole at each, one undo step.
    fx.event(Event::Paste("x\ny".into()));
    assert_eq!(fx.text(), "Ax\nyone\nBx\nytwo\nCx\nythree\n");
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.invalid_position(), None);
    fx.ctrl('z');
    assert_eq!(fx.text(), "Aone\nBtwo\nCthree\n");
}

#[test]
fn a_paste_into_find_takes_its_first_line_as_terminals_break_it() {
    let mut fx = Fixture::new("paste-find", &[("a.txt", "foo\nfoobar\n")]);
    fx.open("a.txt");
    fx.ctrl('f');
    // xterm and others paste line breaks as `\r`.
    fx.event(Event::Paste("foo\rbar".into()));
    assert_eq!(fx.app.find.query.text, "foo");
    // The Search view's too.
    fx.press(KeyCode::Esc);
    fx.app.run_command(crate::commands::Command::FindInFiles);
    fx.event(Event::Paste("foo\rbar".into()));
    assert_eq!(fx.app.search.query.text, "foo");
}

#[test]
fn quitting_saves_all_or_stays_when_it_cannot() {
    let read = |fx: &Fixture, name: &str| std::fs::read_to_string(fx.path(name)).unwrap();
    let files = [("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")];
    let mut fx = Fixture::new("quit-saves", &files);
    for name in ["a.txt", "b.txt", "c.txt"] {
        fx.open(name);
        fx.type_text("x");
    }
    // From the palette (or a key of one's own) as by Ctrl+Q; a click picks.
    fx.app.run_command(Command::Quit);
    let screen = fx.screen();
    assert!(screen.contains("quitting? a.txt, b.txt +1"), "{screen}");
    fx.click(find_on(&screen, "Cancel").unwrap());
    assert!(!fx.app.should_quit && fx.app.prompt.is_none());
    assert_eq!(read(&fx, "a.txt"), "a\n");

    // Without a name: the others saved, its name asked for.
    fx.app.run_command(Command::NewFile);
    fx.type_text("new");
    fx.open("a.txt");
    fx.ctrl('q');
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert_eq!(
        (read(&fx, "a.txt"), read(&fx, "c.txt")),
        ("xa\n".into(), "xc\n".into())
    );
    assert!(
        fx.app
            .prompt
            .as_ref()
            .unwrap()
            .title
            .starts_with("Save Untitled")
    );
    fx.type_text("d.txt");
    fx.press(KeyCode::Enter);
    assert!(read(&fx, "d.txt").starts_with("new"));

    // Not saved: stays, and says why.
    let folder = fx.path("sub");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("e.txt"), "e\n").unwrap();
    fx.open("sub/e.txt");
    fx.type_text("x");
    std::fs::remove_dir_all(&folder).unwrap();
    std::fs::write(&folder, "a file in its place").unwrap();
    fx.ctrl('q');
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    let message = fx.app.message.as_deref().unwrap();
    assert!(message.starts_with("Save failed: e.txt"), "{message}");

    // Changed on disk while it asks: that is asked, nothing overwritten.
    std::fs::remove_file(&folder).unwrap();
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("e.txt"), "theirs\n").unwrap();
    fx.ctrl('q');
    fx.app.conflicts = vec![fx.path("sub/e.txt")];
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert_eq!(read(&fx, "sub/e.txt"), "theirs\n");
    assert!(
        fx.app
            .prompt
            .as_ref()
            .unwrap()
            .title
            .contains("changed on disk")
    );
    fx.press(KeyCode::Esc);

    // Without saving.
    fx.ctrl('q');
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.should_quit);
    assert_eq!(read(&fx, "sub/e.txt"), "theirs\n");
}

#[test]
fn quitting_with_all_saved_asks_if_set_to() {
    let mut fx = Fixture::new("quit-asks", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let set = |fx: &mut Fixture, value: &str| {
        fx.app
            .set_setting("window.confirmBeforeClose", Some(value.into()));
    };
    set(&mut fx, "keyboardOnly");
    fx.ctrl('q');
    assert!(!fx.app.should_quit);
    assert!(fx.screen().contains("Quit VCRust?"));
    fx.ctrl('q');
    assert!(fx.app.should_quit, "again confirms");
    fx.app.should_quit = false;
    // A key of one's own is a key too.
    let own = r#"[{"key": "f10", "command": "workbench.action.quit"}]"#;
    fx.app.keybindings = crate::keybindings::Keybindings::parse(own).unwrap();
    fx.press(KeyCode::F(10));
    assert!(!fx.app.should_quit && fx.app.prompt.is_some());
    fx.press(KeyCode::F(10));
    assert!(fx.app.should_quit, "again confirms");
    fx.app.should_quit = false;
    fx.app.run_command(Command::Quit);
    assert!(fx.app.should_quit, "not by a key");

    fx.app.should_quit = false;
    set(&mut fx, "always");
    fx.app.run_command(Command::Quit);
    assert!(!fx.app.should_quit);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit, "Cancel");
    fx.ctrl('q');
    fx.press(KeyCode::Enter);
    assert!(fx.app.should_quit);

    // Unsaved changes ask their own question, once.
    fx.app.should_quit = false;
    fx.type_text("x");
    fx.ctrl('q');
    assert!(fx.screen().contains("Save before quitting?"));
    fx.ctrl('q');
    assert!(fx.app.should_quit);
    assert_eq!(fx.text(), "xa\n");
    let saved = std::fs::read_to_string(fx.path("a.txt")).unwrap();
    assert_eq!(saved, "xa\n", "again saves, then quits");

    // By default, at once.
    fx.app.should_quit = false;
    set(&mut fx, "never");
    fx.ctrl('q');
    assert!(fx.app.should_quit);
}
