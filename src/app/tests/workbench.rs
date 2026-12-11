//! The workbench: explorer, tabs, menus, settings, the terminal, sessions
//! and the welcome page.

use super::*;
use crate::workspace::TabDrop;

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
fn the_gear_leaves_a_terminal_too_short_for_it() {
    let mut fx = Fixture::new("gear-short", &[]);
    fx.resize(100, 10);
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
fn the_settings_editor_changes_settings_json() {
    let mut fx = Fixture::new("settings-editor", &[("a.txt", "a\n")]);
    fx.open("a.txt");
    let file = fx.app.settings_path.clone().unwrap();
    let written = || fs::read_to_string(&file).unwrap_or_default();

    // Ctrl+, opens a tab with search focused.
    fx.ctrl(',');
    let screen = fx.screen();
    assert!(screen.contains("Settings ×"), "{screen}");
    let found = format!("{} Settings Found", settings::SPECS.len());
    assert!(screen.contains("Search settings") && screen.contains(&found));
    assert!(screen.contains("Tab Size  editor.tabSize"));
    fx.type_text("minimap.enabled");
    assert!(fx.screen().contains("1 Setting Found"));
    let a = &fx.app.workspace.docs()[0];
    assert_eq!(a.buffer.contents(), "a\n", "no file was typed into");

    // Flag: Space toggles, applied and saved.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(!settings::current().minimap);
    assert!(
        written().contains("\"editor.minimap.enabled\": false,"),
        "{}",
        written()
    );
    assert!(fx.screen().contains("• Modified"));
    // Delete resets, removing it from the file.
    fx.press(KeyCode::Delete);
    assert!(settings::current().minimap);
    assert!(!written().contains("\"editor.minimap.enabled\": "));

    // Switch: a flag written as words.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("inlay hints");
    let screen = fx.screen();
    assert!(screen.contains("[x] On"), "{screen}");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(!settings::current().inlay_hints);
    assert!(
        written().contains("\"editor.inlayHints.enabled\": \"off\","),
        "{}",
        written()
    );
    assert!(fx.screen().contains("[ ] Off"));
    fx.press(KeyCode::Char(' '));
    assert!(
        written().contains("\"editor.inlayHints.enabled\": \"on\","),
        "{}",
        written()
    );

    // Number: Enter, value, Enter. Out of range is refused.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("tab size");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Enter);
    fx.type_text("0");
    fx.press(KeyCode::Enter);
    assert!(fx.screen().contains("It takes a number from 1 to 16"));
    assert_eq!(settings::current().tab_size, 4);
    fx.press(KeyCode::Backspace);
    fx.type_text("2");
    fx.press(KeyCode::Enter);
    assert_eq!(settings::current().tab_size, 2);
    assert!(written().contains("\"editor.tabSize\": 2,"));

    // Choice: arrows cycle.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("auto save");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Right);
    assert_eq!(settings::current().auto_save, "afterDelay");
    fx.press(KeyCode::Left);
    fx.press(KeyCode::Left);
    assert_eq!(settings::current().auto_save, "onWindowChange");

    // Mouse: a flag's control, the search box.
    fx.press(KeyCode::Esc);
    fx.press(KeyCode::Esc);
    fx.type_text("insert spaces");
    // Control two lines under the title.
    let title = find_on(&fx.screen(), "Insert Spaces").unwrap();
    fx.click(Position::new(title.x, title.y + 2));
    assert!(settings::current().insert_spaces);
    assert!(!fx.app.settings_editor.in_search);
    fx.screen();
    fx.click(fx.app.view.settings.search.as_position());
    assert!(fx.app.settings_editor.in_search);

    // The link opens the file; Ctrl+, returns to the one tab.
    let link = find_on(&fx.screen(), "Edit in settings.json").unwrap();
    fx.click(link);
    assert_eq!(
        fx.app.workspace.active().unwrap().buffer.path(),
        Some(file.as_path())
    );
    fx.ctrl(',');
    assert!(fx.app.workspace.settings_active());
    assert_eq!(
        fx.app.workspace.tab_count(),
        3,
        "a.txt, Settings, .settings.json"
    );
    // Closes like any tab.
    fx.ctrl('w');
    assert!(!fx.app.workspace.settings_active());
    assert_eq!(fx.app.workspace.tab_count(), 2);
}

#[test]
fn a_settings_file_in_error_is_not_written_over() {
    let mut fx = Fixture::new("settings-broken", &[]);
    let file = fx.app.settings_path.clone().unwrap();
    fs::write(&file, "{ \"editor.tabSize\": }").unwrap();
    fx.ctrl(',');
    fx.type_text("minimap");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Char(' '));
    assert!(fx.app.message.as_deref().unwrap().contains("mend it"));
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "{ \"editor.tabSize\": }"
    );
    assert!(settings::current().minimap);
}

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
    assert!(top.starts_with("┌ ▶ VCRUST ─"), "{top}");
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

    // Unsaved changes: asks twice.
    fx.press(KeyCode::Esc);
    fx.open("a.txt");
    fx.type_text("x");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit);
    assert!(
        fx.app
            .message
            .as_deref()
            .unwrap()
            .starts_with("Unsaved changes!")
    );
    // Edited since: asks again.
    fx.type_text("y");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(!fx.app.should_quit, "edits made after the warning");
    fx.key(KeyCode::Char('r'), KeyModifiers::CONTROL);
    fx.press(KeyCode::Enter);
    assert!(fx.app.should_quit, "this folder ends");
    assert_eq!(
        fx.app.reopen.as_deref(),
        Some(other.as_path()),
        "for the other"
    );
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
    let copied = crate::fileops::without_verbatim(&roots[1])
        .display()
        .to_string();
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
    assert_eq!(fx.app.view.groups[0].text.y + 1, body.y, "a row higher");
    settings::apply(settings::Settings::default());
    assert_eq!(
        crate::settings::parse(r#"{"workbench.editor.showTabs": false}"#)
            .unwrap()
            .show_tabs,
        "none"
    );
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
fn a_settings_group_heading_shows_that_group_alone() {
    let mut fx = Fixture::new("settings-group", &[]);
    fx.ctrl(',');
    let screen = fx.screen();
    let heading = screen
        .lines()
        .position(|l| l.contains(" Text Editor "))
        .unwrap();
    let x = screen.lines().nth(heading).unwrap();
    let x = x[..x.find("Text Editor").unwrap()].chars().count();
    fx.click(Position::new(x as u16, heading as u16));
    assert_eq!(fx.app.settings_editor.search.text, "@group:texteditor");
    let editors = settings::SPECS
        .iter()
        .filter(|spec| spec.group == settings::Group::TextEditor)
        .count();
    let screen = fx.screen();
    assert!(
        screen.contains(&format!("{editors} Settings Found")),
        "{screen}"
    );
}

#[test]
fn reset_modified_puts_every_setting_back() {
    let mut fx = Fixture::new("settings-reset", &[]);
    let file = fx.app.settings_path.clone().unwrap();
    fs::write(
        &file,
        "// mine\n{\n    \"editor.tabSize\": 2,\n    \"editor.minimap.enabled\": false,\n    \"other.key\": 1,\n}\n",
    )
    .unwrap();
    fx.app.load_settings();
    fx.ctrl(',');
    let link = find_on(&fx.screen(), "Reset 2 Modified").unwrap();
    fx.click(link);
    assert!(
        fx.screen()
            .contains("Reset 2 modified settings to their defaults?")
    );
    fx.press(KeyCode::Enter);
    assert_eq!(fx.app.message.as_deref(), Some("2 settings reset"));
    let unknown = vec!["other.key".to_string()];
    let defaults = settings::Settings {
        unknown,
        ..Default::default()
    };
    assert_eq!(*settings::current(), defaults);
    let text = fs::read_to_string(&file).unwrap();
    assert!(
        text.contains("// mine") && text.contains("\"other.key\": 1"),
        "{text}"
    );
    assert!(!fx.screen().contains("Modified"));
    fx.app.run_command(Command::ResetSettings);
    assert_eq!(fx.app.message.as_deref(), Some("No setting is modified"));
}

#[test]
fn a_wrong_value_in_settings_json_is_flagged_and_the_rest_read() {
    let mut fx = Fixture::new("settings-invalid", &[]);
    let file = fx.app.settings_path.clone().unwrap();
    fs::write(
        &file,
        "{\n    \"editor.tabSize\": 0,\n    \"editor.minimap.enabled\": false,\n}\n",
    )
    .unwrap();
    fx.app.load_settings();
    assert_eq!(
        fx.app.message.as_deref(),
        Some("settings.json: \"editor.tabSize\" takes a number from 1 to 16; the default is used")
    );
    assert!(!settings::current().minimap, "the rest read");
    fx.ctrl(',');
    fx.type_text("editor.tabSize");
    let screen = fx.screen();
    assert!(
        screen.contains("Tab Size  editor.tabSize  • Invalid"),
        "{screen}"
    );
    assert!(
        screen.contains("settings.json: \"editor.tabSize\" takes a number from 1"),
        "{screen}"
    );
    // Delete takes it out.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Delete);
    assert!(settings::current().invalid.is_empty());
    assert!(!fs::read_to_string(&file).unwrap().contains("tabSize"));
    assert!(!fx.screen().contains("Invalid"));
}

#[test]
fn keys_vcrust_does_not_use_are_listed_and_lead_to_their_line() {
    let mut fx = Fixture::new("settings-unknown", &[]);
    let file = fx.app.settings_path.clone().unwrap();
    fs::write(
        &file,
        "{\n    \"editor.tabSize\": 2,\n    \"editor.fontSize\": 14,\n}\n",
    )
    .unwrap();
    fx.app.load_settings();
    fx.ctrl(',');
    fx.type_text("font");
    let screen = fx.screen();
    assert!(screen.contains("Not Used by VCRust"), "{screen}");
    let key = find_on(&screen, "editor.fontSize").unwrap();
    fx.click(key);
    let ed = fx.app.workspace.active().unwrap();
    assert_eq!(ed.buffer.path(), Some(file.as_path()));
    assert_eq!(ed.cursor().line, 2);
}

#[test]
fn workspace_settings_go_over_the_user_s_and_are_edited_apart() {
    let mut fx = Fixture::new("settings-workspace", &[]);
    fx.resize(110, 30);
    let user = fx.app.settings_path.clone().unwrap();
    fs::write(&user, "{\n    \"editor.tabSize\": 2,\n}\n").unwrap();
    let workspace = fx.app.workspace_settings_path();
    fs::create_dir_all(workspace.parent().unwrap()).unwrap();
    fs::write(&workspace, "{\n    \"editor.tabSize\": 8,\n}\n").unwrap();
    fx.app.load_settings();
    assert_eq!(settings::current().tab_size, 8);
    // The user's shows its own value, overridden.
    fx.ctrl(',');
    fx.type_text("editor.tabSize");
    let screen = fx.screen();
    assert!(
        screen.contains("• Modified  • Workspace overrides"),
        "{screen}"
    );
    assert!(find_on(&screen, " 2 ").is_some(), "{screen}");
    // The workspace's: its value, and Delete takes it out of its file.
    let tab = find_on(&screen, "Workspace").unwrap();
    fx.click(tab);
    let screen = fx.screen();
    assert!(screen.contains("Edit in .vscode/settings.json"), "{screen}");
    assert!(find_on(&screen, " 8 ").is_some(), "{screen}");
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Delete);
    assert!(!fs::read_to_string(&workspace).unwrap().contains("tabSize"));
    assert!(fs::read_to_string(&user).unwrap().contains("tabSize"));
    assert_eq!(settings::current().tab_size, 2);
    // Settings that run programs stay the user's.
    fx.app.settings_editor.search = crate::field::Field::new("git.postCommitCommand");
    assert!(fx.screen().contains("No settings match"));
    fx.app.set_setting_in(
        settings::File::Workspace,
        "git.postCommitCommand",
        Some("push".into()),
    );
    assert_eq!(
        fx.app.message.as_deref(),
        Some("git.postCommitCommand applies only from the user's settings.json")
    );
}

#[test]
fn toggling_a_setting_the_workspace_sets_changes_the_workspace_s() {
    let mut fx = Fixture::new("settings-toggle-workspace", &[]);
    let workspace = fx.app.workspace_settings_path();
    fs::create_dir_all(workspace.parent().unwrap()).unwrap();
    fs::write(&workspace, "{\n    \"editor.minimap.enabled\": false,\n}\n").unwrap();
    fx.app.load_settings();
    assert!(!settings::current().minimap);
    fx.app.run_command(Command::ToggleMinimap);
    assert!(settings::current().minimap);
    assert!(fs::read_to_string(&workspace).unwrap().contains("true"));
}

#[test]
fn the_workspace_s_reset_counts_only_what_its_list_shows() {
    let mut fx = Fixture::new("settings-reset-workspace", &[]);
    let workspace = fx.app.workspace_settings_path();
    fs::create_dir_all(workspace.parent().unwrap()).unwrap();
    fs::write(
        &workspace,
        "{\n    \"editor.tabSize\": 3,\n    \"git.postCommitCommand\": \"push\",\n}\n",
    )
    .unwrap();
    fx.app.load_settings();
    fx.app.run_command(Command::OpenWorkspaceSettings);
    // Short beside the longer link.
    let link = find_on(&fx.screen(), "Reset 1 ").unwrap();
    fx.click(link);
    let screen = fx.screen();
    assert!(
        screen.contains("Reset editor.tabSize to its default?"),
        "{screen}"
    );
}

#[test]
fn alt_z_toggles_wrap_in_the_language_s_block_when_it_sets_it() {
    let mut fx = Fixture::new("wrap-language", &[("a.md", "# A\n"), ("b.txt", "b\n")]);
    let user = fx.app.settings_path.clone().unwrap();
    fs::write(
        &user,
        "{\n    \"[markdown]\": {\n        \"editor.wordWrap\": \"on\",\n    },\n}\n",
    )
    .unwrap();
    fx.app.load_settings();
    fx.app.open_file(fx.root.join("a.md"), true);
    assert!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .settings()
            .wrap_width()
            .is_some()
    );
    fx.app.run_command(Command::ToggleWordWrap);
    assert!(
        fx.app
            .workspace
            .active()
            .unwrap()
            .settings()
            .wrap_width()
            .is_none()
    );
    let text = fs::read_to_string(&user).unwrap();
    assert!(text.contains("\"editor.wordWrap\": \"off\","), "{text}");
    // Other languages: for all.
    fx.app.open_file(fx.root.join("b.txt"), true);
    fx.app.run_command(Command::ToggleWordWrap);
    assert_eq!(settings::current().word_wrap, "on");
    let md = settings::current().for_language("markdown");
    assert_eq!(md.word_wrap, "off");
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
    // Below, on Outline's top edge: still over it.
    fx.app.sidebar_view = crate::icons::Activity::Outline;
    assert_eq!(
        rows(&mut fx)[5..9],
        ["  G  │", "┌─12┐│", "│ O ││", "└───┘│"]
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
        crate::ui::activity_at(bar, Position::new(bar.x + 7, bar.y + 5)),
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
            crate::ui::activity_at(bar, Position::new(bar.x + 1, y)),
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
fn a_cut_off_open_view_is_bracketed_rather_than_unmarked() {
    let mut fx = Fixture::new("cut-slot", &[]);
    fx.resize(100, 8);
    fx.app.sidebar_view = crate::icons::Activity::Search;
    let screen = fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(bar.height, 4, "Search's slot cut after its icon row");
    let row: String = screen
        .lines()
        .nth(bar.y as usize + 3)
        .unwrap()
        .chars()
        .skip(bar.x as usize)
        .take(bar.width as usize)
        .collect();
    assert_eq!(row, " [S] │", "{screen}");
}

#[test]
fn the_active_tab_has_a_tape_marker_between_lit_separators() {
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
    // Its separators in the badge gradient's ends.
    assert_eq!(cell(&fx, a.right()), ("│".to_owned(), palette.emphasis));
    assert_eq!(cell(&fx, b.right()), ("│".to_owned(), palette.highlight));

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
fn neighboring_boxes_share_their_edge() {
    let mut fx = Fixture::new("shared-edge", &[]);
    // The gear's slot right under Outline's: they share a row.
    fx.resize(100, 15);
    fx.app.sidebar_view = crate::icons::Activity::Outline;
    fx.app.click_activity(crate::ui::ActivityHit::Manage);
    assert!(fx.app.menu.is_some());
    let screen = fx.screen();
    let bar = fx.app.view.areas.activity_bar;
    assert_eq!(bar.height, 11, "{screen}");
    let rows: Vec<String> = screen
        .lines()
        .skip(bar.y as usize + 6)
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
            "│ O ││".into(),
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
