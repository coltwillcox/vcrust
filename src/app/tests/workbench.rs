//! The workbench: the explorer, sessions, the welcome page, recent folders
//! and files, and the shells.

use super::*;
use crate::fileops::without_verbatim;

#[test]
fn the_explorer_takes_keys_and_opens_files() {
    let mut fx = Fixture::new("explorer", &[("main.rs", RUST), ("src/lib.rs", "")]);
    fx.key(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.app.focus, Focus::Sidebar);
    fx.press(KeyCode::Home);
    let main = fx.path("main.rs");
    for _ in 0..10 {
        if fx.app.explorer.selected_entry().map(|e| &e.path) == Some(&main) {
            break;
        }
        fx.press(KeyCode::Down);
    }
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.focus, Focus::Editor);
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.path(),
        Some(main.as_path())
    );

    // Typing goes to the editor; Esc in the explorer returns.
    fx.type_text("x");
    assert!(fx.text().starts_with("xfn"));
    fx.key(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    fx.press(KeyCode::Esc);
    assert_eq!(fx.app.focus, Focus::Editor);
}

#[test]
fn the_wheel_scrolls_and_the_sidebar_edge_drags() {
    let lines: String = (0..100).map(|i| format!("line {i}\n")).collect();
    let mut fx = Fixture::new("wheel", &[("long.txt", &lines)]);
    fx.open("long.txt");
    let screen = fx.screen();
    let text = find_on(&screen, "line 5").unwrap();
    fx.mouse(MouseEventKind::ScrollDown, text);
    fx.mouse(MouseEventKind::ScrollDown, text);
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 6);
    fx.mouse(MouseEventKind::ScrollUp, text);
    assert_eq!(fx.app.workspace.active().unwrap().scroll_line(), 3);

    let width = fx.app.layout.sidebar_width();
    let edge = fx.app.view.areas.sidebar_border().unwrap().as_position();
    fx.mouse(MouseEventKind::Down(MouseButton::Left), edge);
    let to = Position::new(edge.x + 5, edge.y);
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), to);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), to);
    assert_eq!(fx.app.layout.sidebar_width(), width + 5);
    // After release, moving doesn't resize.
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(to.x + 5, to.y),
    );
    assert_eq!(fx.app.layout.sidebar_width(), width + 5);
}

#[test]
fn the_screen_shows_the_file_its_tab_and_the_status() {
    let mut fx = Fixture::new("screen", &[("main.rs", RUST)]);
    fx.open("main.rs");
    fx.press(KeyCode::Down);
    let screen = fx.screen();
    assert!(find_on(&screen, "main.rs ×").is_some(), "the tab");
    // Number, then the line's region chevron.
    assert!(find_on(&screen, "1 ▾ fn main() {").is_some(), "{screen}");
    // Above the frame's bottom edge.
    let status = screen.lines().rev().nth(1).unwrap();
    assert!(status.contains("Ln 2, Col 1"), "{status}");
    assert!(status.contains("Rust"), "{status}");
}

#[test]
fn the_markdown_preview_renders_follows_edits_and_scrolls() {
    let mut text = String::from("# Notes\n\nSome **bold** text.\n\n");
    for i in 0..60 {
        text.push_str(&format!("- item {i}\n"));
    }
    let mut fx = Fixture::new("markdown", &[("a.md", &text), ("b.txt", "b\n")]);
    fx.resize(120, 30);

    // Not Markdown: a word why.
    fx.open("b.txt");
    fx.app.run_command(Command::MarkdownPreview);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Open a Markdown file to preview it")
    );

    // Ctrl+K V: beside the file, rendered.
    fx.open("a.md");
    fx.ctrl('k');
    fx.press(KeyCode::Char('v'));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert!(fx.app.workspace.markdown_active());
    let screen = fx.screen();
    assert!(screen.contains("Preview a.md"), "{screen}");
    assert!(screen.contains("━━━━━━"), "the heading's rule: {screen}");
    assert!(screen.contains("• item 0"), "{screen}");

    // Edits in the file show at once.
    fx.app.workspace.focus_group(0);
    fx.app.workspace.active_mut().unwrap().go_to(0, 7);
    fx.type_text(" and more");
    let screen = fx.screen();
    assert!(screen.contains("Notes and more"), "{screen}");

    // Keys and the wheel scroll it, no further than the end.
    fx.app.workspace.focus_group(1);
    fx.draw();
    fx.press(KeyCode::End);
    let screen = fx.screen();
    assert!(screen.contains("• item 59"), "{screen}");
    assert!(!screen.contains("• item 0 "), "{screen}");
    let text_before = fx.app.workspace.docs()[0].buffer.contents();
    fx.type_text("x");
    assert_eq!(
        fx.app.workspace.docs()[0].buffer.contents(),
        text_before,
        "read-only"
    );
    fx.press(KeyCode::Home);
    assert!(fx.screen().contains("• item 0"));
    let area = fx.app.view.groups[1].area;
    fx.mouse(
        MouseEventKind::ScrollDown,
        Position::new(area.x + 5, area.y + 5),
    );
    assert_eq!(fx.app.workspace.group_markdown(1).unwrap().1, 3);

    // Ctrl+Alt+V in the preview: back to the file; again, the preview.
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fx.key(KeyCode::Char('v'), ctrl_alt);
    assert!(!fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.md");
    fx.key(KeyCode::Char('v'), ctrl_alt);
    assert!(fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.focused_group(), 0, "in its own group");

    // The buttons: the file's opens the preview beside it, the preview's goes
    // back to the file.
    let button = |fx: &mut Fixture, kind: DiffButton| {
        fx.draw();
        let found = fx.app.view.diff_buttons.iter().find(|(_, _, b)| *b == kind);
        found.map(|&(rect, group, _)| (Position::new(rect.x, rect.y), group))
    };
    let (at, group) = button(&mut fx, DiffButton::PreviewSource).expect("the preview's button");
    assert_eq!(group, 0);
    fx.click(at);
    assert!(!fx.app.workspace.markdown_active());
    assert!(
        button(&mut fx, DiffButton::PreviewSource).is_some(),
        "group 1 still previews"
    );
    fx.app.workspace.focus_group(1);
    fx.app
        .workspace
        .close(fx.app.workspace.active_index().unwrap());
    let (at, _) = button(&mut fx, DiffButton::Preview).expect("the file's button");
    fx.click(at);
    assert!(fx.app.workspace.markdown_active());
    assert_eq!(fx.app.workspace.focused_group(), 1, "beside the file");
}

#[test]
fn a_session_brings_back_the_settings_editor() {
    let mut fx = Fixture::new("session-settings", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::OpenSettings);
    let session = fx.app.session();
    // Through the session file, as it is saved.
    let json = serde_json::to_string(&session).unwrap();
    assert_eq!(json.matches("\"settings\":true").count(), 1, "{json}");
    let session: crate::session::Session = serde_json::from_str(&json).unwrap();

    fx.ctrl('w');
    fx.ctrl('w');
    assert_eq!(fx.app.workspace.tab_count(), 0);
    fx.app.apply_session(session);
    assert_eq!(fx.app.workspace.tab_count(), 2);
    assert!(fx.app.workspace.settings_active());
    fx.app.open_startup_editor();
    assert_eq!(fx.app.workspace.tab_count(), 2, "nothing added");
    assert!(fx.screen().contains("Edit in settings.json"));
}

#[test]
fn a_session_brings_back_tabs_cursors_and_the_sidebar() {
    let mut fx = Fixture::new("session", &[("a.txt", "a\nb\nc\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Right);
    fx.open("b.txt");
    fx.ctrl('b');
    fx.key(KeyCode::Char('2'), KeyModifiers::ALT);
    fx.key(KeyCode::Char('1'), KeyModifiers::ALT);
    fx.app.graph.collapsed = true;
    fx.app.panel.problem_severities = [true, false, true];
    fx.app.run_command(Command::ToggleInlineDiff);
    fx.app.find.options.case = true;
    fx.app.search.options.regex = true;
    // A command run from the palette.
    fx.app.open_quick(">");
    fx.type_text("toggle minimap");
    fx.press(KeyCode::Enter);
    fx.app.run_command(Command::ToggleMinimap);
    let session = fx.app.session();
    assert_eq!(session.groups[0].tabs.len(), 2);
    assert!(session.graph_collapsed);
    assert_eq!(session.recent_commands, ["editor.action.toggleMinimap"]);
    fx.app.recent_commands.clear();

    fx.ctrl('w');
    fx.ctrl('w');
    fx.ctrl('b');
    fx.app.graph.collapsed = false;
    fx.app.panel.problem_severities = [true; 3];
    fx.app.diff_inline = false;
    fx.app.find.options = Default::default();
    fx.app.search.options = Default::default();
    assert_eq!(fx.app.workspace.tab_count(), 0);
    fx.app.apply_session(session);
    assert_eq!(fx.app.workspace.tab_count(), 2);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.txt");
    assert_eq!(fx.cursor(), (1, 1));
    assert!(!fx.app.layout.sidebar_visible);
    assert!(fx.app.graph.collapsed);
    assert_eq!(fx.app.panel.problem_severities, [true, false, true]);
    assert!(fx.app.diff_inline);
    assert!(fx.app.find.options.case && !fx.app.find.options.regex);
    assert!(fx.app.search.options.regex && !fx.app.search.options.case);
    assert_eq!(fx.app.recent_commands, [Command::ToggleMinimap]);
}

#[test]
fn files_exclude_leaves_files_out_of_the_explorer_and_quick_open() {
    let mut fx = Fixture::new(
        "files-exclude",
        &[
            ("a.txt", "a\n"),
            ("node_modules/x.js", "x\n"),
            (".git/HEAD", "h\n"),
        ],
    );
    let names = |fx: &Fixture| -> Vec<String> {
        fx.app
            .explorer
            .rows()
            .iter()
            .map(|row| row.entry.name.clone())
            .collect()
    };
    let quick_finds = |fx: &mut Fixture, name: &str| {
        fx.ctrl('p');
        fx.type_text(name);
        let found = fx
            .app
            .quick
            .as_ref()
            .unwrap()
            .items
            .iter()
            .any(|i| i.label == name);
        fx.press(KeyCode::Esc);
        found
    };
    assert!(names(&fx).contains(&"node_modules".to_string()));
    assert!(
        !names(&fx).contains(&".git".to_string()),
        "VS Code's default"
    );
    assert!(quick_finds(&mut fx, "x.js"));

    // `false` re-shows a default.
    fx.app.set_setting(
        "files.exclude",
        Some(serde_json::json!({"**/node_modules": true, "**/.git": false})),
    );
    assert!(
        !names(&fx).contains(&"node_modules".to_string()),
        "{:?}",
        names(&fx)
    );
    assert!(names(&fx).contains(&".git".to_string()));
    assert!(!quick_finds(&mut fx, "x.js"));
    assert!(quick_finds(&mut fx, "a.txt"));
}

#[test]
fn the_explorer_opens_previews_that_the_next_one_takes() {
    let files = [("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")];
    let mut fx = Fixture::new("preview", &files);
    // Off by default: enable previews.
    fx.app
        .set_setting("workbench.editor.enablePreview", Some(true.into()));
    let click = |fx: &mut Fixture, name: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, name).unwrap();
        fx.click(at);
    };
    let tabs = |fx: &mut Fixture| -> Vec<(String, bool)> {
        let group = fx.app.workspace.focused_group();
        (0..fx.app.workspace.tab_count())
            .map(|i| {
                let name = fx.app.workspace.tab_doc(i).unwrap().buffer.name();
                (name, fx.app.workspace.tab_preview(group, i))
            })
            .collect()
    };
    click(&mut fx, "a.txt");
    assert_eq!(tabs(&mut fx), [("a.txt".into(), true)]);
    // Italic.
    let screen = fx.screen();
    let at = find_on(&screen, "a.txt ×").unwrap();
    let cell = fx.terminal.backend().buffer()[(at.x, at.y)].clone();
    assert!(cell.modifier.contains(ratatui::style::Modifier::ITALIC));

    // The next replaces it and its document closes.
    click(&mut fx, "b.txt");
    assert_eq!(tabs(&mut fx), [("b.txt".into(), true)]);
    assert_eq!(fx.app.workspace.docs().len(), 1);

    // Edited: kept; the next opens beside.
    fx.app.focus = Focus::Editor;
    fx.type_text("x");
    click(&mut fx, "c.txt");
    assert_eq!(
        tabs(&mut fx),
        [("b.txt".into(), false), ("c.txt".into(), true)]
    );

    // Kept by Ctrl+K Enter or an explorer double click.
    fx.ctrl('k');
    fx.press(KeyCode::Enter);
    assert_eq!(tabs(&mut fx)[1], ("c.txt".into(), false));
    let screen = fx.screen();
    let row = find_on(&screen, "a.txt").unwrap();
    fx.click(row);
    fx.click(row);
    assert_eq!(tabs(&mut fx)[2], ("a.txt".into(), false), "double-clicked");

    // Off: one tab per file.
    fx.app.set_setting("workbench.editor.enablePreview", None);
    assert!(!crate::settings::current().enable_preview);
    fx.app.workspace.close(2);
    click(&mut fx, "a.txt");
    fx.app.workspace.close(1);
    click(&mut fx, "c.txt");
    assert!(
        tabs(&mut fx).iter().all(|(_, preview)| !preview),
        "{:?}",
        tabs(&mut fx)
    );
    assert_eq!(fx.app.workspace.tab_count(), 3);
}

#[test]
fn an_explorer_entrys_menu_copies_pastes_and_opens_to_the_side() {
    let mut fx = Fixture::new("explorer-menu", &[("a.txt", "a\n"), ("dir/b.txt", "b\n")]);
    fx.app.run_command(Command::ShowExplorer);
    let right_click = |fx: &mut Fixture, name: &str| {
        fx.draw();
        let path = fx.path(name);
        let list = fx.app.view.sidebar_list;
        let row = (0..list.height as usize)
            .find(|&r| {
                fx.app
                    .explorer
                    .row_at(r)
                    .is_some_and(|row| row.entry.path == path)
            })
            .expect(name);
        let at = Position::new(list.x + 4, list.y + row as u16);
        fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Folder: no Open to the Side or history; nothing opens or folds.
    right_click(&mut fx, "dir");
    let screen = fx.screen();
    for item in [
        "New File...",
        "New Folder...",
        "Cut",
        "Paste",
        "Copy Path",
        "Rename...",
        "Delete",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    assert!(!screen.contains("Open to the Side"));
    assert!(fx.app.workspace.active().is_none());
    fx.press(KeyCode::Esc);

    // Copy a file, paste into the folder.
    right_click(&mut fx, "a.txt");
    assert!(fx.screen().contains("View File History"));
    choose(&mut fx, "Copy");
    right_click(&mut fx, "dir");
    choose(&mut fx, "Paste");
    assert_eq!(fs::read_to_string(fx.path("dir/a.txt")).unwrap(), "a\n");

    // Copy Path: the entry's.
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Copy Path");
    let path = fx.path("a.txt").display().to_string();
    assert_eq!(fx.app.clipboard.paste().unwrap().text, path);

    // Open to the Side: a new group once, then reused.
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Open to the Side");
    assert_eq!(fx.app.workspace.group_count(), 1, "nothing shown: no split");
    fx.app.run_command(Command::ShowExplorer);
    right_click(&mut fx, "a.txt");
    choose(&mut fx, "Open to the Side");
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    assert_eq!(fx.app.focus, Focus::Editor);
    fx.app.workspace.focus_group(0);
    fx.app.run_command(Command::ShowExplorer);
    // a.txt last; dir/b.txt above.
    fx.press(KeyCode::Up);
    fx.key(KeyCode::Enter, KeyModifiers::CONTROL);
    assert_eq!(fx.app.workspace.group_count(), 2, "the next group, reused");
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn the_search_titles_buttons_refresh_clear_and_collapse() {
    let mut fx = Fixture::new(
        "search-title",
        &[("a.txt", "needle\nneedle\n"), ("b.txt", "needle\n")],
    );
    fx.app.run_command(Command::FindInFiles);
    fx.type_text("needle");
    fx.press(KeyCode::Enter);
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (3, 2)
    });
    fx.draw();
    let at = |fx: &Fixture, action: crate::search::Action| {
        let (rect, _) = *fx
            .app
            .view
            .search_actions
            .iter()
            .find(|(_, a)| *a == action)
            .unwrap();
        Position::new(rect.x + 1, rect.y)
    };
    use crate::search::Action;

    // Collapse All: files only; again, everything.
    let collapse = at(&fx, Action::CollapseAll);
    fx.click(collapse);
    assert_eq!(fx.app.search.rows().len(), 2);
    assert!(fx.app.search.all_collapsed());
    fx.click(collapse);
    assert_eq!(fx.app.search.rows().len(), 5);

    // Refresh rereads.
    fs::write(fx.path("b.txt"), "needle\nneedle\n").unwrap();
    let refresh = at(&fx, Action::Refresh);
    fx.click(refresh);
    fx.wait_until("the new results", |app| {
        !app.search.running && app.search.counts() == (4, 2)
    });

    // Clear: no query or results.
    let clear = at(&fx, Action::Clear);
    fx.click(clear);
    assert!(fx.app.search.query.text.is_empty());
    assert!(fx.app.search.results().is_empty());
}

#[test]
fn the_welcome_cassette_plays_unless_motion_is_reduced() {
    let mut fx = Fixture::new("welcome-cassette", &[]);
    let screen = fx.screen();
    assert!(screen.contains("BE KIND, REWIND"), "{screen}");
    assert!(screen.contains("Ctrl+P  Go to file"));
    assert!(screen.contains("Ctrl+K Ctrl+O  Open a folder"));
    assert!(fx.app.view.welcome_animating);
    // Rewound: all tape on the left reel.
    assert!(screen.contains("╭───╮▄▄▄▄▄▄▄▄▄▄      ╭───╮"), "{screen}");

    // Halfway.
    fx.app.welcome_since = Some(Instant::now() - Duration::from_secs(90));
    let screen = fx.screen();
    assert!(screen.contains("╭───╮▄▄▄▄▄      ▄▄▄▄▄╭───╮"), "{screen}");

    // Still: rewound, no redraws.
    fx.app
        .set_setting("workbench.reduceMotion", Some("on".into()));
    let screen = fx.screen();
    assert!(screen.contains("╭───╮▄▄▄▄▄▄▄▄▄▄      ╭───╮"), "{screen}");
    assert!(!fx.app.view.welcome_animating);

    // Too small: one-line logo.
    fx.resize(40, 20);
    let screen = fx.screen();
    assert!(!screen.contains("BE KIND, REWIND"));
    assert!(screen.contains("Ctrl+Q  Eject"));

    // A file open: no cassette, clock stopped.
    fx.resize(100, 30);
    fx.app.workspace.new_untitled();
    fx.draw();
    assert!(fx.app.welcome_since.is_none());
    assert!(!fx.app.view.welcome_animating);
}

#[test]
fn open_recent_lists_the_other_folders_and_opens_one() {
    let mut fx = Fixture::new("open-recent", &[("a.txt", "a\n")]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let other = fx.root.join("other");
    std::fs::create_dir_all(&other).unwrap();
    for root in [fx.root.clone(), other.clone()] {
        crate::session::Session {
            root,
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }

    // Ctrl+R: the other folder only.
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    let quick = fx.app.quick.as_ref().expect("Open Recent");
    assert_eq!(quick.list_title(), Some("Open Recent"));
    let screen = fx.screen();
    assert!(screen.contains("other"), "{screen}");
    assert!(
        screen.contains("just now") || screen.contains("seconds ago"),
        "{screen}"
    );

    // Unsaved changes: asks.
    fx.press(KeyCode::Esc);
    fx.open("a.txt");
    fx.type_text("x");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert!(
        fx.screen()
            .contains("Save before opening the folder? a.txt")
    );
    // Quitting isn't what this asks.
    fx.ctrl('q');
    assert!(!fx.app.should_quit && fx.app.reopen.is_none());
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    fx.press(KeyCode::Enter);
    assert_eq!(std::fs::read_to_string(fx.path("a.txt")).unwrap(), "xa\n");
    assert!(fx.app.should_quit, "this folder ends");
    assert_eq!(
        fx.app.reopen.as_deref(),
        Some(other.as_path()),
        "for the other"
    );
}

#[test]
fn open_file_browses_folders_and_opens_a_file() {
    let mut fx = Fixture::new(
        "open-file",
        &[("a.txt", "a\n"), ("sub/b.txt", "b\n"), ("sub/c.txt", "c\n")],
    );
    fx.open("sub/b.txt");
    // From the active file's folder, as typed: on Windows without `\\?\`.
    fx.ctrl('o');
    let folder = |fx: &Fixture| {
        let quick = fx.app.quick.as_ref().expect("Open File");
        quick.browsed_folder().unwrap().to_path_buf()
    };
    assert_eq!(folder(&fx), without_verbatim(&fx.path("sub")));
    let screen = fx.screen();
    assert!(screen.contains(" Open File "), "{screen}");
    assert!(screen.contains("c.txt"), "{screen}");

    // Up by its row, then a name typed.
    fx.press(KeyCode::Up);
    fx.press(KeyCode::Enter);
    assert_eq!(folder(&fx), without_verbatim(&fx.root));
    fx.type_text("nothing-like-it");
    fx.press(KeyCode::Enter);
    let screen = fx.screen();
    assert!(screen.contains("No such file or folder here"), "{screen}");
    fx.key(KeyCode::Backspace, KeyModifiers::CONTROL);
    while !fx
        .app
        .quick
        .as_ref()
        .unwrap()
        .field
        .text
        .ends_with(std::path::MAIN_SEPARATOR)
    {
        fx.press(KeyCode::Backspace);
    }
    fx.type_text("a.t");
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.is_none());
    let path = fx.app.workspace.active().unwrap().buffer.path().unwrap();
    assert_eq!(path, fx.path("a.txt"));

    // A path outside the folder, pasted whole.
    let outside = std::env::temp_dir().join(format!("vcrust-outside-{}.txt", std::process::id()));
    std::fs::write(&outside, "out\n").unwrap();
    fx.ctrl('o');
    let paste = Event::Paste(format!("{}\n", outside.display()));
    fx.app.handle(AppEvent::Input(paste)).unwrap();
    fx.press(KeyCode::Enter);
    let name = fx.app.workspace.active().unwrap().buffer.name();
    std::fs::remove_file(&outside).unwrap();
    assert_eq!(name, outside.file_name().unwrap().to_string_lossy());
}

#[test]
fn open_folder_browses_and_restarts_in_one() {
    let mut fx = Fixture::new("open-folder", &[("a.txt", "a\n"), ("sub/b.txt", "b\n")]);
    fx.open("a.txt");
    fx.type_text("x");
    fx.ctrl('k');
    fx.ctrl('o');
    let quick = fx.app.quick.as_ref().expect("Open Folder");
    assert_eq!(
        quick.browsed_folder(),
        without_verbatim(&fx.root).parent(),
        "beside this one"
    );

    // The open folder: said, and the browser stays.
    let paste = |fx: &mut Fixture, path: PathBuf| {
        let text = format!("{}{}", path.display(), std::path::MAIN_SEPARATOR);
        fx.app.handle(AppEvent::Input(Event::Paste(text))).unwrap();
    };
    let root = fx.root.clone();
    paste(&mut fx, root.clone());
    let screen = fx.screen();
    assert!(screen.contains("Open this folder"), "{screen}");
    assert!(!screen.contains("a.txt/"), "no files\n{screen}");
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.message.as_deref(), Some("That folder is open"));
    assert!(fx.app.quick.is_some());

    // Another, with unsaved changes: asked about.
    paste(&mut fx, root.join("sub"));
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert!(fx.app.quick.is_none(), "the prompt in its place");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.should_quit);
    assert_eq!(fx.app.reopen, Some(root.join("sub")));
    assert_eq!(std::fs::read_to_string(root.join("a.txt")).unwrap(), "a\n");
}

#[test]
fn the_welcome_shelf_has_a_tape_per_recent_folder() {
    let mut fx = Fixture::new("welcome-shelf", &[]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let roots: Vec<PathBuf> = ["alpha", "notes"]
        .iter()
        .map(|name| fx.root.join("work").join(name))
        .collect();
    for root in &roots {
        std::fs::create_dir_all(root.join(".git")).unwrap();
        crate::session::Session {
            root: root.clone(),
            groups: vec![crate::session::GroupState {
                tabs: vec![Default::default(), Default::default()],
                active: Some(0),
            }],
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }
    std::fs::write(roots[0].join(".git/HEAD"), "ref: refs/heads/topic\n").unwrap();
    fx.resize(100, 34);

    // A tape per folder under the cassette.
    let screen = fx.screen();
    assert!(screen.contains("BE KIND, REWIND"));
    assert_eq!(fx.app.view.tapes.len(), 2, "{screen}");
    let (alpha, _) = fx
        .app
        .view
        .tapes
        .iter()
        .find(|(_, root)| *root == roots[0])
        .cloned()
        .unwrap();
    let row: String = (alpha.x..alpha.right())
        .map(|x| fx.cell_at(Position::new(x, alpha.y)).symbol().to_owned())
        .collect();
    assert!(row.starts_with("▐█ alpha  "), "{row}");
    assert!(row.ends_with(" █▌"), "{row}");

    // Hover: where, when, branch.
    let tip = fx.hover_lines(Position::new(alpha.x + 4, alpha.y));
    assert_eq!(tip[0], crate::app::tilde(&roots[0]));
    assert!(tip[1].starts_with("Left "), "{tip:?}");
    assert_eq!(tip[2..4], ["2 tabs open", "On topic"]);
    fx.app.hover = None;

    // Wide but short: beside the cassette.
    fx.resize(140, 24);
    fx.screen();
    let tape = fx.app.view.tapes[0].0;
    assert!(tape.x > fx.app.view.editor_body.x + 44, "{tape:?}");

    // Too short: logo over the shelf.
    fx.resize(82, 20);
    let screen = fx.screen();
    assert!(!screen.contains("BE KIND, REWIND"));
    assert_eq!(fx.app.view.tapes.len(), 2, "{screen}");

    // Click opens.
    let (alpha, _) = fx
        .app
        .view
        .tapes
        .iter()
        .find(|(_, r)| *r == roots[0])
        .cloned()
        .unwrap();
    fx.click(Position::new(alpha.x + 4, alpha.y));
    assert!(fx.app.should_quit);
    assert_eq!(fx.app.reopen.as_deref(), Some(roots[0].as_path()));
}

#[test]
fn a_tapes_menu_copies_and_removes_and_the_shelf_can_shrink() {
    let mut fx = Fixture::new("tape-menu", &[]);
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    let roots: Vec<PathBuf> = ["alpha", "beta", "gamma"]
        .iter()
        .map(|name| fx.root.join("work").join(name))
        .collect();
    for root in &roots {
        std::fs::create_dir_all(root).unwrap();
        crate::session::Session {
            root: root.clone(),
            ..Default::default()
        }
        .save_to(&state)
        .unwrap();
    }
    fx.resize(100, 34);
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 3);
    let tape_of = |fx: &Fixture, root: &PathBuf| {
        fx.app
            .view
            .tapes
            .iter()
            .find(|(_, r)| r == root)
            .map(|(rect, _)| Position::new(rect.x + 4, rect.y))
    };

    // Right click: menu.
    let at = tape_of(&fx, &roots[1]).unwrap();
    fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    let screen = fx.screen();
    assert!(screen.contains("Remove from Recently Opened"), "{screen}");
    // Copy Path.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    let copied = without_verbatim(&roots[1]).display().to_string();
    assert_eq!(fx.app.message, Some(format!("Copied {copied}")));
    assert_eq!(fx.app.clipboard.paste().map(|c| c.text), Some(copied));

    // Remove: off the shelf and Open Recent.
    fx.mouse(MouseEventKind::Down(MouseButton::Right), at);
    fx.press(KeyCode::End);
    fx.press(KeyCode::Enter);
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 2);
    assert!(tape_of(&fx, &roots[1]).is_none());
    let left: Vec<PathBuf> = fx
        .app
        .recent_folders()
        .into_iter()
        .map(|r| r.root)
        .collect();
    assert!(!left.contains(&roots[1]) && left.len() == 2);

    // `vcrust.recentFolders` limits the shelf; 0 hides it.
    fx.app.set_setting("vcrust.recentFolders", Some(1.into()));
    fx.draw();
    assert_eq!(fx.app.view.tapes.len(), 1);
    fx.app.set_setting("vcrust.recentFolders", Some(0.into()));
    let screen = fx.screen();
    assert!(fx.app.view.tapes.is_empty());
    assert!(!screen.contains("━━━━━━"), "no board either");
}

#[test]
fn shells_reopen_fresh_in_their_folders_with_the_session() {
    let mut fx = Fixture::new("panel-shells", &[("sub/a.txt", "a\n")]);
    let sub = fx.path("sub");
    let session = crate::session::Session {
        root: fx.app.workspace.root().to_path_buf(),
        panel_visible: true,
        terminals: vec![sub.clone(), fx.path("gone")],
        terminal_active: 1,
        ..Default::default()
    };
    fx.app.apply_session(session);
    assert_eq!(fx.app.panel.shells.len(), 2);
    assert_eq!(fx.app.panel.active, 1);
    assert!(fx.app.panel.visible && !fx.app.panel.problems);
    assert_eq!(fx.app.focus, Focus::Editor, "the editor keeps focus");
    if cfg!(target_os = "linux") {
        let root = fs::canonicalize(fx.app.workspace.root()).unwrap();
        let sub = fs::canonicalize(&sub).unwrap();
        fx.wait_until("shells in their folders", |app| {
            app.panel.shells[0].cwd().as_deref() == Some(sub.as_path())
                && app.panel.shells[1].cwd().as_deref() == Some(root.as_path())
        });
        // Saved again where they are.
        let saved = fx.app.session();
        assert_eq!(saved.terminals, [sub, root]);
    }
}

#[test]
fn recent_files_follow_explorer_moves_and_deletions() {
    let mut fx = Fixture::new("recent-follow", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    let (a, b, c) = (fx.path("a.txt"), fx.path("b.txt"), fx.path("c.txt"));
    fx.app.recent = vec![a.clone(), b.clone()];
    let moved = fx.app.file_ops.rename(&a, &c);
    fx.app.apply_file_op(moved, "rename");
    assert_eq!(fx.app.recent, [c.clone(), b.clone()]);
    let removed = Ok(crate::fileops::Done::Removed(b));
    fx.app.apply_file_op(removed, "delete");
    assert_eq!(fx.app.recent, std::slice::from_ref(&c));

    // A closed tab reopens under its new name.
    fx.open("c.txt");
    fx.app.run_command(Command::CloseEditor);
    let d = fx.path("d.txt");
    let moved = fx.app.file_ops.rename(&c, &d);
    fx.app.apply_file_op(moved, "rename");
    fx.app.run_command(Command::ReopenClosedEditor);
    let ed = fx.app.workspace.active().expect("reopened");
    assert_eq!(ed.buffer.path(), Some(d.as_path()));
}

#[test]
fn after_delay_saves_once_typing_pauses() {
    let mut fx = Fixture::new("after-delay", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fs::write(
        fx.app.settings_path.clone().unwrap(),
        r#"{"files.autoSave": "afterDelay", "files.autoSaveDelay": 60000}"#,
    )
    .unwrap();
    fx.app.load_settings();
    assert_eq!(fx.app.auto_save, AutoSave::AfterDelay);
    fx.open("a.txt");
    assert!(fx.app.auto_save_wait().is_none(), "nothing to save");
    fx.type_text("x");
    let wait = fx.app.auto_save_wait().unwrap();
    assert!(wait > Duration::from_secs(50), "{wait:?}");
    // Typing again starts the pause over; it isn't saved yet.
    fx.app.unsaved_since = Some((0, Instant::now() - Duration::from_secs(120)));
    fx.type_text("y");
    assert!(fx.app.auto_save_wait().unwrap() > Duration::from_secs(50));
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "a\n");

    fx.app.auto_save_timed_out();
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "xya\n");
    assert!(fx.app.auto_save_wait().is_none());
}

#[test]
fn dropping_an_entry_asks_unless_told_not_to() {
    let mut fx = Fixture::new("confirm-drop", &[("a.txt", "a\n"), ("d/b.txt", "b\n")]);
    let (a, d) = (fx.path("a.txt"), fx.path("d"));
    fx.app.drop_entry(a.clone(), d.clone());
    assert!(
        fx.screen().contains("Move 'a.txt' into 'd'?"),
        "{}",
        fx.screen()
    );
    fx.press(KeyCode::Esc);
    assert!(a.exists(), "cancelled");
    fx.app.drop_entry(a.clone(), d.clone());
    fx.press(KeyCode::Enter);
    assert!(!a.exists() && d.join("a.txt").exists());

    settings::apply(settings::Settings {
        confirm_drag_and_drop: false,
        ..Default::default()
    });
    fx.app.drop_entry(d.join("b.txt"), fx.root.clone());
    assert!(fx.app.prompt.is_none());
    assert!(fx.path("b.txt").exists());
    settings::apply(settings::Settings::default());

    // Delete asks by default.
    fx.key(
        KeyCode::Char('e'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    fx.press(KeyCode::Home);
    fx.press(KeyCode::Delete);
    assert!(matches!(fx.app.prompt_action, PromptAction::Delete(_)));
    fx.press(KeyCode::Esc);
}

#[test]
fn the_startup_editor_opens_when_nothing_else_does() {
    let start = |editor: &str| {
        let mut fx = Fixture::new(
            &format!("startup-{editor}"),
            &[("ReadMe.md", "# Hi\n"), ("a.txt", "a\n")],
        );
        settings::apply(settings::Settings {
            startup_editor: editor.into(),
            ..Default::default()
        });
        fx.app.open_startup_editor();
        settings::apply(settings::Settings::default());
        let name = fx.app.workspace.active().map(|ed| ed.buffer.name());
        (name, fx.screen())
    };
    let (name, screen) = start("welcomePage");
    assert_eq!(name, None);
    assert!(screen.contains("Go to file"), "{screen}");
    let (name, screen) = start("none");
    assert_eq!(name, None);
    assert!(!screen.contains("Go to file"), "{screen}");
    assert_eq!(start("newUntitledFile").0.as_deref(), Some("Untitled-1"));
    assert_eq!(start("readme").0.as_deref(), Some("ReadMe.md"));

    // Not over a file already open.
    let mut fx = Fixture::new("startup-open", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    settings::apply(settings::Settings {
        startup_editor: "newUntitledFile".into(),
        ..Default::default()
    });
    fx.app.open_startup_editor();
    settings::apply(settings::Settings::default());
    assert_eq!(fx.app.workspace.tab_count(), 1);
}

#[test]
fn closing_the_last_tab_ejects_the_cassette_in() {
    let mut fx = Fixture::new("eject", &[("a.txt", "a\n")]);
    // At startup the cassette is simply there.
    let cassette = |screen: &str| screen.contains("BE KIND, REWIND");
    assert!(cassette(&fx.screen()));
    assert!(!fx.app.welcome_slid);

    // Off by default.
    fx.open("a.txt");
    fx.screen();
    fx.ctrl('w');
    assert!(cassette(&fx.screen()));
    assert!(!fx.app.welcome_slid);

    settings::apply(settings::Settings {
        eject_animation: true,
        ..Default::default()
    });
    fx.open("a.txt");
    fx.screen();
    fx.ctrl('w');
    let screen = fx.screen();
    assert!(fx.app.welcome_slid, "the last tab closed");
    assert!(!cassette(&screen), "still above the editor\n{screen}");
    assert!(screen.contains("Go to file"), "the keys are there at once");
    std::thread::sleep(Duration::from_millis(500));
    assert!(cassette(&fx.screen()), "slid in");
    settings::apply(settings::Settings::default());
}

#[test]
fn the_session_is_saved_now_and_then_against_a_crash() {
    let mut fx = Fixture::new("session-saved", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    // Nowhere to save: no timer.
    assert!(fx.app.session_save_wait().is_none());
    let state = fx.root.join("state");
    fx.app.state_dir = Some(state.clone());
    assert!(
        fx.app
            .session_save_wait()
            .is_some_and(|wait| !wait.is_zero())
    );
    fx.open("a.txt");

    // Due: saved, as if the editor had quit there.
    let file = || {
        let sessions = state.join("sessions");
        let entry = std::fs::read_dir(&sessions).ok()?.next()?.ok()?;
        Some(entry.path())
    };
    fx.app.save_session_now();
    let saved = crate::session::Session::load_from(&state, &fx.root).expect("saved");
    assert_eq!(saved.groups[0].tabs[0].path, fx.path("a.txt"));
    assert!(
        fx.app
            .session_save_wait()
            .is_some_and(|wait| !wait.is_zero())
    );

    // Unchanged: not written again.
    let modified = || {
        std::fs::metadata(file().unwrap())
            .unwrap()
            .modified()
            .unwrap()
    };
    let before = modified();
    std::thread::sleep(Duration::from_millis(20));
    fx.app.save_session_now();
    assert_eq!(modified(), before);

    // Changed: written.
    fx.open("b.txt");
    fx.app.save_session_now();
    let saved = crate::session::Session::load_from(&state, &fx.root).unwrap();
    assert_eq!(saved.groups[0].tabs.len(), 2);
}
