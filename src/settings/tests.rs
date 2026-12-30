//! Settings tests.

use super::*;

#[test]
fn reads_vs_code_settings_with_comments() {
    let text = r##"// mine
    {
        "editor.tabSize": 2, /* two */
        "editor.rulers": [80, {"column": 100, "color": "#f00"}],
        "files.trimTrailingWhitespace": true,
        "workbench.colorTheme": "x // not a comment",
    }"##;
    let settings = parse(text).unwrap();
    assert!(settings.unknown.is_empty());
    assert_eq!(settings.tab_size, 2);
    assert_eq!(settings.rulers, [80, 100]);
    assert!(settings.trim_trailing_whitespace);
    assert!(!settings.insert_final_newline, "the default");
    assert_eq!(parse(&template()).unwrap(), Settings::default());
    assert_eq!(parse("").unwrap(), Settings::default());
}

#[test]
fn every_field_has_its_setting() {
    let defaults = Settings::default();
    let mut changed = Settings::default();
    let mut keys = Vec::new();
    for spec in SPECS {
        assert!(!keys.contains(&spec.key), "{} twice", spec.key);
        keys.push(spec.key);
        let value = match spec.kind {
            Kind::Flag | Kind::Switch { .. } => {
                spec.kind.switched(!spec.kind.is_on(&(spec.get)(&defaults)))
            }
            Kind::Number { max, .. } | Kind::Decimal { max } => Value::from(max),
            Kind::Choice(names) => Value::from(names[1]),
            Kind::Columns => serde_json::json!([7, {"column": 9}]),
            Kind::Text => Value::from("fish"),
            Kind::Servers => serde_json::json!({"gopls": false}),
            Kind::Strings => serde_json::json!(["-l", "-i"]),
            Kind::Patterns(defaults) => {
                let mut patterns = crate::exclude::on(defaults);
                patterns.insert("**/elsewhere".into(), Value::Bool(true));
                Value::Object(patterns)
            }
        };
        let value = spec.kind.check(&value).unwrap();
        (spec.set)(&mut changed, &value);
        assert_eq!((spec.get)(&changed), value, "{} reads back", spec.key);
    }
    // Every field changed (new fields fail to build here).
    let Settings {
        tab_size,
        insert_spaces,
        detect_indentation,
        minimap,
        minimap_style,
        line_numbers,
        rulers,
        render_whitespace,
        cursor_blinking,
        cursor_style,
        word_wrap,
        word_wrap_column,
        auto_closing_brackets,
        auto_closing_quotes,
        sticky_scroll,
        scroll_beyond_last_line,
        smooth_scrolling,
        scrollbar_vertical,
        scrollbar_horizontal,
        scrollbar_style,
        scrollbar_characters,
        active_icon_border,
        rainbow_indent_guides,
        cursor_surrounding_lines,
        match_brackets,
        occurrences_highlight,
        render_line_highlight,
        line_highlight_only_when_focus,
        line_highlight_style,
        column_highlight,
        wheel_sensitivity,
        trim_trailing_whitespace,
        insert_final_newline,
        trim_final_newlines,
        eol,
        encoding,
        auto_save,
        auto_save_delay,
        blame,
        blame_template,
        blame_position,
        format_on_save,
        confirm_sync,
        confirm_discard,
        post_commit_command,
        autofetch,
        autofetch_period,
        quick_suggestions,
        show_history_graph,
        color_theme,
        language_servers,
        debug_adapters,
        shell,
        shell_args,
        scrollback,
        confirm_before_close,
        confirm_delete,
        confirm_drag_and_drop,
        terminal_background,
        outer_frame,
        window_title,
        rounded_corners,
        drop_shadows,
        eject_animation,
        tape_flash,
        pause_badge,
        hyperlinks,
        link_underline,
        undercurl,
        zen_grid,
        spinners,
        toasts,
        key_hints,
        activity_bar_size,
        popup_position,
        files_exclude,
        search_exclude,
        enable_preview,
        show_tabs,
        dim_inactive_tabs,
        tab_border,
        active_tab_gradient,
        dim_unfocused_groups,
        startup_editor,
        editor_limit,
        editor_limit_value,
        editor_hover,
        workbench_hovers,
        editor_hover_delay,
        workbench_hover_delay,
        inlay_hints,
        semantic_highlighting,
        code_lens,
        todo_highlights,
        prepare_background_tabs,
        color_decorators,
        reduce_motion,
        recent_folders,
        languages: _,
        invalid: _,
        unknown: _,
    } = &changed;
    assert_ne!(*tab_size, defaults.tab_size);
    assert_ne!(*insert_spaces, defaults.insert_spaces);
    assert_ne!(*detect_indentation, defaults.detect_indentation);
    assert_ne!(*minimap, defaults.minimap);
    assert_ne!(*minimap_style, defaults.minimap_style);
    assert_ne!(*line_numbers, defaults.line_numbers);
    assert_eq!(*rulers, [7, 9]);
    assert_ne!(*word_wrap, defaults.word_wrap);
    assert_ne!(*word_wrap_column, defaults.word_wrap_column);
    assert_ne!(*auto_closing_brackets, defaults.auto_closing_brackets);
    assert_ne!(*auto_closing_quotes, defaults.auto_closing_quotes);
    assert_ne!(*render_whitespace, defaults.render_whitespace);
    assert_ne!(*cursor_blinking, defaults.cursor_blinking);
    assert_ne!(*cursor_style, defaults.cursor_style);
    assert_ne!(*sticky_scroll, defaults.sticky_scroll);
    assert_ne!(*scroll_beyond_last_line, defaults.scroll_beyond_last_line);
    assert_ne!(*smooth_scrolling, defaults.smooth_scrolling);
    assert_ne!(*scrollbar_vertical, defaults.scrollbar_vertical);
    assert_ne!(*scrollbar_horizontal, defaults.scrollbar_horizontal);
    assert_ne!(*scrollbar_style, defaults.scrollbar_style);
    assert_ne!(*scrollbar_characters, defaults.scrollbar_characters);
    assert_ne!(*active_icon_border, defaults.active_icon_border);
    assert_ne!(*rainbow_indent_guides, defaults.rainbow_indent_guides);
    assert_ne!(*cursor_surrounding_lines, defaults.cursor_surrounding_lines);
    assert_ne!(*match_brackets, defaults.match_brackets);
    assert_ne!(*occurrences_highlight, defaults.occurrences_highlight);
    assert_ne!(*render_line_highlight, defaults.render_line_highlight);
    assert_ne!(
        *line_highlight_only_when_focus,
        defaults.line_highlight_only_when_focus
    );
    assert_ne!(*line_highlight_style, defaults.line_highlight_style);
    assert_ne!(*column_highlight, defaults.column_highlight);
    assert_ne!(*wheel_sensitivity, defaults.wheel_sensitivity);
    assert_ne!(*trim_trailing_whitespace, defaults.trim_trailing_whitespace);
    assert_ne!(*insert_final_newline, defaults.insert_final_newline);
    assert_ne!(*trim_final_newlines, defaults.trim_final_newlines);
    assert_ne!(*eol, defaults.eol);
    assert_ne!(*encoding, defaults.encoding);
    assert_ne!(*auto_save, defaults.auto_save);
    assert_ne!(*auto_save_delay, defaults.auto_save_delay);
    assert_ne!(*blame, defaults.blame);
    assert_ne!(*blame_template, defaults.blame_template);
    assert_ne!(*blame_position, defaults.blame_position);
    assert_ne!(*format_on_save, defaults.format_on_save);
    assert_ne!(*confirm_sync, defaults.confirm_sync);
    assert_ne!(*confirm_discard, defaults.confirm_discard);
    assert_ne!(*post_commit_command, defaults.post_commit_command);
    assert_ne!(*autofetch, defaults.autofetch);
    assert_ne!(*autofetch_period, defaults.autofetch_period);
    assert_ne!(*quick_suggestions, defaults.quick_suggestions);
    assert_ne!(*show_history_graph, defaults.show_history_graph);
    assert_ne!(*editor_hover, defaults.editor_hover);
    assert_ne!(*workbench_hovers, defaults.workbench_hovers);
    assert_ne!(*editor_hover_delay, defaults.editor_hover_delay);
    assert_ne!(*workbench_hover_delay, defaults.workbench_hover_delay);
    assert_ne!(*inlay_hints, defaults.inlay_hints);
    assert_ne!(*semantic_highlighting, defaults.semantic_highlighting);
    assert_ne!(*code_lens, defaults.code_lens);
    assert_ne!(*todo_highlights, defaults.todo_highlights);
    assert_ne!(*prepare_background_tabs, defaults.prepare_background_tabs);
    assert_ne!(*color_decorators, defaults.color_decorators);
    assert_ne!(*reduce_motion, defaults.reduce_motion);
    assert_ne!(*recent_folders, defaults.recent_folders);
    assert_ne!(*color_theme, defaults.color_theme);
    assert_ne!(*language_servers, defaults.language_servers);
    assert_ne!(*debug_adapters, defaults.debug_adapters);
    assert_ne!(*shell, defaults.shell);
    assert_ne!(*shell_args, defaults.shell_args);
    assert_ne!(*scrollback, defaults.scrollback);
    assert_ne!(*confirm_before_close, defaults.confirm_before_close);
    assert_ne!(*confirm_delete, defaults.confirm_delete);
    assert_ne!(*confirm_drag_and_drop, defaults.confirm_drag_and_drop);
    assert_ne!(*terminal_background, defaults.terminal_background);
    assert_ne!(*outer_frame, defaults.outer_frame);
    assert_ne!(*window_title, defaults.window_title);
    assert_ne!(*rounded_corners, defaults.rounded_corners);
    assert_ne!(*drop_shadows, defaults.drop_shadows);
    assert_ne!(*eject_animation, defaults.eject_animation);
    assert_ne!(*tape_flash, defaults.tape_flash);
    assert_ne!(*pause_badge, defaults.pause_badge);
    assert_ne!(*hyperlinks, defaults.hyperlinks);
    assert_ne!(*link_underline, defaults.link_underline);
    assert_ne!(*undercurl, defaults.undercurl);
    assert_ne!(*zen_grid, defaults.zen_grid);
    assert_ne!(*spinners, defaults.spinners);
    assert_ne!(*toasts, defaults.toasts);
    assert_ne!(*key_hints, defaults.key_hints);
    assert_ne!(*activity_bar_size, defaults.activity_bar_size);
    assert_ne!(*popup_position, defaults.popup_position);
    assert_ne!(*files_exclude, defaults.files_exclude);
    assert_ne!(*search_exclude, defaults.search_exclude);
    assert_ne!(*enable_preview, defaults.enable_preview);
    assert_ne!(*show_tabs, defaults.show_tabs);
    assert_ne!(*dim_inactive_tabs, defaults.dim_inactive_tabs);
    assert_ne!(*tab_border, defaults.tab_border);
    assert_ne!(*active_tab_gradient, defaults.active_tab_gradient);
    assert_ne!(*dim_unfocused_groups, defaults.dim_unfocused_groups);
    assert_ne!(*startup_editor, defaults.startup_editor);
    assert_ne!(*editor_limit, defaults.editor_limit);
    assert_ne!(*editor_limit_value, defaults.editor_limit_value);
    // And settings.json fills them the same.
    let json: serde_json::Map<String, Value> = SPECS
        .iter()
        .map(|spec| (spec.key.to_string(), (spec.get)(&changed)))
        .collect();
    assert_eq!(parse(&Value::Object(json).to_string()).unwrap(), changed);
}

#[test]
fn the_template_lists_every_setting() {
    let template = template();
    for spec in SPECS {
        assert!(
            template.contains(&format!("// \"{}\": ", spec.key)),
            "{}",
            spec.key
        );
    }
    assert!(template.contains(r#"// "editor.rulers": [80, 100],"#));
    assert!(template.contains(r#"// "files.eol": "auto", // or "\n", "\r\n""#));
    assert!(template.contains(
        r#"// "files.autoSave": "off", // or "afterDelay", "onFocusChange", "onWindowChange""#
    ));
}

#[test]
fn writes_one_setting_and_keeps_the_rest() {
    let dir = std::env::temp_dir().join(format!("vcrust-settings-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let path = dir.join("settings.json");

    // No file: template with the line uncommented.
    let settings = write(&path, File::User, "editor.tabSize", Some(&Value::from(2))).unwrap();
    assert_eq!(settings.tab_size, 2);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\n    \"editor.tabSize\": 2,\n"), "{text}");
    assert!(text.contains("// Tab Size: "), "the description kept");
    assert_eq!(parse(&text).unwrap(), settings);

    let settings = write(
        &path,
        File::User,
        "editor.rulers",
        Some(&serde_json::json!([80, {"column": 100}])),
    );
    assert_eq!(settings.unwrap().rulers, [80, 100]);
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"editor.rulers\": [80, 100],"), "{text}");

    // Reset: the line goes, the rest stays.
    let settings = write(&path, File::User, "editor.tabSize", None).unwrap();
    assert_eq!(settings.tab_size, Settings::default().tab_size);
    assert_eq!(settings.rulers, [80, 100]);
    let after = fs::read_to_string(&path).unwrap();
    assert!(!after.contains("\"editor.tabSize\": 2"), "{after}");
    assert_eq!(after.lines().count() + 1, text.lines().count());

    // Invalid values and broken files are refused.
    let err = write(&path, File::User, "editor.tabSize", Some(&Value::from(0))).unwrap_err();
    assert!(err.contains("1 to 16"), "{err}");
    assert!(write(&path, File::User, "no.such", Some(&Value::from(1))).is_err());
    fs::write(&path, "{ \"editor.tabSize\": }").unwrap();
    let err = write(
        &path,
        File::User,
        "editor.minimap.enabled",
        Some(&Value::from(false)),
    );
    assert!(err.unwrap_err().contains("mend it"));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "{ \"editor.tabSize\": }"
    );

    // Comments only: same as none.
    fs::write(&path, "// nothing yet\n").unwrap();
    write(
        &path,
        File::User,
        "editor.minimap.enabled",
        Some(&Value::from(false)),
    )
    .unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"editor.minimap.enabled\": false,"),
        "{text}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn languages_have_their_own_editor_and_file_settings() {
    let text = r#"{
        "editor.wordWrap": "off",
        "[markdown][plaintext]": {"editor.wordWrap": "on", "files.trimTrailingWhitespace": true},
        "[makefile]": {"editor.insertSpaces": false, "workbench.colorTheme": "Nord", "x.y": 1},
    }"#;
    let settings = Arc::new(parse(text).unwrap());
    assert_eq!(settings.word_wrap, "off");
    let markdown = settings.for_language("markdown");
    assert_eq!(markdown.word_wrap, "on");
    assert!(markdown.trim_trailing_whitespace);
    assert_eq!(settings.for_language("plaintext").word_wrap, "on");
    let rust = settings.for_language("rust");
    assert!(Arc::ptr_eq(&rust, &settings), "untouched: the same");
    let makefile = settings.for_language("makefile");
    assert_eq!(
        makefile.color_theme, settings.color_theme,
        "the workbench's aren't by language"
    );
    let err = problem(r#"{"[go]": {"editor.tabSize": 0}}"#);
    assert!(err.contains(r#""editor.tabSize" in "[go]""#), "{err}");
    assert!(problem(r#"{"[go]": 4}"#).contains("takes settings"));
}

/// The syntax error, or why the values are wrong.
fn problem(text: &str) -> String {
    match parse(text) {
        Err(err) => err,
        Ok(settings) => {
            let why: Vec<String> = settings.invalid.into_iter().map(|(_, why)| why).collect();
            why.join("\n")
        }
    }
}

#[test]
fn the_workspace_s_settings_go_over_the_user_s() {
    let dir = std::env::temp_dir().join(format!("vcrust-layers-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let (user, workspace) = (dir.join("user.json"), dir.join("workspace.json"));
    fs::write(
        &user,
        r#"{"editor.tabSize": 2, "editor.rulers": [80], "files.exclude": {"a": true},
            "editor.fontSize": 12}"#,
    )
    .unwrap();
    fs::write(
        &workspace,
        r#"{"editor.tabSize": 8, "files.exclude": {"b": true}, "git.postCommitCommand": "push",
            "editor.fontSize": 3, "editor.wordWrap": 1}"#,
    )
    .unwrap();
    let layers = load_layers(Some(&user), Some(&workspace)).unwrap();
    let merged = &layers.merged;
    assert_eq!(merged.tab_size, 8);
    assert_eq!(merged.rulers, [80]);
    let exclude = &merged.files_exclude;
    assert!(
        exclude.contains_key("a") && exclude.contains_key("b"),
        "{exclude:?}"
    );
    assert_eq!(merged.post_commit_command, "none", "user's only");
    assert_eq!(merged.unknown, ["editor.fontSize"]);
    let why: Vec<&str> = merged.invalid.iter().map(|(_, why)| why.as_str()).collect();
    assert_eq!(why.len(), 2, "{why:?}");
    assert!(
        why.iter()
            .all(|why| why.starts_with(".vscode/settings.json:"))
    );
    assert_eq!(layers.user.tab_size, 2);
    assert_eq!(layers.workspace.tab_size, 8);
    assert!(
        layers
            .workspace_keys
            .contains(&"editor.tabSize".to_string())
    );
    assert!(
        load_layers(Some(&user), None)
            .unwrap()
            .workspace_keys
            .is_empty()
    );
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn finds_the_line_of_a_key() {
    let text = "{\n  // \"a.b\": 1,\n  \"x\": \"a.b\",\n  \"[go]\": {\n    \"a.b\": 3\n  },\n  \"a.b\" : 2\n}";
    assert_eq!(line_of(text, "a.b"), Some(6));
    assert_eq!(line_of(text, "none"), None);
}

#[test]
fn says_what_is_wrong() {
    let settings = parse("{\n  \"editor.tabSize\": 0, \"editor.insertSpaces\": true\n}").unwrap();
    assert_eq!(settings.tab_size, 4, "the default");
    assert!(settings.insert_spaces, "the rest read");
    assert_eq!(settings.invalid[0].0, "editor.tabSize");
    let err = problem("{\n  \"editor.tabSize\": 0\n}");
    assert!(err.contains("1 to 16"), "{err}");
    let err = parse("{\n  \"a\": 1\n  \"b\": 2\n}").unwrap_err();
    assert!(err.contains("line 3"), "{err}");
    let err = problem(r#"{"terminal.integrated.shellArgs.linux": [1]}"#);
    assert!(!err.is_empty() || cfg!(not(target_os = "linux")));
    let err = problem(r#"{"files.autoSave": 1}"#);
    assert!(
        err.contains(r#""off", "afterDelay", "onFocusChange", "onWindowChange""#),
        "{err}"
    );
    let settings = parse(r#"{"editor.mouseWheelScrollSensitivity": 0.5}"#).unwrap();
    assert_eq!(settings.wheel_sensitivity, 50);
    let err = problem(r#"{"editor.mouseWheelScrollSensitivity": 0}"#);
    assert!(err.contains("over 0"), "{err}");
    let err = problem(r#"{"vcrust.languageServers": {"x": {"args": "-l"}}}"#);
    assert!(err.contains("servers by name"), "{err}");
    let settings = parse(r#"{"editor.fontSize": 14, "[go]": {}}"#).unwrap();
    assert_eq!(settings.unknown, ["editor.fontSize"]);
    // Older true and false, for choices with off.
    let settings = parse(r#"{"editor.occurrencesHighlight": false}"#).unwrap();
    assert_eq!(settings.occurrences_highlight, "off");
    let settings = parse(r#"{"editor.occurrencesHighlight": true}"#).unwrap();
    assert_eq!(settings.occurrences_highlight, "singleFile");
    // Unknown choices are kept and mean the first.
    let settings = parse(r#"{"files.autoSave": "later"}"#).unwrap();
    assert_eq!(settings.auto_save, "later");
}

#[test]
fn a_setting_is_not_uncommented_from_a_remark_after_a_value() {
    // The remark is no template line: uncommenting it there would put two
    // values side by side.
    let text = "{\n    \"x\": 1 // \"a\": 9,\n    , \"y\": 2\n}\n";
    let out = jsonc::set_member(text, "a", Some("true")).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&strip_jsonc(&out)).unwrap();
    assert_eq!(
        parsed,
        serde_json::json!({"x": 1, "y": 2, "a": true}),
        "{out}"
    );
    assert!(out.contains("// \"a\": 9,"), "{out}");
    // A template line alone still is.
    let text = "{\n    \"x\": 1,\n    // \"a\": 9,\n}\n";
    let out = jsonc::set_member(text, "a", Some("true")).unwrap();
    assert_eq!(out, "{\n    \"x\": 1,\n    \"a\": true,\n}\n");
}
