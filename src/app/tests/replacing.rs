//! Replace in Files: the Search view's replace input.

use super::*;
use crate::search::{Row, Scope};

#[test]
fn replace_in_files_replaces_a_match_a_file_and_everything() {
    let mut fx = Fixture::new(
        "replace-in-files",
        &[
            ("a.txt", "foo one\nfoo two\n"),
            ("b.txt", "foo\n"),
            ("c.txt", "x foo\n"),
        ],
    );
    fx.open("a.txt");
    // Ctrl+Shift+H: the Search view with its replace input.
    fx.key(
        KeyCode::Char('H'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert!(fx.app.search.replacing && fx.app.search_input_focused());
    fx.type_text("foo");
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (4, 3)
    });
    fx.press(KeyCode::Tab);
    fx.type_text("bar");
    assert_eq!(fx.app.search.replacement.text, "bar");
    assert_eq!(
        fx.app.search.query.text, "foo",
        "typing went to the replacement"
    );
    // The preview: the match struck through, the replacement after it.
    let screen = fx.screen();
    assert!(screen.contains("foobar one"), "{screen}");

    // Down to the results, the first match: Ctrl+Shift+1 replaces it in the
    // open file, unsaved, and the search (of what is open) no longer has it.
    fx.press(KeyCode::Down);
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.search.selected_row(), Some(Row::Match(0, 0)));
    fx.key(
        KeyCode::Char('1'),
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    assert_eq!(fx.text(), "bar one\nfoo two\n");
    assert!(fx.app.workspace.active().unwrap().buffer.is_dirty());
    assert_eq!(
        fs::read_to_string(fx.path("a.txt")).unwrap(),
        "foo one\nfoo two\n"
    );
    fx.wait_until("the results again", |app| {
        !app.search.running && app.search.counts() == (3, 3)
    });
    assert_eq!(
        fx.app.search.selected_row(),
        Some(Row::Match(0, 0)),
        "the same place: now the next match"
    );

    // A file's button replaces its matches on disk.
    fx.app.search.select_row(Row::File(1));
    fx.draw();
    let (rect, scope) = fx.app.view.search_replace[0];
    assert_eq!(scope, Scope::File(1));
    fx.click(Position::new(rect.x + 1, rect.y));
    assert_eq!(fs::read_to_string(fx.path("b.txt")).unwrap(), "bar\n");
    fx.wait_until("b.txt gone from the results", |app| {
        !app.search.running && app.search.counts() == (2, 2)
    });

    // Replace All asks, then does the rest: the open file in one more undo
    // step.
    fx.key(KeyCode::Enter, KeyModifiers::CONTROL | KeyModifiers::ALT);
    assert!(fx.app.prompt.is_some(), "asks first");
    assert!(
        fx.screen()
            .contains("Replace 2 occurrences across 2 files with 'bar'?")
    );
    fx.press(KeyCode::Enter);
    assert_eq!(fs::read_to_string(fx.path("c.txt")).unwrap(), "x bar\n");
    assert_eq!(fx.text(), "bar one\nbar two\n");
    assert_eq!(
        fx.app.message.as_deref(),
        Some("Replaced 2 occurrences across 2 files with 'bar'")
    );
    fx.wait_until("no results", |app| {
        !app.search.running && app.search.counts() == (0, 0)
    });
    fx.app.focus = Focus::Editor;
    fx.ctrl('z');
    assert_eq!(fx.text(), "bar one\nfoo two\n", "one undo step");
}

#[test]
fn replacements_take_regex_groups_and_keep_line_endings() {
    let mut fx = Fixture::new(
        "replace-regex",
        &[("d.txt", "key=1  \r\nother=2\r\n"), ("e.txt", "nothing\n")],
    );
    // Ctrl+Alt+H, where kitty keeps Ctrl+Shift+H.
    fx.key(
        KeyCode::Char('h'),
        KeyModifiers::CONTROL | KeyModifiers::ALT,
    );
    assert!(fx.app.search.replacing && fx.app.search_input_focused());
    fx.key(KeyCode::Char('r'), KeyModifiers::ALT);
    fx.type_text(r"(\w+)=");
    fx.wait_until("the results", |app| {
        !app.search.running && app.search.counts() == (2, 1)
    });
    fx.press(KeyCode::Down);
    fx.type_text("$1: ");
    // Down to the file's row: Ctrl+Enter replaces its matches.
    fx.press(KeyCode::Down);
    assert_eq!(fx.app.search.selected_row(), Some(Row::File(0)));
    fx.key(KeyCode::Enter, KeyModifiers::CONTROL);
    assert!(fx.app.prompt.is_none(), "one file needs no asking");
    assert_eq!(
        fs::read_to_string(fx.path("d.txt")).unwrap(),
        "key: 1  \r\nother: 2\r\n",
        "groups expanded; CRLF and the trailing spaces kept"
    );
    assert_eq!(fs::read_to_string(fx.path("e.txt")).unwrap(), "nothing\n");
}

#[test]
fn the_chevron_shows_the_replace_input_and_replace_without_it_shows_it() {
    let mut fx = Fixture::new("replace-chevron", &[("a.txt", "foo\n")]);
    fx.app.run_command(Command::FindInFiles);
    assert!(!fx.app.search.replacing);
    // Search: Replace before the input shows opens it, replacing nothing.
    fx.app.run_command(Command::SearchReplace);
    assert!(fx.app.search.replacing && fx.app.search.in_replace);
    assert_eq!(fs::read_to_string(fx.path("a.txt")).unwrap(), "foo\n");
    fx.draw();
    let (chevron, _) = *fx
        .app
        .view
        .search_hits
        .iter()
        .find(|(_, b)| *b == Button::ToggleReplace)
        .unwrap();
    fx.click(Position::new(chevron.x, chevron.y));
    assert!(!fx.app.search.replacing);
    assert!(!fx.screen().contains("Replace"), "the replace row is gone");
}
