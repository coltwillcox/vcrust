use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("vcrust-ws-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn past_the_limit_the_least_recent_tabs_close() {
    let dir = temp_dir("limit");
    for name in ["a", "b", "c", "d"] {
        fs::write(dir.join(name), name).unwrap();
    }
    crate::settings::apply(crate::settings::Settings {
        editor_limit: true,
        editor_limit_value: 2,
        ..Default::default()
    });
    let mut ws = Workspace::new(dir.clone());
    ws.open(&dir.join("a")).unwrap();
    ws.open(&dir.join("b")).unwrap();
    ws.activate(0);
    ws.active_mut().unwrap().insert_char('x');
    ws.activate(1);
    ws.open(&dir.join("c")).unwrap();
    let names = |ws: &Workspace| -> Vec<String> {
        (0..ws.tab_count())
            .map(|t| ws.tab_doc(t).unwrap().buffer.name())
            .collect()
    };
    assert_eq!(names(&ws), ["a", "c"], "b, as a has unsaved changes");
    ws.open(&dir.join("d")).unwrap();
    assert_eq!(names(&ws), ["a", "d"]);
    let reopened = ws.reopen_closed().expect("closed as by hand");
    assert!(same_file(&reopened, &dir.join("c")), "closed as by hand");
    crate::settings::apply(crate::settings::Settings::default());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn open_reuses_existing_document_and_cycles() {
    let dir = temp_dir("open");
    fs::write(dir.join("a.txt"), "a").unwrap();
    fs::write(dir.join("b.txt"), "b").unwrap();

    let mut ws = Workspace::new(dir.clone());
    assert!(ws.active().is_none());
    ws.open(&dir.join("a.txt")).unwrap();
    ws.open(&dir.join("b.txt")).unwrap();
    assert_eq!(ws.active().unwrap().buffer.name(), "b.txt");

    // Same file, different path: no new document.
    ws.open(&dir.join(".").join("a.txt")).unwrap();
    assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");
    assert_eq!(ws.docs.len(), 2);

    ws.cycle(-1);
    assert_eq!(ws.active().unwrap().buffer.name(), "b.txt");
    ws.cycle(1);
    assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");

    fs::remove_dir_all(&dir).unwrap();
}

/// Each group's tab names, the active one starred, the focused group
/// first-marked with `>`.
fn tab_names(ws: &Workspace) -> Vec<String> {
    ws.groups
        .iter()
        .enumerate()
        .map(|(g, group)| {
            let names: Vec<String> = group
                .tabs
                .iter()
                .enumerate()
                .map(|(i, tab)| {
                    let name = ws.docs[tab.doc().unwrap()].buffer.name();
                    if group.active == Some(i) {
                        format!("{name}*")
                    } else {
                        name
                    }
                })
                .collect();
            let mark = if g == ws.focused { ">" } else { "" };
            format!("{mark}{}", names.join(" "))
        })
        .collect()
}

#[test]
fn dragged_tabs_reorder_move_between_groups_and_split() {
    let dir = temp_dir("drag");
    for name in ["a", "b", "c"] {
        fs::write(dir.join(name), name).unwrap();
    }
    let mut ws = Workspace::new(dir.clone());
    for name in ["a", "b", "c"] {
        ws.open(&dir.join(name)).unwrap();
    }
    let tabs = |group, index| TabDrop::Tabs { group, index };
    let split = |group, after, stacked| TabDrop::Split {
        group,
        after,
        stacked,
    };

    // Onto its own place: nothing.
    assert!(!ws.move_tab(0, 0, tabs(0, 0)));
    assert!(!ws.move_tab(0, 0, tabs(0, 1)));
    // Reorder: a after c, then back before b.
    assert!(ws.move_tab(0, 0, tabs(0, 3)));
    assert_eq!(tab_names(&ws), [">b c a*"]);
    assert!(ws.move_tab(0, 2, tabs(0, 1)));
    assert_eq!(tab_names(&ws), [">b a* c"]);

    // To a new group on the right: the source keeps the rest.
    assert!(ws.move_tab(0, 2, split(0, true, false)));
    assert_eq!(tab_names(&ws), ["b a*", ">c*"]);
    assert!(!ws.stacked);
    // Its only tab can't split its own group.
    assert!(!ws.move_tab(1, 0, split(1, false, false)));
    // Into the other group, before b: the emptied group closes.
    assert!(ws.move_tab(1, 0, tabs(0, 0)));
    assert_eq!(tab_names(&ws), [">c* b a"]);

    // Already in the target group: activated there, the dragged tab gone.
    ws.split(false);
    ws.open(&dir.join("b")).unwrap();
    assert_eq!(tab_names(&ws), ["c* b a", ">c b*"]);
    assert!(ws.move_tab(1, 1, tabs(0, 3)));
    assert_eq!(tab_names(&ws), [">c b* a", "c*"]);
    assert_eq!(ws.docs.len(), 3, "no document closed");

    // A split above, stacked; at most MAX_GROUPS.
    assert!(ws.move_tab(0, 2, split(0, false, true)));
    assert_eq!(tab_names(&ws), [">a*", "c b*", "c*"]);
    assert!(ws.stacked);
    ws.focus_group(1);
    ws.split(true);
    assert_eq!(ws.group_count(), MAX_GROUPS);
    assert!(!ws.move_tab(1, 0, split(1, true, true)));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn close_activates_most_recently_used() {
    let dir = temp_dir("close");
    for name in ["a", "b", "c", "d"] {
        fs::write(dir.join(name), name).unwrap();
    }
    let mut ws = Workspace::new(dir.clone());
    for name in ["a", "b", "c", "d"] {
        ws.open(&dir.join(name)).unwrap();
    }
    let active = |ws: &Workspace| ws.active().unwrap().buffer.name();

    ws.activate(1); // b
    ws.activate(3); // d
    ws.close(3);
    assert_eq!(active(&ws), "b", "b was used before d");

    ws.close(0); // a, in the background
    assert_eq!(active(&ws), "b", "closing another tab keeps the active one");
    assert_eq!(ws.active_index(), Some(0));

    ws.close(0);
    assert_eq!(active(&ws), "c");
    ws.close(0);
    assert!(ws.active().is_none());
    ws.close(0); // nothing left: no panic

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn untitled_documents_and_save_as() {
    let dir = temp_dir("untitled");
    let mut ws = Workspace::new(dir.clone());
    ws.new_untitled();
    ws.new_untitled();
    assert_eq!(ws.active().unwrap().buffer.name(), "Untitled-2");
    ws.close(0);
    ws.new_untitled();
    assert_eq!(
        ws.active().unwrap().buffer.name(),
        "Untitled-1",
        "the lowest free number"
    );

    ws.active_mut().unwrap().insert_char('x');
    let path = ws.resolve("sub/new.rs");
    ws.save_active_as(path.clone()).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "x",
        "folders made as needed"
    );
    let ed = ws.active().unwrap();
    assert_eq!(
        (ed.buffer.name(), ed.buffer.is_dirty()),
        ("new.rs".into(), false)
    );
    assert_eq!(
        ed.highlighter().syntax_name(),
        Some("Rust"),
        "the new name's language"
    );

    ws.activate(0);
    assert!(ws.save_active_as(path).is_err(), "open in the other tab");

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_layout_comes_back_without_the_files_gone() {
    let dir = temp_dir("layout");
    fs::write(dir.join("a"), "1\n2\n3\n").unwrap();
    fs::write(dir.join("b"), "b").unwrap();
    let mut ws = Workspace::new(dir.clone());
    ws.open(&dir.join("a")).unwrap();
    ws.active_mut().unwrap().go_to(2, 1);
    ws.split(true);
    ws.open(&dir.join("b")).unwrap();
    ws.new_untitled();
    let mut layout = ws.layout();
    assert_eq!(layout[1].0.len(), 2, "not the untitled tab");
    layout[1]
        .0
        .push(SavedTab::File(dir.join("gone"), ViewState::at(0, 0, 0, 0)));

    let mut back = Workspace::new(dir.clone());
    back.restore_layout(layout, 1, true);
    assert_eq!(
        (back.group_count(), back.focused_group(), back.stacked()),
        (2, 1, true)
    );
    assert_eq!(back.tab_count(), 2, "the missing file left out");
    assert_eq!(back.docs().len(), 2);
    back.focus_group(0);
    assert_eq!(back.active().unwrap().cursor().line, 2);

    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_settings_editor_is_one_tab_of_its_own() {
    let dir = temp_dir("settings-tab");
    fs::write(dir.join("a"), "a").unwrap();
    fs::write(dir.join("b"), "b").unwrap();
    let mut ws = Workspace::new(dir.clone());
    ws.open(&dir.join("a")).unwrap();
    ws.open_settings();
    assert!(ws.settings_active());
    assert!(ws.active().is_none(), "no document to edit");
    assert_eq!(ws.group_tabs(0), [Some(0), None]);
    assert!(!ws.split(false), "not split");
    assert!(ws.tab_doc(1).is_none() && !ws.tab_shared(1));

    // Reopened from another group: one tab, focused.
    ws.activate(0);
    assert!(ws.split(false));
    ws.open(&dir.join("b")).unwrap();
    ws.open_settings();
    assert_eq!((ws.focused_group(), ws.active_index()), (0, Some(1)));
    assert!(ws.group_shows_settings(0) && !ws.group_shows_settings(1));

    // Other documents and views are unaffected.
    ws.activate(0);
    ws.active_mut().unwrap().go_to(0, 1);
    ws.activate(1);
    ws.activate(0);
    assert_eq!(ws.active().unwrap().cursor().col, 1);

    // Saved in the session, active, and back as one tab.
    ws.activate(1);
    let layout = ws.layout();
    assert_eq!(
        layout[0],
        (vec![layout[0].0[0].clone(), SavedTab::Settings], Some(1))
    );
    let mut twice = layout.clone();
    twice[1].0.push(SavedTab::Settings);
    let mut back = Workspace::new(dir.clone());
    back.restore_layout(twice, 0, false);
    assert!(back.settings_active());
    assert!(back.group_shows_settings(0) && !back.group_shows_settings(1));
    assert_eq!(back.group_tabs(1), [Some(0), Some(1)], "no second Settings");

    // Closing it closes no document.
    ws.close(1);
    assert!(!ws.settings_active());
    assert_eq!(ws.docs().len(), 2);
    assert_eq!(ws.group_tabs(0), [Some(0)]);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn split_groups_share_the_document_and_keep_their_views() {
    let dir = temp_dir("split");
    fs::write(dir.join("a"), "1\n2\n3\n4\n").unwrap();
    fs::write(dir.join("b"), "b").unwrap();
    let mut ws = Workspace::new(dir.clone());
    ws.open(&dir.join("a")).unwrap();
    ws.active_mut().unwrap().go_to(3, 0);
    assert!(ws.split(false));
    assert_eq!((ws.group_count(), ws.focused_group()), (2, 1));
    assert_eq!(ws.docs().len(), 1, "one document, two tabs");
    ws.active_mut().unwrap().go_to(0, 0);
    ws.active_mut().unwrap().insert_char('x');
    ws.focus_group(0);
    let ed = ws.active().unwrap();
    assert_eq!(ed.cursor().line, 3, "the first group's own cursor");
    assert_eq!(
        ed.buffer.line_chars(0).collect::<String>(),
        "x1",
        "the edit shows"
    );
    let other = ws.with_group(1, |ed| ed.cursor().col).unwrap();
    assert_eq!(other, 1, "the second group's cursor, after the x");

    ws.open(&dir.join("b")).unwrap();
    assert_eq!(ws.group_tabs(0).len(), 2);
    assert_eq!(ws.group_tabs(1), vec![Some(0)]);
    ws.focus_group(1);
    assert!(ws.tab_shared(0));
    ws.close(0);
    assert_eq!(ws.group_count(), 1, "the emptied group closes");
    assert_eq!(ws.docs().len(), 2, "a is still open in the first group");
    assert_eq!(ws.tab_count(), 2);
    ws.activate(0);
    ws.close(0);
    assert_eq!(ws.docs().len(), 1, "its last tab closes the document");
    assert_eq!(ws.active().unwrap().buffer.name(), "b");

    fs::remove_dir_all(&dir).unwrap();
}
