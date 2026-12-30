//! Language servers, snippets, folding, the outline and Problems.

use super::*;
use ratatui::style::{Color, Modifier};

#[test]
fn diagnostics_hover_and_navigation_come_from_the_server() {
    let text = "fn main() {\n    bad();\n    meh(1, 2);\n}\n";
    let mut fx = Fixture::new("lsp-nav", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 2
    });

    // Colored squiggles; counts in the status bar.
    let screen = fx.screen();
    let bad = find_on(&screen, "bad();").expect(&screen);
    let cell = fx.cell_at(bad);
    assert!(cell.modifier.contains(ratatui::style::Modifier::UNDERLINED));
    assert_eq!(
        cell.underline_color,
        crate::theme::palette().diagnostic_error
    );
    let meh = find_on(&screen, "meh(").unwrap();
    assert_eq!(
        fx.cell_at(meh).underline_color,
        crate::theme::palette().diagnostic_warning
    );
    assert!(screen.contains("⊗ 1 ⚠ 1"), "{screen}");
    // Wavy where the terminal draws it, unless turned off.
    let waved = |fx: &mut Fixture| {
        crate::ui::UNDERCURL_SUPPORTED.with(|s| s.set(true));
        fx.draw();
        crate::ui::UNDERCURL_SUPPORTED.with(|s| s.set(false));
        fx.cell_at(bad).symbol().starts_with("\x1b[4:3m")
    };
    assert!(waved(&mut fx));
    crate::settings::apply(crate::settings::Settings {
        undercurl: false,
        ..Default::default()
    });
    let straight = !waved(&mut fx);
    crate::settings::apply(crate::settings::Settings::default());
    assert!(straight, "turned off");

    // Hover: diagnostic, then server text.
    fx.app.hover = Some(Hover {
        target: HoverTarget::Text {
            path: path.clone(),
            line: 1,
            col: 5,
        },
        at: bad,
        since: Instant::now(),
        shown: false,
        lines: Vec::new(),
    });
    fx.app.show_hover();
    fx.wait_until("the hover", |app| {
        app.hover
            .as_ref()
            .unwrap()
            .lines
            .iter()
            .any(|l| l == "The entry point.")
    });
    assert_eq!(
        fx.app.hover.as_ref().unwrap().lines,
        [
            "error[M1]: bad call (mock)",
            "",
            "fn main()",
            "",
            "The entry point."
        ]
    );

    // F8 next problem, F12 definition, Shift+F12 references.
    fx.press(KeyCode::F(8));
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .starts_with("Error 1 of 2: bad call")
    );
    fx.press(KeyCode::F(12));
    fx.wait_until("the definition", |app| {
        app.workspace.active().unwrap().cursor() == crate::editor::Position { line: 0, col: 3 }
    });
    fx.key(KeyCode::F(12), KeyModifiers::SHIFT);
    fx.wait_until("the references", |app| app.location_peek.is_some());
    let lines: Vec<usize> = fx
        .app
        .location_peek
        .as_ref()
        .unwrap()
        .targets
        .iter()
        .map(|t| t.line)
        .collect();
    assert_eq!(lines, [0, 2]);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.location_peek.is_none());
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.cursor().line, 2);
    assert_eq!(ed.selected_text().as_deref(), Some("meh"));

    // Problems lists and opens them.
    fx.key(
        KeyCode::Char('M'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = fx.screen();
    assert!(
        screen.contains("bad call  mock(M1) [Ln 2, Col 5]"),
        "{screen}"
    );
    assert!(screen.contains("meh value"));
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
}

#[test]
fn completion_signature_help_rename_and_format() {
    let text = "fn main() {\n    add( 1\n}\n";
    let mut fx =
        Fixture::new("lsp-edit", &[("a.rs", text), ("b.rs", "main\nkept  ")]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| {
        app.lsp.diagnostics(&path).is_empty() && app.lsp.active()
    });

    // Typing requests suggestions, filtered as you type.
    fx.app.workspace.active_mut().unwrap().go_to(2, 0);
    fx.type_text("p");
    fx.wait_until("the suggestions", |app| app.completion.is_some());
    fx.type_text("r");
    let completion = fx.app.completion.as_ref().unwrap();
    let shown: Vec<&str> = (0..completion.shown.len())
        .map(|i| completion.item(i).unwrap().label.as_str())
        .collect();
    assert_eq!(shown, ["print", "println!"]);
    assert!(fx.screen().contains("fn print()"));
    // Enter inserts a snippet, cursor at its first stop.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.completion.is_none());
    assert_eq!(fx.line(2), "println!(\"\")}");
    assert_eq!(fx.app.workspace.active().unwrap().cursor().col, 10);

    // `,` shows the signature, second parameter active.
    fx.app.workspace.active_mut().unwrap().go_to(1, 10);
    fx.type_text(",");
    fx.wait_until("the signature", |app| app.signature.is_some());
    let signature = fx.app.signature.clone().unwrap();
    assert_eq!(signature.label, "fn add(a: i32, b: i32)");
    assert_eq!(signature.active, Some(15..21));
    fx.press(KeyCode::Esc);
    assert!(fx.app.signature.is_none());

    // Shift+Alt+F formats.
    fx.key(KeyCode::Char('F'), KeyModifiers::SHIFT | KeyModifiers::ALT);
    fx.wait_until("the formatting", |app| {
        let ed = app.workspace.active().unwrap();
        ed.buffer.line_chars(1).collect::<String>() == "    add(1,"
    });

    // A rename answered after more typing is dropped.
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.press(KeyCode::F(2));
    fx.app.prompt.as_mut().unwrap().field = crate::field::Field::new("start");
    fx.press(KeyCode::Enter);
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.type_text("x");
    fx.wait_until("the stale rename", |app| {
        app.message.as_deref() == Some("Rename: the file changed meanwhile, nothing was renamed")
    });
    assert_eq!(fx.line(0), "xfn main() {");
    assert_eq!(fs::read_to_string(fx.path("b.rs")).unwrap(), "main\nkept  ");
    fx.ctrl('z');

    // F2 renames in open and unopened files, the unopened ones untidied.
    crate::settings::apply(crate::settings::Settings {
        trim_trailing_whitespace: true,
        insert_final_newline: true,
        ..Default::default()
    });
    fx.app.workspace.active_mut().unwrap().go_to(0, 4);
    fx.press(KeyCode::F(2));
    assert_eq!(fx.app.prompt.as_ref().unwrap().field.text, "main");
    fx.app.prompt.as_mut().unwrap().field = crate::field::Field::new("start");
    fx.press(KeyCode::Enter);
    fx.wait_until("the rename", |app| {
        app.message.as_deref() == Some("Renamed to 'start' in 2 files")
    });
    assert_eq!(fx.line(0), "fn start() {");
    assert_eq!(
        fs::read_to_string(fx.path("b.rs")).unwrap(),
        "start\nkept  "
    );
}

#[test]
fn a_signature_with_its_parameter_backwards_still_shows() {
    let mut fx = Fixture::new("signature-backwards", &[("a.rs", "add(1, 2)\n")]);
    fx.open("a.rs");
    fx.app.signature = Some(super::completion::SignatureHelp {
        path: fx.path("a.rs"),
        label: "fn add(a: i32, b: i32)".into(),
        active: Some(std::ops::Range { start: 15, end: 7 }),
        documentation: String::new(),
    });
    assert!(fx.screen().contains("fn add(a: i32, b: i32)"));
}

#[test]
fn the_lightbulb_waits_for_the_cursor_to_rest() {
    let text = "fn main() {\n    bad();\n    bad();\n}\n";
    let mut fx = Fixture::new("code-actions-rest", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        !app.lsp.diagnostics(&path).is_empty()
    });
    let asked = |fx: &Fixture| {
        fx.app
            .lsp
            .waiting(|r| matches!(r, crate::lsp::Request::CodeActions { pick: false, .. }))
    };

    // Passing lines, as a held arrow key does: nothing asked.
    for line in [0, 1, 2, 1] {
        fx.app.workspace.active_mut().unwrap().go_to(line, 4);
        fx.app.track_code_actions();
        assert!(!asked(&fx), "asked on the way past line {line}");
        assert!(
            fx.app
                .code_action_wait()
                .is_some_and(|wait| !wait.is_zero())
        );
    }

    // Resting: asked once, as the event loop fires it.
    std::thread::sleep(fx.app.code_action_wait().unwrap());
    fx.app.fire_due_timers();
    assert!(asked(&fx));
    assert!(fx.app.code_action_wait().is_none());
    fx.wait_until("the lightbulb", |app| app.lightbulb_shown());

    // Leaving the line hides it at once.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.app.track_code_actions();
    assert!(!fx.app.lightbulb_shown());
}

#[test]
fn the_lightbulb_asks_again_when_the_line_s_diagnostics_come() {
    let mut fx = Fixture::new(
        "code-actions-late",
        &[("a.rs", "fn main() {\n    bad();\n}\n")],
    )
    .with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    // Asked before the diagnostics came, as before a check finishes.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.app.track_code_actions();
    fx.app.ask_code_actions();
    assert!(fx.app.lsp.diagnostics(&path).is_empty());
    assert!(fx.app.code_action_wait().is_none());
    fx.wait_until("the diagnostics", |app| {
        !app.lsp.diagnostics(&path).is_empty()
    });

    // They came: asked again once the cursor rests, with them.
    fx.app.track_code_actions();
    assert!(fx.app.code_action_wait().is_some(), "asked again");
    fx.app.ask_code_actions();
    fx.wait_until("the lightbulb", |app| app.lightbulb_shown());
    // Unchanged since: not again.
    fx.app.track_code_actions();
    assert!(fx.app.code_action_wait().is_none());
}

#[test]
fn diagnostics_move_with_lines_added_above_until_new_ones_come() {
    let mut fx = Fixture::new(
        "diagnostics-follow",
        &[("a.rs", "fn main() {\n    bad();\n}\n")],
    )
    .with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        !app.lsp.diagnostics(&path).is_empty()
    });
    let lines = |fx: &Fixture| {
        fx.app
            .lsp
            .diagnostics(&fx.path("a.rs"))
            .iter()
            .map(|d| (d.start.0, d.end.0))
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&fx), [(1, 1)]);

    // Two lines opened above: moved with its line before the server says.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.press(KeyCode::Enter);
    fx.press(KeyCode::Enter);
    fx.app.sync_lsp();
    assert_eq!(lines(&fx), [(3, 3)], "followed at once");
    fx.wait_until("the server's", |app| {
        app.lsp.diagnostics(&path)[0].start.0 == 3
    });

    // Its line deleted whole: gone with it.
    fx.app.workspace.active_mut().unwrap().go_to(3, 0);
    fx.key(
        KeyCode::Char('k'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(!fx.text().contains("bad"), "{}", fx.text());
    fx.app.sync_lsp();
    assert_eq!(lines(&fx), []);
}

#[test]
fn code_actions_show_a_lightbulb_and_apply_as_one_step() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("code-actions", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 1
    });

    // A lightbulb where fixes exist, with a hover naming its key.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.app.track_code_actions();
    fx.app.ask_code_actions();
    fx.wait_until("the lightbulb", |app| app.lightbulb_shown());
    fx.draw();
    let bulb = fx.app.view.lightbulb.expect("drawn");
    assert_eq!(
        fx.cell_at(bulb.as_position()).symbol(),
        fx.app.icons.lightbulb()
    );
    let tip = fx.hover_lines(bulb.as_position());
    assert_eq!(tip, ["Show Code Actions (Ctrl+.)"]);
    fx.app.hover = None;

    // Ctrl+. lists them: preferred fix first, disabled ones hidden.
    fx.key(KeyCode::Char('.'), KeyModifiers::CONTROL);
    fx.wait_until("the actions", |app| app.menu.is_some());
    let titles: Vec<&str> = fx
        .app
        .code_action_choices
        .iter()
        .map(|c| c.title.as_str())
        .collect();
    assert_eq!(titles, ["Replace with good", "Mark the line"]);
    let screen = fx.screen();
    assert!(screen.contains("Replace with good"), "{screen}");
    assert!(!screen.contains("Not here"));

    // Enter applies; one undo reverts.
    fx.press(KeyCode::Enter);
    assert!(fx.app.menu.is_none());
    assert_eq!(fx.line(1), "    good();");
    assert!(!fx.app.lightbulb_shown(), "the text changed");
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(fx.line(1), "    bad();");

    // Lightbulb click lists them too; a command's edit comes back from the
    // server.
    fx.app.sync_lsp();
    fx.app.track_code_actions();
    fx.app.ask_code_actions();
    fx.wait_until("the lightbulb again", |app| app.lightbulb_shown());
    fx.draw();
    let bulb = fx.app.view.lightbulb.expect("drawn");
    fx.click(bulb.as_position());
    fx.wait_until("the actions", |app| app.menu.is_some());
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    fx.wait_until("the server's edit", |app| {
        let ed = app.workspace.active().unwrap();
        ed.buffer.line_chars(1).collect::<String>() == "// marked"
    });
    assert_eq!(fx.line(2), "    bad();");
    assert_eq!(fx.app.message.as_deref(), Some("Mark"));

    // None: no lightbulb, and Ctrl+. says so.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.app.sync_lsp();
    fx.app.track_code_actions();
    fx.app.ask_code_actions();
    fx.draw();
    assert!(fx.app.view.lightbulb.is_none());
    fx.key(KeyCode::Char('.'), KeyModifiers::CONTROL);
    fx.wait_until("the answer", |app| {
        app.message.as_deref() == Some("No code actions available")
    });
    assert!(fx.app.menu.is_none());
}

#[test]
fn inlay_hints_go_between_the_text_out_of_the_cursors_way() {
    let text = "fn main() {\n    let x = add(1, 2);\n    let y = 3;\n}\n";
    let mut fx = Fixture::new("inlay-hints", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the hints", |app| app.inlay_hints.contains_key(&path));

    // Faded hints: a type, a padded parameter name.
    let screen = fx.screen();
    assert!(screen.contains("   let x: i32 = add(a: 1, 2);"), "{screen}");
    assert!(screen.contains("   let y: i32 = 3;"));
    let text_area = fx.app.view.editor_text;
    let y = text_area.y + 1;
    let hint = Position::new(text_area.x + 9, y);
    assert_eq!(fx.cell_at(hint).symbol(), ":");
    assert_ne!(
        fx.cell_at(hint).bg,
        fx.cell_at(Position::new(text_area.x + 8, y)).bg
    );

    // The cursor at a hint's char is before it; past it, after.
    fx.app.workspace.active_mut().unwrap().go_to(1, 9);
    fx.draw();
    assert_eq!(fx.terminal.get_cursor_position().unwrap(), hint);
    fx.app.workspace.active_mut().unwrap().go_to(1, 10);
    fx.draw();
    let after = Position::new(text_area.x + 15, y);
    assert_eq!(fx.terminal.get_cursor_position().unwrap(), after);

    // Clicking a hint goes to its char; after it, to the text.
    fx.click(Position::new(text_area.x + 12, y));
    assert_eq!(fx.cursor(), (1, 9));
    fx.click(Position::new(text_area.x + 17, y));
    assert_eq!(fx.cursor(), (1, 12), "the `a` of `add`");

    // Editing hides the line's hints until new ones arrive; others stay.
    fx.app.workspace.active_mut().unwrap().go_to(1, 9);
    fx.type_text("z");
    let screen = fx.screen();
    assert!(screen.contains("   let xz = add(1, 2);"), "{screen}");
    assert!(screen.contains("   let y: i32 = 3;"));
    fx.app.sync_lsp();
    fx.wait_until("the new hints", |app| {
        let ed = app.workspace.active().unwrap();
        crate::app::hints_for(&app.inlay_hints, ed).is_some_and(|(_, skip)| skip.is_none())
    });
    assert!(fx.screen().contains("   let xz: i32 = add(a: 1, 2);"));

    // Off: none.
    fx.app
        .set_setting("editor.inlayHints.enabled", Some("off".into()));
    let screen = fx.screen();
    assert!(screen.contains("   let xz = add(1, 2);"), "{screen}");
    assert!(screen.contains("   let y = 3;"));
}

#[test]
fn inlay_hints_come_again_when_the_server_says_they_changed() {
    // Mock still loading: no hints, then a refresh.
    let text = "fn main() {\n    let x = 1; // loading\n}\n";
    let mut fx = Fixture::new("inlay-refresh", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the hints after the refresh", |app| {
        let ed = app.workspace.active().unwrap();
        app.inlay_hints.contains_key(&path)
            && crate::app::hints_for(&app.inlay_hints, ed).is_some_and(|(h, _)| !h.is_empty())
    });
    assert!(fx.screen().contains("   let x: i32 = 1; // loading"));
}

#[test]
fn symbols_make_the_breadcrumbs_the_outline_and_go_to_symbol() {
    let text = "struct Point {\n    x: i32,\n    y: i32,\n}\n\nfn main() {\n    let p = 1;\n}\n";
    let mut fx = Fixture::new("lsp-symbols", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols", |app| app.doc_symbols(&path).is_some());

    // Breadcrumbs include symbols at the cursor.
    fx.app.workspace.active_mut().unwrap().go_to(2, 6);
    let screen = fx.screen();
    assert!(screen.contains("a.rs › S Point › · y"), "{screen}");

    // Outline: tree with the cursor's symbol selected; Enter goes.
    fx.app.run_command(Command::ShowOutline);
    let screen = fx.screen();
    assert!(screen.contains(" OUTLINE"), "{screen}");
    assert!(screen.contains("S Point"));
    assert!(screen.contains("  · x i32"));
    assert!(screen.contains("f main fn main()"));
    assert_eq!(fx.app.outline.selected, 2);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 5, col: 3 }
    );

    // Ctrl+Shift+O: filtered symbols.
    fx.key(
        KeyCode::Char('O'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let labels = |fx: &Fixture| -> Vec<String> {
        fx.app
            .quick
            .as_ref()
            .unwrap()
            .items
            .iter()
            .map(|i| i.label.clone())
            .collect()
    };
    assert_eq!(labels(&fx), ["Point", "x", "y", "main"]);
    fx.type_text("y");
    assert_eq!(labels(&fx), ["y"]);
    assert!(fx.screen().contains("field  i32"));
    fx.press(KeyCode::Enter);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 2, col: 4 }
    );

    // Edits refresh; clicking a symbol crumb goes there.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.type_text("w");
    fx.app.sync_lsp();
    fx.wait_until("the new symbols", |app| {
        let list = app.doc_symbols(&path).unwrap();
        list[0].children[0].name == "wx"
    });
    let screen = fx.screen();
    let crumb = find_on(&screen, "S Point").expect(&screen);
    fx.click(crumb);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor(),
        crate::editor::Position { line: 0, col: 7 }
    );
}

#[test]
fn folding_by_the_servers_ranges_chevrons_and_keys() {
    let text = "// one\n// two\nfn main() {\n    a();\n    b();\n}\nfn rest() {\n    c();\n}\n";
    let mut fx = Fixture::new("lsp-folding", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the folding ranges", |app| {
        let ed = app.workspace.active().unwrap();
        ed.fold_ranges_revision() == Some(ed.buffer.revision())
    });
    let _ = &path;
    // The comment folds by the server's range only.
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.fold_range(0), Some(1));
    assert_eq!(ed.fold_range(2), Some(4));

    // Chevrons per region; clicking folds with `⋯`.
    let screen = fx.screen();
    let row = find_on(&screen, "fn main() {").expect(&screen);
    let chevron = Position::new(row.x - 2, row.y);
    assert_eq!(fx.cell_at(chevron).symbol(), "▾", "{screen}");
    fx.click(chevron);
    let screen = fx.screen();
    assert!(screen.contains("fn main() { ⋯ "), "{screen}");
    assert!(!screen.contains("a();"));
    assert!(screen.contains("  6 "), "{screen}");
    assert_eq!(fx.cell_at(chevron).symbol(), "▸");
    // Down skips hidden lines.
    fx.app.workspace.active_mut().unwrap().go_to(2, 0);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 5);
    fx.click(chevron);
    assert!(fx.screen().contains("a();"));

    // Ctrl+K Ctrl+0 / Ctrl+J fold and unfold all; Ctrl+Shift+[ / ] at the
    // cursor.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('0'));
    let screen = fx.screen();
    assert!(
        screen.contains("// one ⋯") && screen.contains("fn rest() { ⋯"),
        "{screen}"
    );
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('j'), KeyModifiers::CONTROL);
    assert!(!fx.screen().contains('⋯'));
    fx.app.workspace.active_mut().unwrap().go_to(7, 2);
    fx.key(
        KeyCode::Char('['),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 6);
    assert!(fx.screen().contains("fn rest() { ⋯"));
    fx.key(
        KeyCode::Char(']'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(!fx.screen().contains('⋯'));
}

#[test]
fn user_snippets_suggest_expand_and_take_tab_between_stops() {
    let mut fx = Fixture::new("snippets", &[("a.rs", "fn main() {\n    \n}\n")]);
    let dir = fx.root.join("config-snippets");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("rust.json"),
        r#"{
            // Comments are fine.
            "For loop": {
                "prefix": "forr",
                "body": ["for ${1:item} in ${2:list} {", "\t$1$0", "}"],
                "description": "A for loop"
            },
            "Pick": {"prefix": "pick", "body": "${1|one,two,three|} = $TM_FILENAME_BASE"}
        }"#,
    )
    .unwrap();
    crate::snippet::TEST_DIR.with(|d| *d.borrow_mut() = Some(dir.clone()));
    fx.open("a.rs");

    // No server: the prefix suggests the snippet.
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.type_text("fo");
    let screen = fx.screen();
    assert!(
        screen.contains("forr") && screen.contains("A for loop"),
        "{screen}"
    );
    fx.press(KeyCode::Enter);
    // Indented like the line with the file's four spaces; first placeholder
    // selected, mirror filled.
    assert_eq!(fx.line(1), "    for item in list {");
    assert_eq!(fx.line(2), "        item");
    assert_eq!(fx.line(3), "    }");
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.selected_text().as_deref(), Some("item"));
    fx.type_text("x");
    assert_eq!(fx.line(2), "        x");
    fx.press(KeyCode::Tab);
    assert_eq!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .selected_text()
            .as_deref(),
        Some("list")
    );
    fx.key(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .selected_text()
            .as_deref(),
        Some("x")
    );
    fx.press(KeyCode::Tab);
    fx.press(KeyCode::Tab);
    // At the end, Tab indents again.
    let cursor = fx.app.workspace.active().unwrap().cursor();
    assert_eq!((cursor.line, cursor.col), (2, 9));
    assert!(!fx.app.workspace.active().unwrap().in_snippet());

    // Insert Snippet: choices shown, variables filled.
    fx.app.workspace.active_mut().unwrap().go_to(5, 0);
    fx.app.run_command(Command::InsertSnippet);
    let labels: Vec<String> = fx
        .app
        .quick
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(labels, ["For loop", "Pick"]);
    fx.type_text("pick");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.line(5), "one = a");
    assert!(fx.app.completion.is_some(), "the choices");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.line(5), "two = a");

    // Configure Snippets opens the language file.
    fx.app.run_command(Command::ConfigureSnippets);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.path(), Some(dir.join("rust.json").as_path()));
    crate::snippet::TEST_DIR.with(|d| *d.borrow_mut() = None);
}

#[test]
fn the_problems_view_filters_by_typing_and_by_severity() {
    let text = "fn main() {\n    bad();\n    meh(1);\n    meh(2);\n}\n";
    let mut fx = Fixture::new("problems-filter", &[("a.rs", text)]).with_mock_lsp();
    fx.resize(110, 30);
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 3
    });
    fx.app.run_command(Command::ToggleProblems);
    let shown = |fx: &mut Fixture| -> Vec<String> {
        fx.draw();
        fx.app
            .problem_rows()
            .iter()
            .filter_map(|row| match row {
                crate::app::ProblemRow::Problem { diagnostic, .. } => {
                    Some(diagnostic.message.clone())
                }
                crate::app::ProblemRow::File { .. } => None,
            })
            .collect()
    };
    assert_eq!(shown(&mut fx), ["bad call", "meh value", "meh value"]);
    assert!(fx.screen().contains("Filter (Ctrl+F)"));

    // Typing filters, with counts.
    fx.type_text("meh");
    assert_eq!(shown(&mut fx), ["meh value", "meh value"]);
    let screen = fx.screen();
    assert!(screen.contains(" 2 "), "{screen}");
    // `!word` excludes; source and file match too.
    fx.press(KeyCode::Esc);
    assert!(fx.app.panel.problem_filter.text.is_empty(), "Esc clears it");
    fx.type_text("!meh");
    assert_eq!(shown(&mut fx), ["bad call"]);
    fx.press(KeyCode::Esc);
    fx.key(KeyCode::Char('f'), KeyModifiers::CONTROL);
    fx.type_text("a.rs mock");
    assert_eq!(shown(&mut fx).len(), 3, "the file and the source");
    fx.type_text(" none");
    assert!(shown(&mut fx).is_empty());
    assert!(
        fx.screen()
            .contains("No results found with provided filter criteria.")
    );
    fx.press(KeyCode::Esc);
    assert_eq!(fx.app.focus, Focus::Terminal, "Esc in the filter stays");

    // Alt+W hides warnings; the errors toggle hides errors.
    fx.key(KeyCode::Char('w'), KeyModifiers::ALT);
    assert_eq!(shown(&mut fx), ["bad call"]);
    let toggle = fx
        .app
        .view
        .panel_buttons
        .iter()
        .find(|(_, b)| *b == crate::app::PanelButton::Severity(0))
        .unwrap()
        .0;
    fx.click(Position::new(toggle.x + 1, toggle.y));
    assert!(shown(&mut fx).is_empty());
    fx.key(KeyCode::Char('e'), KeyModifiers::ALT);
    fx.key(KeyCode::Char('w'), KeyModifiers::ALT);
    assert_eq!(shown(&mut fx).len(), 3);
}

#[test]
fn the_wheel_scrolls_the_problems_view() {
    let text: String = (0..60).map(|n| format!("meh({n});\n")).collect();
    let mut fx = Fixture::new("problems-wheel", &[("a.rs", &text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 60
    });
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let panel = fx.app.view.panel;
    let inside = Position::new(panel.x + 2, panel.bottom() - 2);
    fx.mouse(MouseEventKind::ScrollDown, inside);
    fx.mouse(MouseEventKind::ScrollDown, inside);
    fx.draw();
    assert_eq!(fx.app.panel.problem_scroll, 6);
    fx.mouse(MouseEventKind::ScrollUp, inside);
    fx.draw();
    assert_eq!(fx.app.panel.problem_scroll, 3);
    // A key brings the selection back into view.
    fx.press(KeyCode::Home);
    fx.draw();
    assert_eq!(fx.app.panel.problem_scroll, 0);
}

#[test]
fn the_outline_sorts_and_follows_the_cursor_or_not() {
    let text = "struct Point {\n    x: i32,\n    y: i32,\n}\n\nfn main() {\n    let p = 1;\n}\n";
    let mut fx = Fixture::new("outline-sort", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols", |app| app.doc_symbols(&path).is_some());
    fx.app.run_command(Command::ShowOutline);
    let names = |fx: &mut Fixture| -> Vec<String> {
        fx.draw();
        fx.app
            .outline_rows()
            .iter()
            .map(|(_, s)| s.name.clone())
            .collect()
    };
    assert_eq!(names(&mut fx), ["Point", "x", "y", "main"]);
    assert!(fx.screen().contains("⇅ Position"));

    // By name (case-insensitive); by kind (function before struct).
    fx.app.run_command(Command::OutlineSortByName);
    assert_eq!(names(&mut fx), ["main", "Point", "x", "y"]);
    fx.app.run_command(Command::OutlineSortByCategory);
    assert_eq!(names(&mut fx), ["main", "Point", "x", "y"]);
    // The header button cycles.
    let screen = fx.screen();
    let button = find_on(&screen, "⇅ Category").expect(&screen);
    fx.click(button);
    assert_eq!(fx.app.outline.sort, crate::app::OutlineSort::Position);
    assert_eq!(names(&mut fx), ["Point", "x", "y", "main"]);

    // Follow cursor on and off.
    fx.app.focus = Focus::Editor;
    fx.app.workspace.active_mut().unwrap().go_to(6, 4);
    fx.draw();
    assert_eq!(fx.app.outline.selected, 3, "main");
    fx.app.run_command(Command::OutlineFollowCursor);
    fx.app.workspace.active_mut().unwrap().go_to(1, 4);
    fx.draw();
    assert_eq!(fx.app.outline.selected, 3, "left where it was");

    // Saved in the session.
    fx.app.run_command(Command::OutlineSortByName);
    let session = fx.app.session();
    assert_eq!(session.outline_follow_cursor, Some(false));
    assert_eq!(session.outline_sort, "name");
}

#[test]
fn a_problems_menu_goes_to_it_and_copies_its_message() {
    let text = "fn main() {\n    bad();\n    meh(1);\n}\n";
    let mut fx = Fixture::new("problem-menu", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the diagnostics", |app| {
        app.lsp.diagnostics(&path).len() == 2
    });
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let row = |fx: &Fixture, index: usize| {
        let (rect, _) = *fx
            .app
            .view
            .problem_rows
            .iter()
            .find(|(_, i)| *i == index)
            .unwrap();
        Position::new(rect.x + 4, rect.y)
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Right click selects without opening.
    let meh = row(&fx, 1);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), meh);
    assert_eq!(fx.app.panel.problem_selected, 1);
    assert_eq!(fx.app.focus, Focus::Terminal);
    choose(&mut fx, "Copy Message");
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "meh value");

    let bad = row(&fx, 0);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), bad);
    choose(&mut fx, "Go to Problem");
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(fx.cursor().0, 1);

    // Shift+F10; Ctrl+C copies too.
    fx.app.run_command(Command::ToggleProblems);
    fx.press(KeyCode::Down);
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.is_some());
    fx.press(KeyCode::Esc);
    fx.app.clipboard.copy(crate::clipboard::Clip {
        text: String::new(),
        linewise: false,
    });
    fx.key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "meh value");
}

#[test]
fn definitions_and_references_peek_under_the_line() {
    let text = "fn main() {\n    bad();\n    meh(1, 2);\n}\n";
    let mut fx = Fixture::new("lsp-peek", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    fx.app.sync_lsp();
    fx.app.workspace.active_mut().unwrap().go_to(2, 4);
    let at_meh = crate::editor::Position { line: 2, col: 4 };

    // Alt+F12: the definition in a box under the line; the cursor stays.
    fx.key(KeyCode::F(12), KeyModifiers::ALT);
    fx.wait_until("the definition", |app| app.location_peek.is_some());
    let screen = fx.screen();
    let title = find_on(&screen, "a.rs:1 · Definition").expect(&screen);
    let meh = find_on(&screen, "meh(1, 2);").unwrap();
    assert_eq!(title.y, meh.y + 1, "right under the line: {screen}");
    let line = screen.lines().nth(title.y as usize + 1).unwrap();
    assert!(line.contains("1  fn main() {"), "{line}");
    assert_eq!(fx.app.workspace.active().unwrap().cursor(), at_meh);
    // The symbol is marked.
    let x = line[..line.find("main").unwrap()].chars().count();
    let main = Position::new(x as u16, title.y + 1);
    assert_ne!(fx.cell_at(main).bg, crate::theme::palette().bg);
    fx.press(KeyCode::Esc);
    assert!(fx.app.location_peek.is_none());
    assert!(!fx.screen().contains("Definition"));
    assert_eq!(fx.app.workspace.active().unwrap().cursor(), at_meh);

    // Shift+F12: the references, the one asked from selected, listed beside
    // (with room).
    fx.resize(140, 30);
    fx.key(KeyCode::F(12), KeyModifiers::SHIFT);
    fx.wait_until("the references", |app| app.location_peek.is_some());
    let screen = fx.screen();
    assert!(screen.contains("a.rs:3 · References (2 of 2)"), "{screen}");
    assert!(screen.contains("a.rs:1 fn main() {"), "the list: {screen}");
    fx.press(KeyCode::Up);
    assert!(fx.screen().contains("a.rs:1 · References (1 of 2)"));
    // Another key closes it and goes on.
    fx.press(KeyCode::Right);
    assert!(fx.app.location_peek.is_none());
    assert_eq!(fx.app.workspace.active().unwrap().cursor().col, 5);

    // A click on the code goes there.
    fx.key(KeyCode::F(12), KeyModifiers::SHIFT);
    fx.wait_until("the references", |app| app.location_peek.is_some());
    fx.press(KeyCode::Up);
    fx.draw();
    let (code, _) = *fx
        .app
        .view
        .location_peek_hits
        .iter()
        .find(|(_, hit)| *hit == PeekHit::Code)
        .unwrap();
    fx.click(Position::new(code.x + 4, code.y));
    assert!(fx.app.location_peek.is_none());
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.cursor().line, 0);
    assert_eq!(ed.selected_text().as_deref(), Some("main"));
}

#[test]
fn the_call_hierarchy_peeks_callers_and_calls_a_level_at_a_time() {
    let text = "fn main() {\n    helper();\n    helper();\n}\nfn helper() {\n    leaf();\n    helper();\n}\nfn leaf() {}\nfn other() {\n    main();\n}\n";
    let mut fx = Fixture::new("lsp-calls", &[("a.rs", text)]).with_mock_lsp();
    fx.resize(140, 30);
    fx.open("a.rs");
    fx.app.sync_lsp();
    let calls_key = |fx: &mut Fixture| {
        fx.key(KeyCode::Char('H'), KeyModifiers::SHIFT | KeyModifiers::ALT);
    };
    let loaded = |app: &App| {
        app.location_peek
            .as_ref()
            .and_then(|peek| peek.calls.as_ref())
            .is_some_and(|tree| matches!(tree.children, Children::Loaded(_)))
    };

    // Nothing to ask about.
    fx.app.workspace.active_mut().unwrap().go_to(3, 0);
    calls_key(&mut fx);
    fx.wait_until("the answer", |app| app.message.is_some());
    assert_eq!(fx.app.message.as_deref(), Some("No call hierarchy found"));
    assert!(fx.app.location_peek.is_none());

    // Shift+Alt+H on `helper`: its callers, one row a function, the first
    // call's code beside.
    fx.app.workspace.active_mut().unwrap().go_to(4, 4);
    calls_key(&mut fx);
    fx.wait_until("the callers", loaded);
    let screen = fx.screen();
    assert!(
        screen.contains("a.rs:2 · Callers of helper (2)"),
        "{screen}"
    );
    assert!(screen.contains("main  a.rs:2 ×2"), "two calls: {screen}");
    assert!(screen.contains("helper  a.rs:7"), "{screen}");
    assert!(
        screen.contains("2      helper();"),
        "the call's code: {screen}"
    );
    fx.press(KeyCode::Down);
    assert!(fx.screen().contains("a.rs:7 · Callers of helper"));

    // Right opens `main`, asking for its callers; Left closes it.
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Right);
    fx.wait_until("main's callers", |app| {
        let tree = app.location_peek.as_ref().unwrap().calls.as_ref().unwrap();
        matches!(tree.node(&[0]).unwrap().children, Children::Loaded(_))
    });
    let screen = fx.screen();
    let main = find_on(&screen, "main  a.rs:2").expect(&screen);
    let other = find_on(&screen, "other  a.rs:11").expect(&screen);
    assert_eq!(
        (other.y, other.x),
        (main.y + 1, main.x + 2),
        "under it: {screen}"
    );
    fx.press(KeyCode::Left);
    assert!(!fx.screen().contains("other  a.rs:11"));
    // A chevron click opens it again, already known.
    fx.draw();
    let (chevron, _) = *fx
        .app
        .view
        .location_peek_hits
        .iter()
        .find(|(_, hit)| *hit == PeekHit::Chevron(0))
        .unwrap();
    fx.click(Position::new(chevron.x, chevron.y));
    assert!(fx.screen().contains("other  a.rs:11"));

    // Enter goes to the call.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.location_peek.is_none());
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.cursor().line, 10);
    assert_eq!(ed.selected_text().as_deref(), Some("main"));

    // Shift+Alt+H again turns to the calls it makes; an answer for the
    // callers, late, is dropped.
    fx.app.workspace.active_mut().unwrap().go_to(4, 4);
    calls_key(&mut fx);
    fx.wait_until("the callers", loaded);
    let callers = fx
        .app
        .location_peek
        .as_ref()
        .unwrap()
        .calls
        .as_ref()
        .unwrap()
        .generation;
    calls_key(&mut fx);
    fx.wait_until("the calls", loaded);
    let screen = fx.screen();
    assert!(screen.contains("Calls from helper (2)"), "{screen}");
    assert!(screen.contains("helper  a.rs:7"), "{screen}");
    assert!(screen.contains("leaf  a.rs:6"), "{screen}");
    let late = serde_json::json!([]);
    fx.app.calls_came(
        Vec::new(),
        false,
        callers,
        &late,
        crate::lsp::PosEncoding::default(),
    );
    assert!(fx.screen().contains("Calls from helper (2)"));

    fx.press(KeyCode::Esc);
    assert!(fx.app.location_peek.is_none());
    assert!(!fx.screen().contains("Calls from"));
}

/// The style of char `col` on `line` of the active file, as drawn.
fn drawn_style(fx: &Fixture, line: usize, col: usize) -> ratatui::style::Style {
    let ed = fx.app.workspace.active().unwrap();
    let mut at = 0;
    for run in ed.line_runs(line).iter() {
        if col < at + run.len {
            return run.style;
        }
        at += run.len;
    }
    ratatui::style::Style::new()
}

fn underlined(style: ratatui::style::Style) -> bool {
    style
        .add_modifier
        .contains(ratatui::style::Modifier::UNDERLINED)
}

/// `editor.semanticHighlighting.enabled`, off by default.
fn semantic_highlighting(on: bool) {
    settings::apply(settings::Settings {
        semantic_highlighting: on,
        ..Default::default()
    });
}

#[test]
fn semantic_tokens_style_names_over_the_grammar() {
    let text = "trait Shape {}\nfn area<'a>(s: &'a str) {\n    let mut total = 1;\n    let s = \"😀\"; let mut y = 2;\n    println!(\"{total}\");\n    unsafe_call();\n    total = y;\n}\n";
    let mut fx = Fixture::new("lsp-semantic", &[("a.rs", text)]).with_mock_lsp();
    semantic_highlighting(true);
    fx.open("a.rs");
    fx.app.sync_lsp();
    let tokens_for_now = |app: &App| {
        let ed = app.workspace.active().unwrap();
        ed.semantic_revision() == Some(ed.buffer.revision())
    };
    fx.wait_until("the tokens", tokens_for_now);
    let p = crate::theme::palette();
    let screen = fx.screen();
    let cell = |fx: &Fixture, needle: &str| {
        let at = find_on(&screen, needle).expect(needle);
        fx.cell_at(at)
    };
    // A mutable variable, underlined; a macro bold in the function color; a
    // trait underlined; an unsafe call in the error color.
    assert!(
        cell(&fx, "total = 1")
            .modifier
            .contains(Modifier::UNDERLINED)
    );
    let println = cell(&fx, "println!");
    assert_eq!(println.fg, p.function);
    assert!(println.modifier.contains(Modifier::BOLD));
    assert!(cell(&fx, "Shape").modifier.contains(Modifier::UNDERLINED));
    let unsafe_call = cell(&fx, "unsafe_call");
    assert_eq!(unsafe_call.fg, p.error);
    assert!(unsafe_call.modifier.contains(Modifier::BOLD));
    // After an emoji (two UTF-16 units, one char).
    let y = text.lines().nth(3).unwrap().find("mut y").unwrap();
    let y = text.lines().nth(3).unwrap()[..y + 4].chars().count();
    assert!(underlined(drawn_style(&fx, 3, y)), "y");
    assert!(!underlined(drawn_style(&fx, 3, y - 2)), "not before it");
    // A lifetime: the keyword color, italic.
    let lifetime = drawn_style(&fx, 1, 8);
    assert_eq!(lifetime.fg, Some(p.keyword));
    assert!(lifetime.add_modifier.contains(Modifier::ITALIC));

    // Typing on a line drops its tokens until new ones come; the others stay.
    fx.app.workspace.active_mut().unwrap().go_to(2, 22);
    fx.press(KeyCode::Char(' '));
    fx.draw();
    assert!(!underlined(drawn_style(&fx, 2, 12)), "the edited line");
    assert!(underlined(drawn_style(&fx, 6, 4)), "another line");
    fx.app.sync_lsp();
    fx.wait_until("new tokens", tokens_for_now);
    assert!(underlined(drawn_style(&fx, 2, 12)));

    // Turned off: the grammar's colors alone.
    semantic_highlighting(false);
    assert!(!underlined(drawn_style(&fx, 2, 12)));
    fx.app.sync_lsp();
    assert_eq!(fx.app.workspace.active().unwrap().semantic_revision(), None);
    semantic_highlighting(true);
    fx.app.sync_lsp();
    fx.wait_until("the tokens again", tokens_for_now);
    assert!(underlined(drawn_style(&fx, 2, 12)));
    settings::apply(settings::Settings::default());
}

#[test]
fn semantic_tokens_are_not_asked_for_by_default() {
    let text = "fn main() {\n    let mut x = 1;\n}\n";
    let mut fx = Fixture::new("lsp-semantic-off", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    fx.app.sync_lsp();
    // Something asked after them answers, so the tokens would have come.
    fx.app.workspace.active_mut().unwrap().go_to(1, 12);
    fx.key(KeyCode::F(12), KeyModifiers::ALT);
    fx.wait_until("the definition", |app| app.location_peek.is_some());
    assert_eq!(fx.app.workspace.active().unwrap().semantic_revision(), None);
    assert!(!underlined(drawn_style(&fx, 1, 12)));
}

#[test]
fn semantic_tokens_come_again_when_the_server_says_they_changed() {
    let text = "// loading\nfn main() {\n    let mut x = 1;\n    x = 2;\n}\n";
    let mut fx = Fixture::new("lsp-semantic-refresh", &[("a.rs", text)]).with_mock_lsp();
    semantic_highlighting(true);
    fx.open("a.rs");
    fx.app.sync_lsp();
    // None at first, then a refresh asks again.
    fx.wait_until("the tokens after the refresh", |app| {
        let ed = app.workspace.active().unwrap();
        ed.line_runs(2)
            .iter()
            .any(|run| run.style.add_modifier.contains(Modifier::UNDERLINED))
    });
    settings::apply(settings::Settings::default());
}

#[test]
fn selection_expands_and_shrinks_with_the_servers_ranges() {
    let text = "fn main() {\n    ok(1, 2);\n}\n";
    let mut fx = Fixture::new("smart-select", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| {
        app.lsp.diagnostics(&path).is_empty() && app.lsp.active()
    });
    fx.app.workspace.active_mut().unwrap().go_to(1, 5);
    let expand = |fx: &mut Fixture| {
        fx.key(KeyCode::Right, KeyModifiers::SHIFT | KeyModifiers::ALT);
        fx.app.workspace.active().unwrap().selected_text().unwrap()
    };

    // The word at once; the server's ranges, asked there, come after.
    assert_eq!(expand(&mut fx), "ok");
    fx.wait_until("the selection ranges", |app| {
        let ed = app.workspace.active().unwrap();
        !ed.wants_server_selection(ed.expand_origin())
    });
    assert_eq!(expand(&mut fx), "ok(1, 2);");
    // The server's whole line, indentation and all.
    assert_eq!(expand(&mut fx), "    ok(1, 2);");
    assert_eq!(expand(&mut fx), "\n    ok(1, 2);\n");
    assert_eq!(expand(&mut fx), "{\n    ok(1, 2);\n}");
    assert_eq!(expand(&mut fx), "fn main() {\n    ok(1, 2);\n}");

    fx.key(KeyCode::Left, KeyModifiers::SHIFT | KeyModifiers::ALT);
    fx.key(KeyCode::Left, KeyModifiers::SHIFT | KeyModifiers::ALT);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.selected_text().unwrap(), "\n    ok(1, 2);\n");

    // From the palette too.
    fx.app.run_command(Command::ShrinkSelection);
    fx.app.run_command(Command::ShrinkSelection);
    fx.app.run_command(Command::ShrinkSelection);
    fx.app.run_command(Command::ShrinkSelection);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!((ed.selected_text(), ed.cursor().line), (None, 1));
    fx.app.run_command(Command::ExpandSelection);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.selected_text().as_deref(), Some("ok"));
}

#[test]
fn color_literals_get_a_swatch_before_them() {
    let text = "{\n  \"bg\": \"#ff0000\", \"fg\": rgba(0, 0, 255, 0.5)\n}\n";
    let mut fx = Fixture::new("swatches", &[("theme.json", text)]);
    fx.open("theme.json");
    let screen = fx.screen();
    // The text moves two cells right of each swatch.
    let hash = find_on(&screen, "#ff0000").expect(&screen);
    let swatch = fx.cell_at(Position::new(hash.x - 2, hash.y));
    assert_eq!(swatch.bg, Color::Rgb(255, 0, 0));
    assert_eq!(swatch.symbol(), " ");
    assert!(screen.contains("\"  #ff0000\""), "{screen}");
    // Half alpha: blended with the background.
    let rgba = find_on(&screen, "rgba(").expect(&screen);
    let bg = crate::theme::palette().bg;
    assert_eq!(
        fx.cell_at(Position::new(rgba.x - 2, rgba.y)).bg,
        crate::theme::lerp(bg, Color::Rgb(0, 0, 255), 128.0 / 255.0)
    );
    // Clicks map past them: on `#`, the cursor goes before it.
    fx.click(hash);
    assert_eq!(fx.cursor(), (1, 9));

    // editor.colorDecorators off: none.
    let mut off = (*crate::settings::current()).clone();
    off.color_decorators = false;
    crate::settings::apply(off);
    let screen = fx.screen();
    assert!(screen.contains("\"#ff0000\""), "{screen}");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn the_servers_colors_get_swatches_too() {
    let text = "fn main() {\n    paint(RED);\n}\n";
    let mut fx = Fixture::new("server-colors", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the colors", |app| {
        app.document_colors.get(&path).is_some_and(|_| {
            !crate::app::colors_for(&app.document_colors, app.workspace.active().unwrap())
                .is_empty()
        })
    });
    let screen = fx.screen();
    let red = find_on(&screen, "RED").expect(&screen);
    assert_eq!(
        fx.cell_at(Position::new(red.x - 2, red.y)).bg,
        Color::Rgb(255, 0, 0)
    );
}

#[test]
fn kitty_safe_alternatives_to_ctrl_shift_keys() {
    let text = "fn main() {\n    add(1, 2); add(3, 4);\n}\n";
    let mut fx = Fixture::new("kitty-keys", &[("a.rs", text)]).with_mock_lsp();
    fx.app.keyboard_enhanced = true;
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| {
        app.lsp.diagnostics(&path).is_empty() && app.lsp.active()
    });
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let editor = |fx: &mut Fixture, line, col| {
        fx.app.focus = Focus::Editor;
        fx.app.workspace.active_mut().unwrap().go_to(line, col);
    };

    // Ctrl+Alt+E: the Explorer.
    fx.key(KeyCode::Char('e'), ctrl_alt);
    assert_eq!(
        (fx.app.sidebar_view, fx.app.focus),
        (Activity::Explorer, Focus::Sidebar)
    );

    // Ctrl+Alt+P: the palette.
    fx.key(KeyCode::Char('p'), ctrl_alt);
    assert_eq!(fx.app.quick.as_ref().unwrap().field.text, ">");
    fx.press(KeyCode::Esc);

    // Ctrl+K F: Find in Files.
    fx.ctrl('k');
    fx.press(KeyCode::Char('f'));
    assert_eq!(
        (fx.app.sidebar_view, fx.app.focus),
        (Activity::Search, Focus::Sidebar)
    );
    // Ctrl+Alt+G: Source Control.
    fx.key(KeyCode::Char('g'), ctrl_alt);
    assert_eq!(fx.app.sidebar_view, Activity::SourceControl);
    // Ctrl+Alt+O: Go to Symbol.
    editor(&mut fx, 0, 0);
    fx.key(KeyCode::Char('o'), ctrl_alt);
    assert_eq!(fx.app.quick.as_ref().unwrap().field.text, "@");
    fx.press(KeyCode::Esc);

    // Ctrl+F2: every `add`.
    editor(&mut fx, 1, 5);
    fx.key(KeyCode::F(2), KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.active().unwrap().carets().len(), 1);
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);

    // Ctrl+Alt+[ / ]: fold, unfold.
    editor(&mut fx, 1, 0);
    fx.key(KeyCode::Char('['), ctrl_alt);
    assert!(fx.app.workspace.active().unwrap().is_folded(0));
    fx.key(KeyCode::Char(']'), ctrl_alt);
    assert!(!fx.app.workspace.active().unwrap().is_folded(0));

    // Ctrl+Alt+Space: the signature, and Ctrl+Shift+Space too (both went
    // to the terminal under kitty's protocol before).
    for mods in [ctrl_alt, KeyModifiers::CONTROL | KeyModifiers::SHIFT] {
        editor(&mut fx, 1, 8);
        fx.key(KeyCode::Char(' '), mods);
        fx.wait_until("the signature", |app| app.signature.is_some());
        assert!(!fx.app.panel.visible);
        fx.press(KeyCode::Esc);
    }
    // Ctrl+Space suggests; the panel stays as it was.
    editor(&mut fx, 1, 5);
    fx.key(KeyCode::Char(' '), KeyModifiers::CONTROL);
    fx.wait_until("the suggestions", |app| app.completion.is_some());
    assert!(!fx.app.panel.visible);
    fx.press(KeyCode::Esc);

    // Ctrl+Alt+Enter: a line above.
    editor(&mut fx, 1, 3);
    fx.key(KeyCode::Enter, ctrl_alt);
    assert_eq!(fx.line(1), "    ");
    assert_eq!(fx.line(2), "    add(1, 2); add(3, 4);");

    // Ctrl+Alt+K: delete the line, not a chord.
    editor(&mut fx, 1, 0);
    fx.key(KeyCode::Char('k'), ctrl_alt);
    assert!(!fx.app.chord);
    assert_eq!(fx.line(1), "    add(1, 2); add(3, 4);");
    fx.app.workspace.active_mut().unwrap().undo();

    // Ctrl+K Alt+Z: Stash Pop, as the palette's.
    fx.app.run_command(Command::GitStashPop);
    let popped = fx.app.message.take();
    assert!(popped.is_some());
    fx.ctrl('k');
    fx.key(KeyCode::Char('z'), KeyModifiers::ALT);
    assert_eq!(fx.app.message, popped);

    // Ctrl+Alt+`: a new terminal.
    fx.key(KeyCode::Char('`'), ctrl_alt);
    assert_eq!(fx.app.panel.shells.len(), 1);
}

#[test]
fn keyboard_shortcuts_copy_the_command_id() {
    let mut fx = Fixture::new("copy-id", &[("a.txt", "a\n")]);
    fx.app.run_command(Command::KeyboardShortcuts);
    fx.type_text("copylinesdown");
    fx.ctrl('c');
    assert_eq!(
        fx.app.clipboard.paste().unwrap().text,
        "editor.action.copyLinesDownAction"
    );
    assert!(fx.app.quick.is_some(), "the list stays open");
}

#[test]
fn new_server_settings_restart_the_servers() {
    let mut fx = Fixture::new("lsp-restart", &[("a.rs", "bad();\n")]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| app.lsp.has_server(&path));
    fx.app.lsp.set_configs(Vec::new());
    assert!(!fx.app.lsp.has_server(&path), "stopped");
    assert!(fx.app.lsp.diagnostics(&path).is_empty());
    fx.app.sync_lsp();
    assert!(!fx.app.lsp.has_server(&path), "none for Rust now");
    fx.app.lsp.set_configs(vec![crate::lsp::mock::config()]);
    fx.app.sync_lsp();
    fx.wait_until("a new server", |app| app.lsp.has_server(&path));
}

#[test]
fn a_stopped_servers_problems_go_with_it() {
    let files = [("a.rs", "bad();\n"), ("b.rs", "bad();\n")];
    let mut fx = Fixture::new("lsp-stopped", &files).with_mock_lsp();
    let (a, b) = (fx.path("a.rs"), fx.path("b.rs"));
    let known = |app: &App, path: &std::path::Path| !app.lsp.diagnostics(path).is_empty();
    fx.open("b.rs");
    fx.app.sync_lsp();
    fx.wait_until("b's problem", |app| known(app, &b));
    fx.ctrl('w');
    fx.open("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("a's problem", |app| known(app, &a));
    assert!(known(&fx.app, &b), "a closed file's stays");

    // It crashes: nothing would clear them any more.
    fx.type_text("// crash the server\n");
    fx.app.sync_lsp();
    fx.wait_until("the crash", |app| !app.lsp.has_server(&a));
    assert!(fx.app.lsp.all_diagnostics().is_empty());

    // Stopped for new settings: a closed file's go too.
    let mut fx = Fixture::new("lsp-stopped-settings", &files).with_mock_lsp();
    let b = fx.path("b.rs");
    fx.open("b.rs");
    fx.app.sync_lsp();
    fx.wait_until("b's problem", |app| known(app, &b));
    fx.ctrl('w');
    fx.app.sync_lsp();
    fx.app.lsp.set_configs(Vec::new());
    assert!(fx.app.lsp.all_diagnostics().is_empty());
}

#[test]
fn workspace_symbols_search_every_file_and_open_one() {
    let a = "fn main() {\n}\n";
    let b = "struct Other {\n}\n\nstruct Point {\n    x: i32,\n}\n\nfn point_at() {\n}\n";
    let mut fx = Fixture::new("lsp-workspace-symbols", &[("a.rs", a), ("b.rs", b)]).with_mock_lsp();

    // No server yet: nothing to ask.
    fx.ctrl('p');
    fx.type_text("#poi");
    assert!(fx.app.quick.as_ref().unwrap().items.is_empty());
    assert!(fx.screen().contains("No language server running"));
    fx.press(KeyCode::Esc);

    // A Rust file starts the server; Ctrl+Alt+T opens Quick Open with `#`.
    fx.open("a.rs");
    fx.app.sync_lsp();
    fx.key(
        KeyCode::Char('t'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    assert_eq!(fx.app.quick.as_ref().unwrap().field.text, "#");
    assert!(
        fx.screen()
            .contains("Type to search symbols across the workspace")
    );

    // Symbols of an unopened file, best match first, with kind, container
    // and file.
    fx.type_text("poi");
    fx.wait_until("the symbols", |app| {
        app.quick
            .as_ref()
            .is_some_and(|q| q.workspace_servers() == Some((1, 0)))
    });
    let quick = fx.app.quick.as_ref().unwrap();
    let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["Point", "point_at"]);
    assert_eq!(quick.items[0].label_hits, [0, 1, 2]);
    assert!(
        fx.screen().contains("Point struct  mock  b.rs"),
        "{}",
        fx.screen()
    );

    // Typing on narrows what arrived at once, then asks again.
    fx.type_text("n");
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.asked_query(), Some("poin"));
    fx.wait_until("the new symbols", |app| {
        app.quick
            .as_ref()
            .is_some_and(|q| q.workspace_servers() == Some((1, 0)))
    });
    fx.type_text("tz");
    fx.wait_until("no symbols", |app| {
        app.quick
            .as_ref()
            .is_some_and(|q| q.workspace_servers() == Some((1, 0)))
    });
    assert!(fx.screen().contains("No matching symbols"));
    fx.press(KeyCode::Backspace);
    fx.press(KeyCode::Backspace);
    fx.wait_until("Point again", |app| {
        app.quick
            .as_ref()
            .is_some_and(|q| q.workspace_servers() == Some((1, 0)) && !q.items.is_empty())
    });

    // Enter opens the file at the name.
    fx.press(KeyCode::Enter);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.path(), Some(fx.path("b.rs").as_path()));
    assert_eq!(ed.cursor(), crate::editor::Position { line: 3, col: 7 });
}

#[test]
fn code_lenses_sit_above_their_lines_and_run() {
    let text = "struct Point {\n    x: i32,\n}\n\nimpl Show for Point {\n}\n\nfn main() {\n}\n";
    let mut fx = Fixture::new("lsp-code-lens", &[("a.rs", text)]).with_mock_lsp();
    fx.resize(100, 30);
    fx.open("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the lenses, resolved", |app| {
        let lenses = app.workspace.active().unwrap().code_lenses();
        lenses.len() == 2 && lenses.iter().all(|lens| lens.title.is_some())
    });
    let screen = fx.screen();
    let lines: Vec<&str> = screen.lines().collect();
    let row_of = |needle: &str| lines.iter().position(|l| l.contains(needle)).unwrap();
    // Each over its line, at its indent, without a line number.
    let struct_row = row_of("struct Point");
    assert!(
        lines[struct_row - 1].contains("1 implementation"),
        "{screen}"
    );
    let main_row = row_of("fn main()");
    assert!(lines[main_row - 1].contains("▶ Run"), "{screen}");
    assert!(
        !lines[main_row - 1].contains('8'),
        "no number: {}",
        lines[main_row - 1]
    );
    assert!(lines[main_row].contains('8'), "{}", lines[main_row]);
    let hit = |fx: &Fixture, index: usize| {
        let lens = fx
            .app
            .view
            .code_lenses
            .iter()
            .find(|(_, _, i)| *i == index)
            .unwrap();
        Position::new(lens.0.x, lens.0.y)
    };
    let text_area = fx.app.view.editor_text;
    assert_eq!(hit(&fx, 1).x, text_area.x, "at the line's indent");

    // `1 implementation`: a peek at it.
    fx.click(hit(&fx, 0));
    let peek = fx.app.location_peek.as_ref().expect("a peek");
    assert_eq!(peek.targets.len(), 1);
    assert_eq!(peek.target().line, 4);
    fx.press(KeyCode::Esc);

    // `▶ Run`: its line typed into a new terminal, the editor kept.
    fx.click(hit(&fx, 1));
    assert_eq!(fx.app.panel.shells.len(), 1);
    assert!(fx.app.panel.visible);
    assert_eq!(fx.app.focus, Focus::Editor);
    fx.wait_until("it ran", |app| {
        // Its output, not the line typed.
        app.panel.shells[0].with_screen(|s| s.contents().lines().any(|l| l.trim() == "ran main"))
    });

    // From the palette: the cursor line's lenses.
    fx.app.workspace.active_mut().unwrap().go_to(7, 0);
    fx.app.run_command(Command::ShowCodeLensCommands);
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.items.len(), 1);
    assert_eq!(quick.items[0].label, "▶ Run");
    fx.press(KeyCode::Esc);

    // Off: no lens rows.
    crate::settings::apply(crate::settings::Settings {
        code_lens: false,
        ..Default::default()
    });
    fx.app.sync_lsp();
    let screen = fx.screen();
    assert!(
        !screen.contains("▶ Run") && !screen.contains("implementation"),
        "{screen}"
    );
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn suggestions_close_when_a_new_file_opens() {
    // Line 3 of a.rs is past the end of the untitled file shown instead.
    let text = "fn main() {\n\n\n\n}\n";
    let mut fx = Fixture::new("lsp-untitled", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the server", |app| {
        app.lsp.diagnostics(&path).is_empty() && app.lsp.active()
    });
    fx.app.workspace.active_mut().unwrap().go_to(3, 0);
    fx.type_text("p");
    fx.wait_until("the suggestions", |app| app.completion.is_some());
    fx.ctrl('n');
    fx.draw();
    // Not drawn there, nor taking its keys: Enter is a new line.
    fx.press(KeyCode::Enter);
    assert!(fx.app.completion.is_none());
    // An untitled file breaks lines the platform's way.
    assert_eq!(fx.text(), crate::buffer::LineEnding::NATIVE.as_str());
}

#[test]
fn a_closed_file_s_line_is_read_as_the_buffer_breaks_lines() {
    // A lone `\r` breaks a line, for the editor and language servers alike.
    let fx = Fixture::new("line-text", &[("a.rs", "a\rb\r\nc\n")]);
    let path = fx.path("a.rs");
    let lines: Vec<_> = (0..4).map(|line| fx.app.line_text(&path, line)).collect();
    assert_eq!(
        lines,
        [Some("a".into()), Some("b".into()), Some("c".into()), None]
    );
}

#[test]
fn a_workspace_edit_with_both_forms_is_applied_once() {
    let mut fx = Fixture::new("edit-both-forms", &[("a.rs", "let old = 1;\n")]);
    fx.open("a.rs");
    let uri = crate::lsp::path_to_uri(&fx.path("a.rs"));
    let edit = serde_json::json!({"start": {"line": 0, "character": 4}, "end": {"line": 0, "character": 7}});
    let edits = serde_json::json!([{"range": edit, "newText": "new"}]);
    // The spec: `documentChanges` over `changes` when a server sends both.
    let both = serde_json::json!({
        "changes": {uri.clone(): edits.clone()},
        "documentChanges": [{"textDocument": {"uri": uri, "version": 1}, "edits": edits}],
    });
    let outcome = fx
        .app
        .apply_workspace_edit(&both, crate::lsp::PosEncoding::Utf16);
    assert_eq!(outcome.files, 1);
    assert_eq!(fx.text(), "let new = 1;\n");
}
