use super::*;

#[test]
fn contains_finds_text_across_the_ropes_chunks() {
    let filler = "abc déf\n".repeat(400);
    assert!(!Buffer::from_str(&filler).contains("<<<<<<<"));
    assert!(!Buffer::from_str("<<<<<<").contains("<<<<<<<"), "one short");
    // Every place, so some straddle chunk boundaries.
    for at in (0..filler.len()).filter(|&i| filler.is_char_boundary(i)) {
        let text = format!("{}<<<<<<<{}", &filler[..at], &filler[at..]);
        assert!(Buffer::from_str(&text).contains("<<<<<<<"), "at {at}");
    }
}

#[test]
fn large_files_open_read_only() {
    let dir = std::env::temp_dir().join(format!("vcrust-large-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (small, large) = (dir.join("small.rs"), dir.join("large.rs"));
    std::fs::write(&small, "fn main() {}\n").unwrap();
    std::fs::write(&large, "fn main() {}\n".repeat(LARGE_FILE / 13 + 1)).unwrap();
    assert!(!Buffer::open(&small).unwrap().is_large());
    let buf = Buffer::open(&large).unwrap();
    assert!(buf.is_large());
    let ed = crate::editor::Editor::new(buf);
    assert_eq!(ed.highlighter().syntax_name(), None, "not highlighted");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn encodings_read_and_write_back() {
    let text = "café ünïcode\n";
    for encoding in Encoding::ALL {
        let bytes = encoding.encode(text).unwrap();
        assert_eq!(
            Encoding::detect(&bytes) == encoding,
            encoding != Encoding::Latin1
        );
        assert_eq!(encoding.decode(&bytes), text, "{encoding:?}");
    }
    assert_eq!(Encoding::detect("plain".as_bytes()), Encoding::Utf8);
    let without_bom: Vec<u8> = "ab".encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(Encoding::detect(&without_bom), Encoding::Utf16Le);
    assert_eq!(
        Encoding::detect(&[0x63, 0x61, 0x66, 0xE9]),
        Encoding::Windows1252
    );
    assert_eq!(Encoding::Windows1252.decode(&[0x80]), "€");
    assert_eq!(Encoding::Latin1.decode(&[0x80]), "\u{80}");
    let err = Encoding::Latin1.encode("€").unwrap_err();
    assert!(err.to_string().contains("U+20AC"), "{err}");
    assert!(Encoding::Windows1252.encode("€").is_ok());
    assert!(Encoding::Windows1252.encode("ж").is_err());
}

#[test]
fn line_len_excludes_line_breaks() {
    let buf = Buffer::from_str("abc\nde\r\nf");
    assert_eq!(buf.len_lines(), 3);
    assert_eq!(buf.line_len(0), 3);
    assert_eq!(buf.line_len(1), 2);
    assert_eq!(buf.line_len(2), 1);
}

#[test]
fn only_line_feeds_and_returns_break_lines() {
    // Counted as language servers, git and search do.
    let buf = Buffer::from_str("a\u{0C}b\u{2028}c\u{85}d\u{0B}e\nf\rg");
    assert_eq!(buf.len_lines(), 3);
    assert_eq!(buf.line_len(0), 9);
}

#[test]
fn trailing_newline_adds_empty_line() {
    let buf = Buffer::from_str("abc\n");
    assert_eq!(buf.len_lines(), 2);
    assert_eq!(buf.line_len(1), 0);
}

#[test]
fn edits_mark_dirty() {
    let mut buf = Buffer::from_str("abc");
    assert!(!buf.is_dirty());
    buf.remove(1..1);
    assert!(!buf.is_dirty(), "empty removal is not an edit");
    buf.insert(3, "!");
    assert!(buf.is_dirty());
    assert_eq!(buf.text(), "abc!");
}

#[test]
fn open_missing_file_is_empty_and_save_creates_it() {
    let dir = std::env::temp_dir().join(format!("vcrust-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("new.txt");
    let _ = std::fs::remove_file(&path);

    let mut buf = Buffer::open(&path).unwrap();
    assert_eq!(buf.len_lines(), 1);
    buf.insert(0, "hello\n");
    buf.save().unwrap();
    assert!(!buf.is_dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hello\n");

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn detects_line_endings() {
    assert_eq!(Buffer::from_str("a\r\nb\n").line_ending(), LineEnding::Crlf);
    assert_eq!(Buffer::from_str("a\nb\r\n").line_ending(), LineEnding::Lf);
    assert_eq!(
        Buffer::from_str("no break").line_ending(),
        LineEnding::NATIVE
    );
}

#[test]
fn converts_line_endings() {
    let mut buf = Buffer::from_str("a\nb\r\nc");
    buf.set_line_ending(LineEnding::Crlf);
    assert_eq!(buf.text(), "a\r\nb\r\nc");
    assert!(buf.is_dirty());
    buf.set_line_ending(LineEnding::Lf);
    assert_eq!(buf.text(), "a\nb\nc");
    assert_eq!(buf.len_lines(), 3);
}

#[test]
fn converting_line_endings_keeps_every_line() {
    // A lone `\r` before a `\r\n` is two breaks, not one.
    let mut buf = Buffer::from_str("a\r\r\nb\rc\n");
    assert_eq!(buf.len_lines(), 5);
    buf.set_line_ending(LineEnding::Lf);
    assert_eq!(buf.text(), "a\n\nb\nc\n");
    assert_eq!(buf.len_lines(), 5);
    buf.set_line_ending(LineEnding::Crlf);
    assert_eq!(buf.text(), "a\r\n\r\nb\r\nc\r\n");
    assert_eq!(buf.len_lines(), 5);
}

#[test]
fn keeps_byte_order_mark() {
    let dir = std::env::temp_dir().join(format!("vcrust-bom-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bom.txt");
    std::fs::write(&path, "\u{FEFF}hi\n").unwrap();

    let mut buf = Buffer::open(&path).unwrap();
    assert_eq!(buf.encoding(), Encoding::Utf8Bom);
    assert_eq!(buf.text(), "hi\n", "the mark is not editable text");
    buf.insert(2, "!");
    buf.save().unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "\u{FEFF}hi!\n");

    std::fs::write(&path, [0xff, 0xfe, b'h', 0x00]).unwrap();
    let buf = Buffer::open(&path).unwrap();
    assert_eq!(
        (buf.encoding(), buf.text()),
        (Encoding::Utf16Le, "h".into())
    );

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn tells_other_writes_from_its_own() {
    let dir = std::env::temp_dir().join(format!("vcrust-disk-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.txt");
    fs::write(&path, "\u{FEFF}one\r\n").unwrap();
    let mut buf = Buffer::open(&path).unwrap();
    assert_eq!(buf.disk_state(), DiskState::Same);
    buf.insert(0, "x");
    buf.save().unwrap();
    assert_eq!(
        buf.disk_state(),
        DiskState::Same,
        "its own save, pieces and all"
    );

    fs::write(&path, "two\n").unwrap();
    let DiskState::Changed(disk) = buf.disk_state() else {
        panic!("another write");
    };
    let (fresh, fresh_disk) = buf.read_disk(None).unwrap().unwrap();
    assert_eq!((fresh.text().as_str(), fresh_disk), ("two\n", disk));
    buf.acknowledge_disk(Some(disk));
    assert_eq!(buf.disk_state(), DiskState::Same);

    fs::remove_file(&path).unwrap();
    assert_eq!(buf.disk_state(), DiskState::Deleted);
    buf.acknowledge_disk(None);
    assert!(
        buf.is_deleted() && buf.is_dirty(),
        "deleted counts as unsaved"
    );
    buf.save().unwrap();
    assert!(!buf.is_deleted() && !buf.is_dirty());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn new_files_take_files_eol() {
    let with = |eol: &str| {
        crate::settings::apply(crate::settings::Settings {
            eol: eol.into(),
            ..Default::default()
        });
        let endings = (
            Buffer::untitled(1).line_ending(),
            Buffer::from_str("a").line_ending(),
            Buffer::from_str("a\nb").line_ending(),
        );
        crate::settings::apply(crate::settings::Settings::default());
        endings
    };
    use LineEnding::{Crlf, Lf};
    assert_eq!(with("\r\n"), (Crlf, Crlf, Lf), "a file's own kept");
    assert_eq!(with("\n"), (Lf, Lf, Lf));
    let native = LineEnding::NATIVE;
    assert_eq!(with("auto"), (native, native, Lf));
}

#[test]
fn new_files_take_files_encoding() {
    crate::settings::apply(crate::settings::Settings {
        encoding: "utf16le".into(),
        ..Default::default()
    });
    assert_eq!(Buffer::untitled(1).encoding(), Encoding::Utf16Le);
    let missing = std::env::temp_dir().join("vcrust-no-such-file-for-encoding.txt");
    assert_eq!(
        Buffer::open(&missing).unwrap().encoding(),
        Encoding::Utf16Le
    );
    assert_eq!(Encoding::detect(b"plain"), Encoding::Utf8, "detected first");
    assert_eq!(Encoding::detect(b"caf\xe9"), Encoding::Windows1252);
    crate::settings::apply(crate::settings::Settings {
        encoding: "iso88591".into(),
        ..Default::default()
    });
    assert_eq!(Encoding::detect(b"caf\xe9"), Encoding::Latin1);
    crate::settings::apply(crate::settings::Settings::default());
    assert_eq!(Buffer::untitled(1).encoding(), Encoding::Utf8);
}
