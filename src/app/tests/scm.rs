//! Git: diffs, Source Control, the graph, blame, branches, stashes and
//! conflicts.

use super::*;

#[test]
fn alt_f5_goes_to_the_next_change() {
    let mut fx = Fixture::new("changes", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let b = 2;\n}\n",
    );
    fx.draw();
    fx.key(KeyCode::F(5), KeyModifiers::ALT);
    assert_eq!(fx.cursor().0, 1, "a changed");
    fx.key(KeyCode::F(5), KeyModifiers::ALT);
    assert_eq!(fx.cursor().0, 3, "println added");
}

#[test]
fn a_diff_shows_the_old_text_beside_the_new() {
    let mut fx = Fixture::new("diff", &[("main.rs", RUST)]);
    fx.resize(140, 30);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let c = 3;\n}\n",
    );
    let path = fx.path("main.rs");
    fx.app.open_diff(path, DiffKind::WorkingTree, true);
    let screen = fx.screen();
    assert!(screen.contains("main.rs (Working Tree)"));
    // Changed lines face their replacements; println has filler.
    let row = |text: &str| screen.lines().find(|line| line.contains(text)).unwrap();
    assert!(row("let a = 0;").contains("let a = 1;"));
    assert!(row("let c = 3;").contains("let b = 2;"));
    assert!(row("println!").contains("╱╱╱"));

    // Inline: removals then additions, marked.
    fx.app.diff_inline = true;
    let screen = fx.screen();
    let removed = find_on(&screen, "-     let a = 0;").unwrap();
    let added = find_on(&screen, "+     let a = 1;").unwrap();
    assert!(removed.y < added.y);
}

#[test]
fn clicks_in_a_diff_place_the_cursor_on_the_new_side() {
    let mut fx = Fixture::new("diff-click", &[("main.rs", RUST)]);
    fx.resize(140, 30);
    fx.open("main.rs");
    fx.set_git_base(
        "main.rs",
        "fn main() {\n    let a = 0;\n    let c = 3;\n}\n",
    );
    let path = fx.path("main.rs");
    fx.app.open_diff(path.clone(), DiffKind::WorkingTree, true);
    let screen = fx.screen();
    let at = find_on(&screen, "let b").unwrap();
    fx.click(at);
    assert_eq!(fx.cursor(), (2, 4));

    // Dragging selects past filler to the target line.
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

    // Inline: the added row takes the click.
    fx.app.diff_inline = true;
    let screen = fx.screen();
    let at = find_on(&screen, "+     let a = 1;").unwrap();
    fx.click(Position::new(at.x + 6, at.y));
    assert_eq!(fx.cursor(), (1, 4));

    // Clicks on the old side go to the facing new line's start.
    fx.app.diff_inline = false;
    let screen = fx.screen();
    fx.click(find_on(&screen, "let c").unwrap());
    assert_eq!(fx.cursor(), (2, 0));

    // Staged diffs are read-only and cursorless: clicks do nothing.
    fx.app.open_diff(path, DiffKind::Staged, true);
    let screen = fx.screen();
    fx.click(find_on(&screen, "let a = 0;").unwrap());
    assert_eq!(fx.cursor(), (2, 0));
}

pub(super) fn names(changes: &[git::Change]) -> Vec<String> {
    changes
        .iter()
        .map(|c| c.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn source_control_stages_commits_and_discards() {
    let Some(mut fx) = Fixture::with_git("scm", &[("a.txt", "a\nb\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nB\n").unwrap();
    fs::write(fx.path("c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);

    // `+` stages the first file, a.txt.
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.scm.selected_file().unwrap().0.path, fx.path("a.txt"));
    fx.press(KeyCode::Char('+'));
    fx.wait_until("a.txt staged", |app| app.git.snapshot.staged.len() == 1);
    assert_eq!(names(&fx.app.git.snapshot.staged), ["a.txt"]);
    let screen = fx.screen();
    assert!(screen.contains("Staged Changes"), "{screen}");
    assert!(screen.contains("Message (Enter to commit on"), "{screen}");

    // Typing in the list goes to the message; Enter commits.
    fx.type_text("Fix b");
    assert!(fx.app.scm.in_input);
    fx.press(KeyCode::Enter);
    fx.wait_until("the commit", |app| app.git.snapshot.staged.is_empty());
    assert!(fx.app.message.as_deref().unwrap().ends_with(" Fix b"));
    assert_eq!(fx.app.scm.message.text, "", "the message is used up");
    assert_eq!(names(&fx.app.git.snapshot.unstaged), ["c.txt"]);

    // Nothing staged: Enter offers to commit all.
    fs::write(fx.path("a.txt"), "a\nB\nmore\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("a.txt changed", |app| app.git.snapshot.unstaged.len() == 2);
    fx.type_text("Everything");
    fx.press(KeyCode::Enter);
    assert!(fx.app.prompt.is_some());
    fx.press(KeyCode::Enter);
    fx.wait_until("everything committed", |app| {
        app.git.snapshot.unstaged.is_empty() && app.message.as_deref() != Some("")
    });

    // Delete discards after confirming.
    fs::write(fx.path("a.txt"), "changed\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("a.txt changed", |app| app.git.snapshot.unstaged.len() == 1);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Delete);
    assert!(fx.screen().contains("Discard the changes in 'a.txt'?"));
    fx.press(KeyCode::Enter);
    fx.wait_until("a.txt discarded", |app| {
        app.git.snapshot.unstaged.is_empty()
    });
    assert_eq!(
        fs::read_to_string(fx.path("a.txt")).unwrap(),
        "a\nB\nmore\n"
    );

    // Without confirming, when told so.
    settings::apply(settings::Settings {
        confirm_discard: false,
        ..Default::default()
    });
    fs::write(fx.path("a.txt"), "again\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("a.txt changed", |app| app.git.snapshot.unstaged.len() == 1);
    fx.press(KeyCode::Delete);
    assert!(fx.app.prompt.is_none());
    fx.wait_until("a.txt discarded", |app| {
        app.git.snapshot.unstaged.is_empty()
    });
    settings::apply(settings::Settings::default());
    assert_eq!(
        fs::read_to_string(fx.path("a.txt")).unwrap(),
        "a\nB\nmore\n"
    );
}

#[test]
fn the_graph_lists_the_commits_under_the_changes() {
    let Some(mut fx) = Fixture::with_git("graph", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    assert!(Fixture::git(
        &root,
        &["commit", "-qam", "Second\n\nWhy it was."]
    ));
    assert!(Fixture::git(&root, &["tag", "v1"]));
    fs::write(fx.path("c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the history", |app| {
        app.graph.commits.len() == 2 && names(&app.git.snapshot.unstaged) == ["c.txt"]
    });

    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = fx.screen();
    assert!(screen.contains("Graph"), "{screen}");
    let second = find_on(&screen, "Second").expect(&screen);
    let first = find_on(&screen, "First").expect(&screen);
    assert!(second.y < first.y, "newest first");
    assert!(screen.contains("● ⎇ main # v1 Second"), "{screen}");
    let changes = find_on(&screen, "c.txt").unwrap();
    assert!(changes.y < second.y, "under the changes");

    // Down from the last file enters the graph; Up from its first commit
    // returns.
    fx.press(KeyCode::Down);
    assert!(fx.app.graph.active);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "Second");
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "First");
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Up);
    assert!(!fx.app.graph.active);
    assert_eq!(fx.app.scm.selected_file().unwrap().0.path, fx.path("c.txt"));
    fx.press(KeyCode::Tab);
    assert!(fx.app.graph.active);
    fx.press(KeyCode::Tab);
    assert!(!fx.app.graph.active);

    // Clicking selects a commit; its hover shows details.
    fx.click(first);
    assert!(fx.app.graph.active);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "First");
    let target = fx.app.hover_target(second).expect("a commit's hover");
    fx.app.hover = Some(Hover {
        target,
        at: second,
        since: Instant::now(),
        shown: false,
        lines: Vec::new(),
    });
    fx.app.show_hover();
    let lines = fx.app.hover.as_ref().unwrap().lines.clone();
    assert_eq!(lines[0], "Second");
    assert!(
        lines[1].starts_with("Test <test@example.com>, "),
        "{lines:?}"
    );
    assert_eq!(lines[3], "main, v1");
    assert_eq!(lines[5], "Why it was.");

    // New commits load; the heading folds.
    assert!(Fixture::git(&root, &["add", "c.txt"]));
    assert!(Fixture::git(&root, &["commit", "-qm", "Third"]));
    fx.app.refresh_git();
    fx.wait_until("the new commit", |app| app.graph.commits.len() == 3);
    assert_eq!(
        fx.app.graph.selected_commit().unwrap().summary,
        "First",
        "still selected"
    );
    let heading = find_on(&fx.screen(), "Graph").unwrap();
    fx.click(heading);
    let screen = fx.screen();
    assert!(!screen.contains("Third"), "{screen}");
    assert!(!fx.app.graph.active);
    // Folded at the bottom.
    let folded = find_on(&screen, "Graph").unwrap();
    assert!(folded.y > heading.y, "{screen}");
    fx.click(folded);
    let screen = fx.screen();
    assert!(screen.contains("Third"), "{screen}");

    // Palette: focus graph, copy ID or message.
    fx.app.focus = Focus::Editor;
    fx.app.run_command(Command::FocusGraph);
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert!(fx.app.graph.active);
    fx.press(KeyCode::Home);
    fx.press(KeyCode::Down);
    let second = fx.app.graph.commits[1].id;
    fx.app.run_command(Command::GitCopyCommitId);
    assert_eq!(fx.app.clipboard.paste().unwrap().text, second.to_string());
    let short = second.to_hex_with_len(7).to_string();
    assert_eq!(fx.app.message, Some(format!("Copied the ID of {short}")));
    fx.app.run_command(Command::GitCopyCommitMessage);
    assert_eq!(
        fx.app.clipboard.paste().unwrap().text,
        "Second\n\nWhy it was."
    );

    // Off: no graph; on: reloaded.
    fx.app
        .set_setting("scm.showHistoryGraph", Some(false.into()));
    let screen = fx.screen();
    assert!(
        !screen.contains("Graph") && !screen.contains("Third"),
        "{screen}"
    );
    assert!(!fx.app.graph.active);
    fx.app.run_command(Command::FocusGraph);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The graph is off (scm.showHistoryGraph)")
    );
    fx.app.set_setting("scm.showHistoryGraph", None);
    assert!(fx.app.graph.loading);
    fx.wait_until("the history again", |app| !app.graph.loading);
    assert!(fx.screen().contains("Third"));
}

#[test]
fn a_commits_files_open_in_read_only_diffs() {
    let Some(mut fx) = Fixture::with_git("graph-files", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    let root = fx.root.clone();
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Change two"]));
    assert!(Fixture::git(&root, &["rm", "-q", "a.txt"]));
    assert!(Fixture::git(&root, &["commit", "-qm", "Remove a"]));
    fx.app.refresh_git();
    fx.wait_until("the history", |app| {
        app.graph.commits.len() == 3 && app.git.snapshot.unstaged.is_empty()
    });
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );

    // Enter lists files; Left folds. Down goes past the Changes heading.
    fx.press(KeyCode::Down);
    assert!(!fx.app.graph.active, "on the heading");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected(), Some(Item::Commit(1)));
    fx.press(KeyCode::Enter);
    let screen = fx.screen();
    let commit = find_on(&screen, "Change two").expect(&screen);
    let file = find_on(&screen, "a.txt").expect(&screen);
    assert_eq!(file.y, commit.y + 1, "{screen}");
    fx.press(KeyCode::Left);
    assert!(!fx.app.graph.is_expanded(1));
    fx.press(KeyCode::Right);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.graph.selected(), Some(Item::File(1, 0)));

    // Enter on a file: its change (a.txt deleted).
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    let id = fx.app.graph.commits[1].id.to_hex_with_len(7).to_string();
    let screen = fx.screen();
    assert!(screen.contains(&format!("a.txt ({id})")), "{screen}");
    assert!(screen.contains("TWO"), "{screen}");
    assert!(fx.app.workspace.docs().is_empty(), "the file is not opened");
    // Read-only.
    fx.type_text("x");
    assert_eq!(
        fx.app.message.as_deref(),
        Some("This diff is read-only: open the file to edit it")
    );

    // Deleted in that commit.
    fx.app.focus = Focus::Sidebar;
    let screen = fx.screen();
    let removed = find_on(&screen, "Remove a").expect(&screen);
    fx.click(removed);
    assert!(fx.app.graph.is_expanded(0), "a click lists them too");
    fx.screen();
    let gone = Position::new(removed.x + 2, removed.y + 1);
    fx.click(gone);
    assert_eq!(fx.app.focus, Focus::Sidebar, "a click keeps the focus");
    let screen = fx.screen();
    assert_eq!(fx.app.workspace.tab_count(), 2, "{screen}");
    // Closes like any tab.
    fx.app.focus = Focus::Editor;
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 1);
}

#[test]
fn changes_stage_and_revert_from_the_gutter() {
    let base = "one\ntwo\nthree\nfour\nfive\n";
    let Some(mut fx) = Fixture::with_git("hunks", &[("a.txt", base)]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "ONE\ntwo\nthree\nfour\nFIVE\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the markers", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // Ctrl+K Ctrl+Alt+S stages only the change at the cursor.
    fx.ctrl('k');
    fx.key(
        KeyCode::Char('s'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    let path = fx.path("a.txt");
    fx.wait_until("the first change staged", |app| {
        app.git
            .snapshot
            .bases
            .get(&path)
            .cloned()
            .flatten()
            .as_deref()
            == Some("ONE\ntwo\nthree\nfour\nfive\n")
    });

    // The peek's Revert restores the index line.
    let screen = fx.screen();
    let marker = find_on(&screen, "▎  FIVE").expect(&screen);
    fx.click(marker);
    assert!(fx.app.peek.is_some(), "{screen}");
    fx.draw();
    let revert = fx
        .app
        .view
        .peek_buttons
        .iter()
        .find(|(_, b)| *b == PeekButton::Revert)
        .unwrap()
        .0;
    fx.click(revert.as_position());
    assert_eq!(fx.text(), "ONE\ntwo\nthree\nfour\nfive\n");
}

#[test]
fn the_branch_picker_creates_and_switches_branches() {
    let Some(mut fx) = Fixture::with_git("branches", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.refresh_git();
    fx.wait_until("the branch", |app| app.git.snapshot.branch.is_some());

    // Branch click lists branches; typing a name creates one.
    let screen = fx.screen();
    let branch = find_on(&screen, "⎇ main").expect(&screen);
    fx.click(branch);
    let screen = fx.screen();
    assert!(screen.contains("+ Create new branch..."), "{screen}");
    assert!(screen.contains("main"));
    fx.type_text("feature");
    assert!(fx.screen().contains("+ Create new branch 'feature'"));
    fx.press(KeyCode::Enter);
    fx.wait_until("the new branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("feature")
    });
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Switched to a new branch 'feature'")
    );

    // Picking checks out.
    fx.app.run_command(Command::GitCheckout);
    fx.type_text("main");
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(
        quick.items[0].label, "main",
        "an existing name offers no new branch"
    );
    fx.press(KeyCode::Enter);
    fx.wait_until("main again", |app| {
        app.git.snapshot.branch.as_deref() == Some("main")
    });

    // Create Branch only asks a name, and waits for one.
    fx.app.run_command(Command::GitCreateBranch);
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.is_some());
    fx.type_text("fix");
    fx.press(KeyCode::Enter);
    fx.wait_until("the fix branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("fix")
    });
}

#[test]
fn the_current_line_shows_its_blame() {
    let Some(mut fx) = Fixture::with_git("blame", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // Committed line: author, age, summary.
    fx.app.track_blame();
    assert_eq!(fx.app.blame_text(), None, "not before the cursor rests");
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());
    assert_eq!(fx.app.blame_text(), Some("Test, just now • First"));
    let screen = fx.screen();
    let row = screen.lines().find(|l| l.contains("1   one")).unwrap();
    assert!(row.contains("one   Test, just now • First"), "{screen}");

    // Changed line: uncommitted.
    fx.press(KeyCode::Down);
    fx.app.track_blame();
    assert_eq!(fx.app.blame_text(), None);
    fx.app.look_up_blame();
    assert_eq!(fx.app.blame_text(), Some("You, Uncommitted changes"));
}

#[test]
fn the_blame_can_go_in_the_status_bar() {
    let Some(mut fx) = Fixture::with_git("blame-status", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    fx.app
        .set_setting("vcrust.blamePosition", Some("statusBar".into()));
    fx.app.track_blame();
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());

    // Not after the line: in the status bar, saying it in full.
    let screen = fx.screen();
    let row = screen.lines().find(|l| l.contains("1   one")).unwrap();
    assert!(!row.contains("Test, just now"), "{screen}");
    let status = screen.lines().rev().nth(1).unwrap();
    assert!(status.contains("Test, just now • First"), "{screen}");
    assert!(fx.app.view.blame.is_none());
    let &(rect, _) = fx
        .app
        .view
        .status_items
        .iter()
        .find(|(_, item)| *item == StatusItem::Blame)
        .expect("a status item");
    let lines = fx.hover_lines(Position::new(rect.x + 1, rect.y));
    assert_eq!(
        lines.last().unwrap(),
        "Click to open what it did to the file"
    );

    // Back on the line.
    fx.app
        .set_setting("vcrust.blamePosition", Some("line".into()));
    let screen = fx.screen();
    let row = screen.lines().find(|l| l.contains("1   one")).unwrap();
    assert!(row.contains("one   Test, just now • First"), "{screen}");
    assert!(
        !fx.app
            .view
            .status_items
            .iter()
            .any(|(_, i)| *i == StatusItem::Blame)
    );
}

#[test]
fn staged_lines_blame_as_uncommitted_and_the_rest_by_their_place_in_head() {
    let Some(mut fx) = Fixture::with_git("blame-staged", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "zero\none\ntwo\n").unwrap();
    assert!(Fixture::git(&fx.root, &["add", "a.txt"]));
    fs::write(fx.path("a.txt"), "zero\none\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // Staged, not committed.
    fx.app.track_blame();
    fx.app.look_up_blame();
    assert_eq!(fx.app.blame_text(), Some("You, Uncommitted changes"));

    // Line 2 here, line 1 in HEAD.
    fx.press(KeyCode::Down);
    fx.app.track_blame();
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());
    assert_eq!(fx.app.blame_text(), Some("Test, just now • First"));

    // The marker on line 3 (`two` in the index, line 2 in HEAD) names it too.
    fx.screen();
    let text = fx.app.view.groups[0].text;
    let marker = Position::new(text.x - 3, text.y + 2);
    let target = fx.app.hover_target(marker).expect("a marker's hover");
    assert!(
        matches!(
            target,
            HoverTarget::Marker {
                base_line: Some(1),
                ..
            }
        ),
        "{target:?}"
    );
    fx.app.hover = Some(Hover {
        target,
        at: marker,
        since: Instant::now(),
        shown: false,
        lines: Vec::new(),
    });
    fx.app.show_hover();
    fx.wait_until("the commit", |app| {
        app.hover.as_ref().unwrap().lines.len() > 2
    });
    assert_eq!(fx.app.hover.as_ref().unwrap().lines[2], "First");
}

#[test]
fn the_sync_item_counts_commits_and_syncs_them() {
    let mut fx = Fixture::new("sync", &[]);
    fx.app.git.snapshot.branch = Some("main".into());
    fx.app.git.snapshot.upstream = Some(git::Upstream {
        name: "origin/main".into(),
        ahead: 1,
        behind: 2,
    });
    let screen = fx.screen();
    let item = find_on(&screen, "⟳ 2↓ 1↑").expect(&screen);
    assert!(screen.contains("⎇ main ⟳ 2↓ 1↑"), "{screen}");
    // Sync click confirms, then syncs.
    fx.click(item);
    let prompt = fx.app.prompt.as_ref().expect("the confirmation");
    assert_eq!(
        prompt.title,
        "Pull 2 commits and push 1, from and to 'origin/main'?"
    );
    fx.press(KeyCode::Esc);
    assert!(fx.app.prompt.is_none());
    fx.click(item);
    fx.press(KeyCode::Enter);
    // (Not a repository: nowhere to sync.)
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The folder currently open doesn't have a git repository")
    );

    // Clicking a choice takes it; clicking elsewhere in the prompt doesn't
    // close it.
    fx.app.message = None;
    fx.click(item);
    let title = find_on(&fx.screen(), "Pull 2 commits").unwrap();
    fx.click(Position::new(fx.app.view.prompt.right() - 2, title.y));
    assert!(fx.app.prompt.is_some(), "the border keeps it open");
    let cancel = find_on(&fx.screen(), " Cancel").unwrap();
    fx.click(cancel);
    assert!(fx.app.prompt.is_none());
    assert_eq!(fx.app.message, None, "no sync");
    fx.click(item);
    let sync = find_on(&fx.screen(), " Sync").unwrap();
    fx.click(sync);
    assert!(fx.app.prompt.is_none());
    assert_eq!(
        fx.app.message.as_deref(),
        Some("The folder currently open doesn't have a git repository")
    );

    // Up to date: icon only.
    fx.app.git.snapshot.upstream = Some(git::Upstream {
        name: "origin/main".into(),
        ahead: 0,
        behind: 0,
    });
    fx.app.message = None;
    fx.app.key_hints = vec![(Command::Save, "save")];
    let screen = fx.screen();
    assert!(screen.contains("⎇ main ⟳  Ctrl+S"), "{screen}");

    // No upstream with a remote: Publish.
    fx.app.git.snapshot.upstream = None;
    fx.app.git.snapshot.publishable = true;
    let screen = fx.screen();
    assert!(screen.contains("⎇ main ☁ Publish"), "{screen}");
}

#[test]
fn merge_conflicts_resolve_from_their_actions_and_staging_marks_them() {
    let Some(mut fx) = Fixture::with_git("merge", &[("a.txt", "a\nx\nb\n")]) else {
        return;
    };
    fx.resize(200, 30);
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    git(&["checkout", "-q", "-b", "feature"]);
    fs::write(fx.path("a.txt"), "a\ntheirs\nb\n").unwrap();
    git(&["commit", "-q", "-am", "Theirs"]);
    git(&["checkout", "-q", "main"]);
    fs::write(fx.path("a.txt"), "a\nours\nb\n").unwrap();
    git(&["commit", "-q", "-am", "Ours"]);
    assert!(
        !Fixture::git(&fx.root, &["merge", "-q", "feature"]),
        "a conflict"
    );
    fx.app.refresh_git();
    fx.wait_until("the conflict", |app| {
        app.git
            .snapshot
            .unstaged
            .iter()
            .any(|c| c.kind == ChangeKind::Conflict)
    });

    // Own section; Enter opens the file.
    fx.app.run_command(Command::ShowSourceControl);
    let screen = fx.screen();
    assert!(screen.contains("Merge Changes"), "{screen}");
    assert!(!screen.contains("Staged Changes"), "{screen}");
    fx.app.scm.in_input = false;
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.workspace.active_diff(), None);
    let ed = fx.app.workspace.active().unwrap();
    assert!(ed.buffer.path().unwrap().ends_with("a.txt"));

    // Actions above the conflict; sides colored.
    let screen = fx.screen();
    assert!(
        screen.contains("(Current Change)   Accept Current Change | Accept Incoming Change"),
        "{screen}"
    );
    assert!(screen.contains("(Incoming Change)"), "{screen}");
    let ours = find_on(&screen, "ours").unwrap();
    let theirs = find_on(&screen, "theirs").unwrap();
    assert_ne!(fx.cell_at(ours).bg, fx.cell_at(theirs).bg);

    // Clicking accepts a side; undo restores.
    let accept = find_on(&screen, "Accept Incoming Change").unwrap();
    fx.click(accept);
    assert_eq!(fx.line(1), "theirs");
    assert!(fx.app.workspace.active().unwrap().conflicts().is_empty());
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.active().unwrap().conflicts().len(), 1);

    // Compare Changes, then Accept Both from inside.
    fx.app.run_command(Command::MergeCompare);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::Conflicts));
    let screen = fx.screen();
    assert!(screen.contains("Current ↔ Incoming"), "{screen}");
    // The comparison is read-only: accepting there changes nothing.
    fx.app.workspace.active_mut().unwrap().go_to(0, 0);
    fx.app.run_command(Command::MergeAcceptAllBoth);
    assert_eq!(fx.app.message.as_deref(), Some(DIFF_READ_ONLY));
    assert_eq!(fx.app.workspace.active().unwrap().conflicts().len(), 1);
    fx.app.run_command(Command::CloseEditor);
    fx.app.run_command(Command::MergeAcceptBoth);
    assert!(fx.app.message.as_deref().unwrap().contains("not within"));
    fx.app.run_command(Command::MergeNext);
    fx.app.run_command(Command::MergeAcceptBoth);
    assert_eq!(fx.line(1), "ours");
    assert_eq!(fx.line(2), "theirs");

    // Staging resolves.
    fx.app.run_command(Command::Save);
    fx.app.run_command(Command::GitStage);
    fx.wait_until("resolved", |app| {
        app.git.snapshot.unstaged.is_empty() && app.git.snapshot.staged.len() == 1
    });
    assert!(!fx.screen().contains("Merge Changes"));
}

#[test]
fn a_files_history_follows_its_renames_and_opens_each_change() {
    let Some(mut fx) = Fixture::with_git("file-history", &[("a.txt", "one\n"), ("o.txt", "o\n")])
    else {
        return;
    };
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    fs::write(fx.path("a.txt"), "one\ntwo\n").unwrap();
    git(&["commit", "-q", "-am", "Add two"]);
    fs::write(fx.path("o.txt"), "other\n").unwrap();
    git(&["commit", "-q", "-am", "Not this file"]);
    git(&["mv", "a.txt", "b.txt"]);
    git(&["commit", "-q", "-m", "Rename it"]);
    fx.open("b.txt");

    fx.app.run_command(Command::GitViewFileHistory);
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.list_title(), Some("File History: b.txt"));
    let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["Rename it", "Add two", "First"]);
    assert!(quick.items[0].description.contains("renamed from a.txt"));
    assert!(quick.items[1].description.starts_with("Test, "));
    let screen = fx.screen();
    assert!(screen.contains("Add two"), "{screen}");

    // Before the rename: old name.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("a commit's diff");
    };
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), id)];
    assert_eq!(texts, &("one\n".to_string(), "one\ntwo\n".to_string()));
    let screen = fx.screen();
    assert!(screen.contains("a.txt ("), "{screen}");

    // First commit: all added.
    fx.open("b.txt");
    fx.app.run_command(Command::GitViewFileHistory);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("a commit's diff");
    };
    assert_eq!(fx.app.commit_texts[&(fx.path("a.txt"), id)].0, "");

    // Uncommitted: no history.
    fs::write(fx.path("new.txt"), "n\n").unwrap();
    fx.open("new.txt");
    fx.app.run_command(Command::GitViewFileHistory);
    assert!(fx.app.quick.is_none());
    assert!(fx.app.message.as_deref().unwrap().contains("no history"));
}

#[test]
fn a_graph_commits_menu_asks_then_reverts_branches_and_checks_out() {
    let Some(mut fx) = Fixture::with_git("commit-menu", &[("a.txt", "a\n")]) else {
        return;
    };
    let git = |args: &[&str]| assert!(Fixture::git(&fx.root, args), "git {args:?}");
    fs::write(fx.path("b.txt"), "b\n").unwrap();
    git(&["add", "b.txt"]);
    git(&["commit", "-q", "-m", "Add b"]);
    fs::write(fx.path("a.txt"), "a\nmore\n").unwrap();
    git(&["commit", "-q", "-am", "More a"]);
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 3);
    fx.app.run_command(Command::FocusGraph);

    // Right click: the commit's menu.
    let screen = fx.screen();
    let add_b = find_on(&screen, "Add b").expect(&screen);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), add_b);
    assert_eq!(fx.app.graph.selected_commit().unwrap().summary, "Add b");
    let screen = fx.screen();
    for item in [
        "Checkout (Detached)",
        "Create Branch...",
        "Cherry Pick",
        "Revert",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    let revert = find_on(&screen, " Revert ").expect(&screen);
    assert_eq!(revert.y, add_b.y + 1 + 5, "under the click");

    // Each confirms: Esc cancels, the first choice runs.
    fx.click(Position::new(revert.x + 1, revert.y));
    assert!(fx.app.menu.is_none());
    let screen = fx.screen();
    assert!(
        screen.contains("\"Add b\" with a new commit on main?"),
        "{screen}"
    );
    fx.press(KeyCode::Esc);
    assert!(fx.app.prompt.is_none());
    fx.app.run_command(Command::GitRevertCommit);
    fx.press(KeyCode::Enter);
    fx.wait_until("the revert", |app| app.graph.commits.len() == 4);
    assert!(fx.app.message.as_deref().unwrap().starts_with("Reverted "));
    assert_eq!(fx.app.graph.commits[0].summary, "Revert \"Add b\"");
    assert!(!fx.path("b.txt").exists());

    // Shift+F10 on the first commit; Create Branch asks a name.
    fx.app.graph.active = true;
    while fx.app.graph.selected_commit().unwrap().summary != "First" {
        fx.press(KeyCode::Down);
    }
    fx.key(KeyCode::F(10), KeyModifiers::SHIFT);
    assert!(fx.app.menu.is_some());
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.as_ref().unwrap().create_only());
    fx.type_text("old");
    fx.press(KeyCode::Enter);
    fx.wait_until("the new branch", |app| {
        app.git.snapshot.branch.as_deref() == Some("old")
    });
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "a\n");

    // Detached checkout from the palette.
    fx.wait_until("the branch's history", |app| app.graph.commits.len() == 1);
    fx.app.run_command(Command::FocusGraph);
    fx.app.run_command(Command::GitCheckoutDetached);
    assert!(fx.screen().contains("HEAD will be on no branch"));
    fx.press(KeyCode::Enter);
    fx.wait_until("detached", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.contains("on no branch"))
    });
    assert!(!Fixture::git(&fx.root, &["symbolic-ref", "-q", "HEAD"]));
}

#[test]
fn changes_are_stashed_listed_opened_applied_popped_and_dropped() {
    let Some(mut fx) = Fixture::with_git("stash", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.resize(110, 30);
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fs::write(fx.path("new.txt"), "new\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);

    // Git: Stash asks a message; changes go, untracked too.
    fx.app.run_command(Command::GitStash);
    assert!(fx.screen().contains("Stash message"));
    fx.type_text("Half done");
    fx.press(KeyCode::Enter);
    fx.wait_until("the stash", |app| {
        app.git.snapshot.stashes.len() == 1 && app.git.snapshot.unstaged.is_empty()
    });
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "a\n");
    assert!(!fx.path("new.txt").exists());

    // Listed under Stashes; → shows files, one opens.
    fx.app.run_command(Command::ShowSourceControl);
    fx.app.scm.in_input = false;
    let screen = fx.screen();
    assert!(screen.contains("Stashes"), "{screen}");
    assert!(screen.contains("▸ On main: Half"), "{screen}");
    fx.press(KeyCode::Right);
    let screen = fx.screen();
    let a = find_on(&screen, "a.txt").expect(&screen);
    assert!(find_on(&screen, "new.txt").unwrap().y > a.y, "{screen}");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let stash = fx.app.git.snapshot.stashes[0].id;
    assert_eq!(
        fx.app.workspace.active_diff(),
        Some(DiffKind::Commit(stash))
    );
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), stash)];
    assert_eq!(texts, &("a\n".to_string(), "a\nb\n".to_string()));

    // Apply keeps it; Pop takes the newest.
    fx.app.run_command(Command::GitStashApply);
    assert_eq!(fx.app.quick.as_ref().unwrap().items.len(), 1);
    fx.press(KeyCode::Enter);
    fx.wait_until("applied", |app| app.git.snapshot.unstaged.len() == 2);
    assert_eq!(fx.app.git.snapshot.stashes.len(), 1);
    fx.app.run_command(Command::GitStash);
    fx.press(KeyCode::Enter);
    fx.wait_until("the second stash", |app| {
        app.git.snapshot.stashes.len() == 2
    });
    assert!(
        fx.app.git.snapshot.stashes[0]
            .message
            .starts_with("WIP on main")
    );
    fx.app.run_command(Command::GitStashPop);
    fx.press(KeyCode::Enter);
    fx.wait_until("popped", |app| {
        app.git.snapshot.stashes.len() == 1 && app.git.snapshot.unstaged.len() == 2
    });

    // Drop confirms.
    fx.app.run_command(Command::ShowSourceControl);
    fx.app.scm.in_input = false;
    fx.press(KeyCode::End);
    // ← from its last file folds it.
    fx.press(KeyCode::Left);
    assert!(matches!(
        fx.app.scm.selected_row(),
        Some(crate::scm::ScmRow::Stash {
            expanded: false,
            ..
        })
    ));
    fx.draw();
    let drop = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| matches!(b, super::source_control::ScmButton::StashDrop(_)))
        .expect("the stash's buttons")
        .0;
    fx.click(Position::new(drop.x + 1, drop.y));
    assert!(fx.screen().contains("It cannot be undone"));
    fx.press(KeyCode::Enter);
    fx.wait_until("dropped", |app| app.git.snapshot.stashes.is_empty());
    assert!(!fx.screen().contains("Stashes"));

    // Nothing to stash or pick.
    fx.app.run_command(Command::GitStashDrop);
    assert!(fx.app.message.as_deref().unwrap().contains("no stashes"));
}

#[test]
fn conflicts_have_keys_a_status_item_and_marks() {
    let one = "<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> b\n";
    let text = format!("top\n{one}mid\n{one}end\n");
    let mut fx = Fixture::new("conflict-keys", &[("a.txt", &text)]);
    fx.open("a.txt");

    // Status count; click goes to the next.
    let screen = fx.screen();
    let item = find_on(&screen, "⇄ 2 conflicts").expect(&screen);
    fx.click(item);
    assert_eq!(fx.cursor(), (1, 0));
    // Alt+F8 / Shift+Alt+F8, wrapping.
    fx.key(KeyCode::F(8), KeyModifiers::ALT);
    assert_eq!(fx.cursor(), (7, 0));
    fx.key(KeyCode::F(8), KeyModifiers::ALT);
    assert_eq!(fx.cursor(), (1, 0));
    fx.key(KeyCode::F(8), KeyModifiers::ALT | KeyModifiers::SHIFT);
    assert_eq!(fx.cursor(), (7, 0));

    // Sides in scrollbar and minimap.
    fx.draw();
    let buf = fx.terminal.backend().buffer().clone();
    use ratatui::style::Color;
    let colors: Vec<Color> = (0..buf.area.height)
        .flat_map(|y| (0..buf.area.width).map(move |x| (x, y)))
        .map(|(x, y)| buf[(x, y)].fg)
        .collect();
    assert!(colors.contains(&Color::Rgb(0x40, 0xc8, 0xae)), "teal marks");
    assert!(colors.contains(&Color::Rgb(0x40, 0xa6, 0xff)), "blue marks");

    // Ctrl+K I incoming; C current, B both.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('i'));
    assert_eq!(fx.line(7), "theirs");
    assert!(fx.screen().contains("⇄ 1 conflict "));
    fx.app.workspace.active_mut().unwrap().go_to(1, 0);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('b'));
    assert_eq!(fx.text(), "top\nours\ntheirs\nmid\ntheirs\nend\n");
    assert!(!fx.screen().contains("⇄"));
    let shortcut = Command::MergeAcceptCurrent.key_label();
    assert_eq!(shortcut, "Ctrl+K C");
}

#[test]
fn the_history_has_a_button_a_key_and_the_blame_opens_its_commit() {
    let Some(mut fx) = Fixture::with_git("history-ways", &[("a.txt", "one\ntwo\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });

    // History button for tracked files.
    fx.draw();
    let button = fx
        .app
        .view
        .diff_buttons
        .iter()
        .find(|(_, _, b)| *b == DiffButton::History)
        .expect("the history button")
        .0;
    fx.click(Position::new(button.x + 1, button.y));
    assert_eq!(
        fx.app.quick.as_ref().unwrap().list_title(),
        Some("File History: a.txt")
    );
    fx.press(KeyCode::Esc);
    // Ctrl+K Ctrl+H too.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('h'), KeyModifiers::CONTROL);
    assert!(fx.app.quick.is_some());
    fx.press(KeyCode::Esc);

    // Blame click: the commit's change.
    fx.app.track_blame();
    fx.app.look_up_blame();
    fx.wait_until("the commit", |app| app.blame_text().is_some());
    let screen = fx.screen();
    let blame = find_on(&screen, "Test, just now").expect(&screen);
    fx.click(blame);
    let Some(DiffKind::Commit(id)) = fx.app.workspace.active_diff() else {
        panic!("the commit's diff");
    };
    let texts = &fx.app.commit_texts[&(fx.path("a.txt"), id)];
    assert_eq!(texts, &(String::new(), "one\ntwo\n".to_string()));

    // Changed line: working changes.
    fx.app.run_command(Command::CloseEditor);
    fx.press(KeyCode::Down);
    fx.app.track_blame();
    fx.app.look_up_blame();
    let screen = fx.screen();
    let blame = find_on(&screen, "You, Uncommitted").expect(&screen);
    fx.click(blame);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));
}

#[test]
fn the_selected_commit_has_a_menu_button_and_says_so() {
    let Some(mut fx) = Fixture::with_git("commit-button", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 1);
    fx.app.run_command(Command::FocusGraph);
    let screen = fx.screen();
    let first = find_on(&screen, "First").unwrap();
    // The commit's, not the title's.
    let row: String = screen.lines().nth(first.y as usize).unwrap().into();
    let x = row.chars().position(|c| c == '⋯').expect(&row) as u16;
    let button = Position::new(x, first.y);
    assert_eq!(button.y, first.y, "on the selected commit's row");
    fx.click(button);
    let menu = fx.app.menu.as_ref().expect("the commit's menu");
    assert_eq!(menu.anchor, Some((button.x - 1, button.y + 1)));
    assert!(fx.screen().contains("Cherry Pick"));
    fx.press(KeyCode::Esc);

    let lines = commit_lines(&fx.app.graph.commits[0]);
    assert!(
        lines
            .last()
            .unwrap()
            .starts_with("Right click, ⋯ or Shift+F10")
    );
}

#[test]
fn the_sections_buttons_and_keys_stash_and_pop() {
    let Some(mut fx) = Fixture::with_git("stash-buttons", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let button = |fx: &mut Fixture, which: super::source_control::ScmButton| {
        fx.draw();
        let rect = fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == which)
            .expect("the button")
            .0;
        Position::new(rect.x + 1, rect.y)
    };

    // Changes header stash asks a message.
    let stash = button(&mut fx, super::source_control::ScmButton::Stash);
    fx.click(stash);
    assert!(fx.screen().contains("Stash message"));
    fx.press(KeyCode::Enter);
    fx.wait_until("the stash", |app| app.git.snapshot.stashes.len() == 1);

    // Stashes header pop pops the newest.
    let pop = button(&mut fx, super::source_control::ScmButton::PopLatestStash);
    fx.click(pop);
    fx.wait_until("popped", |app| {
        app.git.snapshot.stashes.is_empty() && app.git.snapshot.unstaged.len() == 1
    });

    // Ctrl+K Ctrl+Z stashes; with Shift picks one to pop.
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(KeyCode::Char('z'), KeyModifiers::CONTROL);
    assert!(fx.screen().contains("Stash message"));
    fx.press(KeyCode::Enter);
    fx.wait_until("stashed again", |app| app.git.snapshot.stashes.len() == 1);
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.key(
        KeyCode::Char('Z'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(
        fx.app.quick.as_ref().unwrap().list_title(),
        Some("Pick a stash to pop")
    );
}

#[test]
fn a_changed_files_menu_opens_stages_and_unstages_it() {
    let Some(mut fx) = Fixture::with_git("change-menu", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "a\nb\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.app.run_command(Command::ShowSourceControl);
    let right_click = |fx: &mut Fixture| {
        let screen = fx.screen();
        let row = find_on(&screen, "    a.txt").expect(&screen);
        fx.mouse(MouseEventKind::Down(MouseButton::Right), row);
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    right_click(&mut fx);
    let screen = fx.screen();
    for item in [
        "Open Changes",
        "Open File",
        "Stage Changes",
        "Discard Changes",
        "View File History",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    assert!(!screen.contains("Unstage Changes"));
    choose(&mut fx, "Open Changes");
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));

    // Staged: unstage.
    fx.app.run_command(Command::ShowSourceControl);
    right_click(&mut fx);
    choose(&mut fx, "Stage Changes");
    fx.wait_until("staged", |app| app.git.snapshot.staged.len() == 1);
    right_click(&mut fx);
    assert!(fx.screen().contains("Unstage Changes"));
    choose(&mut fx, "Open File");
    assert_eq!(fx.app.workspace.active_diff(), None);
    assert!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .buffer
            .path()
            .unwrap()
            .ends_with("a.txt")
    );
}

#[test]
fn source_controls_title_commits_refreshes_and_opens_its_menu() {
    let Some(mut fx) = Fixture::with_git("scm-title", &[("a.txt", "a\n")]) else {
        return;
    };
    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let button = |fx: &Fixture, which: fn(&ScmButton) -> bool| {
        let (rect, _) = *fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| which(b))
            .expect("button");
        Position::new(rect.x + 1, rect.y)
    };
    let title_y = fx.app.view.areas.sidebar.unwrap().y;
    for which in [
        (|b: &ScmButton| *b == ScmButton::Commit) as fn(&ScmButton) -> bool,
        |b| *b == ScmButton::Refresh,
        |b| matches!(b, ScmButton::More(..)),
    ] {
        assert_eq!(button(&fx, which).y, title_y, "on the title row");
    }

    // ↻ refreshes.
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    let refresh = button(&fx, |b| *b == ScmButton::Refresh);
    fx.click(refresh);
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);

    // ⋯ opens the view menu.
    let more = button(&fx, |b| matches!(b, ScmButton::More(..)));
    fx.click(more);
    let menu = fx.app.menu.as_ref().expect("the menu");
    assert_eq!(menu.anchor, Some((more.x, more.y + 1)));
    let screen = fx.screen();
    for item in [
        "Pull",
        "Push",
        "Fetch",
        "Checkout to...",
        "Create Branch...",
        "Pop Stash...",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    let stash = find_on(&screen, "Stash ").unwrap();
    fx.click(stash);
    assert!(fx.app.prompt.is_some(), "the stash's message is asked");
}

#[test]
fn the_graph_headings_buttons_fetch_pull_and_push() {
    let Some(mut fx) = Fixture::with_git("graph-remote", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-qam", "Second"]));
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 2);
    fx.app.run_command(Command::ShowSourceControl);
    fx.draw();
    let at = |fx: &Fixture, button: ScmButton| {
        let (rect, _) = *fx
            .app
            .view
            .scm_hits
            .iter()
            .find(|(_, b)| *b == button)
            .expect("shown");
        Position::new(rect.x + 1, rect.y)
    };
    let refresh = at(&fx, ScmButton::GraphRefresh);
    for button in [
        ScmButton::GraphFetch,
        ScmButton::GraphPull,
        ScmButton::GraphPush,
    ] {
        assert_eq!(at(&fx, button).y, refresh.y, "on the heading");
    }

    // ↑ pushes.
    let push = at(&fx, ScmButton::GraphPush);
    fx.click(push);
    let count = |dir: &Path| {
        let out = Process::new("git")
            .args(["rev-list", "--count", "HEAD"])
            .current_dir(dir)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    fx.wait_until("the push", |_| count(&bare) == "2");
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn a_diffs_arrows_go_from_change_to_change() {
    let text: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    let Some(mut fx) = Fixture::with_git("diff-arrows", &[("a.txt", &text)]) else {
        return;
    };
    let changed = text
        .replace("line 3\n", "three\n")
        .replace("line 15\n", "fifteen\n");
    fs::write(fx.path("a.txt"), changed).unwrap();
    fx.app.refresh_git();
    fx.wait_until("the change", |app| app.git.snapshot.unstaged.len() == 1);
    fx.open("a.txt");
    fx.wait_until("the base", |app| {
        app.workspace
            .active()
            .is_some_and(|ed| ed.git_base().is_some())
    });
    fx.app.run_command(Command::OpenChanges);
    assert_eq!(fx.app.workspace.active_diff(), Some(DiffKind::WorkingTree));
    fx.draw();
    let at = |fx: &Fixture, button: DiffButton| {
        let &(rect, ..) = fx
            .app
            .view
            .diff_buttons
            .iter()
            .find(|(_, _, b)| *b == button)
            .unwrap();
        Position::new(rect.x + 1, rect.y)
    };
    let (next, previous) = (
        at(&fx, DiffButton::NextChange),
        at(&fx, DiffButton::PreviousChange),
    );
    assert!(previous.x < next.x, "↑ then ↓");
    assert!(next.x < at(&fx, DiffButton::OpenFile).x);

    fx.click(next);
    assert_eq!(fx.cursor().0, 2);
    fx.click(next);
    assert_eq!(fx.cursor().0, 14);
    fx.click(previous);
    assert_eq!(fx.cursor().0, 2);
}

#[test]
fn autofetch_fetches_quietly_each_period() {
    let Some(mut fx) = Fixture::with_git("autofetch", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(fx.app.autofetch_wait().is_none(), "off by default");
    settings::apply(settings::Settings {
        autofetch: true,
        autofetch_period: 60,
        ..Default::default()
    });
    assert_eq!(fx.app.autofetch_wait(), Some(Duration::ZERO), "at once");
    fx.app.message = None;
    fx.app.autofetch();
    assert!(fx.app.autofetch_wait().unwrap() > Duration::from_secs(50));
    fx.wait_until("the fetch", |app| !app.remote_busy);
    assert_eq!(fx.app.message, None, "nothing said");
    assert!(root.join(".git/FETCH_HEAD").exists());
    settings::apply(settings::Settings::default());
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn a_running_fetch_spins_in_the_status_bar() {
    let Some(mut fx) = Fixture::with_git("spinner", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    let spun = |screen: &str| {
        "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
            .chars()
            .any(|c| screen.contains(&format!("{c} Fetching...")))
    };
    fx.app.run_git(crate::git::Op::Fetch);
    let screen = fx.screen();
    assert!(spun(&screen), "{screen}");
    assert!(fx.app.view.spinning, "redraws for the next frame");
    // A key clears the message; the spinner stays till the fetch is done,
    // the key hints kept away from it.
    fx.app.key_hints = vec![(Command::Save, "save")];
    fx.press(KeyCode::Right);
    let screen = fx.screen();
    assert!(spun(&screen));
    assert!(!screen.contains("Ctrl+S save"), "{screen}");
    fx.wait_until("the fetch", |app| app.remote_progress.is_none());
    assert!(!fx.screen().contains("Fetching..."));
    assert!(!fx.app.view.spinning);

    settings::apply(settings::Settings {
        spinners: false,
        ..Default::default()
    });
    fx.app.run_git(crate::git::Op::Fetch);
    let screen = fx.screen();
    assert!(
        screen.contains("Fetching...") && !spun(&screen),
        "vcrust.spinners off"
    );
    fx.wait_until("the fetch", |app| app.remote_progress.is_none());
    settings::apply(settings::Settings::default());
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn a_commit_can_push_after_itself() {
    let Some(mut fx) = Fixture::with_git("post-commit", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    settings::apply(settings::Settings {
        post_commit_command: "push".into(),
        ..Default::default()
    });
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["add", "a.txt"]));
    fx.app.refresh_git();
    fx.wait_until("a.txt staged", |app| app.git.snapshot.staged.len() == 1);
    fx.app.scm.message = crate::field::Field::new("Second");
    fx.app.commit();
    fx.wait_until("the push", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Pushed"))
    });
    settings::apply(settings::Settings::default());
    let out = Process::new("git")
        .args(["log", "--format=%s", "-1"])
        .current_dir(&bare)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "Second");
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn a_line_between_the_changes_and_the_graph_moves_it() {
    let Some(mut fx) = Fixture::with_git("graphsash", &[("a.txt", "a\n")]) else {
        return;
    };
    fs::write(fx.path("c.txt"), "c\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the history", |app| app.graph.commits.len() == 1);
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let screen = fx.screen();
    let sash = fx.app.view.graph_sash;
    assert_eq!(sash.height, 1, "{screen}");
    let heading = find_on(&screen, "Graph").expect(&screen);
    assert_eq!(heading.y, sash.y + 1, "the line right over the heading");
    let row: String = screen.lines().nth(sash.y as usize).unwrap().into();
    assert!(row.contains("───"), "{row}");
    // Joined to the activity bar's border and the sidebar's.
    let buffer = fx.terminal.backend().buffer();
    assert_eq!(buffer[(sash.x - 1, sash.y)].symbol(), "├", "{row}");
    assert_eq!(buffer[(sash.right(), sash.y)].symbol(), "┤", "{row}");

    // Dragged down, the graph shrinks under it and stays so.
    let split = fx.app.view.graph_split;
    let to = sash.y + 5;
    fx.mouse(MouseEventKind::Down(MouseButton::Left), sash.as_position());
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(sash.x, to),
    );
    // Let go, it is redrawn in its own color.
    let up = Event::Mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        column: sash.x,
        row: to,
        modifiers: KeyModifiers::NONE,
    });
    assert!(fx.app.handle(AppEvent::Input(up)).unwrap(), "redrawn");
    assert!(!fx.app.resizing_graph);
    assert_eq!(fx.app.graph.size, split.bottom() - to - 1);
    let screen = fx.screen();
    assert_eq!(fx.app.view.graph_sash.y, to, "{screen}");
    assert_eq!(find_on(&screen, "Graph").unwrap().y, to + 1);

    // Not past the last change, nor folding the graph to its heading.
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(sash.x, to),
    );
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(sash.x, 0),
    );
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(sash.x, 200),
    );
    fx.mouse(
        MouseEventKind::Up(MouseButton::Left),
        Position::new(sash.x, 200),
    );
    fx.draw();
    assert_eq!(fx.app.graph.size, 2, "a commit row kept");
}

#[test]
fn source_control_sections_fold_and_unfold() {
    let Some(mut fx) = Fixture::with_git("scm-fold", &[("a.txt", "a\n"), ("b.txt", "b\n")]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "A\n").unwrap();
    fs::write(fx.path("b.txt"), "B\n").unwrap();
    fx.app.refresh_git();
    fx.wait_until("the changes", |app| app.git.snapshot.unstaged.len() == 2);
    fx.key(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    let open = fx.app.icons.chevron(true);
    let folded = fx.app.icons.chevron(false);
    let screen = fx.screen();
    let heading = find_on(&screen, "Changes").expect(&screen);
    assert!(screen.contains(&format!("{open} Changes")), "{screen}");

    // The mouse highlights files, not headings.
    let border = crate::theme::palette().border;
    let lit = |fx: &mut Fixture, at: Position| {
        fx.mouse(MouseEventKind::Moved, at);
        fx.draw();
        fx.terminal.backend().buffer()[at].bg == border
    };
    assert!(!lit(&mut fx, heading), "not the heading");
    let file = find_on(&screen, "a.txt").expect(&screen);
    assert!(lit(&mut fx, file), "a file");
    fx.mouse(MouseEventKind::Moved, Position::new(0, 0));

    // A click on the heading folds it, keeping its count; again unfolds.
    fx.click(heading);
    let screen = fx.screen();
    assert!(screen.contains(&format!("{folded} Changes")), "{screen}");
    assert!(!screen.contains("a.txt"), "{screen}");
    assert!(screen.contains(" 2 "), "the count stays: {screen}");
    assert!(fx.app.menu.is_none());
    fx.click(heading);
    assert!(fx.screen().contains("b.txt"));

    // Keys: Left from a file to its heading, Left folds, Right unfolds,
    // Enter toggles.
    fx.app.focus = Focus::Sidebar;
    fx.app.scm.in_input = false;
    fx.app.graph.active = false;
    fx.press(KeyCode::Home);
    fx.press(KeyCode::Down);
    assert!(fx.app.scm.selected_file().is_some());
    fx.press(KeyCode::Left);
    assert!(matches!(
        fx.app.scm.selected_row(),
        Some(crate::scm::ScmRow::Header { folded: false, .. })
    ));
    fx.press(KeyCode::Left);
    assert!(!fx.screen().contains("a.txt"));
    fx.press(KeyCode::Right);
    assert!(fx.screen().contains("a.txt"));
    fx.press(KeyCode::Enter);
    assert!(!fx.screen().contains("a.txt"));

    // A right click on the heading opens no file menu.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), heading);
    assert!(fx.app.menu.is_none());

    // Folded in the session, and back from it.
    let session = fx.app.session();
    assert_eq!(session.scm_folded, ["Changes"]);
    fx.press(KeyCode::Enter);
    assert!(fx.screen().contains("a.txt"));
    fx.app.apply_session(session);
    assert!(!fx.screen().contains("a.txt"));
}

#[test]
fn selected_lines_stage_and_unstage_alone() {
    let head = "one\ntwo\nthree\nfour\n";
    let Some(mut fx) = Fixture::with_git("line_stage", &[("a.txt", head)]) else {
        return;
    };
    // One change: two and three rewritten, x added after them.
    fs::write(fx.path("a.txt"), "one\nTWO\nTHREE\nx\nfour\n").unwrap();
    fx.open("a.txt");
    fx.wait_until("the markers", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    let path = fx.path("a.txt");
    let index = |app: &App| app.git.snapshot.bases.get(&path).cloned().flatten();

    // THREE selected: Ctrl+K Ctrl+Alt+S stages it alone, in three's place.
    let ed = fx.app.workspace.active_mut().unwrap();
    ed.go_to(2, 0);
    ed.motion(true, crate::editor::Editor::move_end);
    fx.ctrl('k');
    fx.key(
        KeyCode::Char('s'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    fx.wait_until("THREE staged", |app| {
        index(app).as_deref() == Some("one\ntwo\nTHREE\nfour\n")
    });

    // The peek's Stage, the selection in its change: TWO alone, not x.
    let ed = fx.app.workspace.active_mut().unwrap();
    ed.clear_selection();
    ed.go_to(1, 0);
    ed.motion(true, crate::editor::Editor::move_end);
    let screen = fx.screen();
    let marker = find_on(&screen, "▎  TWO").expect(&screen);
    fx.click(marker);
    assert!(fx.app.peek.is_some(), "{screen}");
    fx.draw();
    let stage = fx
        .app
        .view
        .peek_buttons
        .iter()
        .find(|(_, b)| *b == PeekButton::Stage);
    fx.click(stage.unwrap().0.as_position());
    fx.wait_until("TWO staged", |app| {
        index(app).as_deref() == Some("one\nTWO\nTHREE\nfour\n")
    });

    // Unstage works in a staged diff.
    fx.ctrl('k');
    fx.ctrl('n');
    assert!(fx.app.message.as_deref().unwrap().contains("staged diff"));

    // There, rows selected by a click and Shift+Down: THREE's row and
    // four's, so THREE alone goes back to three.
    fx.app.peek = None;
    fx.app.diff_inline = false;
    fx.resize(160, 30);
    fx.app.open_diff(path.clone(), DiffKind::Staged, true);
    let screen = fx.screen();
    let three = find_on(&screen, "THREE").expect(&screen);
    fx.click(three);
    fx.key(KeyCode::Down, KeyModifiers::SHIFT);
    let key = (path.clone(), DiffKind::Staged);
    assert_eq!(fx.app.diffs[&key].selected_rows(), Some(2..=3));
    fx.ctrl('k');
    fx.ctrl('n');
    fx.wait_until("THREE unstaged", |app| {
        index(app).as_deref() == Some("one\nTWO\nthree\nfour\n")
    });
    assert_eq!(fx.app.diffs[&key].selected_rows(), None, "cleared");
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "one\nTWO\nTHREE\nx\nfour\n",
        "the file kept"
    );

    // One row: its whole change.
    fx.draw();
    let screen = fx.screen();
    let two = find_on(&screen, "TWO").expect(&screen);
    fx.click(two);
    fx.ctrl('k');
    fx.ctrl('n');
    fx.wait_until("all unstaged", |app| index(app).as_deref() == Some(head));
}

#[test]
fn a_diff_rows_plus_stages_it_and_minus_unstages_it() {
    let head = "one\ntwo\nthree\nfour\n";
    let Some(mut fx) = Fixture::with_git("line_buttons", &[("a.txt", head)]) else {
        return;
    };
    fs::write(fx.path("a.txt"), "one\nTWO\nTHREE\nfour\n").unwrap();
    let path = fx.path("a.txt");
    let index = |app: &App| app.git.snapshot.bases.get(&path).cloned().flatten();
    fx.resize(160, 30);
    fx.app.diff_inline = false;
    fx.app.open_diff(path.clone(), DiffKind::WorkingTree, true);
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    // The + on THREE's row (side by side: three beside it) stages it alone.
    let button = |fx: &mut Fixture, text: &str| {
        let screen = fx.screen();
        let y = find_on(&screen, text).expect(&screen).y;
        let (rect, stage) = *fx
            .app
            .view
            .line_stage_buttons
            .iter()
            .find(|(r, _)| r.y == y)
            .unwrap_or_else(|| panic!("no button by {text}\n{screen}"));
        let sign = fx.cell_at(rect.as_position()).symbol().to_string();
        (rect.as_position(), stage.unstage, sign)
    };
    let (plus, unstage, sign) = button(&mut fx, "THREE");
    assert_eq!((unstage, sign.as_str()), (false, "+"));
    let tip = fx.app.button_tip(plus).unwrap().1;
    assert!(tip.starts_with("Stage Line"), "{tip}");
    fx.click(plus);
    fx.wait_until("THREE staged", |app| {
        index(app).as_deref() == Some("one\ntwo\nTHREE\nfour\n")
    });

    // Inline, a removed line has a + of its own: two's removal alone.
    fx.app.diff_inline = true;
    let (plus, ..) = button(&mut fx, "- two");
    fx.click(plus);
    fx.wait_until("two's removal staged", |app| {
        index(app).as_deref() == Some("one\nTHREE\nfour\n")
    });

    // In the staged diff (two beside THREE, three alone: as the row shows),
    // − unstages that row: two back, THREE out.
    fx.app.diff_inline = false;
    fx.app.open_diff(path.clone(), DiffKind::Staged, true);
    let (minus, unstage, sign) = button(&mut fx, "THREE");
    assert_eq!((unstage, sign.as_str()), (true, "−"));
    fx.click(minus);
    fx.wait_until("the row unstaged", |app| {
        index(app).as_deref() == Some("one\ntwo\nfour\n")
    });
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "one\nTWO\nTHREE\nfour\n",
        "the file kept"
    );
}

#[test]
fn a_blocks_buttons_stage_revert_and_unstage_it_whole() {
    let head = "one\ntwo\nthree\nfour\nfive\n";
    let Some(mut fx) = Fixture::with_git("block_buttons", &[("a.txt", head)]) else {
        return;
    };
    // Two changes: two, and four with an added line.
    fs::write(fx.path("a.txt"), "one\nTWO\nthree\nFOUR\nmore\nfive\n").unwrap();
    let path = fx.path("a.txt");
    let index = |app: &App| app.git.snapshot.bases.get(&path).cloned().flatten();
    fx.resize(160, 30);
    fx.app.diff_inline = false;
    fx.app.open_diff(path.clone(), DiffKind::WorkingTree, true);
    fx.wait_until("the base", |app| {
        app.workspace.active().unwrap().git_base().is_some()
    });
    // Nothing until the mouse is on a change.
    let screen = fx.screen();
    assert!(!screen.contains("Stage Block"), "{screen}");
    let button = |fx: &mut Fixture, over: &str, label: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, over).expect(&screen);
        fx.mouse(MouseEventKind::Moved, at);
        let screen = fx.screen();
        let button = find_on(&screen, label).unwrap_or_else(|| panic!("{label}\n{screen}"));
        assert_eq!(
            button.y,
            find_on(&screen, over).unwrap().y,
            "on the block's first row"
        );
        button
    };
    // On more (the second block's second row): its buttons, on FOUR's row.
    let screen = fx.screen();
    let more = find_on(&screen, "more").unwrap();
    fx.mouse(MouseEventKind::Moved, more);
    let screen = fx.screen();
    let revert = find_on(&screen, "Revert Block").expect(&screen);
    assert_eq!(revert.y, find_on(&screen, "FOUR").unwrap().y);
    let tip = fx.app.button_tip(revert).unwrap().1;
    assert!(tip.starts_with("Revert this change"), "{tip}");
    fx.click(revert);
    assert_eq!(
        fx.text(),
        "one\nTWO\nthree\nfour\nfive\n",
        "that block alone"
    );

    // Stage Block on the first.
    let stage = button(&mut fx, "TWO", "Stage Block");
    fx.click(stage);
    fx.wait_until("TWO staged", |app| {
        index(app).as_deref() == Some("one\nTWO\nthree\nfour\nfive\n")
    });

    // Unstage Block in the staged diff.
    fx.app.open_diff(path.clone(), DiffKind::Staged, true);
    let screen = fx.screen();
    assert!(!screen.contains("Revert Block"), "{screen}");
    let unstage = button(&mut fx, "TWO", "Unstage Block");
    fx.click(unstage);
    fx.wait_until("unstaged", |app| index(app).as_deref() == Some(head));
}

/// The Source Control action button's row, as drawn.
fn action_button(fx: &mut Fixture) -> String {
    let screen = fx.screen();
    let (rect, _) = fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(r, b)| {
            // Not the title's Commit icon.
            let action = matches!(b, ScmButton::Commit | ScmButton::Sync | ScmButton::Publish);
            action && r.width > 2
        })
        .copied()
        .expect("the button");
    let line = screen.lines().nth(rect.y as usize).unwrap();
    line.chars()
        .skip(rect.x as usize)
        .take(rect.width as usize)
        .collect::<String>()
        .trim()
        .to_string()
}

#[test]
fn the_action_button_syncs_or_publishes_when_there_is_nothing_to_commit() {
    let Some(mut fx) = Fixture::with_git("action-button", &[("a.txt", "a\n")]) else {
        return;
    };
    let root = fx.root.clone();
    let bare = root.with_extension("bare");
    let _ = fs::remove_dir_all(&bare);
    let bare_path = &git_path(&bare);
    assert!(Fixture::git(
        &root,
        &["clone", "-q", "--bare", ".", bare_path]
    ));
    assert!(Fixture::git(&root, &["remote", "add", "origin", bare_path]));
    assert!(Fixture::git(&root, &["push", "-q", "-u", "origin", "HEAD"]));
    fs::write(fx.path("a.txt"), "b\n").unwrap();
    assert!(Fixture::git(&root, &["commit", "-q", "-am", "Second"]));
    fx.app.run_command(Command::ShowSourceControl);
    fx.app.refresh_git();
    let ahead = |n| {
        move |app: &App| {
            let up = app.git.snapshot.upstream.as_ref();
            up.is_some_and(|up| up.ahead == n) && app.git.snapshot.unstaged.is_empty()
        }
    };
    fx.wait_until("a commit to push", ahead(1));
    assert_eq!(action_button(&mut fx), "⟳ Sync Changes 0↓ 1↑");

    // A message typed: Commit.
    fx.app.scm.message = crate::field::Field::new("Third");
    assert_eq!(action_button(&mut fx), "✓ Commit");
    fx.app.scm.message = crate::field::Field::new("");
    fx.draw();

    // A click asks first, as the status bar's sync.
    let (rect, _) = *fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| *b == ScmButton::Sync)
        .unwrap();
    let at = Position::new(rect.x + 2, rect.y);
    fx.click(at);
    let prompt = fx.app.prompt.as_ref().expect("the confirmation");
    assert_eq!(prompt.title, "Push 1 commit, from and to 'origin/main'?");
    fx.press(KeyCode::Esc);

    // A push, pull or fetch running: its progress, dimmed.
    fx.app.remote_progress = Some("Syncing...");
    assert!(action_button(&mut fx).ends_with("Syncing..."));
    fx.app.remote_progress = None;

    // Without asking; then up to date, Commit again.
    settings::apply(settings::Settings {
        confirm_sync: false,
        ..Default::default()
    });
    fx.click(at);
    assert!(fx.app.prompt.is_none());
    fx.wait_until("the sync", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Synced with origin/main"))
    });
    fx.app.refresh_git();
    fx.wait_until("up to date", ahead(0));
    assert_eq!(action_button(&mut fx), "✓ Commit");
    settings::apply(settings::Settings::default());

    // A branch not on the remote: Publish Branch.
    assert!(Fixture::git(&root, &["checkout", "-q", "-b", "feature"]));
    fx.app.refresh_git();
    fx.wait_until("a branch to publish", |app| app.git.snapshot.publishable);
    assert_eq!(action_button(&mut fx), "☁ Publish Branch");
    let (rect, _) = *fx
        .app
        .view
        .scm_hits
        .iter()
        .find(|(_, b)| *b == ScmButton::Publish)
        .unwrap();
    fx.click(Position::new(rect.x + 2, rect.y));
    fx.wait_until("the publish", |app| {
        app.message
            .as_deref()
            .is_some_and(|m| m.starts_with("Published 'feature'"))
    });
    let _ = fs::remove_dir_all(&bare);
}

#[test]
fn the_change_peek_shows_the_removed_lines_as_the_buffer_breaks_them() {
    // A lone `\r` before, a CRLF line changed.
    let mut fx = Fixture::new("peek-lone-cr", &[("a.txt", "one\rtwo\nNEWER\r\nend\n")]);
    fx.open("a.txt");
    fx.set_git_base("a.txt", "one\rtwo\nolder\r\nend\n");
    fx.draw();
    let screen = fx.screen();
    let at = find_on(&screen, "NEWER").expect(&screen);
    let marker = (0..at.x)
        .rev()
        .map(|x| Position::new(x, at.y))
        .find(|&p| fx.cell_at(p).symbol() == "▎")
        .expect(&screen);
    fx.click(marker);
    assert!(fx.app.peek.is_some(), "{screen}");
    let screen = fx.screen();
    assert!(screen.contains("- older"), "the base's line: {screen}");
    assert!(screen.contains("+ NEWER"), "{screen}");
}
