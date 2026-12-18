//! Debugging: breakpoints and the debug adapter.

use super::*;

/// The cell left of `line`'s number in the focused group, and the row's text.
fn breakpoint_cell(fx: &Fixture, line: usize) -> Position {
    let hit = fx.app.view.groups[fx.app.workspace.focused_group()];
    let row = fx.app.workspace.active().unwrap().row_of(line).unwrap();
    Position::new(hit.body.x, hit.text.y + row as u16)
}

fn lines(fx: &Fixture) -> Vec<usize> {
    let ed = fx.app.workspace.active().unwrap();
    ed.breakpoints().iter().map(|b| b.line).collect()
}

#[test]
fn breakpoints_set_by_f9_and_the_gutter_edited_and_kept() {
    let mut fx = Fixture::new(
        "breakpoints",
        &[
            ("a.rs", "fn main() {\n    let x = 1;\n    let y = 2;\n}\n"),
            ("b.rs", "b\n"),
        ],
    );
    fx.open("a.rs");
    let red = crate::theme::palette().diagnostic_error;

    // F9 on the cursor's line: a red dot left of its number.
    fx.app.workspace.active_mut().unwrap().go_to(1, 0);
    fx.key(KeyCode::F(9), KeyModifiers::NONE);
    assert_eq!(lines(&fx), [1]);
    fx.draw();
    let cell = breakpoint_cell(&fx, 1);
    assert_eq!(fx.cell_at(cell).symbol(), "●");
    assert_eq!(fx.cell_at(cell).fg, red);

    // The mouse over another line's cell: a faint dot and a tip; a click
    // sets one, again removes it.
    let empty = breakpoint_cell(&fx, 2);
    fx.mouse(MouseEventKind::Moved, empty);
    fx.draw();
    assert_eq!(fx.cell_at(empty).symbol(), "●");
    assert_ne!(fx.cell_at(empty).fg, red, "faint");
    let (_, tip) = fx.app.button_tip(empty).unwrap();
    assert!(tip.starts_with("Click to add a breakpoint"), "{tip}");
    fx.click(empty);
    assert_eq!(lines(&fx), [1, 2]);
    assert_eq!(
        fx.app.workspace.active().unwrap().cursor().line,
        1,
        "the cursor stays"
    );
    fx.click(empty);
    assert_eq!(lines(&fx), [1]);

    // Right click: the menu, the cursor on its line; a condition from the
    // prompt changes the dot and the tip.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), cell);
    let menu = fx.app.menu.as_ref().expect("a menu");
    let labels: Vec<String> = menu
        .entries
        .iter()
        .filter_map(|e| match e {
            crate::menu::Entry::Item { label, .. } => Some(label.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(
        labels,
        [
            "Remove Breakpoint",
            "Disable Breakpoint",
            "Edit Condition...",
            "Edit Hit Count...",
            "Edit Log Message (Make Logpoint)..."
        ]
    );
    fx.press(KeyCode::Esc);
    fx.app.run_command(Command::EditBreakpoint);
    assert!(fx.screen().contains("Break when expression is true"));
    fx.type_text("x > 0");
    fx.press(KeyCode::Enter);
    assert!(fx.app.prompt.is_none());
    let b = fx
        .app
        .workspace
        .active()
        .unwrap()
        .breakpoint_at(1)
        .unwrap()
        .clone();
    assert_eq!(b.condition, "x > 0");
    fx.draw();
    assert_eq!(fx.cell_at(cell).symbol(), "◉");
    let (_, tip) = fx.app.button_tip(cell).unwrap();
    assert_eq!(
        tip,
        "Breakpoint, when x > 0: click removes, right click edits"
    );

    // A logpoint on another line; Esc leaves the prompt with nothing set.
    fx.app.workspace.active_mut().unwrap().go_to(3, 0);
    fx.app.run_command(Command::AddLogpoint);
    fx.type_text("y");
    fx.press(KeyCode::Esc);
    assert_eq!(lines(&fx), [1]);
    fx.app.run_command(Command::AddLogpoint);
    fx.type_text("x is {x}");
    fx.press(KeyCode::Enter);
    fx.draw();
    assert_eq!(fx.cell_at(breakpoint_cell(&fx, 3)).symbol(), "◈");

    // Off: dim, in the scrollbar and minimap too.
    fx.app.run_command(Command::DisableAllBreakpoints);
    fx.draw();
    assert_ne!(fx.cell_at(cell).fg, red);
    fx.app.run_command(Command::EnableAllBreakpoints);
    fx.draw();
    let bar = fx.app.view.scrollbars[0].area;
    let row = |line: usize| (line * bar.height as usize / 5) as u16;
    assert_eq!(fx.cell_at(Position::new(bar.x, bar.y + row(1))).fg, red);
    let map = fx.app.view.minimap;
    assert_eq!(
        fx.cell_at(Position::new(map.x, map.y)).bg,
        red,
        "line 2: the first row's lower half"
    );

    // Lines added above move them, in the app's copy too; kept in the
    // session, and with the file when renamed.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.press(KeyCode::Enter);
    fx.draw();
    fx.app.sync_lsp();
    let a = fx.path("a.rs");
    let saved: Vec<usize> = fx.app.breakpoints[&a].iter().map(|b| b.line).collect();
    assert_eq!(saved, [2, 4]);
    let session = fx.app.session();
    fx.app.run_command(Command::RemoveAllBreakpoints);
    assert!(lines(&fx).is_empty() && fx.app.breakpoints.is_empty());
    fx.app.apply_session(session);
    assert_eq!(lines(&fx), [2, 4]);
    assert_eq!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .breakpoint_at(4)
            .unwrap()
            .log_message,
        "x is {x}"
    );
    let done = fx.app.file_ops.rename(&a, &fx.path("c.rs"));
    fx.app.apply_file_op(done, "rename");
    fx.app.sync_lsp();
    let files: Vec<_> = fx.app.breakpoints.keys().cloned().collect();
    assert_eq!(files, [fx.path("c.rs")]);

    // An untitled file takes none.
    fx.app.run_command(Command::NewFile);
    fx.app.run_command(Command::EditBreakpoint);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Breakpoints are for saved files")
    );
}

#[test]
fn checking_the_debug_adapter_names_what_it_supports() {
    let mut fx = Fixture::new("dap_check", &[("a.rs", "fn main() {}\n")]);
    fx.app.dap.set_configs(Vec::new());
    fx.app.run_command(Command::CheckDebugAdapter);
    let message = fx.app.message.clone().unwrap();
    assert!(
        message.starts_with("No debug adapter found: install"),
        "{message}"
    );

    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.app.run_command(Command::CheckDebugAdapter);
    assert_eq!(fx.app.message.as_deref(), Some("Starting mock…"));
    fx.wait_until("the answer", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.contains("is ready"))
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("mock (Mock Adapter 1.0) is ready: conditions, hit counts, logpoints")
    );

    // One that is not there is skipped; one that exits says so.
    let missing = crate::dap::AdapterConfig {
        name: "missing".into(),
        command: "vcrust-no-such-adapter".into(),
        args: Vec::new(),
        env: Vec::new(),
    };
    let quits = crate::dap::AdapterConfig {
        name: "quits".into(),
        command: std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        args: ["--exact", "no::such::test", "-q"]
            .map(String::from)
            .to_vec(),
        env: Vec::new(),
    };
    fx.app.dap.set_configs(vec![missing, quits]);
    fx.app.run_command(Command::CheckDebugAdapter);
    assert_eq!(fx.app.message.as_deref(), Some("Starting quits…"));
    fx.wait_until("the exit", |app| {
        app.message.as_deref() == Some("quits exited before it answered")
    });
}

/// The mock as the only adapter, and a launch.json for it.
fn debug_fixture(name: &str, source: &str) -> Fixture {
    let launch = r#"{
        // The mock adapter takes any type.
        "configurations": [
            {"name": "Good", "type": "mock", "request": "launch",
             "program": "${workspaceFolder}/prog", "args": ["${fileBasename}"]},
            {"name": "Bad", "type": "mock", "request": "launch",
             "program": "${workspaceFolder}/fail"},
        ],
    }"#;
    let mut fx = Fixture::new(name, &[("a.rs", source), (".vscode/launch.json", launch)]);
    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.open("a.rs");
    fx
}

fn set_breakpoints(fx: &mut Fixture, lines: &[usize]) {
    let list = lines
        .iter()
        .map(|&l| crate::editor::Breakpoint::at(l))
        .collect();
    fx.app.workspace.active_mut().unwrap().set_breakpoints(list);
    fx.app.sync_lsp();
}

fn stopped_at(app: &App) -> Option<(String, usize)> {
    app.dap.frame().map(|f| (f.name.clone(), f.line))
}

#[test]
fn f5_debugs_stopping_at_breakpoints_stepping_and_continuing() {
    let source = "fn main() {\n    let x = 1;\n\n    let y = 2;\n    println!();\n}\n";
    let mut fx = debug_fixture("debugging", source);
    // One on a line with text, one on an empty line (not placed).
    set_breakpoints(&mut fx, &[1, 2]);
    let red = crate::theme::palette().diagnostic_error;

    // F5: launched with launch.json's arguments filled in; stops at the
    // first, which opens at its line.
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    assert_eq!(fx.app.message.as_deref(), Some("Starting mock…"));
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    assert_eq!(stopped_at(&fx.app), Some(("main".into(), 1)));
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Paused on breakpoint in main (a.rs:2)")
    );
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);

    // The stopped line: ▶ in its cell, tinted; the empty line's breakpoint
    // faint, not placed.
    fx.draw();
    let arrow = breakpoint_cell(&fx, 1);
    assert_eq!(fx.cell_at(arrow).symbol(), "▶");
    let text = fx.app.view.groups[0].text;
    let tinted = fx.cell_at(Position::new(text.x + 20, arrow.y)).bg;
    let plain = fx.cell_at(Position::new(text.x + 20, arrow.y + 3)).bg;
    assert_ne!(tinted, plain);
    let empty = fx.cell_at(breakpoint_cell(&fx, 2));
    assert_eq!(empty.symbol(), "●");
    assert_ne!(empty.fg, red, "faint");

    // The output in the Debug Console, a line made of pieces; stderr in red.
    let lines: Vec<String> = fx
        .app
        .debug_console
        .lines
        .iter()
        .map(|(_, t)| t.clone())
        .collect();
    assert!(
        lines.iter().any(|l| l.ends_with("prog [\"a.rs\"]")),
        "{lines:?}"
    );
    assert!(lines.contains(&"hello from mock".to_string()), "{lines:?}");
    let screen = fx.screen();
    assert!(
        screen.contains(" DEBUG ") && screen.contains("hello from mock"),
        "{screen}"
    );
    let warned = find_on(&screen, "warned").unwrap();
    assert_eq!(fx.cell_at(warned).fg, red);
    fx.resize(160, 30);
    assert!(
        fx.screen().contains(" DEBUG CONSOLE "),
        "in full where there is room"
    );
    fx.resize(100, 30);

    // A breakpoint set while stopped goes to the adapter at once.
    fx.app.workspace.active_mut().unwrap().go_to(5, 0);
    fx.key(KeyCode::F(9), KeyModifiers::NONE);

    // F10, F11, Shift+F11: a line each, into and out of a function.
    let step = |fx: &mut Fixture, key: KeyCode, mods: KeyModifiers, to: (&str, usize)| {
        fx.key(key, mods);
        fx.wait_until("the step", |app| {
            stopped_at(app) == Some((to.0.to_string(), to.1))
        });
    };
    step(&mut fx, KeyCode::F(10), KeyModifiers::NONE, ("main", 2));
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Paused on step in main (a.rs:3)")
    );
    step(&mut fx, KeyCode::F(11), KeyModifiers::NONE, ("inner", 3));
    step(&mut fx, KeyCode::F(11), KeyModifiers::SHIFT, ("main", 4));

    // F5 continues to the breakpoint set while stopped, then to the end.
    step(&mut fx, KeyCode::F(5), KeyModifiers::NONE, ("main", 5));
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(fx.app.message.as_deref(), Some("Good exited with code 0"));
    assert_eq!(fx.app.debug_console.lines.last().unwrap().1, "bye");
    fx.draw();
    assert_eq!(fx.cell_at(arrow).symbol(), "●", "no longer stopped");
    assert_eq!(
        fx.cell_at(breakpoint_cell(&fx, 2)).fg,
        red,
        "not debugging: as set"
    );
}

#[test]
fn shift_f5_stops_and_launches_say_what_went_wrong() {
    // Nothing to launch, nothing to step.
    let mut fx = Fixture::new("debug_nothing", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Nothing to debug: add .vscode/launch.json, or open a Cargo project")
    );
    fx.key(KeyCode::F(10), KeyModifiers::NONE);
    assert_eq!(fx.app.message.as_deref(), Some("Not debugging: F5 starts"));

    // Select and Start lists launch.json's; one that cannot launch says so.
    let mut fx = debug_fixture("debug_stop", "fn main() {\n    work();\n}\n");
    set_breakpoints(&mut fx, &[1]);
    fx.app.run_command(Command::SelectAndStartDebugging);
    let labels: Vec<String> = fx
        .app
        .quick
        .as_ref()
        .unwrap()
        .items
        .iter()
        .map(|i| i.label.clone())
        .collect();
    assert_eq!(labels, ["Good", "Bad"]);
    fx.app.quick = None;
    fx.app.launch_chosen(1);
    fx.wait_until("the refusal", |app| {
        app.message.as_deref() == Some("Cannot debug Bad: no such program")
    });
    fx.wait_until("the end", |app| app.dap.state().is_none());

    // Shift+F5 while stopped ends it, the program with it.
    fx.app.launch_chosen(0);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(fx.app.message.as_deref(), Some("Debugging Good ended"));
    assert!(fx.app.dap.frame().is_none());

    // F5 remembers the last one launched.
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}
