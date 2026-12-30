//! Tabs and editor groups: activating, closing, scrolling, dragging,
//! menus, reopening and how the tabs look.

use super::*;
use crate::workspace::TabDrop;

#[test]
fn ctrl_b_hides_the_sidebar_and_tabs_cycle() {
    let mut fx = Fixture::new("sidebar", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    assert!(fx.screen().contains("EXPLORER"));
    fx.ctrl('b');
    assert!(!fx.screen().contains("EXPLORER"));

    let name = |fx: &Fixture| fx.app.workspace.active().unwrap().buffer.name();
    assert_eq!(name(&fx), "b.txt");
    fx.key(KeyCode::PageDown, KeyModifiers::CONTROL);
    assert_eq!(name(&fx), "a.txt", "wraps around");
    fx.key(KeyCode::Char('9'), KeyModifiers::ALT);
    assert_eq!(name(&fx), "b.txt", "Alt+9: the last tab");
}

#[test]
fn tabs_activate_on_a_click_and_close_on_a_middle_click() {
    let mut fx = Fixture::new("tabs", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    fx.draw();
    let tab = |fx: &Fixture, index: usize| {
        let hit = fx.app.view.tabs.iter().find(|t| t.index == index).unwrap();
        hit.area.as_position()
    };
    let first = tab(&fx, 0);
    fx.click(first);
    assert_eq!(fx.app.workspace.active_index(), Some(0));
    fx.mouse(MouseEventKind::Down(MouseButton::Middle), first);
    assert_eq!(fx.app.workspace.tab_count(), 1);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "b.txt");
}

#[test]
fn the_wheel_scrolls_the_tab_bar() {
    let names: Vec<String> = (0..12).map(|i| format!("file-{i:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut fx = Fixture::new("tab-wheel", &files);
    for name in &names {
        fx.open(name);
    }
    let bar = |fx: &mut Fixture| {
        fx.draw();
        fx.app.view.tab_bars[0]
    };
    let shown = |fx: &mut Fixture, name: &str| {
        fx.draw();
        fx.app
            .view
            .tabs
            .iter()
            .any(|t| fx.app.workspace.tab_doc(t.index).unwrap().buffer.name() == name)
    };
    let start = bar(&mut fx);
    assert!(start.first > 0, "the last, active, is shown");
    assert!(!shown(&mut fx, "file-00.txt"));
    let at = Position::new(start.area.x + 2, start.area.y);

    // Up scrolls toward the first tab; the active one stays.
    for _ in 0..start.first {
        fx.mouse(MouseEventKind::ScrollUp, at);
    }
    assert_eq!(bar(&mut fx).first, 0);
    assert!(shown(&mut fx, "file-00.txt"));
    assert_eq!(fx.app.workspace.active_index(), Some(11));
    fx.mouse(MouseEventKind::ScrollUp, at);
    assert_eq!(bar(&mut fx).first, 0, "no further");

    // Down stops when the last tab is whole.
    for _ in 0..20 {
        fx.mouse(MouseEventKind::ScrollRight, at);
    }
    assert_eq!(bar(&mut fx).first, start.max_first);
    assert!(shown(&mut fx, "file-11.txt"));

    // Activating a tab scrolls to it.
    for _ in 0..start.first {
        fx.mouse(MouseEventKind::ScrollUp, at);
    }
    fx.key(KeyCode::PageUp, KeyModifiers::CONTROL);
    assert!(shown(&mut fx, "file-10.txt"));
    assert!(bar(&mut fx).first > 0);
}

#[test]
fn arrows_show_and_scroll_the_tabs_out_of_sight() {
    let names: Vec<String> = (0..12).map(|i| format!("file-{i:02}.txt")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "x\n")).collect();
    let mut fx = Fixture::new("tab-arrows", &files);
    fx.open(&names[0]);
    fx.draw();
    assert!(fx.app.view.tab_bars[0].arrows.is_none(), "one tab: none");
    for name in &names[1..] {
        fx.open(name);
    }
    let bar = |fx: &mut Fixture| {
        fx.draw();
        fx.app.view.tab_bars[0]
    };
    let start = bar(&mut fx);
    let (left, right) = start.arrows.expect("arrows past the tabs");
    let cell = |fx: &Fixture, at: Rect| fx.terminal.backend().buffer()[(at.x, at.y)].clone();
    assert_eq!(cell(&fx, left).symbol(), "‹");
    assert_eq!(cell(&fx, right).symbol(), "›");
    // At the end: tabs hidden on the left only.
    assert_eq!(cell(&fx, left).fg, crate::theme::palette().info);
    assert_eq!(cell(&fx, right).fg, crate::theme::palette().border);

    // ‹ and › scroll a tab.
    fx.click(Position::new(left.x, left.y));
    assert_eq!(bar(&mut fx).first, start.first - 1);
    assert_eq!(cell(&fx, right).fg, crate::theme::palette().info);
    fx.click(Position::new(right.x, right.y));
    assert_eq!(bar(&mut fx).first, start.first);
    // Off a tab: active stays.
    assert_eq!(fx.app.workspace.active_index(), Some(11));
}

#[test]
fn a_tabs_menu_closes_others_copies_and_reveals() {
    let names = ["a.txt", "b.txt", "c.txt", "d.txt"];
    let files: Vec<(&str, &str)> = names.iter().map(|n| (*n, "x\n")).collect();
    let mut fx = Fixture::new("tab-menu", &files);
    for name in names {
        fx.open(name);
    }
    let tabs = |fx: &Fixture| -> Vec<String> {
        (0..fx.app.workspace.tab_count())
            .map(|i| fx.app.workspace.tab_doc(i).unwrap().buffer.name())
            .collect()
    };
    let right_click_tab = |fx: &mut Fixture, name: &str| {
        fx.draw();
        let tab = fx
            .app
            .view
            .tabs
            .iter()
            .find(|t| fx.app.workspace.tab_doc(t.index).unwrap().buffer.name() == name)
            .expect(name)
            .area;
        fx.mouse(
            MouseEventKind::Down(MouseButton::Right),
            Position::new(tab.x + 1, tab.y),
        );
    };
    let choose = |fx: &mut Fixture, item: &str| {
        let screen = fx.screen();
        let at = find_on(&screen, item).expect(&screen);
        fx.click(at);
    };

    // Right click activates the tab and opens its menu.
    right_click_tab(&mut fx, "b.txt");
    assert_eq!(fx.app.workspace.active_index(), Some(1));
    let screen = fx.screen();
    for item in [
        "Close Others",
        "Close to the Right",
        "Close All",
        "Keep Open",
        "Copy Path",
    ] {
        assert!(screen.contains(item), "{item}: {screen}");
    }
    choose(&mut fx, "Close to the Right");
    assert_eq!(tabs(&fx), ["a.txt", "b.txt"]);

    // Close Others keeps unsaved tabs.
    fx.open("c.txt");
    fx.type_text("y");
    fx.open("a.txt");
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Close Others");
    assert_eq!(tabs(&fx), ["a.txt", "c.txt"]);
    assert!(fx.app.message.as_deref().unwrap().contains("Kept 1 tab"));

    // Copy Path, Reveal in Explorer View.
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Copy Path");
    let path = fx.path("a.txt").display().to_string();
    assert_eq!(fx.app.clipboard.paste().unwrap().text, path);
    right_click_tab(&mut fx, "a.txt");
    choose(&mut fx, "Reveal in Explorer View");
    assert_eq!(fx.app.focus, Focus::Sidebar);
    assert_eq!(fx.app.sidebar_view, Activity::Explorer);

    // Ctrl+K W: Close All (unsaved stays).
    fx.key(KeyCode::Char('k'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Char('w'));
    assert_eq!(tabs(&fx), ["c.txt"]);
}

#[test]
fn tabs_drag_to_reorder_split_and_move_between_groups() {
    let mut fx = Fixture::new(
        "drag-tabs",
        &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")],
    );
    for name in ["a.txt", "b.txt", "c.txt"] {
        fx.open(name);
    }
    fx.draw();
    let tab = |fx: &Fixture, group: usize, index: usize| {
        let hit = fx
            .app
            .view
            .tabs
            .iter()
            .find(|t| t.group == group && t.index == index)
            .copied()
            .unwrap();
        hit.area
    };
    let names = |fx: &Fixture, group: usize| -> Vec<String> {
        fx.app
            .workspace
            .group_tabs(group)
            .into_iter()
            .map(|doc| fx.app.workspace.docs()[doc.unwrap()].buffer.name())
            .collect()
    };
    let drag = |fx: &mut Fixture, from: Position, to: Position| {
        fx.mouse(MouseEventKind::Down(MouseButton::Left), from);
        fx.mouse(MouseEventKind::Drag(MouseButton::Left), to);
    };

    // A click alone moves nothing.
    let a = tab(&fx, 0, 0);
    fx.click(Position::new(a.x + 1, a.y));
    assert_eq!(names(&fx, 0), ["a.txt", "b.txt", "c.txt"]);

    // Onto c's right half: after it, marked in the bar while dragging.
    let c = tab(&fx, 0, 2);
    let c_right = Position::new(c.right() - 1, c.y);
    drag(&mut fx, Position::new(a.x + 1, a.y), c_right);
    assert_eq!(fx.app.tab_drop, Some(TabDrop::Tabs { group: 0, index: 3 }));
    assert!(fx.screen().contains('▌'), "the insertion bar");
    fx.mouse(MouseEventKind::Up(MouseButton::Left), c_right);
    assert_eq!(names(&fx, 0), ["b.txt", "c.txt", "a.txt"]);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.txt");
    assert!(fx.app.tab_drop.is_none());

    // Onto the editor's right edge: a new group there.
    fx.draw();
    let b = tab(&fx, 0, 0);
    let editor = fx.app.view.groups[0].area;
    let edge = Position::new(editor.right() - 2, editor.y + editor.height / 2);
    drag(&mut fx, Position::new(b.x + 1, b.y), edge);
    assert!(matches!(
        fx.app.tab_drop,
        Some(TabDrop::Split {
            group: 0,
            after: true,
            stacked: false
        })
    ));
    // The right half tinted, the left not.
    fx.draw();
    let right = Position::new(editor.right() - 3, editor.y + editor.height - 2);
    let left = Position::new(editor.x + 2, editor.y + editor.height - 2);
    assert_ne!(fx.cell_at(right).bg, fx.cell_at(left).bg);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), edge);
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(names(&fx, 0), ["c.txt", "a.txt"]);
    assert_eq!(names(&fx, 1), ["b.txt"]);
    assert_eq!(fx.app.workspace.focused_group(), 1);

    // Back into the first group's middle: after its tabs, and the emptied
    // group closes.
    fx.draw();
    let b = tab(&fx, 1, 0);
    let first = fx.app.view.groups[0].area;
    let middle = Position::new(first.x + first.width / 2, first.y + first.height / 2);
    drag(&mut fx, Position::new(b.x + 1, b.y), middle);
    assert_eq!(fx.app.tab_drop, Some(TabDrop::Tabs { group: 0, index: 2 }));
    fx.mouse(MouseEventKind::Up(MouseButton::Left), middle);
    assert_eq!(fx.app.workspace.group_count(), 1);
    assert_eq!(names(&fx, 0), ["c.txt", "a.txt", "b.txt"]);
}

#[test]
fn a_zoomed_group_hides_the_sidebar_panel_and_other_groups() {
    let mut fx = Fixture::new("zoom-group", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.ctrl('\\');
    fx.open("b.txt");
    fx.app.run_command(Command::ToggleProblems);
    fx.ctrl('2');
    fx.draw();
    assert!(fx.app.view.areas.sidebar.is_some());
    let whole = fx.app.view.areas.editor;
    let zoom = |fx: &mut Fixture| {
        fx.ctrl('k');
        fx.key(KeyCode::Char('M'), KeyModifiers::SHIFT);
        fx.draw();
    };

    // Ctrl+K Shift+M: group 2 alone, over the sidebar's room too.
    zoom(&mut fx);
    assert!(fx.app.zoomed.is_some());
    assert!(fx.app.view.areas.sidebar.is_none());
    assert_eq!(fx.app.view.panel, Rect::default());
    assert_eq!(fx.app.view.groups[0].area, Rect::default());
    let zoomed = fx.app.view.groups[1].area;
    assert_eq!(zoomed.width, fx.app.view.areas.editor.width);
    assert!(zoomed.width > whole.width && zoomed.height > whole.height / 2);
    assert!(fx.screen().contains("b.txt") && !fx.screen().contains("EXPLORER"));

    // Again: all back.
    zoom(&mut fx);
    assert!(fx.app.zoomed.is_none());
    assert!(fx.app.view.areas.sidebar.is_some());
    assert!(fx.app.view.panel.height > 0);

    // A new group, or the sidebar, ends it.
    zoom(&mut fx);
    fx.ctrl('\\');
    fx.draw();
    assert!(fx.app.zoomed.is_none());
    zoom(&mut fx);
    fx.ctrl('b');
    fx.draw();
    assert!(fx.app.zoomed.is_none());
    assert!(fx.app.view.areas.sidebar.is_some());
}

#[test]
fn copy_relative_path_from_keys_and_the_tabs_menu() {
    let mut fx = Fixture::new("relative-path", &[("src/a.txt", "a\n")]);
    fx.open("src/a.txt");
    let relative = Path::new("src").join("a.txt").display().to_string();
    let copied = |fx: &mut Fixture| fx.app.clipboard.paste().map(|c| c.text);

    // Ctrl+K Shift+P.
    fx.ctrl('k');
    fx.key(KeyCode::Char('P'), KeyModifiers::SHIFT);
    assert_eq!(copied(&mut fx), Some(relative.clone()));
    assert_eq!(fx.app.message, Some(format!("Copied {relative}")));
    // Ctrl+K P stays the full path.
    fx.ctrl('k');
    fx.press(KeyCode::Char('p'));
    assert_eq!(
        copied(&mut fx),
        Some(fx.path("src/a.txt").display().to_string())
    );
    // VS Code's Ctrl+K Ctrl+Shift+C, where the terminal sends it.
    fx.ctrl('k');
    fx.key(
        KeyCode::Char('C'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(copied(&mut fx), Some(relative.clone()));

    // The tab's menu has it after Copy Path.
    fx.app.clipboard.copy(crate::clipboard::Clip {
        text: String::new(),
        linewise: false,
    });
    fx.draw();
    let tab = fx.app.view.tabs[0].area;
    fx.mouse(
        MouseEventKind::Down(MouseButton::Right),
        Position::new(tab.x + 1, tab.y),
    );
    let screen = fx.screen();
    assert!(screen.contains("Copy Relative Path"), "{screen}");
    let menu = fx.app.menu.as_ref().unwrap();
    let index = menu
        .entries
        .iter()
        .position(|e| {
            matches!(
                e,
                crate::menu::Entry::Item {
                    label: "Copy Relative Path",
                    ..
                }
            )
        })
        .unwrap();
    fx.app.menu.as_mut().unwrap().selected = Some(index);
    fx.press(KeyCode::Enter);
    assert_eq!(copied(&mut fx), Some(relative));
}

#[test]
fn closed_editors_reopen_last_first_at_their_cursor() {
    let mut fx = Fixture::new(
        "reopen",
        &[
            ("a.txt", "a\nb\nc\n"),
            ("b.txt", "x\ny\n"),
            ("c.txt", "c\n"),
        ],
    );
    fx.open("a.txt");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Right);
    fx.open("b.txt");
    fx.press(KeyCode::Down);
    fx.open("c.txt");
    let name = |fx: &Fixture| fx.app.workspace.active().unwrap().buffer.name();

    // Close a (not active) and b, then c's file goes from disk.
    fx.app.workspace.activate(0);
    fx.ctrl('w');
    fx.app.workspace.activate(0);
    fx.ctrl('w');
    assert_eq!(
        (fx.app.workspace.tab_count(), name(&fx)),
        (1, "c.txt".to_string())
    );
    fs::remove_file(fx.path("c.txt")).unwrap();
    fx.ctrl('w');

    // Ctrl+Shift+T: the last closed still there first (c is gone), at its
    // cursor; then Ctrl+T, kitty's stand-in.
    fx.key(
        KeyCode::Char('T'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!((name(&fx), fx.cursor()), ("b.txt".to_string(), (1, 0)));
    fx.ctrl('t');
    assert_eq!((name(&fx), fx.cursor()), ("a.txt".to_string(), (2, 1)));
    fx.ctrl('t');
    assert_eq!(
        fx.app.message.as_deref(),
        Some("No closed editor to reopen")
    );
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn close_saved_leaves_only_unsaved_tabs() {
    let mut fx = Fixture::new(
        "close-saved",
        &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")],
    );
    for name in ["a.txt", "b.txt", "c.txt"] {
        fx.open(name);
    }
    fx.app.workspace.activate(1);
    fx.type_text("x");
    // Ctrl+K U.
    fx.ctrl('k');
    fx.press(KeyCode::Char('u'));
    assert_eq!(fx.app.workspace.tab_count(), 1);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "b.txt");
    assert!(
        fx.app.message.is_none(),
        "nothing to say about the kept one"
    );

    // From the tab's menu, after Close Others and before Close All.
    fx.open("a.txt");
    fx.draw();
    let tab = fx.app.view.tabs[0].area;
    fx.mouse(
        MouseEventKind::Down(MouseButton::Right),
        Position::new(tab.x + 1, tab.y),
    );
    let labels: Vec<&str> = fx
        .app
        .menu
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .filter_map(|e| match e {
            crate::menu::Entry::Item { label, .. } => Some(*label),
            _ => None,
        })
        .take(5)
        .collect();
    assert_eq!(
        labels,
        [
            "Close",
            "Close Others",
            "Close to the Right",
            "Close Saved",
            "Close All"
        ]
    );
    fx.app.menu.as_mut().unwrap().selected = Some(3);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.workspace.tab_count(), 1);
}

#[test]
fn show_tabs_shows_one_tab_or_none() {
    let mut fx = Fixture::new("show-tabs", &[("one.txt", "1\n"), ("two.txt", "2\n")]);
    fx.open("one.txt");
    fx.open("two.txt");
    let screen = fx.screen();
    assert!(screen.contains("one.txt") && screen.contains("two.txt"));
    let body = fx.app.view.groups[0].text;
    settings::apply(settings::Settings {
        show_tabs: "single".into(),
        ..Default::default()
    });
    let screen = fx.screen();
    let bar = screen
        .lines()
        .nth(fx.app.view.tab_bars[0].area.y as usize)
        .unwrap();
    assert!(bar.contains("two.txt") && !bar.contains("one.txt"), "{bar}");
    settings::apply(settings::Settings {
        show_tabs: "none".into(),
        ..Default::default()
    });
    fx.screen();
    assert!(fx.app.view.tab_bars.is_empty());
    assert_eq!(
        fx.app.view.groups[0].text.y + 2,
        body.y,
        "two rows higher: the tabs and the line under them"
    );
    settings::apply(settings::Settings::default());
    assert_eq!(
        crate::settings::parse(r#"{"workbench.editor.showTabs": false}"#)
            .unwrap()
            .show_tabs,
        "none"
    );
}

#[test]
fn the_active_tab_has_a_tape_marker_between_plain_separators() {
    let mut fx = Fixture::new("tabmarker", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    fx.draw();
    let palette = crate::theme::palette();
    let (a, b) = (fx.app.view.tabs[0].area, fx.app.view.tabs[1].area);
    let close = fx.app.view.tabs[1].close;
    let cell = |fx: &Fixture, x: u16| {
        let cell = &fx.terminal.backend().buffer()[(x, b.y)];
        (cell.symbol().to_owned(), cell.fg)
    };
    // `▶` before the active tab, a space before the other.
    assert_eq!(cell(&fx, b.x), ("▶".to_owned(), palette.emphasis));
    assert_eq!(cell(&fx, a.x).0, " ");
    // Its separators as the others, in the border color.
    assert_eq!(cell(&fx, a.right()), ("│".to_owned(), palette.border));
    assert_eq!(cell(&fx, b.right()), ("│".to_owned(), palette.border));

    // Unsaved: `●` as the status bar's REC, the close button kept.
    fx.press(KeyCode::Char('x'));
    fx.draw();
    assert_eq!(cell(&fx, b.x), ("●".to_owned(), palette.emphasis));
    assert_eq!(cell(&fx, close.x).0, "×");
}

#[test]
fn inactive_tabs_are_dimmed_unless_turned_off() {
    let mut fx = Fixture::new("tabdim", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    fx.draw();
    let palette = crate::theme::palette();
    let (a, b) = (fx.app.view.tabs[0].area, fx.app.view.tabs[1].area);
    let fg = |fx: &Fixture, x: u16, name: &str| {
        let buffer = fx.terminal.backend().buffer();
        let x = (x..x + 6)
            .find(|&x| buffer[(x, a.y)].symbol() == name)
            .unwrap();
        buffer[(x, a.y)].fg
    };
    assert_ne!(fg(&fx, a.x, "a"), palette.fg, "dimmed");
    assert_eq!(fg(&fx, b.x, "b"), palette.fg, "the active one");
    crate::settings::apply(crate::settings::Settings {
        dim_inactive_tabs: false,
        ..Default::default()
    });
    fx.draw();
    assert_eq!(fg(&fx, a.x, "a"), palette.fg, "vcrust.dimInactiveTabs off");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn the_active_tab_takes_the_sidebar_gradient_when_turned_on() {
    let mut fx = Fixture::new("tabgradient", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    fx.draw();
    let (a, b) = (fx.app.view.tabs[0].area, fx.app.view.tabs[1].area);
    let underlines = |fx: &Fixture, tab: Rect| -> Vec<Option<ratatui::style::Color>> {
        let buffer = fx.terminal.backend().buffer();
        (tab.x..tab.right())
            .map(|x| &buffer[(x, tab.y)])
            .map(|cell| {
                cell.modifier
                    .contains(ratatui::style::Modifier::UNDERLINED)
                    .then_some(cell.underline_color)
            })
            .collect()
    };
    assert!(
        underlines(&fx, b).iter().all(Option::is_none),
        "off by default"
    );

    crate::settings::apply(crate::settings::Settings {
        active_tab_gradient: true,
        ..Default::default()
    });
    fx.draw();
    let line = underlines(&fx, b);
    assert!(line.iter().all(Option::is_some), "the whole active tab");
    let gradient = crate::theme::palette().border_gradient();
    let ends = (
        crate::theme::gradient(&gradient, 0.0),
        crate::theme::gradient(&gradient, 1.0),
    );
    assert_eq!(
        (line[0], line[line.len() - 1]),
        (Some(ends.0), Some(ends.1))
    );
    assert!(
        underlines(&fx, a).iter().all(Option::is_none),
        "not the others"
    );

    crate::settings::apply(crate::settings::Settings {
        active_tab_gradient: false,
        ..Default::default()
    });
    fx.draw();
    assert!(underlines(&fx, b).iter().all(Option::is_none), "turned off");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn unfocused_groups_are_dimmed_when_turned_on() {
    let mut fx = Fixture::new("groupdim", &[("a.rs", RUST)]);
    fx.open("a.rs");
    assert!(fx.app.workspace.split(false));
    crate::settings::apply(crate::settings::Settings {
        dim_unfocused_groups: true,
        ..Default::default()
    });
    fx.draw();
    assert_eq!(fx.app.workspace.focused_group(), 1);
    // The same `fn` at the top left of each group's text.
    let cell = |fx: &Fixture, group: usize| {
        let text = fx.app.view.groups[group].text;
        fx.terminal.backend().buffer()[(text.x, text.y)].clone()
    };
    let (other, focused) = (cell(&fx, 0), cell(&fx, 1));
    assert_eq!((other.symbol(), focused.symbol()), ("f", "f"));
    assert_eq!(
        other.fg,
        crate::theme::lerp(focused.fg, focused.bg, crate::ui::UNFOCUSED_DIM),
        "blended toward the background"
    );
    assert_eq!(other.bg, focused.bg, "the background stays");
    // Its tab bar is left to `vcrust.dimInactiveTabs`.
    let tab = fx.app.view.tabs.iter().find(|t| t.group == 0).unwrap().area;
    let name = (tab.x..tab.right())
        .map(|x| &fx.terminal.backend().buffer()[(x, tab.y)])
        .find(|c| c.symbol() == "a")
        .unwrap()
        .fg;
    assert_eq!(
        name,
        crate::theme::palette().fg,
        "the active tab's name, undimmed"
    );

    crate::settings::apply(crate::settings::Settings {
        dim_unfocused_groups: false,
        ..Default::default()
    });
    fx.draw();
    assert_eq!(
        cell(&fx, 0).fg,
        cell(&fx, 1).fg,
        "vcrust.dimUnfocusedGroups off"
    );
    crate::settings::apply(crate::settings::Settings::default());
}

/// Right-clicks the focused group's active tab: its menu opens.
fn right_click_active_tab(fx: &mut Fixture) {
    fx.draw();
    let group = fx.app.workspace.focused_group();
    let active = fx.app.workspace.active_index();
    let tab = fx
        .app
        .view
        .tabs
        .iter()
        .find(|t| t.group == group && Some(t.index) == active)
        .unwrap()
        .area;
    fx.mouse(
        MouseEventKind::Down(MouseButton::Right),
        Position::new(tab.x + 1, tab.y),
    );
}

/// The open menu's labels.
fn menu_labels(fx: &Fixture) -> Vec<&'static str> {
    fx.app
        .menu
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .filter_map(|entry| match entry {
            crate::menu::Entry::Item { label, .. } => Some(*label),
            _ => None,
        })
        .collect()
}

#[test]
fn a_tabs_menu_splits_the_way_the_groups_go() {
    let mut fx = Fixture::new("tab-split", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    right_click_active_tab(&mut fx);
    let labels = menu_labels(&fx);
    for split in ["Split Right", "Split Left", "Split Down", "Split Up"] {
        assert!(labels.contains(&split), "{split}: {labels:?}");
    }

    let screen = fx.screen();
    fx.click(find_on(&screen, "Split Right").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert!(!fx.app.workspace.stacked());
    assert_eq!(
        fx.app.workspace.focused_group(),
        1,
        "the new group, focused"
    );
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "a.txt");

    // Side by side now: down would turn every group.
    right_click_active_tab(&mut fx);
    let labels = menu_labels(&fx);
    assert!(
        labels.contains(&"Split Left") && !labels.contains(&"Split Up"),
        "{labels:?}"
    );

    // Left: a new group before this one, focused, the others after it.
    let screen = fx.screen();
    fx.click(find_on(&screen, "Split Left").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 3);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    assert!(!fx.app.workspace.stacked());

    // No more at the most groups.
    while fx.app.workspace.group_count() < crate::workspace::MAX_GROUPS {
        assert!(fx.app.workspace.split(false));
    }
    right_click_active_tab(&mut fx);
    let labels = menu_labels(&fx);
    assert!(!labels.iter().any(|l| l.starts_with("Split")), "{labels:?}");
}

#[test]
fn ctrl_alt_arrows_move_the_tab_between_groups() {
    let mut fx = Fixture::new("tab-move", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    let names = |fx: &Fixture, group: usize| -> Vec<String> {
        fx.app
            .workspace
            .group_tabs(group)
            .into_iter()
            .map(|doc| fx.app.workspace.docs()[doc.unwrap()].buffer.name())
            .collect()
    };
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;

    // From the last group, next is a new one: the tab moves, not copied.
    fx.key(KeyCode::Right, ctrl_alt);
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(
        (names(&fx, 0), names(&fx, 1)),
        (vec!["a.txt".into()], vec!["b.txt".into()])
    );
    assert_eq!(fx.app.workspace.focused_group(), 1, "it goes with the tab");

    // Back to the end of the first group's tabs; the emptied group closes.
    fx.key(KeyCode::Left, ctrl_alt);
    assert_eq!(fx.app.workspace.group_count(), 1);
    assert_eq!(names(&fx, 0), ["a.txt", "b.txt"]);
    assert_eq!(fx.app.workspace.active().unwrap().buffer.name(), "b.txt");

    fx.key(KeyCode::Left, ctrl_alt);
    assert_eq!(
        fx.app.message.as_deref(),
        Some("There is no editor group before this one")
    );
    fx.app.workspace.activate(0);
    fx.app.workspace.close(1);
    fx.key(KeyCode::Right, ctrl_alt);
    assert_eq!(fx.app.message.as_deref(), Some("The only tab in its group"));
    assert_eq!(fx.app.workspace.group_count(), 1);
}

#[test]
fn a_tabs_menu_moves_it_between_groups() {
    let mut fx = Fixture::new("tab-move-menu", &[("a.txt", "a\n"), ("b.txt", "b\n")]);
    fx.open("a.txt");
    fx.open("b.txt");
    right_click_active_tab(&mut fx);
    let labels = menu_labels(&fx);
    assert!(labels.contains(&"Move into New Group"), "{labels:?}");
    assert!(
        !labels
            .iter()
            .any(|l| l.contains("Next") || l.contains("Previous"))
    );
    let screen = fx.screen();
    fx.click(find_on(&screen, "Move into New Group").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(fx.app.workspace.tab_count(), 1);

    // Alone in the second group: back, but not into another new group.
    right_click_active_tab(&mut fx);
    let labels = menu_labels(&fx);
    assert!(labels.contains(&"Move to Previous Group"), "{labels:?}");
    assert!(!labels.contains(&"Move to Next Group") && !labels.contains(&"Move into New Group"));
    let screen = fx.screen();
    fx.click(find_on(&screen, "Move to Previous Group").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 1);
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn split_up_puts_the_new_group_above() {
    let mut fx = Fixture::new("tab-split-up", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    right_click_active_tab(&mut fx);
    let screen = fx.screen();
    fx.click(find_on(&screen, "Split Up").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert!(fx.app.workspace.stacked());
    assert_eq!(fx.app.workspace.focused_group(), 0, "the new group, above");
    assert_eq!(
        fx.app.workspace.group_editor(1).unwrap().buffer.name(),
        "a.txt"
    );
}

#[test]
fn a_markdown_tabs_menu_opens_its_preview_beside() {
    let mut fx = Fixture::new("tab-md", &[("a.md", "# Title\n"), ("b.txt", "b\n")]);
    fx.open("b.txt");
    right_click_active_tab(&mut fx);
    assert!(!menu_labels(&fx).contains(&"Open Preview to the Side"));
    fx.press(KeyCode::Esc);

    fx.open("a.md");
    right_click_active_tab(&mut fx);
    let screen = fx.screen();
    fx.click(find_on(&screen, "Open Preview to the Side").expect(&screen));
    assert_eq!(fx.app.workspace.group_count(), 2);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    assert!(fx.app.workspace.markdown_active());

    // Not on the preview itself.
    right_click_active_tab(&mut fx);
    assert!(!menu_labels(&fx).contains(&"Open Preview to the Side"));
}

#[test]
fn a_line_under_the_tabs_opens_under_the_active_one() {
    let mut fx = Fixture::new(
        "tab-border",
        &[("a.txt", "a\n"), ("b.txt", "b\n"), ("c.txt", "c\n")],
    );
    fx.open("a.txt");
    fx.open("b.txt");
    fx.open("c.txt");
    fx.app.run_command(crate::commands::Command::PreviousEditor);
    let screen = fx.screen();
    let tabs = &fx.app.view.tabs;
    let (a, b, c) = (tabs[0].area, tabs[1].area, tabs[2].area);
    assert_eq!(fx.app.workspace.active_index(), Some(1), "b.txt active");
    let lines: Vec<&str> = screen.lines().collect();
    let row: Vec<char> = lines[a.y as usize + 1].chars().collect();
    let at = |x: u16| row[x as usize];
    // Under a: the line; the separators join it, open under b.
    assert_eq!(at(a.x + 1), '─');
    assert_eq!(at(a.right()), '┘', "{}", lines[a.y as usize + 1]);
    assert!((b.left()..b.right()).all(|x| at(x) == ' '), "open under b");
    assert_eq!(at(b.right()), '└');
    assert_eq!(at(c.right()), '┴', "c's separator joins it");
    assert_eq!(at(c.right() + 1), '─', "on to the end");
    // Its left end joins the sidebar's edge.
    let edge = fx.app.view.areas.sidebar.unwrap().right() - 1;
    assert_eq!(at(edge), '├');
    // The editor starts under it.
    assert_eq!(fx.app.view.breadcrumbs.first().unwrap().0.y, a.y + 2);

    // Off: no line, a row back for the editor.
    let text = fx.app.view.groups[0].text;
    crate::settings::apply(crate::settings::Settings {
        tab_border: false,
        ..Default::default()
    });
    fx.draw();
    assert_eq!(fx.app.view.groups[0].text.y + 1, text.y);
    crate::settings::apply(crate::settings::Settings::default());
}

/// Runs the event loop's readying of tabs not shown until it's done.
fn prepare_background_tabs(fx: &mut Fixture) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < deadline, "timed out readying tabs");
        // Language server answers, as the loop takes them.
        while let Ok(event) = fx.events.try_recv() {
            fx.app.handle(event).unwrap();
        }
        // As the event loop: wait for the timer, then fire what is due.
        match fx.app.background_wait() {
            Some(wait) => {
                std::thread::sleep(wait);
                fx.app.fire_due_timers();
            }
            None if crate::syntax::busy() || fx.app.lsp.waiting(|_| true) => {
                std::thread::sleep(Duration::from_millis(5));
            }
            None => return,
        }
    }
}

#[test]
fn tabs_not_shown_are_made_ready_while_idle() {
    // Far enough down that reaching it takes a worker.
    let text: String = (0..3_000)
        .map(|i| format!("fn f{i}() {{ let s = \"{i}\"; }}\n"))
        .collect();
    let mut fx = Fixture::new(
        "background-tabs",
        &[("big.rs", &text), ("small.rs", "fn main() {}\n")],
    )
    .with_mock_lsp();
    fx.resize(100, 30);
    fx.open("small.rs");
    fx.draw();
    // A tab left deep in the big file, never drawn there, as a session
    // reopens one: its view is the tab's, not the document's.
    fx.open("big.rs");
    fx.app.workspace.active_mut().unwrap().go_to(2_500, 0);
    fx.app.workspace.active_mut().unwrap().prepare_view(80, 25);
    fx.open("small.rs");
    fx.app.sync_lsp();
    let big = fx.app.doc_index(&fx.path("big.rs")).unwrap();
    let base = text.replacen("fn f2492()", "fn changed()", 1);
    fx.app.workspace.docs_mut()[big].set_git_base(Some(base));
    let (_, top) = fx.app.workspace.hidden_docs()[0];
    assert!(top > 2_400, "{top}");
    let ed = &fx.app.workspace.docs()[big];
    assert!(ed.highlighter().highlighted() < top && ed.prepare_pending());

    // Off: left alone.
    settings::apply(settings::Settings {
        prepare_background_tabs: false,
        ..Default::default()
    });
    assert!(fx.app.background_wait().is_none());
    settings::apply(settings::Settings::default());

    // On, by default: highlighted, markers and conflicts found, and the
    // language server asked, as the event loop fires them.
    prepare_background_tabs(&mut fx);
    let big_path = fx.path("big.rs");
    let ed = &fx.app.workspace.docs()[big];
    assert!(ed.highlighter().highlighted() >= top + 25);
    assert!(!ed.prepare_pending());
    assert_eq!(ed.fold_ranges_revision(), Some(ed.buffer.revision()));
    assert!(fx.app.doc_symbols(&big_path).is_some(), "symbols asked");

    // Shown: complete in its first frame, nothing left to do.
    fx.open("big.rs");
    fx.terminal
        .draw(|frame| ui::render(frame, &mut fx.app))
        .unwrap();
    assert!(!fx.app.view.highlight_pending);
    let screen = fx.screen();
    let at = find_on(&screen, "fn f2490()").expect(&screen);
    assert_ne!(fx.cell_at(at).fg, crate::theme::palette().fg, "fn colored");
    let marked = find_on(&screen, "fn f2492()").expect(&screen);
    let row = screen.lines().nth(marked.y as usize).unwrap();
    assert!(row.contains('▎'), "the change marked: {row}");
}

#[test]
fn a_session_reopened_on_settings_readies_its_file_tabs() {
    let code: String = (0..400).map(|i| format!("fn f{i}() {{}}\n")).collect();
    let mut fx = Fixture::new(
        "background-session",
        &[("notes.txt", "a\n"), ("a.rs", &code), ("b.rs", &code)],
    );
    fx.resize(120, 40);
    let tab = |name: &str, line: usize| crate::session::TabState {
        path: fx.path(name),
        line,
        scroll_line: line - 10,
        ..Default::default()
    };
    let settings_tab = crate::session::TabState {
        settings: true,
        ..Default::default()
    };
    let tabs = vec![
        tab("notes.txt", 10),
        tab("a.rs", 300),
        tab("b.rs", 150),
        settings_tab,
    ];
    fx.app.apply_session(crate::session::Session {
        root: fx.root.clone(),
        groups: vec![crate::session::GroupState {
            tabs,
            active: Some(3),
        }],
        ..Default::default()
    });
    fx.draw();
    assert!(fx.app.workspace.settings_active());
    prepare_background_tabs(&mut fx);
    // Clicked first: colored in its first frame, where it was left.
    fx.app.workspace.activate(1);
    fx.terminal
        .draw(|frame| ui::render(frame, &mut fx.app))
        .unwrap();
    assert!(!fx.app.view.highlight_pending);
    let screen = fx.screen();
    let at = find_on(&screen, "fn f300()").expect(&screen);
    assert_ne!(fx.cell_at(at).fg, crate::theme::palette().fg, "fn colored");
}

#[test]
fn another_group_s_cursor_stays_on_its_text_when_lines_come_above() {
    let text: String = (0..60).map(|i| format!("line {i}\n")).collect();
    let mut fx = Fixture::new("group-view-follows", &[("a.txt", &text)]);
    fx.resize(120, 40);
    fx.open("a.txt");
    fx.app.run_command(crate::commands::Command::SplitEditor);
    for _ in 0..20 {
        fx.press(KeyCode::Down);
    }
    fx.draw();
    fx.app.run_command(crate::commands::Command::FocusEditor);
    fx.key(KeyCode::Home, KeyModifiers::CONTROL);
    fx.type_text("a");
    fx.press(KeyCode::Enter);
    fx.press(KeyCode::Enter);
    fx.draw();
    fx.app
        .run_command(crate::commands::Command::FocusSecondGroup);
    fx.draw();
    let ed = fx.app.workspace.active().unwrap();
    let line: String = ed.buffer.line_chars(ed.cursor().line).collect();
    assert_eq!(line, "line 20");
}

#[test]
fn arrows_by_the_tabs_go_back_and_forward() {
    let lines = "x\n".repeat(40);
    let mut fx = Fixture::new("arrows", &[("a.txt", &lines), ("b.txt", "b\n")]);
    let arrow = |fx: &mut Fixture, forward: bool| {
        fx.draw();
        let arrows = &fx.app.view.nav_arrows;
        let (rect, ..) = *arrows.iter().find(|(.., f)| *f == forward).unwrap();
        let at = Position::new(rect.x + 1, rect.y);
        let cell = fx.cell_at(at);
        assert_eq!(cell.symbol(), fx.app.icons.nav_arrow(forward));
        (at, cell.fg == crate::theme::palette().fg)
    };
    fx.open("a.txt");
    fx.press(KeyCode::Down);
    let (back, lit) = arrow(&mut fx, false);
    assert!(!lit, "nowhere to go yet");
    fx.click(back);
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);

    fx.open("b.txt");
    fx.press(KeyCode::Down);
    assert!(arrow(&mut fx, false).1);
    assert!(!arrow(&mut fx, true).1);
    fx.mouse(MouseEventKind::Moved, back);
    fx.app.show_hover();
    assert_eq!(fx.app.hover.as_ref().unwrap().lines, ["Go Back (Alt+Left)"]);

    let name = |fx: &Fixture| fx.app.workspace.active().unwrap().buffer.name();
    fx.click(back);
    assert_eq!(name(&fx), "a.txt");
    assert_eq!(fx.app.workspace.active().unwrap().cursor().line, 1);
    let (forward, lit) = arrow(&mut fx, true);
    assert!(lit && !arrow(&mut fx, false).1);
    fx.click(forward);
    assert_eq!(name(&fx), "b.txt");

    // At the end of the tabs' row, just before the split button.
    let split = fx.app.view.split_buttons[0].0;
    let (rect, ..) = fx.app.view.nav_arrows[0];
    assert_eq!((rect.right(), rect.y), (split.x, split.y));

    // Each group has them; a click works in its group.
    fx.app.run_command(Command::SplitEditor);
    fx.draw();
    assert_eq!(fx.app.view.nav_arrows.len(), 4);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    let (rect, group, _) = fx.app.view.nav_arrows[1];
    assert_eq!(group, 0);
    fx.click(Position::new(rect.x + 1, rect.y));
    assert_eq!(fx.app.workspace.focused_group(), 0);
    assert_eq!(name(&fx), "a.txt");

    // Not in Zen mode.
    fx.app.zen = true;
    fx.draw();
    assert!(fx.app.view.nav_arrows.is_empty());
}
