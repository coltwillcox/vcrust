//! The frame around the editor: the activity bar and gear, menus, the
//! panel, the status bar's bell, toasts, themes, Zen mode and borders.

use super::*;

#[test]
fn the_gear_opens_the_manage_menu() {
    let mut fx = Fixture::new("gear", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    let gear = Position::new(bar.x + 1, crate::ui::manage_row(bar).unwrap());
    assert_eq!(gear.y, bar.bottom() - 2, "in the bottom slot's middle");

    // Hovering shows a tooltip.
    fx.mouse(MouseEventKind::Moved, gear);
    fx.app.show_hover();
    assert_eq!(fx.app.hover.as_ref().unwrap().lines, ["Manage"]);

    fx.click(gear);
    let screen = fx.screen();
    for item in [
        "Command Palette...",
        "Settings",
        "Keyboard Shortcuts",
        "Snippets",
        "Themes",
        "About",
    ] {
        assert!(screen.contains(item), "{item} in\n{screen}");
    }
    assert!(screen.contains("Ctrl+Shift+P"), "keys at the right");
    // Its bottom is on the gear row.
    let menu = fx.app.view.menu;
    assert_eq!((menu.x, menu.bottom()), (bar.right(), gear.y + 1));

    // Other keys do nothing; Esc closes.
    fx.type_text("x");
    assert!(fx.app.menu.is_some());
    assert_eq!(fx.text(), "a\n", "the file was not typed into");
    fx.press(KeyCode::Esc);
    assert!(fx.app.menu.is_none());

    // Down, Down, Enter: the second item, past the separator.
    fx.click(gear);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert!(fx.app.menu.is_none());
    let quick = fx.app.quick.as_ref().expect("Keyboard Shortcuts");
    assert_eq!(quick.mode(), crate::quick::Mode::Keys);
    fx.press(KeyCode::Esc);

    // Hovering selects, clicking runs.
    fx.click(gear);
    fx.screen();
    let palette = find_on(&fx.screen(), "Command Palette...").unwrap();
    fx.mouse(MouseEventKind::Moved, palette);
    assert_eq!(fx.app.menu.as_ref().unwrap().selected, Some(0));
    fx.click(palette);
    assert_eq!(
        fx.app.quick.as_ref().unwrap().mode(),
        crate::quick::Mode::Commands
    );
    fx.press(KeyCode::Esc);

    // Clicking elsewhere, even the gear, only closes.
    fx.click(gear);
    fx.screen();
    fx.click(gear);
    assert!(fx.app.menu.is_none());
    fx.click(gear);
    fx.screen();
    fx.click(Position::new(bar.x + 1, bar.y));
    assert!(fx.app.menu.is_none());
    assert!(
        fx.app.layout.sidebar_visible,
        "the Explorer's icon was not clicked"
    );
}

#[test]
fn the_theme_picker_shows_each_theme_and_keeps_the_one_taken() {
    use crate::theme;
    let mut fx = Fixture::new("themes", &[("a.rs", "// a\nfn main() {}\n")]);
    fx.open("a.rs");
    let file = fx.app.settings_path.clone().unwrap();
    let background = |fx: &mut Fixture| {
        fx.draw();
        let area = fx.app.view.areas.editor;
        fx.terminal.backend().buffer()[(area.x + 20, area.y + 1)].bg
    };
    assert_eq!(background(&mut fx), theme::SYNTHWAVE.bg);

    fx.ctrl('k');
    fx.ctrl('t');
    let screen = fx.screen();
    for name in ["Synthwave", "Dracula", "Nord"] {
        assert!(screen.contains(name), "{name} in\n{screen}");
    }
    // Down previews the next theme; Esc reverts.
    fx.press(KeyCode::Down);
    assert_eq!(theme::palette().name, "Outrun");
    fx.press(KeyCode::Esc);
    assert_eq!(theme::index(), 0);
    assert!(!file.exists(), "nothing written");

    // Typed, then taken: it stays, in settings.json.
    fx.ctrl('k');
    fx.ctrl('t');
    fx.type_text("nord");
    assert_eq!(theme::palette().name, "Nord", "shown as it is chosen");
    fx.press(KeyCode::Enter);
    assert!(fx.app.quick.is_none());
    assert_eq!(theme::palette().name, "Nord");
    assert_eq!(background(&mut fx), theme::NORD.bg);
    assert_eq!(crate::settings::current().color_theme, "Nord");
    let written = fs::read_to_string(&file).unwrap();
    assert!(
        written.contains(r#""workbench.colorTheme": "Nord""#),
        "{written}"
    );

    // Reopened on it; another picker (Ctrl+P) reverts.
    fx.ctrl('k');
    fx.ctrl('t');
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.selected_item().unwrap().label, "Nord");
    fx.press(KeyCode::Up);
    assert_eq!(theme::palette().name, "Monokai");
    fx.ctrl('p');
    fx.press(KeyCode::Esc);
    fx.ctrl('k');
    fx.ctrl('t');
    fx.press(KeyCode::Up);
    fx.ctrl('p');
    assert_eq!(theme::palette().name, "Nord");
}

#[test]
fn help_about_says_what_this_is_and_copies_it() {
    use crate::commands::Command;
    let mut fx = Fixture::new("about", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::ShowAbout);
    let screen = fx.screen();
    println!("{screen}");
    for text in [
        " About ",
        "Version",
        crate::about::VERSION,
        "Synthwave",
        "MIT · github.com/coltwillcox/vcrust",
        "[ Copy ]",
        "[ OK ]",
    ] {
        assert!(screen.contains(text), "{text} in\n{screen}");
    }
    // Keys go to it, not the file.
    fx.type_text("x");
    assert_eq!(fx.text(), "a\n");
    assert!(fx.app.about.is_some());

    // Tab to Copy, Enter: copied and closed.
    fx.press(KeyCode::Tab);
    fx.press(KeyCode::Enter);
    assert!(fx.app.about.is_none());
    let copied = fx.app.clipboard.paste().unwrap().text;
    assert!(
        copied.starts_with(&format!("Version: {}\n", crate::about::VERSION)),
        "{copied}"
    );

    // Esc or a click outside closes; a click inside doesn't.
    fx.app.run_command(Command::ShowAbout);
    fx.press(KeyCode::Esc);
    assert!(fx.app.about.is_none());
    fx.app.run_command(Command::ShowAbout);
    fx.screen();
    let about = fx.app.view.about;
    fx.click(Position::new(about.x + 2, about.y + 1));
    assert!(fx.app.about.is_some(), "inside");
    fx.click(Position::new(0, 0));
    assert!(fx.app.about.is_none(), "outside");

    // OK closes.
    fx.app.run_command(Command::ShowAbout);
    let ok = find_on(&fx.screen(), "[ OK ]").unwrap();
    fx.click(ok);
    assert!(fx.app.about.is_none());

    // Last in the gear menu.
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    fx.click(Position::new(
        bar.x + 1,
        crate::ui::manage_row(bar).unwrap(),
    ));
    fx.screen();
    let menu = fx.app.view.menu;
    fx.click(Position::new(menu.x + 2, menu.bottom() - 2));
    assert!(fx.app.menu.is_none());
    assert!(fx.app.about.is_some());
}

#[test]
fn the_terminal_background_shows_through() {
    use crate::theme;
    use ratatui::style::Color;
    let mut fx = Fixture::new("terminal-bg", &[("a.txt", "a\nb\n")]);
    fx.open("a.txt");
    let cell = |fx: &mut Fixture, dy: u16| {
        fx.draw();
        let area = fx.app.view.areas.editor;
        let at = (area.x + 20, area.y + dy);
        fx.terminal.backend().buffer()[at].bg
    };
    fx.draw();
    let bottom = fx.app.view.areas.editor.height - 1;
    assert_eq!(cell(&mut fx, 1), theme::palette().bg);
    assert_ne!(cell(&mut fx, bottom), theme::palette().bg, "the glow");

    fx.app
        .set_setting("vcrust.terminalBackground", Some(true.into()));
    assert_eq!(cell(&mut fx, 1), Color::Reset);
    assert_eq!(cell(&mut fx, bottom), Color::Reset, "no glow over it");
    // The selection keeps its color.
    fx.ctrl('a');
    fx.draw();
    let p = theme::palette();
    let selected = theme::lerp(p.bg, p.selection, theme::SELECTION_ALPHA);
    let buffer = fx.terminal.backend().buffer();
    assert!(buffer.content.iter().any(|cell| cell.bg == selected));
}

#[test]
fn the_gear_leaves_a_terminal_too_short_for_it_and_a_view() {
    let mut fx = Fixture::new("gear-short", &[]);
    fx.resize(100, 8);
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(crate::ui::manage_row(bar), None, "{bar:?}");
    fx.app.menu = Some(crate::menu::Menu::manage(true, true));
    fx.screen();
    assert!(fx.app.menu.is_none(), "its menu goes with it");
}

#[test]
fn a_terminal_a_row_high_or_a_column_wide_draws_a_file() {
    let mut fx = Fixture::new("tiny", &[("a.rs", "fn main() {\n    let x = 1;\n}\n")]);
    fx.open("a.rs");
    // Word highlight, selection and find each paint over the text.
    fx.key(KeyCode::Right, KeyModifiers::SHIFT);
    fx.ctrl('f');
    let sizes = (1..=12).flat_map(|w| (1..=6).map(move |h| (w, h)));
    let rows = (1..=80).map(|w| (w, 1));
    let columns = (1..=30).map(|h| (1, h));
    for (w, h) in sizes.chain(rows).chain(columns) {
        fx.resize(w, h);
        fx.draw();
    }
}

#[test]
fn the_outer_frame_goes_around_the_screen_joined_to_its_lines() {
    let mut fx = Fixture::new("outer-frame", &[("main.rs", RUST)]);
    // Wide enough to see the sidebar joint.
    fx.resize(200, 30);
    fx.open("main.rs");
    let screen = fx.screen();
    let lines: Vec<&str> = screen.lines().collect();
    let areas = fx.app.view.areas;
    let (activity, sidebar) = (
        areas.activity_bar.right() as usize - 1,
        areas.sidebar.unwrap().right() as usize - 1,
    );
    let at = |row: usize, col: usize| lines[row].chars().nth(col).unwrap();
    // Title on the top edge.
    let top = lines[0];
    assert!(top.starts_with("┌ ▶ VCRUST ← → ─"), "{top}");
    assert!(top.contains(" main.rs - "), "{top}");
    assert!(top.ends_with('┐'), "{top}");
    assert_eq!(at(0, sidebar), '┬', "the sidebar's border joins it");
    // Sides, joined by the status border.
    let border = areas.status_border.y as usize;
    assert_eq!((at(1, 0), at(1, 199)), ('│', '│'));
    assert_eq!((at(border, 0), at(border, 199)), ('├', '┤'));
    assert_eq!((at(border, activity), at(border, sidebar)), ('┴', '┴'));
    let bottom = lines.last().unwrap();
    assert_eq!(*bottom, format!("└{}┘", "─".repeat(198)));

    // Off: edge to edge.
    fx.app.set_setting("vcrust.outerFrame", Some(false.into()));
    let screen = fx.screen();
    assert!(screen.starts_with(" ▶ VCRUST "), "{screen}");
    assert!(screen.lines().last().unwrap().contains("Ln 1, Col 1"));
    assert_eq!(fx.app.view.areas.frame, None);
}

#[test]
fn the_panel_maximizes_from_its_header_and_restores() {
    let mut fx = Fixture::new("max-panel", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let editor = fx.app.view.areas.editor;
    assert!(fx.app.view.panel.height < editor.height / 2);
    let button = |fx: &Fixture, which: PanelButton| {
        fx.app
            .view
            .panel_buttons
            .iter()
            .find(|(_, b)| *b == which)
            .map(|(r, _)| Position::new(r.x + 1, r.y))
    };

    // Maximize: the panel takes the editor area, the editors gone.
    let at = button(&fx, PanelButton::Maximize).unwrap();
    fx.click(at);
    fx.draw();
    assert!(fx.app.panel.maximized);
    assert_eq!(fx.app.view.panel, editor);
    assert!(fx.app.view.groups.is_empty() && fx.app.view.tabs.is_empty());
    assert!(button(&fx, PanelButton::Maximize).is_none());

    // Restore from the same button.
    let at = button(&fx, PanelButton::Restore).unwrap();
    fx.click(at);
    fx.draw();
    assert!(!fx.app.panel.maximized);
    assert!(fx.app.view.panel.height < editor.height / 2);

    // The command maximizes; the editor taking focus restores it.
    fx.app.run_command(Command::ToggleMaximizedPanel);
    fx.draw();
    assert_eq!(fx.app.view.panel, editor);
    fx.ctrl('1');
    fx.draw();
    assert!(!fx.app.panel.maximized);
    assert!(fx.app.panel.visible);
    assert!(!fx.app.view.groups.is_empty());
}

#[test]
fn the_panel_resizes_from_its_top_edge_and_comes_back_with_the_session() {
    let mut fx = Fixture::new("panel-resize", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::ToggleProblems);
    fx.draw();
    let panel = fx.app.view.panel;
    let editor = fx.app.view.areas.editor;

    // The header's free space, dragged up four rows.
    let view = &fx.app.view;
    let edge = (panel.x..panel.right())
        .map(|x| Position::new(x, panel.y))
        .find(|&at| {
            !view.panel_buttons.iter().any(|(r, _)| r.contains(at))
                && !view.panel_views.iter().any(|(r, _)| r.contains(at))
        })
        .unwrap();
    fx.mouse(MouseEventKind::Down(MouseButton::Left), edge);
    let up = Position::new(edge.x, panel.y - 4);
    fx.mouse(MouseEventKind::Drag(MouseButton::Left), up);
    fx.mouse(MouseEventKind::Up(MouseButton::Left), up);
    fx.draw();
    assert_eq!(fx.app.view.panel.height, panel.height + 4);
    assert_eq!(fx.app.view.panel.bottom(), panel.bottom());

    // Past the top: the editor keeps its least; low, the panel keeps its.
    fx.mouse(
        MouseEventKind::Down(MouseButton::Left),
        Position::new(edge.x, panel.y - 4),
    );
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(edge.x, 0),
    );
    fx.draw();
    assert_eq!(fx.app.view.panel.height, editor.height - 6);
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(edge.x, panel.bottom()),
    );
    fx.mouse(
        MouseEventKind::Up(MouseButton::Left),
        Position::new(edge.x, panel.bottom()),
    );
    fx.draw();
    assert_eq!(fx.app.view.panel.height, 6);
    // A press on the panel's text doesn't drag.
    let text = Position::new(edge.x, fx.app.view.panel.y + 2);
    fx.mouse(MouseEventKind::Down(MouseButton::Left), text);
    fx.mouse(
        MouseEventKind::Drag(MouseButton::Left),
        Position::new(edge.x, 2),
    );
    fx.mouse(
        MouseEventKind::Up(MouseButton::Left),
        Position::new(edge.x, 2),
    );
    assert_eq!(fx.app.panel.height, 6);

    // The session keeps its height and that Problems was open.
    let session = fx.app.session();
    assert!(session.panel_visible && session.panel_problems);
    assert_eq!((session.panel_height, session.terminals.len()), (6, 0));
    fx.app.panel.visible = false;
    fx.app.panel.problems = false;
    fx.app.panel.height = 0;
    fx.app.apply_session(session);
    assert!(fx.app.panel.visible && fx.app.panel.problems);
    assert_eq!(fx.app.panel.height, 6);
}

#[test]
fn the_bell_keeps_messages_after_the_status_bar_moves_on() {
    let mut fx = Fixture::new("bell", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let bell = |fx: &mut Fixture| -> (Rect, String) {
        fx.draw();
        let rect = fx
            .app
            .view
            .status_items
            .iter()
            .find(|(_, item)| *item == StatusItem::Notifications)
            .map(|(r, _)| *r)
            .unwrap();
        let line = fx
            .screen()
            .lines()
            .nth(rect.y as usize)
            .unwrap()
            .to_string();
        let text: String = line
            .chars()
            .skip(rect.x as usize)
            .take(rect.width as usize)
            .collect();
        (rect, text)
    };
    assert_eq!(bell(&mut fx).1, "♪");

    // A message that came on its own (as a git result does), while shown,
    // isn't counted; gone from the bar, it is.
    fx.app.message = Some("git push failed:\nrejected".into());
    fx.app.handle(AppEvent::ShellOutput).unwrap();
    assert_eq!(bell(&mut fx).1, "♪");
    fx.press(KeyCode::Right);
    assert_eq!(bell(&mut fx).1, "♪ 1");
    fx.app.message = Some("Server crashed".into());
    fx.app.handle(AppEvent::ShellOutput).unwrap();
    fx.press(KeyCode::Left);
    assert_eq!(bell(&mut fx).1, "♪ 2");
    // A key's own reply is kept, not counted.
    fx.app.run_command(Command::Save);
    fx.event(Event::Resize(120, 30));
    assert_eq!(fx.app.notifications.list.len(), 3);
    fx.press(KeyCode::Right);
    let (rect, text) = bell(&mut fx);
    assert_eq!(text, "♪ 2");

    // The list: newest first, one line each, then Clear All; opening it reads them.
    fx.click(Position::new(rect.x, rect.y));
    let quick = fx.app.quick.as_ref().unwrap();
    assert_eq!(quick.list_title(), Some("Notifications"));
    let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            fx.app.notifications.list[2].text.as_str(),
            "Server crashed",
            "git push failed: rejected",
            "Clear All Notifications"
        ]
    );
    assert_eq!(fx.app.notifications.unread, 0);
    // Enter copies one, and that note isn't kept.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.message.as_deref(), Some("Notification copied"));
    assert_eq!(fx.app.notifications.list.len(), 3);
    fx.press(KeyCode::Right);
    assert_eq!(bell(&mut fx).1, "♪");

    fx.app.run_command(Command::ClearNotifications);
    assert!(fx.app.notifications.list.is_empty());
    fx.app.run_command(Command::ShowNotifications);
    assert_eq!(
        fx.app.quick.as_ref().unwrap().list_title(),
        Some("No New Notifications")
    );
}

#[test]
fn the_gear_turns_the_minimap_and_inline_blame_on_and_off() {
    let mut fx = Fixture::new("gear-toggles", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let gear = |fx: &mut Fixture| {
        fx.app.menu = None;
        fx.app.click_activity(crate::ui::ActivityHit::Manage);
        fx.screen()
    };
    let screen = gear(&mut fx);
    assert!(screen.contains("✓ Minimap"), "{screen}");
    assert!(screen.contains("✓ Inline Blame"), "{screen}");
    let pick = |fx: &mut Fixture, command: Command| {
        let menu = fx.app.menu.as_mut().unwrap();
        menu.selected = (0..menu.entries.len()).find(|&i| menu.command(i) == Some(command));
        fx.press(KeyCode::Enter);
    };

    pick(&mut fx, Command::ToggleMinimap);
    assert!(!crate::settings::current().minimap);
    let screen = gear(&mut fx);
    assert!(
        !screen.contains("✓ Minimap") && screen.contains("  Minimap"),
        "{screen}"
    );
    pick(&mut fx, Command::ToggleBlame);
    assert!(!crate::settings::current().blame);
    assert!(!gear(&mut fx).contains("✓ Inline Blame"));

    // And back on.
    pick(&mut fx, Command::ToggleMinimap);
    gear(&mut fx);
    pick(&mut fx, Command::ToggleBlame);
    let screen = gear(&mut fx);
    assert!(screen.contains("✓ Minimap") && screen.contains("✓ Inline Blame"));
}

#[test]
fn the_active_view_is_boxed() {
    let mut fx = Fixture::new("activity-box", &[]);
    let rows = |fx: &mut Fixture| -> Vec<String> {
        let screen = fx.screen();
        let bar = fx.app.view.areas.activity_bar;
        screen
            .lines()
            .skip(bar.y as usize)
            .take(9)
            .map(|line| {
                line.chars()
                    .skip(bar.x as usize)
                    .take(bar.width as usize)
                    .collect()
            })
            .collect()
    };
    // Slots two rows apart: a box's edges are its neighbors'.
    assert_eq!(
        rows(&mut fx)[..4],
        ["┌───┐│", "│ E ││", "└───┘│", "  S  │"],
        "Explorer's slot"
    );
    fx.app.sidebar_view = crate::icons::Activity::Search;
    assert_eq!(
        rows(&mut fx)[..5],
        ["     │", "  E  │", "┌───┐│", "│ S ││", "└───┘│"]
    );
    // The change count: at the icon's corner, or set into the box's bottom
    // edge short of its corner.
    let root = fx.root.clone();
    fx.app.git.snapshot.unstaged = (0..12)
        .map(|i| crate::git::Change {
            path: root.join(format!("f{i}")),
            kind: crate::git::ChangeKind::Modified,
        })
        .collect();
    assert_eq!(rows(&mut fx)[6], "   12│", "unboxed");
    fx.app.sidebar_view = crate::icons::Activity::SourceControl;
    assert_eq!(rows(&mut fx)[4..7], ["┌───┐│", "│ G ││", "└─12┘│"]);
    // Below, on Run and Debug's top edge: still over it.
    fx.app.sidebar_view = crate::icons::Activity::Run;
    assert_eq!(
        rows(&mut fx)[5..9],
        ["  G  │", "┌─12┐│", "│ D ││", "└───┘│"]
    );
    fx.app.layout.sidebar_visible = false;
    assert!(
        !rows(&mut fx).concat().contains('┌'),
        "none with the sidebar hidden"
    );
}

#[test]
fn the_activity_bar_comes_compact_default_or_wide() {
    let mut fx = Fixture::new("activity-size", &[]);
    let column = |fx: &mut Fixture, size: &str| -> (u16, Vec<String>) {
        settings::apply(settings::Settings {
            activity_bar_size: size.into(),
            ..Default::default()
        });
        let screen = fx.screen();
        let bar = fx.app.view.areas.activity_bar;
        let rows = screen
            .lines()
            .skip(bar.y as usize)
            .take(16)
            .map(|line| {
                line.chars()
                    .skip(bar.x as usize)
                    .take(bar.width as usize)
                    .collect()
            })
            .collect();
        (bar.width, rows)
    };
    let (width, rows) = column(&mut fx, "compact");
    assert_eq!(width, 4);
    assert_eq!(rows[..4], ["[E]│", "   │", " S │", "   │"]);
    let (width, rows) = column(&mut fx, "default");
    assert_eq!(width, 6);
    assert_eq!(rows[..4], ["┌───┐│", "│ E ││", "└───┘│", "  S  │"]);
    let (width, rows) = column(&mut fx, "wide");
    assert_eq!(width, 10);
    assert_eq!(
        rows[..8],
        [
            "┌───────┐│",
            "│   E   ││",
            "│ Files ││",
            "└───────┘│",
            "    S    │",
            "  Search │",
            "         │",
            "    G    │"
        ]
    );
    // A click anywhere in a slot picks its view.
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(
        crate::ui::activity_at(bar, Position::new(bar.x + 7, bar.y + 5), fx.app.open_view()),
        Some(crate::ui::ActivityHit::View(crate::icons::Activity::Search))
    );
    settings::apply(settings::Settings::default());
}

#[test]
fn the_activity_entry_under_the_mouse_is_boxed_in_the_border_color() {
    let mut fx = Fixture::new("activity-hover", &[]);
    fx.draw();
    let bar = fx.app.view.areas.activity_bar;
    let rows = |fx: &mut Fixture, from: u16, count: usize| -> Vec<String> {
        let screen = fx.screen();
        screen
            .lines()
            .skip((bar.y + from) as usize)
            .take(count)
            .map(|line| {
                line.chars()
                    .skip(bar.x as usize)
                    .take(bar.width as usize)
                    .collect()
            })
            .collect()
    };
    let palette = crate::theme::palette();
    let no_background = |fx: &Fixture| {
        let buffer = fx.terminal.backend().buffer();
        (bar.y..bar.bottom()).all(|y| buffer[(bar.x + 1, y)].bg != palette.surface)
    };
    // Search's slot, from anywhere in it.
    fx.mouse(MouseEventKind::Moved, Position::new(bar.x + 3, bar.y + 3));
    assert_eq!(
        fx.app.activity_hover,
        Some(crate::ui::ActivityHit::View(crate::icons::Activity::Search))
    );
    // Its top edge is Explorer's (open) bottom one: in the badge gradient.
    assert_eq!(
        rows(&mut fx, 0, 5),
        ["┌───┐│", "│ E ││", "├───┤│", "│ S ││", "└───┘│"]
    );
    assert!(no_background(&fx));
    let buffer = fx.terminal.backend().buffer();
    assert_eq!(buffer[(bar.x, bar.y + 3)].fg, palette.border, "its side");
    assert_eq!(
        buffer[(bar.x + 2, bar.y + 4)].fg,
        palette.border,
        "its bottom"
    );
    assert_ne!(buffer[(bar.x + 2, bar.y + 2)].fg, palette.border, "shared");
    // The gear: its whole slot.
    let gear = crate::ui::manage_row(bar).unwrap();
    fx.mouse(MouseEventKind::Moved, Position::new(bar.x + 1, gear));
    let icon = fx.app.icons.manage();
    assert_eq!(
        rows(&mut fx, gear - bar.y - 1, 3),
        [
            "┌───┐│".to_string(),
            format!("│ {icon} ││"),
            "└───┘│".into()
        ]
    );
    // Off the bar: none.
    fx.mouse(
        MouseEventKind::Moved,
        Position::new(bar.right() + 5, bar.y + 5),
    );
    assert_eq!(fx.app.activity_hover, None);
    assert_eq!(rows(&mut fx, 2, 3), ["└───┘│", "  S  │", "     │"]);
    assert!(no_background(&fx));
}

#[test]
fn the_gear_takes_a_slot_as_high_as_a_views() {
    let mut fx = Fixture::new("gear-slot", &[]);
    let bottom = |fx: &mut Fixture| -> Vec<String> {
        let screen = fx.screen();
        let bar = fx.app.view.areas.activity_bar;
        let lines: Vec<&str> = screen.lines().collect();
        lines[bar.bottom() as usize - 3..bar.bottom() as usize]
            .iter()
            .map(|line| {
                line.chars()
                    .skip(bar.x as usize)
                    .take(bar.width as usize)
                    .collect()
            })
            .collect()
    };
    let gear = fx.app.icons.manage();
    assert_eq!(
        bottom(&mut fx),
        [
            "     │".to_string(),
            format!("  {gear}  │"),
            "     │".into()
        ]
    );
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(
        crate::ui::manage_row(bar),
        Some(bar.bottom() - 2),
        "in the middle"
    );
    // Any of its rows is the gear's.
    for y in bar.bottom() - 3..bar.bottom() {
        assert_eq!(
            crate::ui::activity_at(bar, Position::new(bar.x + 1, y), fx.app.open_view()),
            Some(crate::ui::ActivityHit::Manage),
            "row {y}"
        );
    }
    // Boxed while its menu is open.
    fx.app.click_activity(crate::ui::ActivityHit::Manage);
    assert!(fx.app.menu.is_some());
    assert_eq!(
        bottom(&mut fx),
        [
            "┌───┐│".to_string(),
            format!("│ {gear} ││"),
            "└───┘│".into()
        ]
    );
}

#[test]
fn rounded_corners_round_every_box() {
    let mut fx = Fixture::new("rounded", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.click_activity(crate::ui::ActivityHit::Manage);
    let corners = |screen: &str, set: &str| set.chars().filter(|&c| screen.contains(c)).count();
    let square = fx.screen();
    assert_eq!(corners(&square, "╭╮╰╯"), 0, "square by default\n{square}");

    settings::apply(settings::Settings {
        rounded_corners: true,
        ..Default::default()
    });
    let screen = fx.screen();
    assert_eq!(corners(&screen, "┌┐└┘"), 0, "none left square\n{screen}");
    let lines: Vec<&str> = screen.lines().collect();
    // The outer frame, at the screen's corners.
    assert!(
        lines[0].starts_with('╭') && lines[0].ends_with('╮'),
        "{}",
        lines[0]
    );
    let last = lines.last().unwrap();
    assert!(last.starts_with('╰') && last.ends_with('╯'), "{last}");
    // The menu and the gear's box.
    let menu = fx.app.view.menu;
    assert!(
        lines[menu.y as usize].contains("╭─"),
        "{}",
        lines[menu.y as usize]
    );
    let bar = fx.app.view.areas.activity_bar;
    let gear = crate::ui::manage_row(bar).unwrap() as usize;
    assert!(lines[gear - 1].contains("╭───╮"), "{}", lines[gear - 1]);
    settings::apply(settings::Settings::default());
}

/// Cells drawn differently with `vcrust.dropShadows` (off by default) than
/// without, and whether each kept its text and only went darker.
fn shadowed(fx: &mut Fixture) -> Vec<(u16, u16, bool)> {
    settings::apply(settings::Settings::default());
    fx.screen();
    let plain = fx.terminal.backend().buffer().clone();
    settings::apply(settings::Settings {
        drop_shadows: true,
        ..Default::default()
    });
    fx.screen();
    settings::apply(settings::Settings::default());
    let shadowed = fx.terminal.backend().buffer();
    use ratatui::style::Color;
    let light = |color: Color| match color {
        Color::Rgb(r, g, b) => u32::from(r) + u32::from(g) + u32::from(b),
        _ => u32::MAX,
    };
    let area = plain.area;
    let mut changed = Vec::new();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let (before, after) = (&plain[(x, y)], &shadowed[(x, y)]);
            if before != after {
                // A black background can't go darker: its text does.
                let darker = before.symbol() == after.symbol()
                    && light(after.bg) <= light(before.bg)
                    && light(after.fg) <= light(before.fg)
                    && (light(after.bg) < light(before.bg) || light(after.fg) < light(before.fg));
                changed.push((x, y, darker));
            }
        }
    }
    changed
}

#[test]
fn popups_cast_shadows_right_and_below() {
    let mut fx = Fixture::new("shadows", &[("a.txt", &"some text here\n".repeat(25))]);
    fx.open("a.txt");
    fx.screen();
    assert!(shadowed(&mut fx).is_empty(), "no popup, no shadow");

    // The gear menu: two columns right, a row below, one cell in.
    fx.app.click_activity(crate::ui::ActivityHit::Manage);
    fx.screen();
    let menu = fx.app.view.menu;
    let mut expected: Vec<(u16, u16, bool)> = (menu.y + 1..menu.bottom())
        .flat_map(|y| [(menu.right(), y, true), (menu.right() + 1, y, true)])
        .chain((menu.x + 1..menu.right() + 2).map(|x| (x, menu.bottom(), true)))
        .filter(|&(x, y, _)| x < 100 && y < 30)
        .collect();
    expected.sort_by_key(|&(x, y, _)| (y, x));
    assert!(!expected.is_empty());
    assert_eq!(shadowed(&mut fx), expected, "menu at {menu:?}");
    fx.press(KeyCode::Esc);

    // The palette.
    let ctrl_alt = KeyModifiers::CONTROL | KeyModifiers::ALT;
    fx.key(KeyCode::Char('p'), ctrl_alt);
    assert!(fx.app.quick.is_some());
    let cells = shadowed(&mut fx);
    assert!(!cells.is_empty(), "the palette's shadow");
    assert!(cells.iter().all(|&(.., darker)| darker), "{cells:?}");
    let list = fx.app.view.quick_list;
    assert!(
        cells
            .iter()
            .all(|&(x, y, _)| !list.contains(Position::new(x, y))),
        "none inside the box"
    );
    fx.press(KeyCode::Esc);
}

#[test]
fn a_shadow_at_the_screen_edge_is_cut() {
    let mut fx = Fixture::new("shadow-edge", &[("a.txt", &"x".repeat(200))]);
    fx.open("a.txt");
    fx.screen();
    // A context menu at the text's bottom right corner.
    let text = fx.app.view.groups[0].text;
    let corner = Position::new(text.right() - 1, text.bottom() - 1);
    fx.mouse(MouseEventKind::Down(MouseButton::Right), corner);
    assert!(fx.app.menu.is_some(), "a context menu");
    let cells = shadowed(&mut fx);
    assert!(cells.iter().all(|&(.., darker)| darker), "{cells:?}");
}

#[test]
fn background_notifications_pop_up_as_toasts() {
    let mut fx = Fixture::new("toasts", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let toast_on = |screen: &str, text: &str| {
        screen
            .lines()
            .any(|line| line.contains(&format!("│ {text}")))
    };
    // From a key: the status bar alone.
    fx.app.message = Some("Saved by hand".into());
    fx.app.note_message(false);
    assert!(fx.app.notifications.toasts.is_empty());

    fx.app.message = Some("Pushed to origin/main".into());
    fx.app.note_message(true);
    assert_eq!(fx.app.notifications.toasts.len(), 1);
    assert!(
        fx.app.notifications.toast_wait(false).is_some(),
        "redraws as it slides"
    );
    std::thread::sleep(crate::app::TOAST_SLIDE);
    let screen = fx.screen();
    assert!(toast_on(&screen, "Pushed to origin/main"), "{screen}");
    let toast = fx.app.view.toasts[0];
    let status = fx.app.view.areas.status;
    assert_eq!(toast.bottom(), status.y - 1, "over the status bar's border");
    assert_eq!(toast.right(), status.right() - 1, "at the right");
    let cell = &fx.terminal.backend().buffer()[(toast.x + 2, toast.y + 1)];
    assert_eq!(cell.bg, crate::theme::palette().bg, "a hover's background");

    // Stacked, newest lowest; a click dismisses one.
    fx.app.message = Some("Fetched".into());
    fx.app.note_message(true);
    std::thread::sleep(crate::app::TOAST_SLIDE);
    fx.screen();
    let [older, newer] = fx.app.view.toasts[..] else {
        panic!("{:?}", fx.app.view.toasts);
    };
    assert!(newer.y > older.y);
    fx.click(Position::new(older.x + 2, older.y + 1));
    let texts: Vec<_> = fx
        .app
        .notifications
        .toasts
        .iter()
        .map(|t| t.text.as_str())
        .collect();
    assert_eq!(texts, ["Fetched"]);
    assert_eq!(
        fx.app.notifications.list.len(),
        3,
        "the bell keeps them all"
    );

    // Gone once its time is up.
    fx.app.notifications.toasts[0].at -= crate::app::TOAST_LIFE;
    assert!(!toast_on(&fx.screen(), "Fetched"));
    assert!(fx.app.notifications.toasts.is_empty());

    settings::apply(settings::Settings {
        toasts: false,
        ..Default::default()
    });
    fx.app.message = Some("Pulled".into());
    fx.app.note_message(true);
    assert!(fx.app.notifications.toasts.is_empty(), "vcrust.toasts off");
    settings::apply(settings::Settings::default());
}

#[test]
fn the_gears_tint_goes_when_the_mouse_moves_into_its_menu() {
    let mut fx = Fixture::new("gear-tint", &[]);
    fx.draw();
    let bar = fx.app.view.areas.activity_bar;
    let gear = Position::new(bar.x + 1, crate::ui::manage_row(bar).unwrap());
    fx.mouse(MouseEventKind::Moved, gear);
    assert_eq!(fx.app.activity_hover, Some(crate::ui::ActivityHit::Manage));
    fx.click(gear);
    fx.draw();
    let menu = fx.app.view.menu;
    fx.mouse(MouseEventKind::Moved, Position::new(menu.x + 2, menu.y + 1));
    assert_eq!(fx.app.activity_hover, None, "off the bar, into the menu");
    fx.press(KeyCode::Esc);
    assert_eq!(fx.app.activity_hover, None);
}

#[test]
fn a_sliding_toast_stays_inside_the_outer_frame() {
    let mut fx = Fixture::new("toast-frame", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    fx.app.message = Some("Pushed to origin/main".into());
    fx.app.note_message(true);
    // Halfway in.
    std::thread::sleep(crate::app::TOAST_SLIDE / 3);
    let screen = fx.screen();
    let frame = fx.app.view.areas.frame.expect("framed by default");
    let right = frame.right() as usize - 1;
    for (y, line) in screen
        .lines()
        .enumerate()
        .skip(1)
        .take(frame.height as usize - 2)
    {
        let edge = line.chars().nth(right);
        assert!(
            matches!(edge, Some('│' | '┤')),
            "row {y}: {edge:?}\n{screen}"
        );
    }
}

#[test]
fn a_git_operations_progress_is_no_toast() {
    let mut fx = Fixture::new("progress-toast", &[]);
    // As `git.postCommitCommand` starts a push after a commit's result.
    fx.app.remote_progress = Some("Pushing...");
    fx.app.message = Some("Pushing...".into());
    fx.app.note_message(true);
    assert!(
        fx.app.notifications.toasts.is_empty(),
        "the spinner says it"
    );
    assert_eq!(fx.app.notifications.unseen(None), 0, "not news");
}

#[test]
fn a_cut_off_hovered_slot_is_bracketed_rather_than_unmarked() {
    let mut fx = Fixture::new("cut-slot", &[]);
    fx.resize(100, 8);
    fx.app.sidebar_view = crate::icons::Activity::Search;
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(bar.height, 4, "the second slot cut after its icon row");
    let row = |fx: &mut Fixture, y: u16| -> String {
        let screen = fx.screen();
        screen
            .lines()
            .nth((bar.y + y) as usize)
            .unwrap()
            .chars()
            .skip(bar.x as usize)
            .take(bar.width as usize)
            .collect()
    };
    // No room for the gear and a view: the open view first, whole, then `⋯`.
    assert_eq!(crate::ui::manage_row(bar), None);
    assert_eq!(row(&mut fx, 1), "│ S ││", "boxed, open");
    assert_eq!(row(&mut fx, 3), "  ⋯  │");
    fx.app.activity_hover = Some(crate::ui::ActivityHit::More);
    assert_eq!(row(&mut fx, 3), " [⋯] │");
}

#[test]
fn views_with_no_room_go_behind_a_more_slot_the_open_one_kept() {
    use crate::icons::Activity;
    use crate::ui::ActivityHit;
    let mut fx = Fixture::new("more-slot", &[]);
    fx.resize(100, 16);
    fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    let hits = |fx: &Fixture| -> Vec<ActivityHit> {
        crate::ui::bar_layout(fx.app.view.areas.activity_bar, fx.app.open_view())
            .slots
            .into_iter()
            .map(|s| s.1)
            .collect()
    };
    // The gear keeps its place; three views and `⋯` above it.
    assert!(crate::ui::manage_row(bar).is_some());
    assert_eq!(
        hits(&fx),
        [
            ActivityHit::View(Activity::Explorer),
            ActivityHit::View(Activity::Search),
            ActivityHit::View(Activity::SourceControl),
            ActivityHit::More,
        ]
    );
    // Hovering it names them; clicking it lists them, and one opens.
    let more = Position::new(bar.x + 2, bar.y + 3 * 2 + 1);
    assert_eq!(
        crate::ui::activity_at(bar, more, fx.app.open_view()),
        Some(ActivityHit::More)
    );
    fx.click(more);
    let screen = fx.screen();
    assert!(
        screen.contains("Outline") && screen.contains("Bookmarks"),
        "{screen}"
    );
    let at = find_on(&screen, "Bookmarks").unwrap();
    fx.click(at);
    assert_eq!(fx.app.sidebar_view, Activity::Bookmarks);
    // Open, it takes the slot before `⋯`, boxed; Source Control goes behind.
    assert_eq!(
        hits(&fx),
        [
            ActivityHit::View(Activity::Explorer),
            ActivityHit::View(Activity::Search),
            ActivityHit::View(Activity::Bookmarks),
            ActivityHit::More,
        ]
    );
    assert!(fx.screen().contains("│ B │"));
    fx.resize(100, 40);
    fx.screen();
    assert_eq!(hits(&fx).len(), Activity::ALL.len(), "all fit: no `⋯`");
}

#[test]
fn neighboring_boxes_share_their_edge() {
    let mut fx = Fixture::new("shared-edge", &[]);
    // The gear's slot right under Bookmarks', the last: they share a row.
    fx.resize(100, 19);
    fx.app.sidebar_view = crate::icons::Activity::Bookmarks;
    fx.app.click_activity(crate::ui::ActivityHit::Manage);
    assert!(fx.app.menu.is_some());
    let screen = fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(bar.height, 15, "{screen}");
    let rows: Vec<String> = screen
        .lines()
        .skip(bar.y as usize + 10)
        .take(5)
        .map(|line| {
            line.chars()
                .skip(bar.x as usize)
                .take(bar.width as usize)
                .collect()
        })
        .collect();
    let gear = fx.app.icons.manage();
    assert_eq!(
        rows,
        [
            "┌───┐│".to_string(),
            "│ B ││".into(),
            "├───┤│".into(),
            format!("│ {gear} ││"),
            "└───┘│".into(),
        ],
        "{screen}"
    );
}

#[test]
fn the_sidebar_row_under_the_mouse_is_highlighted_as_quick_opens() {
    let mut fx = Fixture::new("row-hover", &[("a.txt", ""), ("b.txt", "")]);
    fx.draw();
    let palette = crate::theme::palette();
    let tree = fx.app.view.sidebar_list;
    let screen = fx.screen();
    let a = find_on(&screen, "a.txt").expect(&screen);
    let highlighted = |fx: &Fixture, y: u16| {
        let buffer = fx.terminal.backend().buffer();
        (tree.left()..tree.right()).all(|x| buffer[(x, y)].bg == palette.border)
    };
    assert!(!highlighted(&fx, a.y));
    fx.mouse(MouseEventKind::Moved, a);
    fx.draw();
    assert!(highlighted(&fx, a.y), "the whole row");
    // Its text readable on it.
    let buffer = fx.terminal.backend().buffer();
    assert!((tree.left()..tree.right()).all(|x| buffer[(x, a.y)].fg != palette.border));
    assert!(
        fx.app.workspace.active().is_none(),
        "only hovered, not opened"
    );
    // Not a blank row past the end, nor off the list.
    let blank = Position::new(a.x, tree.bottom() - 1);
    fx.mouse(MouseEventKind::Moved, blank);
    fx.draw();
    assert!(!highlighted(&fx, a.y));
    assert!(!highlighted(&fx, blank.y));
    fx.mouse(MouseEventKind::Moved, a);
    fx.mouse(MouseEventKind::Moved, Position::new(tree.right() + 5, a.y));
    fx.draw();
    assert!(!highlighted(&fx, a.y), "gone when the mouse leaves");
}

#[test]
fn zen_mode_shows_the_text_alone_over_a_grid() {
    let mut fx = Fixture::new(
        "zen",
        &[("a.txt", "first line\nsecond line\n"), ("b.txt", "b\n")],
    );
    fx.open("b.txt");
    fx.ctrl('\\');
    fx.open("a.txt");
    fx.app.run_command(Command::ToggleProblems);
    fx.ctrl('2');
    let zen = |fx: &mut Fixture| {
        fx.ctrl('k');
        fx.press(KeyCode::Char('z'));
        fx.screen()
    };

    // Ctrl+K Z: the focused editor's text, centered; no tabs, numbers,
    // bars or other groups.
    let screen = zen(&mut fx);
    assert!(fx.app.zen);
    let text = find_on(&screen, "first line").expect(&screen);
    assert!(text.x > 0 && text.x < 10, "{screen}");
    for chrome in ["EXPLORER", "a.txt", "b.txt", " 1 ", "PROBLEMS", "VCRust"] {
        assert!(!screen.contains(chrome), "{chrome}: {screen}");
    }
    // The grid a row below the text (its empty last line too): its
    // horizon, then lines.
    let rows: Vec<&str> = screen.lines().collect();
    assert_eq!(rows[text.y as usize + 3], "", "{screen}");
    assert!(rows[text.y as usize + 4].starts_with('─'), "{screen}");
    assert!(rows[29].contains('╱') && rows[29].contains('╲'), "{screen}");
    assert!(fx.app.view.zen_grid);
    // Turned off: no grid, nothing to animate.
    crate::settings::apply(crate::settings::Settings {
        zen_grid: false,
        ..Default::default()
    });
    let plain = fx.screen();
    crate::settings::apply(crate::settings::Settings::default());
    assert!(!plain.contains('─') && !plain.contains('╱'), "{plain}");
    assert!(!fx.app.view.zen_grid);
    // Typing still edits.
    fx.press(KeyCode::Char('x'));
    assert!(fx.screen().contains("xfirst line"));

    // Esc Esc leaves; a single one doesn't.
    fx.press(KeyCode::Esc);
    assert!(fx.app.zen);
    fx.press(KeyCode::Esc);
    assert!(!fx.app.zen);
    let screen = fx.screen();
    assert!(
        screen.contains("EXPLORER") && screen.contains("b.txt"),
        "{screen}"
    );
    assert!(!fx.app.view.zen_grid);

    // Ctrl+K Z again leaves too, as does the sidebar taking focus.
    zen(&mut fx);
    let screen = zen(&mut fx);
    assert!(!fx.app.zen && screen.contains("EXPLORER"));
    zen(&mut fx);
    fx.ctrl('b');
    fx.ctrl('b');
    fx.app.focus = crate::app::Focus::Sidebar;
    assert!(fx.screen().contains("EXPLORER") && !fx.app.zen);
}

#[test]
fn the_open_views_box_is_drawn_as_the_active_icon_border_says() {
    let mut fx = Fixture::new("icon-border", &[("main.rs", RUST)]);
    fx.open("main.rs");
    // The open view's box: its top-left corner in the activity bar.
    let corner = |fx: &mut Fixture| {
        fx.draw();
        let bar = fx.app.view.areas.activity_bar;
        (bar.top()..bar.bottom())
            .map(|y| Position::new(bar.x, y))
            .find(|&at| matches!(fx.cell_at(at).symbol(), "┌" | "╭"))
            .map(|at| (at, bar.width - 1))
    };
    let (at, width) = corner(&mut fx).unwrap();
    let fg = |fx: &Fixture, dx: u16, dy: u16| fx.cell_at(Position::new(at.x + dx, at.y + dy)).fg;
    let palette = crate::theme::palette();
    // Gradient, the default: the border color at the sides, the accent
    // between.
    assert_eq!(fg(&fx, 0, 0), palette.border);
    assert_eq!(fg(&fx, width - 1, 0), palette.border);
    assert_eq!(fg(&fx, 0, 1), palette.border, "the sides all one end");
    assert_eq!(fg(&fx, (width - 1) / 2, 0), palette.accent);

    let with = |fx: &mut Fixture, style: &str| {
        crate::settings::apply(crate::settings::Settings {
            active_icon_border: style.into(),
            ..Default::default()
        });
        corner(fx)
    };
    with(&mut fx, "plain");
    assert!(
        [0, width - 1]
            .iter()
            .all(|&dx| fg(&fx, dx, 0) == palette.border)
    );
    assert_eq!(fg(&fx, (width - 1) / 2, 0), palette.border);
    with(&mut fx, "accent");
    assert_eq!(fg(&fx, 0, 0), palette.accent);
    // Badge: clockwise, so the top-left corner starts it.
    with(&mut fx, "badge");
    assert_eq!(fg(&fx, 0, 0), palette.badge_gradient()[0]);
    assert_eq!(with(&mut fx, "none"), None, "no box");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn the_window_title_can_be_turned_off() {
    let mut fx = Fixture::new("no-title", &[("main.rs", RUST)]);
    fx.resize(80, 20);
    fx.open("main.rs");
    let screen = fx.screen();
    assert!(
        screen.lines().next().unwrap().contains("▶ VCRUST"),
        "on by default"
    );

    // Framed: a plain top edge.
    crate::settings::apply(crate::settings::Settings {
        window_title: false,
        ..Default::default()
    });
    let screen = fx.screen();
    let top = screen.lines().next().unwrap();
    assert!(
        !screen.contains("▶ VCRUST") && !top.contains("main.rs"),
        "{screen}"
    );
    assert!(
        top.chars().skip(1).take(10).all(|c| c == '─' || c == '┬'),
        "{top}"
    );

    // Unframed: the row goes to the rest.
    crate::settings::apply(crate::settings::Settings {
        window_title: false,
        outer_frame: false,
        ..Default::default()
    });
    fx.draw();
    assert_eq!(fx.app.view.areas.activity_bar.y, 0);
    assert!(!fx.screen().contains("▶ VCRUST"));
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn popups_join_the_lines_they_lie_on() {
    let mut fx = Fixture::new("popup-joins", &[("main.rs", RUST), ("b.rs", RUST)]);
    fx.resize(100, 16);
    fx.open("main.rs");
    fx.open("b.rs");
    fx.draw();
    let tabs = fx.app.view.tabs[0].area;
    let border_row = tabs.y as usize + 1;
    // Quick open's top edge lies on the line under the tabs: the line goes
    // on through its corners, the tab separators meet its edge.
    fx.app.run_command(crate::commands::Command::QuickOpen);
    let screen = fx.screen();
    let row: String = screen.lines().nth(border_row).unwrap().chars().collect();
    let editor = fx.app.view.areas.editor;
    let row: String = row
        .chars()
        .skip(editor.x as usize)
        .take(editor.width as usize)
        .collect();
    assert!(!row.contains('┌') && !row.contains('┐'), "{row}");
    assert_eq!(row.matches('┬').count(), 2, "both corners joined: {row}");
    assert!(row.contains('┴'), "a separator meets its edge: {row}");
}

#[test]
fn popups_open_at_the_top_center_or_bottom() {
    let mut fx = Fixture::new("popup-position", &[]);
    // (the palette's list's top, its list's height, a prompt's top) where `position`.
    let place = |fx: &mut Fixture, position: &str, typed: &str| {
        settings::apply(settings::Settings {
            popup_position: position.into(),
            ..Default::default()
        });
        fx.app
            .run_command(crate::commands::Command::ShowAllCommands);
        for c in typed.chars() {
            fx.press(KeyCode::Char(c));
        }
        fx.draw();
        let list = fx.app.view.quick_list;
        fx.press(KeyCode::Esc);
        fx.app
            .run_command(crate::commands::Command::AddWatchExpression);
        fx.draw();
        let prompt = fx.app.view.prompt;
        fx.press(KeyCode::Esc);
        (list.y, list.height, prompt.y, prompt.height)
    };
    let (top, full, prompt_top, prompt_height) = place(&mut fx, "top", "");
    let editor = fx.app.view.areas.editor;
    // At the top, a row under the editors' edge: the list `offset` rows
    // into the box.
    let offset = top - (editor.y + 1);
    let box_height = offset + full + 1;
    assert_eq!(prompt_top, editor.y + 1);

    // Centered: the box's middle at the editors'; the input stays put as
    // the list narrows.
    let (center, _, prompt_center, _) = place(&mut fx, "center", "");
    assert_eq!(center - offset, editor.y + (editor.height - box_height) / 2);
    let (narrowed, rows, _, _) = place(&mut fx, "center", "watch");
    assert_eq!(narrowed, center);
    assert!(rows < full, "{rows} < {full}");
    assert_eq!(
        prompt_center,
        editor.y + (editor.height - prompt_height) / 2
    );

    // At the bottom: a row above the editors' foot.
    let (bottom, _, prompt_bottom, _) = place(&mut fx, "bottom", "");
    assert_eq!(bottom - offset + box_height, editor.bottom() - 1);
    assert_eq!(prompt_bottom + prompt_height, editor.bottom() - 1);
    let (narrowed, _, _, _) = place(&mut fx, "bottom", "watch");
    assert_eq!(narrowed, bottom);
    settings::apply(settings::Settings::default());
}

/// The line and column highlight settings.
fn line_highlight(mode: &str, style: &str, column: bool, focus_only: bool) {
    settings::apply(settings::Settings {
        render_line_highlight: mode.into(),
        line_highlight_style: style.into(),
        column_highlight: column,
        line_highlight_only_when_focus: focus_only,
        ..Default::default()
    });
}

/// Group `group`'s text cell `x, y`, drawn.
fn text_cell(fx: &mut Fixture, group: usize, x: u16, y: u16) -> ratatui::buffer::Cell {
    fx.draw();
    let text = fx.app.view.groups[group].text;
    fx.cell_at(Position::new(text.x + x, text.y + y))
}

/// Group `group`'s gutter cell on row `y` (its last column).
fn gutter_cell(fx: &mut Fixture, group: usize, y: u16) -> ratatui::buffer::Cell {
    fx.draw();
    let text = fx.app.view.groups[group].text;
    fx.cell_at(Position::new(text.x - 1, text.y + y))
}

fn underlined(cell: &ratatui::buffer::Cell) -> bool {
    cell.modifier.contains(ratatui::style::Modifier::UNDERLINED)
}

#[test]
fn the_cursor_line_is_marked_as_render_line_highlight_says() {
    let mut fx = Fixture::new(
        "line-highlight",
        &[("a.txt", "alpha\nbeta\ngamma\ndelta\n")],
    );
    fx.open("a.txt");
    fx.app.workspace.active_mut().unwrap().go_to(1, 2);
    line_highlight("none", "underline", false, false);
    let plain = text_cell(&mut fx, 0, 4, 1).bg;
    let plain_gutter = gutter_cell(&mut fx, 0, 1).bg;
    let plain_above = text_cell(&mut fx, 0, 4, 0).bg;
    assert!(!underlined(&text_cell(&mut fx, 0, 4, 1)));

    // The default: today's underline across the text.
    line_highlight("line", "underline", false, false);
    let cell = text_cell(&mut fx, 0, 4, 1);
    assert!(underlined(&cell) && cell.bg == plain);
    assert!(!underlined(&text_cell(&mut fx, 0, 4, 0)));
    assert_eq!(gutter_cell(&mut fx, 0, 1).bg, plain_gutter);

    // A tint instead.
    line_highlight("line", "background", false, false);
    let cell = text_cell(&mut fx, 0, 4, 1);
    assert!(!underlined(&cell) && cell.bg != plain);
    assert_eq!(text_cell(&mut fx, 0, 4, 0).bg, plain_above);
    assert_eq!(gutter_cell(&mut fx, 0, 1).bg, plain_gutter);

    // The number alone, then both.
    line_highlight("gutter", "underline", false, false);
    let cell = text_cell(&mut fx, 0, 4, 1);
    assert!(!underlined(&cell) && cell.bg == plain);
    assert_ne!(gutter_cell(&mut fx, 0, 1).bg, plain_gutter);
    line_highlight("all", "background", false, false);
    assert_ne!(text_cell(&mut fx, 0, 4, 1).bg, plain);
    assert_ne!(gutter_cell(&mut fx, 0, 1).bg, plain_gutter);

    // Every cursor's line.
    line_highlight("line", "underline", false, false);
    fx.app
        .workspace
        .active_mut()
        .unwrap()
        .add_caret_vertical(false);
    assert!(underlined(&text_cell(&mut fx, 0, 4, 2)));
    assert!(underlined(&text_cell(&mut fx, 0, 4, 1)));
    assert!(!underlined(&text_cell(&mut fx, 0, 4, 3)));
    settings::apply(settings::Settings::default());
}

#[test]
fn the_column_highlight_follows_the_cursor_under_selections() {
    let long = format!("{}\nb\nc\nd\n", "x".repeat(300));
    let mut fx = Fixture::new("column-highlight", &[("a.txt", long.as_str())]);
    fx.open("a.txt");
    fx.app.workspace.active_mut().unwrap().go_to(0, 2);
    line_highlight("none", "underline", false, false);
    let plain = |fx: &mut Fixture, x, y| text_cell(fx, 0, x, y).bg;
    let base = [plain(&mut fx, 2, 2), plain(&mut fx, 3, 2)];

    line_highlight("line", "background", true, false);
    assert_ne!(plain(&mut fx, 2, 2), base[0], "the column");
    assert_eq!(plain(&mut fx, 3, 2), base[1], "beside it");
    // Crossing the tinted row, tinted once.
    assert_eq!(plain(&mut fx, 2, 0), plain(&mut fx, 9, 0));
    fx.press(KeyCode::Right);
    assert_ne!(plain(&mut fx, 3, 2), base[1], "moved");
    assert_eq!(plain(&mut fx, 2, 2), base[0]);

    // A selection shows over it.
    fx.key(KeyCode::Right, KeyModifiers::SHIFT);
    assert_ne!(plain(&mut fx, 3, 0), plain(&mut fx, 9, 0));

    // Scrolled off to the side: none.
    fx.press(KeyCode::Left);
    fx.draw();
    let text = fx.app.view.groups[0].text;
    for _ in 0..10 {
        fx.mouse(
            MouseEventKind::ScrollRight,
            Position::new(text.x + 5, text.y + 2),
        );
    }
    fx.draw();
    assert!(fx.app.workspace.active().unwrap().scroll_vcol() > 3);
    let shown: Vec<_> = (0..40).map(|x| plain(&mut fx, x, 2)).collect();
    line_highlight("none", "underline", false, false);
    let without: Vec<_> = (0..40).map(|x| plain(&mut fx, x, 2)).collect();
    assert_eq!(shown, without);
    settings::apply(settings::Settings::default());
}

#[test]
fn only_the_focused_group_marks_its_line_when_asked() {
    let mut fx = Fixture::new("line-highlight-focus", &[("a.txt", "a\nb\n")]);
    fx.open("a.txt");
    fx.app.run_command(Command::SplitEditor);
    assert_eq!(fx.app.workspace.focused_group(), 1);
    line_highlight("line", "underline", true, false);
    assert!(underlined(&text_cell(&mut fx, 0, 0, 0)));
    line_highlight("line", "underline", true, true);
    assert!(underlined(&text_cell(&mut fx, 1, 0, 0)));
    assert!(
        !underlined(&text_cell(&mut fx, 0, 0, 0)),
        "not the other group"
    );
    settings::apply(settings::Settings::default());
}

#[test]
fn the_column_highlight_runs_straight_down_past_inlay_hints() {
    let text =
        "fn main() {\n    let x = add(1, 2);\n    let yy = 3;\n    zzzzzzzzzzzzzzzzzzzzzzzz;\n}\n";
    let mut fx = Fixture::new("column-hints", &[("a.rs", text)]).with_mock_lsp();
    fx.open("a.rs");
    let path = fx.path("a.rs");
    fx.app.sync_lsp();
    fx.wait_until("the hints", |app| app.inlay_hints.contains_key(&path));
    // At `,`: after `: i32` and `a: `, eight cells right of its column.
    fx.app.workspace.active_mut().unwrap().go_to(1, 17);
    let rows = |fx: &mut Fixture| {
        fx.draw();
        let t = fx.app.view.groups[0].text;
        (0..5)
            .map(|y| {
                (0..t.width)
                    .map(|x| text_cell(fx, 0, x, y).bg)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
    };
    line_highlight("none", "underline", false, false);
    let off = rows(&mut fx);
    line_highlight("none", "underline", true, false);
    let on = rows(&mut fx);
    let caret = fx.terminal.get_cursor_position().unwrap();
    let x = (caret.x - fx.app.view.groups[0].text.x) as usize;
    assert_eq!(x, 25, "the caret, past the hints");
    for (y, (off, on)) in off.iter().zip(&on).enumerate() {
        let tinted: Vec<usize> = (0..off.len()).filter(|&i| off[i] != on[i]).collect();
        assert_eq!(tinted, [x], "row {y}");
    }
    settings::apply(settings::Settings::default());
}

#[test]
fn the_title_arrows_go_back_and_forward() {
    let lines = "x\n".repeat(40);
    let mut fx = Fixture::new("arrows", &[("a.txt", &lines), ("b.txt", "b\n")]);
    let arrow = |fx: &mut Fixture, forward: bool| {
        fx.draw();
        let (rect, _) = fx.app.view.nav_arrows[usize::from(forward)];
        let at = Position::new(rect.x, rect.y);
        let cell = fx.cell_at(at);
        assert_eq!(cell.symbol(), if forward { "→" } else { "←" });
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

    // Narrow: the name is cut first, then the arrows go.
    fx.resize(32, 20);
    let title = fx.screen().lines().next().unwrap().to_string();
    assert!(title.contains("VCRUST ← →  b.txt - "), "{title}");
    fx.resize(14, 20);
    fx.draw();
    assert!(fx.app.view.nav_arrows.is_empty());

    // None without a title, or in Zen mode.
    fx.resize(100, 30);
    fx.draw();
    assert_eq!(fx.app.view.nav_arrows.len(), 2);
    fx.app.zen = true;
    fx.draw();
    assert!(fx.app.view.nav_arrows.is_empty());
}
