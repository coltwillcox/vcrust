//! The status bar's items and the hovers that say what things are.

use super::*;

#[test]
fn the_status_bars_position_and_hint_are_clickable() {
    let mut fx = Fixture::new("status-clicks", &[("a.txt", "one\ntwo\n")]);
    fx.open("a.txt");
    fx.app.message = None;

    // Ln, Col: Go to Line.
    let screen = fx.screen();
    let position = find_on(&screen, "Ln 1, Col 1").expect(&screen);
    fx.click(position);
    let prompt = fx.app.quick.as_ref().map(|q| q.field.text.clone());
    assert_eq!(prompt.as_deref(), Some(":"), "Go to Line is open");
    fx.press(KeyCode::Esc);

    // Hint parts run: Ctrl+B toggles the sidebar, Ctrl+S saves. (Each run
    // draws its own three.)
    fx.app.key_hints = vec![
        (Command::ToggleSidebar, "sidebar"),
        (Command::Save, "save"),
        (Command::Quit, "quit"),
    ];
    fx.app.message = None;
    let visible = fx.app.layout.sidebar_visible;
    let screen = fx.screen();
    let sidebar = find_on(&screen, "Ctrl+B sidebar").expect(&screen);
    fx.click(sidebar);
    assert_ne!(fx.app.layout.sidebar_visible, visible);

    fx.type_text("x");
    fx.app.message = None;
    let screen = fx.screen();
    let save = find_on(&screen, "Ctrl+S save").expect(&screen);
    fx.click(save);
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "xone\ntwo\n");

    // Quit is key-only.
    fx.app.message = None;
    let screen = fx.screen();
    let quit = find_on(&screen, "Ctrl+Q").expect(&screen);
    fx.click(quit);
    assert!(!fx.app.should_quit);

    crate::settings::apply(crate::settings::Settings {
        key_hints: false,
        ..Default::default()
    });
    assert!(
        !fx.screen().contains("Ctrl+B sidebar"),
        "vcrust.keyHints off"
    );
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn each_run_draws_its_own_key_hints() {
    let draws: std::collections::HashSet<_> = (0..20)
        .map(|_| {
            let hints = crate::app::shuffled_key_hints();
            assert_eq!(
                hints.len(),
                crate::app::status_bar::KEY_HINTS.len(),
                "all of them"
            );
            hints[..3].to_vec()
        })
        .collect();
    assert!(draws.len() > 1, "not the same three every time");
}

#[test]
fn the_status_bars_language_and_indentation_pick() {
    let mut fx = Fixture::new("status-pickers", &[("a.txt", "x\n\ty\n")]);
    fx.open("a.txt");
    fx.app.message = None;
    let click_item = |fx: &mut Fixture, text: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, text).expect(&screen);
        fx.click(at);
    };

    // Language: picked by typing.
    click_item(&mut fx, "Plain Text");
    let quick = fx.app.quick.as_ref().expect("the languages");
    assert_eq!(quick.items[0].label, "Plain Text", "the current one first");
    fx.type_text("python");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.workspace.active().unwrap().language(), "Python");
    assert!(fx.screen().contains("Python"));
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('m'));
    assert!(fx.app.quick.is_some(), "Ctrl+K M");
    fx.press(KeyCode::Esc);

    // Indentation actions; conversion is one undo step.
    fx.app.message = None;
    click_item(&mut fx, "Tab Size: 4");
    fx.type_text("to spaces");
    fx.press(KeyCode::Enter);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.contents(), "x\n    y\n");
    assert!(fx.screen().contains("Spaces: 4"));

    // Tab size.
    fx.app.message = None;
    click_item(&mut fx, "Spaces: 4");
    fx.type_text("tab display");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.quick.as_ref().unwrap().selected, 3, "the size now");
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Enter);
    let file = fs::read_to_string(fx.app.settings_path.clone().unwrap()).unwrap();
    assert!(file.contains("\"editor.tabSize\": 2"), "{file}");
}

#[test]
fn buttons_say_what_they_do_and_their_keys() {
    let Some(mut fx) = Fixture::with_git("tips", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.open("a.txt");
    fx.app.run_command(Command::ShowExplorer);
    fx.draw();
    let at = |rect: Rect| Position::new(rect.x + 1, rect.y);

    let new_file = fx
        .app
        .view
        .explorer_hits
        .iter()
        .find(|(_, a)| *a == crate::explorer::Action::NewFile)
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(new_file)), ["New File..."]);
    let split = fx.app.view.split_buttons[0].0;
    assert_eq!(fx.hover_lines(at(split)), ["Split Editor Right (Ctrl+\\)"]);

    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let hit = |fx: &Fixture, button: ScmButton| {
        fx.app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == button)
            .unwrap()
            .0
    };
    let stash = hit(&fx, ScmButton::Stash);
    assert_eq!(fx.hover_lines(at(stash)), ["Stash (Ctrl+K Ctrl+Z)"]);
    let stage = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, ScmButton::Stage(_)))
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(stage)), ["Stage Changes (+)"]);
    // Another button: its hover at once.
    let discard = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, ScmButton::Discard(_)))
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(discard)), ["Discard Changes (Delete)"]);

    fx.app.run_command(Command::FindInFiles);
    fx.draw();
    let case = fx
        .app
        .view
        .search_hits
        .iter()
        .find(|(_, b)| *b == Button::Case)
        .unwrap()
        .0;
    assert_eq!(fx.hover_lines(at(case)), ["Match Case (Alt+C)"]);
    // Off buttons: no tip.
    let input = fx
        .app
        .view
        .search_hits
        .iter()
        .find(|(_, b)| *b == Button::FindInput)
        .unwrap()
        .0;
    assert!(fx.hover_lines(at(input)).is_empty());
}

#[test]
fn status_bar_items_say_what_they_show_and_do() {
    let Some(mut fx) = Fixture::with_git("status-tips", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(&root, &["init", "-q", "--bare", bare_path]));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Second"]));
    fx.app.refresh_git();
    fx.wait_until("ahead", |app| {
        app.git
            .snapshot
            .upstream
            .as_ref()
            .is_some_and(|u| u.ahead == 1)
    });
    fx.open("a.txt");
    fx.app.message = None;
    fx.draw();
    let item = |fx: &Fixture, item: StatusItem| {
        let rect = fx
            .app
            .view
            .status_items
            .iter()
            .find(|(_, i)| *i == item)
            .unwrap()
            .0;
        Position::new(rect.x + 1, rect.y)
    };
    let branch = fx.app.git.snapshot.branch.clone().unwrap();

    let lines = fx.hover_lines(item(&fx, StatusItem::Branch));
    assert_eq!(lines[0], format!("{branch}, tracking origin/{branch}"));
    let lines = fx.hover_lines(item(&fx, StatusItem::Sync));
    assert_eq!(
        lines[0],
        format!("0 commits to pull, 1 commit to push (origin/{branch})")
    );
    let lines = fx.hover_lines(item(&fx, StatusItem::Position));
    assert_eq!(lines, ["Go to Line/Column (Ctrl+G)"]);
    let lines = fx.hover_lines(item(&fx, StatusItem::Language));
    assert_eq!(lines, ["Select Language Mode (Ctrl+K M)"]);
    assert_eq!(
        fx.hover_lines(item(&fx, StatusItem::Badge)),
        ["No unsaved changes"]
    );
    fx.type_text("x");
    fx.app.message = None;
    fx.app.hover = None;
    let lines = fx.hover_lines(item(&fx, StatusItem::Badge));
    assert_eq!(lines, ["a.txt has unsaved changes", "Save (Ctrl+S)"]);
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn changed_and_explorer_rows_say_their_path_and_change() {
    let Some(mut fx) = Fixture::with_git(
        "row-tips",
        &[
            ("dir/a.txt", "a\n"),
            ("dir/b.txt", "b\n"),
            (".gitignore", "out/\n"),
            ("out/x.txt", "x\n"),
        ],
    ) else {
        return;
    };
    fs::write(fx.path("dir/a.txt"), "x\n").unwrap();
    fs::write(fx.path("dir/c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);
    let row_of = |fx: &mut Fixture, text: &str| {
        fx.app.hover = None;
        let screen = fx.screen();
        find_on(&screen, text).expect(&screen)
    };

    fx.app.run_command(Command::ShowSourceControl);
    let a = row_of(&mut fx, "    a.txt");
    assert_eq!(
        fx.hover_lines(Position::new(a.x + 5, a.y)),
        [native("dir/a.txt").as_str(), "Modified"]
    );
    let c = row_of(&mut fx, "    c.txt");
    assert_eq!(
        fx.hover_lines(Position::new(c.x + 5, c.y)),
        [native("dir/c.txt").as_str(), "Untracked"]
    );

    fx.app.run_command(Command::ShowExplorer);
    fx.app.explorer.reveal(&fx.path("dir/a.txt"));
    let dir = row_of(&mut fx, " dir");
    assert_eq!(
        fx.hover_lines(Position::new(dir.x + 2, dir.y)),
        ["dir", "2 changed files inside"]
    );
    let a = row_of(&mut fx, " a.txt");
    assert_eq!(
        fx.hover_lines(Position::new(a.x + 2, a.y)),
        [native("dir/a.txt").as_str(), "Modified"]
    );
    let out = row_of(&mut fx, " out");
    assert_eq!(
        fx.hover_lines(Position::new(out.x + 2, out.y)),
        ["out", "Ignored by git"]
    );
}

#[test]
fn the_blame_says_its_commit_in_full() {
    let Some(mut fx) = Fixture::with_git("blame-tip", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 1);
    let blame_at = |fx: &mut Fixture| {
        fx.app.track_blame();
        fx.app.look_up_blame();
        fx.wait_until("the commit", |app| app.blame_text().is_some());
        fx.draw();
        let rect = fx.app.view.blame.expect("drawn");
        Position::new(rect.x + 2, rect.y)
    };

    // Committed line: the full commit, then the click action.
    let at = blame_at(&mut fx);
    let lines = fx.hover_lines(at);
    let commit = &fx.app.graph.commits[0];
    assert_eq!(lines[0], commit.summary);
    assert!(lines.contains(&commit.id.to_string()), "{lines:?}");
    assert_eq!(
        lines.last().unwrap(),
        "Click to open what it did to the file"
    );

    // Changed line.
    fx.app.hover = None;
    fx.press(KeyCode::Down);
    let at = blame_at(&mut fx);
    assert_eq!(
        fx.hover_lines(at),
        ["Not committed yet", "Click to open the file's changes"]
    );
}

#[test]
fn search_outline_and_problem_rows_say_them_whole() {
    let text = "struct Point {\n    x: i32,\n}\n\nfn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("list-tips", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the symbols and problems", |app| {
        app.doc_symbols(&path).is_some() && !app.lsp.diagnostics(&path).is_empty()
    });
    let row_of = |fx: &mut Fixture, text: &str| {
        fx.app.hover = None;
        let screen = fx.screen();
        let at = find_on(&screen, text).expect(&screen);
        Position::new(at.x + 1, at.y)
    };

    // Outline: kind and lines.
    fx.app.run_command(Command::ShowOutline);
    let point = row_of(&mut fx, "S Point");
    let lines = fx.hover_lines(point);
    assert_eq!(&lines[..2], ["Point", "struct, lines 1–3"]);

    // Problems: message, then location.
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let row = fx.app.view.problem_rows[0].0;
    let lines = fx.hover_lines(Position::new(row.x + 4, row.y));
    assert!(
        lines[0].ends_with("bad call") || lines[0].contains("bad call"),
        "{lines:?}"
    );
    assert_eq!(lines.last().unwrap(), "a.rs:6:5");

    // Search: full match line and place; file count.
    fx.app.run_command(Command::FindInFiles);
    fx.type_text("bad");
    fx.press(KeyCode::Enter);
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (1, 1)
    });
    let found = row_of(&mut fx, "bad();");
    assert_eq!(fx.hover_lines(found), ["bad();", "a.rs:6"]);
    let list = fx.app.view.sidebar_list;
    let file = Position::new(list.x + 3, list.y);
    assert_eq!(fx.hover_lines(file), ["a.rs", "1 match"]);
}

#[test]
fn a_stash_row_says_its_message_and_name() {
    let Some(mut fx) = Fixture::with_git("stash-tip", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(
        &root,
        &["stash", "push", "-q", "-m", "half done"]
    ));
    fx.app.refresh_git();
    fx.wait_until("the stash", |app| app.git.snapshot.stashes.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let screen = fx.screen();
    // Truncated by buttons: the hover is complete.
    let at = find_on(&screen, ": half").expect(&screen);
    let lines = fx.hover_lines(Position::new(at.x + 1, at.y));
    assert!(lines[0].ends_with("half done"), "{lines:?}");
    assert_eq!(lines[1], "stash@{0}");
}

#[test]
fn conflict_actions_chevrons_and_the_badge_say_what_they_are() {
    let Some(mut fx) = Fixture::with_git(
        "small-tips",
        &[("a.rs", "fn main() {\n    let a = 1;\n    let b = 2;\n}\n")],
    ) else {
        return;
    };
    fs::write(fx.path("c.txt"), "<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> b\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.change_count() == 1);
    fx.resize(200, 30);

    // Badge count under the icon name.
    fx.draw();
    let bar = fx.app.view.areas.activity_bar;
    let icon = (bar.y..bar.bottom())
        .map(|y| Position::new(bar.x + 1, y))
        .find(|&p| {
            crate::ui::activity_at(bar, p, fx.app.open_view())
                == Some(crate::ui::ActivityHit::View(Activity::SourceControl))
        })
        .unwrap();
    assert_eq!(fx.hover_lines(icon), ["Source Control", "1 pending change"]);

    // Conflict action: full name and key.
    fx.app.hover = None;
    fx.open("c.txt");
    fx.draw();
    let &(rect, ..) = fx
        .app
        .view
        .conflict_actions
        .iter()
        .find(|(.., a)| *a == crate::editor::ConflictAction::Compare)
        .unwrap();
    let at = Position::new(rect.x + 1, rect.y);
    assert_eq!(fx.hover_lines(at), ["Compare Changes (Ctrl+K Ctrl+C)"]);

    // Fold chevron: action and lines.
    fx.app.hover = None;
    fx.open("a.rs");
    fx.draw();
    let text = fx.app.view.groups[0].text;
    let chevron = Position::new(text.x - 2, text.y);
    assert_eq!(
        fx.hover_lines(chevron),
        ["Fold (Ctrl+K Ctrl+L)", "lines 2–3"]
    );
    fx.app.hover = None;
    fx.click(chevron);
    assert_eq!(
        fx.hover_lines(chevron),
        ["Unfold (Ctrl+K Ctrl+L)", "lines 2–3 hidden"]
    );
}

#[test]
fn settings_turn_the_hovers_off() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("hover-settings", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the problems", |app| !app.lsp.diagnostics(&path).is_empty());
    fx.draw();
    let split = fx.app.view.split_buttons[0].0;
    let split = Position::new(split.x + 1, split.y);
    let text_area = fx.app.view.groups[0].text;
    let bad = Position::new(text_area.x + 5, text_area.y + 1);
    let target = |fx: &mut Fixture, at| {
        fx.draw();
        fx.app.hover_target(at)
    };
    assert!(matches!(
        target(&mut fx, split),
        Some(HoverTarget::Tip { .. })
    ));
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));

    // Workbench hovers off: buttons silent, text still shows.
    fx.app
        .set_setting("vcrust.workbenchHovers", Some(false.into()));
    assert_eq!(target(&mut fx, split), None);
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));

    // Text hovers off too; Ctrl+K Ctrl+I still works.
    fx.app
        .set_setting("editor.hover.enabled", Some("off".into()));
    assert_eq!(target(&mut fx, bad), None);
    fx.app.workspace.active_mut().unwrap().go_to(1, 5);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('i'), KeyModifiers::CONTROL);
    assert!(matches!(
        fx.app.hover.as_ref().map(|h| &h.target),
        Some(HoverTarget::Text { .. })
    ));

    // Back on.
    fx.app
        .set_setting("editor.hover.enabled", Some("on".into()));
    fx.app.set_setting("vcrust.workbenchHovers", None);
    assert!(matches!(
        target(&mut fx, split),
        Some(HoverTarget::Tip { .. })
    ));
    assert!(matches!(
        target(&mut fx, bad),
        Some(HoverTarget::Text { .. })
    ));
}

#[test]
fn each_kind_of_hover_waits_its_own_delay() {
    let text = "fn main() {\n    bad();\n}\n";
    let mut fx = Fixture::new("hover-delays", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the problems", |app| !app.lsp.diagnostics(&path).is_empty());
    fx.app
        .set_setting("workbench.hover.delay", Some(3000.into()));
    fx.app.set_setting("editor.hover.delay", Some(0.into()));
    fx.draw();
    let split = fx.app.view.split_buttons[0].0;
    let text_area = fx.app.view.groups[0].text;
    let wait_at = |fx: &mut Fixture, at| {
        fx.app.hover = None;
        fx.draw();
        fx.mouse(MouseEventKind::Moved, at);
        fx.app.hover_wait().expect("a hover waiting")
    };

    let wait = wait_at(&mut fx, Position::new(split.x + 1, split.y));
    assert!(wait > Duration::from_millis(2500), "{wait:?}");
    let wait = wait_at(&mut fx, Position::new(text_area.x + 5, text_area.y + 1));
    assert_eq!(wait, Duration::ZERO);
}
