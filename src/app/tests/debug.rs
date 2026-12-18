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

/// Where the Run and Debug view's `index`th row is on screen.
fn run_row(fx: &Fixture, index: usize) -> Position {
    let list = fx.app.view.sidebar_list;
    Position::new(list.x + 6, list.y + (index - fx.app.run_view.scroll) as u16)
}

fn run_rows_now(fx: &mut Fixture) -> Vec<RunRow> {
    fx.screen();
    fx.app.run_rows()
}

#[test]
fn the_run_view_lists_configurations_and_every_breakpoint() {
    let source = "fn main() {\n    work();\n}\n";
    let mut fx = debug_fixture("run_view", source);
    set_breakpoints(&mut fx, &[1, 2]);
    // A closed file's too.
    let other = fx.path("b.rs");
    fx.app
        .breakpoints
        .insert(other.clone(), vec![crate::editor::Breakpoint::at(4)]);
    let a = fx.path("a.rs");
    // Watch has its own test.
    fx.app.run_view.folded = vec![RunSection::Watch];

    // Ctrl+Shift+D: launch.json's configurations, F5's marked, then the
    // breakpoints by file.
    fx.key(
        KeyCode::Char('d'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.sidebar_view, Activity::Run);
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert_eq!(
        run_rows_now(&mut fx),
        [
            RunRow::Header(RunSection::Launch),
            RunRow::Launch(0),
            RunRow::Launch(1),
            RunRow::Header(RunSection::Watch),
            RunRow::Header(RunSection::Breakpoints),
            RunRow::Breakpoint(a.clone(), 0),
            RunRow::Breakpoint(a.clone(), 1),
            RunRow::Breakpoint(other.clone(), 0),
        ]
    );
    let screen = fx.screen();
    for text in [
        "CONFIGURATIONS",
        "Good",
        "launch.json, mock",
        "F5",
        "BREAKPOINTS",
    ] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
    assert!(fx.app.button_tip(run_row(&fx, 1)).is_none());

    // Space on a breakpoint turns it off, in its editor too; Delete removes
    // it; Enter goes to a closed file's, opening it.
    fx.app.run_view.selected = 6;
    fx.press(KeyCode::Char(' '));
    assert!(!fx.app.workspace.active().unwrap().breakpoints()[1].enabled);
    fx.draw();
    let icon = Position::new(fx.app.view.sidebar_list.x + 3, run_row(&fx, 6).y);
    fx.click(icon);
    assert!(
        fx.app.workspace.active().unwrap().breakpoints()[1].enabled,
        "a click on it"
    );
    fx.press(KeyCode::Delete);
    assert_eq!(lines(&fx), [1]);
    std::fs::write(&other, "a\nb\nc\nd\ne\n").unwrap();
    fx.app.run_view.selected = 6;
    fx.press(KeyCode::Enter);
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.path(),
        Some(other.as_path())
    );
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 4);
    assert_eq!(fx.app.focus, Focus::Editor);

    // A header folds its section, with a click or Left.
    fx.app.show_view(Activity::Run);
    fx.draw();
    fx.click(run_row(&fx, 0));
    assert_eq!(
        run_rows_now(&mut fx)[..2],
        [
            RunRow::Header(RunSection::Launch),
            RunRow::Header(RunSection::Watch),
        ]
    );
    fx.app.run_view.selected = 0;
    fx.press(KeyCode::Right);
    assert_eq!(run_rows_now(&mut fx).len(), 7);

    // The toolbar's one button starts debugging.
    fx.draw();
    let &(rect, button) = fx.app.view.debug_hits.first().unwrap();
    assert_eq!(button, DebugButton::Start);
    let start = Position::new(rect.x + 1, rect.y);
    assert_eq!(fx.app.button_tip(start).unwrap().1, "Start Debugging (F5)");
    fx.click(start);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
fn the_call_stack_shows_threads_and_frames_to_choose() {
    let source = "fn main() {\n    let a = 1;\n    inner();\n    done();\n}\n";
    let mut fx = debug_fixture("call_stack", source);
    set_breakpoints(&mut fx, &[1]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.wait_until("the threads", |app| app.dap.threads().0.len() == 2);
    fx.app.show_view(Activity::Run);
    fx.app.run_view.folded = vec![RunSection::Variables, RunSection::Watch];
    let a = fx.path("a.rs");
    assert_eq!(
        run_rows_now(&mut fx),
        [
            RunRow::Header(RunSection::Variables),
            RunRow::Header(RunSection::Watch),
            RunRow::Header(RunSection::CallStack),
            RunRow::Thread {
                id: 1,
                name: "main".into(),
                stopped: true
            },
            RunRow::Frame(0),
            RunRow::Frame(1),
            RunRow::Thread {
                id: 2,
                name: "worker".into(),
                stopped: false
            },
            RunRow::Header(RunSection::Breakpoints),
            RunRow::Exception("cpp_throw".into()),
            RunRow::Exception("cpp_catch".into()),
            RunRow::Breakpoint(a, 0),
        ]
    );
    let screen = fx.screen();
    for text in ["CALL STACK", "PAUSED ON BREAKPOINT", "a.rs:2", "start"] {
        assert!(screen.contains(text), "{text}: {screen}");
    }
    // A frame with no source is dim.
    let start = find_on(&screen, "start").unwrap();
    assert_eq!(fx.cell_at(start).fg, crate::theme::palette().border);

    // The toolbar steps: into `inner`, called from `main` a line up.
    let button = |fx: &Fixture, which| {
        let &(rect, _) = fx
            .app
            .view
            .debug_hits
            .iter()
            .find(|(_, b)| *b == which)
            .unwrap();
        Position::new(rect.x + 1, rect.y)
    };
    let into = button(&fx, DebugButton::StepInto);
    assert_eq!(fx.app.button_tip(into).unwrap().1, "Step Into (F11)");
    fx.click(into);
    fx.wait_until("the step", |app| {
        stopped_at(app) == Some(("inner".into(), 2))
    });
    assert_eq!(fx.app.dap.selected_frame(), Some(0));

    // A click on the caller: it opens at its line, tinted green.
    fx.app.show_view(Activity::Run);
    fx.draw();
    fx.click(run_row(&fx, 5));
    assert_eq!(fx.app.dap.selected_frame(), Some(1));
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
    fx.draw();
    let text = fx.app.view.groups[0].text;
    let row = fx.app.workspace.active().unwrap().row_of(1).unwrap() as u16;
    let green = crate::theme::lerp(
        crate::theme::palette().bg,
        crate::theme::palette().git_added,
        0.18,
    );
    assert_eq!(
        fx.cell_at(Position::new(text.x + 30, text.y + row)).bg,
        green
    );
    // One with no source says so.
    fx.click(run_row(&fx, 6));
    assert_eq!(fx.app.message.as_deref(), Some("No source for this frame"));

    // Running, the steps are off; the toolbar's Stop ends it.
    fx.draw();
    assert!(
        fx.app
            .view
            .debug_hits
            .iter()
            .any(|(_, b)| *b == DebugButton::StepOver)
    );
    let stop = button(&fx, DebugButton::Stop);
    fx.click(stop);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(run_rows_now(&mut fx)[0], RunRow::Header(RunSection::Launch));
}

/// Draws (values are fetched as they are drawn) and handles events until
/// `done`.
fn settle(fx: &mut Fixture, what: &str, done: impl Fn(&App) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        fx.draw();
        if done(&fx.app) {
            return;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        if let Ok(event) = fx.events.recv_timeout(Duration::from_millis(50)) {
            fx.app.handle(event).unwrap();
        }
    }
}

/// The view's values as (depth, name, value), watches as (0, `=expr`, "").
fn value_rows(app: &App) -> Vec<(usize, String, String)> {
    app.run_rows()
        .into_iter()
        .filter_map(|row| match row {
            RunRow::Value {
                depth, name, value, ..
            } => Some((depth, name, value)),
            RunRow::Watch(i) => Some((0, format!("={}", app.run_view.watches[i]), String::new())),
            _ => None,
        })
        .collect()
}

fn row_named(app: &App, name: &str) -> usize {
    app.run_rows()
        .iter()
        .position(|row| match row {
            RunRow::Value { name: n, .. } => n == name,
            RunRow::Watch(i) => app.run_view.watches[*i] == name,
            _ => false,
        })
        .unwrap()
}

#[test]
fn variables_open_as_a_tree_and_watches_follow_each_stop() {
    let source = "fn main() {\n    let a = 1;\n    inner();\n    done();\n    end();\n}\n";
    let mut fx = debug_fixture("variables", source);
    set_breakpoints(&mut fx, &[1]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| {
        stopped_at(app) == Some(("main".into(), 1))
    });
    fx.app.show_view(Activity::Run);
    fx.app.run_view.folded = vec![RunSection::CallStack, RunSection::Breakpoints];

    // The first scope opens by itself; Registers, slow, stays folded.
    settle(&mut fx, "the locals", |app| row_named_opt(app, "line"));
    let s = |d: usize, n: &str, v: &str| (d, n.to_string(), v.to_string());
    assert_eq!(
        value_rows(&fx.app),
        [
            s(0, "Locals", ""),
            s(1, "line", "2"),
            s(1, "point", "Point"),
            s(1, "name", "\"main\""),
            s(0, "Registers", ""),
        ]
    );
    let screen = fx.screen();
    assert!(
        screen.contains("VARIABLES") && screen.contains("line: 2"),
        "{screen}"
    );

    // → opens a struct, fetching its fields.
    fx.app.run_view.selected = row_named(&fx.app, "point");
    fx.press(KeyCode::Right);
    settle(&mut fx, "point's fields", |app| row_named_opt(app, "y"));
    assert_eq!(value_rows(&fx.app)[3..5], [s(2, "x", "1"), s(2, "y", "4")]);

    // Insert adds a watch; one that cannot be evaluated says why, in red.
    fx.press(KeyCode::Insert);
    fx.type_text("line");
    fx.press(KeyCode::Enter);
    fx.app.run_command(Command::AddWatchExpression);
    fx.type_text("nope");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.run_view.watches, ["line", "nope"]);
    settle(&mut fx, "the watches", |app| {
        app.dap.evaluated("nope").is_some()
    });
    let screen = fx.screen();
    // Cut short at the sidebar's edge; resting on it says it all.
    let why = "no symbol";
    assert!(screen.contains("nope: no symbol"), "{screen}");
    assert_eq!(
        fx.cell_at(find_on(&screen, why).unwrap()).fg,
        crate::theme::palette().diagnostic_error
    );

    // A step: what changed is marked; point stays open.
    fx.key(KeyCode::F(10), KeyModifiers::NONE);
    fx.wait_until("the step", |app| {
        stopped_at(app) == Some(("main".into(), 2))
    });
    fx.app.show_view(Activity::Run);
    settle(&mut fx, "the new values", |app| {
        value_rows(app).contains(&(1, "line".into(), "3".into()))
            && value_rows(app).contains(&(2, "y".into(), "6".into()))
            && matches!(app.dap.evaluated("line"), Some(Ok(v)) if v.value == "3")
    });
    let warning = crate::theme::palette().diagnostic_warning;
    let screen = fx.screen();
    let at = find_on(&screen, "line: 3").unwrap();
    assert_eq!(fx.cell_at(Position::new(at.x + 6, at.y)).fg, warning);
    assert_ne!(
        fx.cell_at(find_on(&screen, "\"main\"").unwrap()).fg,
        warning,
        "the same"
    );

    // Ctrl+C copies a value.
    fx.app.run_view.selected = row_named(&fx.app, "line");
    fx.key(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "3");

    // F2 edits a watch, here into one with fields; → opens it.
    fx.app.run_view.selected = row_named(&fx.app, "nope");
    fx.press(KeyCode::F(2));
    for _ in 0..4 {
        fx.press(KeyCode::Backspace);
    }
    fx.type_text("point");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.run_view.watches, ["line", "point"]);
    settle(&mut fx, "point's value", |app| {
        matches!(app.dap.evaluated("point"), Some(Ok(_)))
    });
    fx.app.run_view.selected = row_named(&fx.app, "point");
    // The watch, not the local of the same name: the last.
    fx.app.run_view.selected = fx
        .app
        .run_rows()
        .iter()
        .position(|r| *r == RunRow::Watch(1))
        .unwrap();
    fx.press(KeyCode::Right);
    settle(&mut fx, "the watch's fields", |app| {
        value_rows(app).ends_with(&[
            (0, "=point".into(), String::new()),
            (1, "x".into(), "1".into()),
            (1, "y".into(), "6".into()),
        ])
    });

    // Delete removes one; the rest is kept in the session, for this folder.
    fx.app.run_view.selected = fx
        .app
        .run_rows()
        .iter()
        .position(|r| *r == RunRow::Watch(0))
        .unwrap();
    fx.press(KeyCode::Delete);
    assert_eq!(fx.app.run_view.watches, ["point"]);
    assert_eq!(fx.app.session().watches, ["point"]);

    // Not debugging, a watch has no value.
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert!(fx.screen().contains("point: not available"));

    // Add to Watch, in the editor: the word at the cursor.
    fx.app.focus = Focus::Editor;
    fx.app.workspace.active_mut().unwrap().go_to(2, 6);
    fx.app.run_command(Command::AddToWatch);
    assert_eq!(fx.app.run_view.watches, ["point", "inner"]);
}

fn row_named_opt(app: &App, name: &str) -> bool {
    app.run_rows()
        .iter()
        .any(|row| matches!(row, RunRow::Value { name: n, .. } if n == name))
}

#[test]
fn resting_on_code_while_paused_shows_its_value() {
    let source = "fn main() {\n    let s = point.y + line;\n    done();\n}\n";
    let mut fx = debug_fixture("debug_hover", source);
    set_breakpoints(&mut fx, &[1]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.draw();
    let at = |fx: &Fixture, col: u16| {
        let text = fx.app.view.groups[0].text;
        let row = fx.app.workspace.active().unwrap().row_of(1).unwrap() as u16;
        Position::new(text.x + col, text.y + row)
    };
    let shown = |app: &App| {
        app.hover
            .as_ref()
            .map(|h| h.lines.clone())
            .unwrap_or_default()
    };

    // A struct: its value, type and fields.
    let point = at(&fx, 12);
    fx.hover_lines(point);
    settle(&mut fx, "point's fields", |app| shown(app).len() >= 4);
    assert_eq!(
        shown(&fx.app)[..4],
        ["point: Point", "Point", "  x: 1", "  y: 4"]
    );
    assert!(fx.screen().contains("point: Point"));

    // A field: reached through what is before it.
    let y = at(&fx, 18);
    fx.hover_lines(y);
    settle(&mut fx, "point.y", |app| !shown(app).is_empty());
    assert_eq!(shown(&fx.app), ["point.y: 4", "i32"]);

    // Not a value: nothing.
    let s = at(&fx, 8);
    fx.hover_lines(s);
    settle(&mut fx, "the refusal", |app| app.debug_hover.is_none());
    assert!(shown(&fx.app).is_empty());

    // Not paused: not asked.
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    fx.hover_lines(point);
    assert!(fx.app.debug_hover.is_none());
    assert!(shown(&fx.app).is_empty());
}

#[test]
fn the_debug_console_evaluates_what_is_typed() {
    let source = "fn main() {\n    let s = point.y + line;\n    done();\n}\n";
    let mut fx = debug_fixture("console_input", source);
    set_breakpoints(&mut fx, &[1]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    assert!(fx.app.panel.console, "shown as debugging starts");
    fx.app.focus = Focus::Terminal;
    let last = |app: &App| app.debug_console.lines.last().cloned().unwrap_or_default();
    let said = |category: &str, text: &str| (category.to_string(), text.to_string());

    // Enter evaluates it in the paused frame; why not, in red.
    fx.type_text("point.y");
    fx.press(KeyCode::Enter);
    fx.wait_until("the value", |app| last(app) == said("result", "4"));
    let n = fx.app.debug_console.lines.len();
    assert_eq!(
        fx.app.debug_console.lines[n - 2],
        said("input", "› point.y")
    );
    assert!(fx.app.debug_console.input.text.is_empty());
    fx.type_text("nope");
    fx.press(KeyCode::Enter);
    fx.wait_until("the refusal", |app| last(app).0 == "stderr");
    assert_eq!(last(&fx.app).1, "no symbol \"nope\" in current context");
    let screen = fx.screen();
    assert!(
        screen.contains("› point.y") && screen.contains(" › "),
        "{screen}"
    );

    // ↑ and ↓ go through what was typed.
    let input = |fx: &Fixture| fx.app.debug_console.input.text.clone();
    fx.press(KeyCode::Up);
    assert_eq!(input(&fx), "nope");
    fx.press(KeyCode::Up);
    assert_eq!(input(&fx), "point.y");
    fx.press(KeyCode::Down);
    assert_eq!(input(&fx), "nope");
    fx.press(KeyCode::Down);
    assert_eq!(input(&fx), "");

    // Tab completes: one way is put in; several are listed.
    fx.type_text("1 + po");
    fx.press(KeyCode::Tab);
    fx.wait_until("the completion", |app| {
        app.debug_console.input.text == "1 + point"
    });
    assert_eq!(fx.app.debug_console.input.cursor, 9);
    for _ in 0..9 {
        fx.press(KeyCode::Backspace);
    }
    fx.press(KeyCode::Tab);
    fx.wait_until("the list", |app| {
        last(app) == said("console", "line  point  name")
    });

    // Ctrl+L clears the output; not debugging, nothing is evaluated.
    fx.ctrl('l');
    assert!(fx.app.debug_console.lines.is_empty());
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    fx.app.focus = Focus::Terminal;
    fx.type_text("line");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.message.as_deref(), Some("Not debugging: F5 starts"));
    assert_eq!(input(&fx), "line", "kept");
}

/// The mock as gdb (or not), a launch.json of one configuration.
#[cfg(unix)]
fn terminal_fixture(name: &str, adapter: &str, config: &str) -> Fixture {
    let launch = format!(r#"{{"configurations": [{config}]}}"#);
    let mut fx = Fixture::new(
        name,
        &[("a.rs", "fn main() {}\n"), (".vscode/launch.json", &launch)],
    );
    let mut mock = crate::dap::mock::config();
    mock.name = adapter.into();
    fx.app.dap.set_configs(vec![mock]);
    fx.open("a.rs");
    fx
}

#[cfg(unix)]
fn tab_shows(app: &App, name: &str, text: &str) -> bool {
    app.panel
        .shells
        .iter()
        .find(|s| s.name.starts_with(name))
        .is_some_and(|s| s.with_screen(|screen| screen.contents().contains(text)))
}

#[test]
#[cfg(unix)]
fn a_program_asked_to_run_in_a_terminal_gets_a_tab_and_its_input() {
    let config = r#"{"name": "Term", "type": "mock", "request": "launch",
        "program": "${workspaceFolder}/prog", "runInTerminal": true}"#;
    let mut fx = terminal_fixture("run_in_terminal", "mock", config);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the program's output", |app| {
        tab_shows(app, "mock program", "hello from the terminal")
    });
    let index = fx.app.panel.active;
    assert_eq!(fx.app.panel.shells[index].name, "mock program");
    assert!(!fx.app.panel.console, "its tab shown");
    // The adapter is told its process.
    let pid = fx.app.panel.shells[index].pid().unwrap();
    fx.wait_until("the answer", |app| {
        app.debug_console
            .lines
            .iter()
            .any(|(_, t)| *t == format!("ran in terminal: {pid}"))
    });
    // Typed there, read by the program; ended, its tab stays.
    fx.app.panel.shells[index].write(b"typed\r");
    fx.wait_until("the read", |app| {
        tab_shows(app, "mock program", "got typed")
    });
    fx.wait_until("the end of it", |app| {
        app.panel
            .shells
            .iter()
            .any(|s| s.name == "mock program (ended)")
    });
    fx.key(KeyCode::F(5), KeyModifiers::SHIFT);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
#[cfg(unix)]
fn gdb_gives_the_program_a_terminal_tab_unless_told_not_to() {
    let config = r#"{"name": "Tty", "type": "gdb", "request": "launch",
        "program": "${workspaceFolder}/prog"}"#;
    let mut fx = terminal_fixture("gdb_tty", "gdb", config);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the output on its terminal", |app| {
        tab_shows(app, "Debug: Tty", "output on the tty")
    });
    let device = fx.app.panel.shells[fx.app.panel.active].device.clone();
    assert!(device.is_some());
    fx.wait_until("the end", |app| app.dap.state().is_none());
    // Again: the same tab.
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(fx.app.panel.shells.len(), 1);

    // `"console": "internalConsole"`: none.
    let config = r#"{"name": "Plain", "type": "gdb", "request": "launch",
        "program": "${workspaceFolder}/prog", "console": "internalConsole"}"#;
    let mut fx = terminal_fixture("gdb_console", "gdb", config);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert!(fx.app.panel.shells.is_empty());
    assert!(
        fx.app
            .debug_console
            .lines
            .iter()
            .any(|(_, t)| t == "hello from mock")
    );
}

fn console_has(app: &App, text: &str) -> bool {
    app.debug_console.lines.iter().any(|(_, t)| t == text)
}

#[test]
fn exception_breakpoints_stop_on_panics_and_throws_and_are_kept() {
    let source = "fn main() {\n    let x = 1;\n    panic!(\"boom\");\n}\n";
    let launch = r#"{"configurations": [
        {"name": "Panics", "type": "mock", "request": "launch",
         "program": "${workspaceFolder}/panics", "console": "internalConsole"},
        {"name": "Throws", "type": "mock", "request": "launch",
         "program": "${workspaceFolder}/throws", "console": "internalConsole"},
    ]}"#;
    let mut fx = Fixture::new(
        "exceptions",
        &[
            ("a.rs", source),
            ("Cargo.toml", "[package]\nname = \"a\"\n"),
            (".vscode/launch.json", launch),
        ],
    );
    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.open("a.rs");
    set_breakpoints(&mut fx, &[1]);
    fx.app.show_view(Activity::Run);
    fx.app.run_view.folded = vec![RunSection::Watch];
    let a = fx.path("a.rs");

    // Not debugging, a Rust folder: "Rust: on panic", on, above the
    // breakpoints.
    let rows = run_rows_now(&mut fx);
    let at = rows
        .iter()
        .position(|r| *r == RunRow::Exception(crate::dap::PANIC.into()))
        .expect("the panic entry");
    assert_eq!(rows[at - 1], RunRow::Header(RunSection::Breakpoints));
    assert_eq!(rows[at + 1], RunRow::Breakpoint(a.clone(), 0));
    let screen = fx.screen();
    assert!(screen.contains("[x] Rust: on panic"), "{screen}");
    let tip = fx.app.row_tip(run_row(&fx, at)).unwrap().1.join("\n");
    assert!(tip.contains("rust_panic"), "{tip}");

    // F5: the adapter's filters (its defaults) and the panic function
    // breakpoint sent; past the breakpoint, the panic stops it in std, shown
    // at main's line, with its message.
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    assert!(console_has(&fx.app, "exception filters: cpp_throw"));
    assert!(console_has(
        &fx.app,
        "function breakpoints: __rustc::rust_panic,rust_panic"
    ));
    fx.app.run_command(Command::ContinueDebugging);
    fx.wait_until("the panic", |app| {
        stopped_at(app).is_some_and(|(name, _)| name == "main")
            && app.message.as_deref().is_some_and(|m| m.contains("panic"))
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Paused on panic: boom in main (a.rs:2)")
    );
    let screen = fx.screen();
    assert!(screen.contains("PAUSED ON PANIC"), "{screen}");
    assert!(screen.contains("main boom"), "the thread row: {screen}");
    // The adapter's filters listed with it, C++ catch off.
    let rows = run_rows_now(&mut fx);
    for id in [crate::dap::PANIC, "cpp_throw", "cpp_catch"] {
        assert!(
            rows.contains(&RunRow::Exception(id.into())),
            "{id}: {rows:?}"
        );
    }
    assert!(screen.contains("[ ] C++: on catch"), "{screen}");
    fx.app.run_command(Command::ContinueDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Panics exited with code 101")
    );

    // Space turns the panic entry off, a click C++ catch on: sent, and
    // kept per folder.
    fx.app.focus = Focus::Sidebar;
    let rows = run_rows_now(&mut fx);
    let panic = rows
        .iter()
        .position(|r| *r == RunRow::Exception(crate::dap::PANIC.into()))
        .unwrap();
    fx.app.run_view.selected = panic;
    fx.press(KeyCode::Char(' '));
    let catch = rows
        .iter()
        .position(|r| *r == RunRow::Exception("cpp_catch".into()))
        .unwrap();
    fx.draw();
    fx.click(run_row(&fx, catch));
    let entries = fx.app.dap.exception_entries();
    let on = |id: &str| entries.iter().find(|e| e.id == id).unwrap().on;
    assert!(!on(crate::dap::PANIC) && on("cpp_catch") && on("cpp_throw"));
    let session = fx.app.session();
    assert_eq!(session.exceptions.get(crate::dap::PANIC), Some(&false));
    assert_eq!(session.exceptions.get("cpp_catch"), Some(&true));

    // Off, a panic does not stop it.
    fx.app.debug_console.lines.clear();
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    assert!(console_has(
        &fx.app,
        "exception filters: cpp_throw,cpp_catch"
    ));
    assert!(console_has(&fx.app, "function breakpoints: "));
    fx.app.run_command(Command::ContinueDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Panics exited with code 101")
    );

    // A throw stops it on the exception, said by exceptionInfo.
    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.app.run_view.selected = 0;
    fx.app.last_launch = Some("Throws".into());
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.app.run_command(Command::ContinueDebugging);
    fx.wait_until("the throw", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.contains("std::runtime_error: thrown"))
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Paused on exception: std::runtime_error: thrown in main (a.rs:2)")
    );
    fx.app.run_command(Command::StopDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
fn ctrl_shift_f5_and_ctrl_k_f5_restart_debugging() {
    let source = "fn main() {\n    let x = 1;\n    let y = 2;\n}\n";
    let mut fx = debug_fixture("restart", source);
    set_breakpoints(&mut fx, &[1]);
    let ctrl_shift = KeyModifiers::CONTROL | KeyModifiers::SHIFT;

    // Nothing launched yet: it says so.
    fx.key(KeyCode::F(5), ctrl_shift);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Nothing to restart: F5 starts")
    );

    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    // Stepped on, then restarted: back at the first breakpoint.
    fx.key(KeyCode::F(10), KeyModifiers::NONE);
    fx.wait_until("the step", |app| {
        stopped_at(app) == Some(("main".into(), 2))
    });
    fx.key(KeyCode::F(5), ctrl_shift);
    assert_eq!(fx.app.message.as_deref(), Some("Starting mock…"));
    fx.wait_until("the restart", |app| {
        stopped_at(app) == Some(("main".into(), 1))
    });

    // Ctrl+K F5, where kitty keeps Ctrl+Shift+F5.
    fx.key(KeyCode::F(10), KeyModifiers::NONE);
    fx.wait_until("the step", |app| {
        stopped_at(app) == Some(("main".into(), 2))
    });
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the restart", |app| {
        stopped_at(app) == Some(("main".into(), 1))
    });
    fx.app.run_command(Command::StopDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
fn another_threads_frames_load_when_opened_and_can_be_chosen() {
    let source = "fn main() {\n    let a = 1;\n    let b = 2;\n}\n";
    let mut fx = debug_fixture("threads", source);
    set_breakpoints(&mut fx, &[2]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.wait_until("the threads", |app| app.dap.threads().0.len() == 2);
    fx.app.show_view(Activity::Run);
    fx.app.focus = Focus::Sidebar;
    fx.app.run_view.folded = vec![
        RunSection::Variables,
        RunSection::Watch,
        RunSection::Breakpoints,
    ];
    let worker = RunRow::Thread {
        id: 2,
        name: "worker".into(),
        stopped: false,
    };
    let rows = run_rows_now(&mut fx);
    let at = rows.iter().position(|r| *r == worker).unwrap();
    assert_eq!(rows.len(), at + 2, "folded: {rows:?}");
    let screen = fx.screen();
    assert!(
        screen.contains("▸ worker") && screen.contains("▾ main"),
        "{screen}"
    );
    let tip = fx.app.row_tip(run_row(&fx, at)).unwrap().1.join("\n");
    assert!(tip.contains("Enter or a click shows its frames"), "{tip}");

    // A click: its frames, fetched; the stop's reason stays with main.
    fx.click(run_row(&fx, at));
    fx.wait_until("its frames", |app| app.dap.thread_frames(2).is_some());
    let rows = run_rows_now(&mut fx);
    assert_eq!(
        rows[at + 1..at + 3],
        [RunRow::OtherFrame(2, 0), RunRow::OtherFrame(2, 1)]
    );
    let screen = fx.screen();
    assert!(
        screen.contains("▾ worker") && screen.contains("a.rs:1"),
        "{screen}"
    );
    // ← hides them, → shows them again.
    fx.app.run_view.selected = at;
    fx.press(KeyCode::Left);
    assert!(!run_rows_now(&mut fx).contains(&RunRow::OtherFrame(2, 0)));
    fx.press(KeyCode::Right);
    assert!(run_rows_now(&mut fx).contains(&RunRow::OtherFrame(2, 0)));

    // Choosing its frame: worker's the thread now, its values shown, main
    // still listed with its frames, the reason with it.
    fx.app.run_view.folded = vec![RunSection::Watch, RunSection::Breakpoints];
    let rows = run_rows_now(&mut fx);
    let frame = rows
        .iter()
        .position(|r| *r == RunRow::OtherFrame(2, 0))
        .unwrap();
    fx.click(run_row(&fx, frame));
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 0);
    settle(&mut fx, "worker's locals", |app| {
        value_rows(app)
            .iter()
            .any(|(_, name, value)| name == "job" && value == "7")
    });
    let (_, focused, _) = fx.app.dap.threads();
    assert_eq!(focused, Some(2));
    assert_eq!(fx.app.dap.stopped_thread(), Some(1));
    let rows = run_rows_now(&mut fx);
    assert!(rows.contains(&RunRow::OtherFrame(1, 0)), "main's: {rows:?}");
    let screen = fx.screen();
    assert!(screen.contains("PAUSED ON BREAKPOINT"), "{screen}");

    // A step goes to it; the next stop is main's again.
    fx.key(KeyCode::F(10), KeyModifiers::NONE);
    fx.wait_until("the step", |app| {
        app.debug_console
            .lines
            .iter()
            .any(|(_, t)| t == "next thread 2")
    });
    fx.app.run_command(Command::StopDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
fn long_arrays_open_in_pages_fetched_as_they_open() {
    let source = "fn main() {\n    let items = vec![0; 2500];\n    println!();\n}\n";
    let launch = r#"{"configurations": [{"name": "Arrays", "type": "mock", "request": "launch",
        "program": "${workspaceFolder}/arrays", "console": "internalConsole"}]}"#;
    let mut fx = Fixture::new(
        "arrays",
        &[("a.rs", source), (".vscode/launch.json", launch)],
    );
    fx.app.dap.set_configs(vec![crate::dap::mock::config()]);
    fx.open("a.rs");
    set_breakpoints(&mut fx, &[2]);
    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.app.show_view(Activity::Run);
    fx.app.focus = Focus::Sidebar;
    fx.app.run_view.folded = vec![
        RunSection::Watch,
        RunSection::CallStack,
        RunSection::Breakpoints,
    ];
    settle(&mut fx, "the locals", |app| row_named_opt(app, "items"));
    let console = |app: &App| -> Vec<String> {
        app.debug_console
            .lines
            .iter()
            .map(|(_, t)| t.clone())
            .collect()
    };

    // 2500 by index: its length by name, then 25 pages of 100; none of its
    // elements fetched.
    let items = row_named(&fx.app, "items");
    fx.click(run_row(&fx, items));
    settle(&mut fx, "its length", |app| row_named_opt(app, "len"));
    let names: Vec<String> = value_rows(&fx.app)
        .into_iter()
        .filter(|(depth, ..)| *depth == 2)
        .map(|(_, name, _)| name)
        .collect();
    assert_eq!(names.len(), 26, "{names:?}");
    assert_eq!(names[..3], ["len", "[0..99]", "[100..199]"]);
    assert_eq!(names[25], "[2400..2499]");
    assert!(!console(&fx.app).iter().any(|l| l.contains("elements")));
    let screen = fx.screen();
    assert!(screen.contains("[100..199]"), "{screen}");
    let page = row_named(&fx.app, "[100..199]");
    let tip = fx.app.row_tip(run_row(&fx, page)).unwrap().1;
    assert_eq!(tip[0], "Elements 100 to 199");

    // A page opens to its elements, those alone fetched.
    fx.click(run_row(&fx, page));
    settle(&mut fx, "its elements", |app| row_named_opt(app, "[150]"));
    assert!(console(&fx.app).contains(&"elements 100+100".to_string()));
    assert!(!console(&fx.app).iter().any(|l| l == "all elements"));
    let values = value_rows(&fx.app);
    assert!(
        values.contains(&(3, "[150]".into(), "300".into())),
        "{values:?}"
    );
    assert!(
        !values
            .iter()
            .any(|(_, name, _)| name == "[99]" || name == "[200]")
    );
    // Not a value: Copy Value and Add to Watch leave a page be.
    fx.app.run_view.selected = row_named(&fx.app, "[100..199]");
    fx.app.clipboard.copy(crate::clipboard::Clip {
        text: "before".into(),
        linewise: false,
    });
    fx.app.run_command(Command::CopyValue);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, "before");

    // One sent whole, 150 (an adapter that does not count them): in pages
    // all the same, nothing more asked for.
    fx.app.run_view.toggled.remove(&{
        let RunRow::Value { key, .. } = &fx.app.run_rows()[items] else {
            unreachable!()
        };
        key.clone()
    });
    let flat = row_named(&fx.app, "flat");
    fx.click(run_row(&fx, flat));
    settle(&mut fx, "its pages", |app| row_named_opt(app, "[100..149]"));
    let pages = row_named(&fx.app, "[100..149]");
    fx.click(run_row(&fx, pages));
    fx.draw();
    let values = value_rows(&fx.app);
    assert!(
        values.contains(&(3, "[149]".into(), "298".into())),
        "{values:?}"
    );
    assert!(
        !values.iter().any(|(_, name, _)| name == "[0]"),
        "{values:?}"
    );

    // One that sends them all for a page (gdb): its other pages taken from
    // those, not asked for again.
    // (Below the list's end: by the keys.)
    fx.app.run_view.selected = row_named(&fx.app, "greedy");
    fx.press(KeyCode::Enter);
    settle(&mut fx, "its pages", |app| row_named_opt(app, "[200..299]"));
    // Its pages: those after it.
    let after = |app: &App, name: &str| {
        let greedy = row_named(app, "greedy");
        let rows = app.run_rows();
        greedy
            + rows[greedy..]
                .iter()
                .position(|r| matches!(r, RunRow::Value { name: n, .. } if n == name))
                .unwrap()
    };
    let page = after(&fx.app, "[0..99]");
    let RunRow::Value { key, .. } = &fx.app.run_rows()[page] else {
        unreachable!()
    };
    let first = key.clone();
    fx.app.run_view.selected = page;
    fx.press(KeyCode::Enter);
    settle(&mut fx, "its elements", |app| row_named_opt(app, "[50]"));
    fx.app.toggle_value(&first);
    fx.app.run_view.selected = after(&fx.app, "[200..299]");
    fx.press(KeyCode::Enter);
    fx.draw();
    let values = value_rows(&fx.app);
    assert!(
        values.contains(&(3, "[250]".into(), "500".into())),
        "{values:?}"
    );
    let asked = console(&fx.app).iter().filter(|l| *l == "greedy").count();
    assert_eq!(asked, 1);

    fx.app.run_command(Command::StopDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}

#[test]
fn f2_sets_a_variables_value_through_the_adapter() {
    let source = "fn main() {\n    let a = 1;\n    let b = 2;\n}\n";
    let mut fx = debug_fixture("set_value", source);
    set_breakpoints(&mut fx, &[1]);
    // Not paused: nothing to set.
    fx.app.run_command(Command::SetValue);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Values are set while paused")
    );

    fx.key(KeyCode::F(5), KeyModifiers::NONE);
    fx.wait_until("the stop", |app| stopped_at(app).is_some());
    fx.app.show_view(Activity::Run);
    fx.app.focus = Focus::Sidebar;
    fx.app.run_view.folded = vec![RunSection::CallStack, RunSection::Breakpoints];
    settle(&mut fx, "the locals", |app| row_named_opt(app, "line"));

    // F2 on a variable: its value, selected, to type over.
    fx.app.run_view.selected = row_named(&fx.app, "line");
    fx.press(KeyCode::F(2));
    let prompt = fx.app.prompt.as_ref().expect("a prompt");
    assert_eq!(prompt.title, "Set Value: line (Enter)");
    assert_eq!(prompt.field.text, "2");
    fx.type_text("40");
    fx.press(KeyCode::Enter);
    assert!(fx.app.prompt.is_none());
    settle(&mut fx, "the new value", |app| {
        value_rows(app).contains(&(1, "line".into(), "40".into()))
    });
    assert_eq!(fx.app.message.as_deref(), Some("line = 40"));

    // A struct's field, set in the struct; the menu has it too.
    fx.app.run_view.selected = row_named(&fx.app, "point");
    fx.press(KeyCode::Right);
    settle(&mut fx, "point's fields", |app| row_named_opt(app, "y"));
    let y = row_named(&fx.app, "y");
    fx.mouse(MouseEventKind::Down(MouseButton::Right), run_row(&fx, y));
    let screen = fx.screen();
    let set = find_on(&screen, "Set Value").expect("in the menu");
    fx.click(Position::new(set.x + 1, set.y));
    fx.type_text("9");
    fx.press(KeyCode::Enter);
    settle(&mut fx, "y set", |app| {
        value_rows(app).contains(&(2, "y".into(), "9".into()))
    });
    assert!(value_rows(&fx.app).contains(&(1, "line".into(), "40".into())));

    // One the adapter refuses says why; the value stays.
    fx.app.run_view.selected = row_named(&fx.app, "line");
    fx.press(KeyCode::F(2));
    fx.type_text("oops");
    fx.press(KeyCode::Enter);
    fx.wait_until("the refusal", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Could not"))
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Could not set line: cannot parse \"oops\"")
    );
    fx.draw();
    assert!(value_rows(&fx.app).contains(&(1, "line".into(), "40".into())));

    // A watch: this adapter cannot set expressions.
    fx.app.run_view.watches = vec!["line".into()];
    fx.draw();
    fx.app.run_view.selected = fx
        .app
        .run_rows()
        .iter()
        .position(|r| *r == RunRow::Watch(0))
        .unwrap();
    fx.app.run_command(Command::SetValue);
    assert!(fx.app.prompt.is_none());
    assert_eq!(
        fx.app.message.as_deref(),
        Some("mock cannot set watch expressions' values")
    );
    fx.app.run_command(Command::StopDebugging);
    fx.wait_until("the end", |app| app.dap.state().is_none());
}
