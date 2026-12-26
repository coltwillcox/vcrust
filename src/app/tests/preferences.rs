//! Settings: the Settings editor, settings.json, the workspace's own
//! settings and language blocks.

use super::*;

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
fn a_long_description_wraps_and_the_control_follows_it() {
    let mut fx = Fixture::new("settings-wrap", &[]);
    fx.ctrl(',');
    fx.type_text("semantichighlighting");
    let screen = fx.screen();
    let lines: Vec<&str> = screen.lines().collect();
    let first = lines
        .iter()
        .position(|l| l.contains("The language server's colors"))
        .expect(&screen);
    // On, not cut: its last words, lines below; then the checkbox.
    let last = lines
        .iter()
        .position(|l| l.contains("every theme takes part."))
        .expect(&screen);
    assert!(last > first, "{screen}");
    assert!(!screen.contains('…'), "{screen}");
    assert!(lines[last + 1].contains("[ ] Off"), "{screen}");
    // A click on a wrapped line picks the setting.
    fx.click(Position::new(10, last as u16));
    let spec = &settings::SPECS[fx.app.settings_editor.selected];
    assert_eq!(spec.key, "editor.semanticHighlighting.enabled");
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
fn a_settings_write_within_the_clock_s_granularity_still_applies() {
    let mut fx = Fixture::new("settings-stamp", &[("a.txt", "a\n")]);
    let file = fx.app.settings_path.clone().unwrap();
    let write = |text: &str, when: std::time::SystemTime| {
        crate::paths::write_atomically(&file, text.as_bytes()).unwrap();
        fs::File::options()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(when)
            .unwrap();
    };
    let when = std::time::SystemTime::now() - Duration::from_secs(5);
    write("{\"editor.tabSize\": 3}\n", when);
    fx.press(KeyCode::Null);
    assert_eq!(settings::current().tab_size, 3);
    // Written again in the same second (another instance, on a clock of
    // whole seconds): same time, but applied.
    write("{\"editor.tabSize\": 7}\n", when);
    fx.press(KeyCode::Null);
    assert_eq!(settings::current().tab_size, 7);
    settings::apply(settings::Settings::default());
}
