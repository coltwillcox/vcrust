use super::*;

#[test]
fn language_servers_settings_change_add_and_drop_servers() {
    let settings = json!({
        "gopls": false,
        "Pyright": {"command": "basedpyright-langserver", "initializationOptions": {"x": 1}},
        "zls": {"command": "zls", "languages": {".zig": "zig"}},
        "half": {"command": "no-languages"},
    });
    let configs = configs(settings.as_object().unwrap());
    let names: Vec<&str> = configs.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "zls",
            "rust-analyzer",
            "Blood",
            "clangd",
            "Pyright",
            "TypeScript"
        ],
        "added first; gopls off; half has no languages"
    );
    let pyright = &configs[4];
    assert_eq!(pyright.command, "basedpyright-langserver");
    assert_eq!(pyright.args, ["--stdio"], "kept");
    assert_eq!(pyright.initialization_options, json!({"x": 1}));
    assert_eq!(super::configs(&serde_json::Map::new()), builtin());

    let (tx, _rx) = std::sync::mpsc::channel();
    let lsp = Lsp::new(PathBuf::from("/"), tx, configs);
    assert_eq!(
        lsp.config_for(Path::new("/a/b.ZIG")),
        Some((0, "zig".into()))
    );
    assert_eq!(
        lsp.config_for(Path::new("/a/b.blood")),
        Some((2, "blood".into()))
    );
    assert_eq!(lsp.config_for(Path::new("/a/b.go")), None);
}

#[test]
fn columns_convert_between_chars_and_the_servers_units() {
    let line = "a😀é b";
    for (encoding, units) in [
        (PosEncoding::Utf32, 4),
        (PosEncoding::Utf16, 5),
        (PosEncoding::Utf8, 8),
    ] {
        assert_eq!(to_lsp_col(line.chars(), 4, encoding), units, "{encoding:?}");
        assert_eq!(
            from_lsp_col(line.chars(), units, encoding),
            4,
            "{encoding:?}"
        );
    }
    assert_eq!(from_lsp_col("ab".chars(), 9, PosEncoding::Utf16), 2);
}

#[test]
fn a_percent_sign_not_escaping_stays_as_it_is() {
    let dir = if cfg!(windows) {
        "file:///C:/x/"
    } else {
        "file:///x/"
    };
    let name = |uri: &str| {
        let path = uri_to_path(uri).expect(uri);
        path.file_name().unwrap().to_string_lossy().into_owned()
    };
    // The two bytes after `%` cut a char: `€` is three bytes, `é` two.
    assert_eq!(name(&format!("{dir}50%€.rs")), "50%€.rs", "a char cut");
    assert_eq!(name(&format!("{dir}50%aé.rs")), "50%aé.rs", "after one");
    assert_eq!(
        name(&format!("{dir}50%zz.rs")),
        "50%zz.rs",
        "before non-hex"
    );
    assert_eq!(name(&format!("{dir}a%2")), "a%2", "cut short");
    assert_eq!(
        name(&format!("{dir}%C3%A9.rs")),
        "é.rs",
        "escapes still decode"
    );
}

#[test]
fn paths_and_uris_go_both_ways() {
    let path = if cfg!(windows) {
        PathBuf::from(r"C:\code\a b#.rs")
    } else {
        PathBuf::from("/code/a b#.rs")
    };
    let uri = path_to_uri(&path);
    if cfg!(windows) {
        assert_eq!(uri, "file:///C:/code/a%20b%23.rs");
    } else {
        assert_eq!(uri, "file:///code/a%20b%23.rs");
    }
    let back = uri_to_path(&uri).unwrap();
    assert_eq!(
        back.to_string_lossy().replace('\\', "/"),
        path.to_string_lossy().replace('\\', "/")
    );
}
