//! Editor tests.

use super::*;
use crate::{buffer::LineEnding, clipboard::Clip};

#[test]
fn indentation_converts_both_ways_in_one_undo_step() {
    // Tab size is 4 in tests.
    let text = "a\n\tb\n      c\n  \td\n";
    let mut ed = Editor::new(Buffer::from_str(text));
    assert_eq!(ed.convert_indentation(true), 2, "c's are spaces already");
    assert_eq!(ed.buffer.contents(), "a\n    b\n      c\n    d\n");
    assert!(ed.indents_with_spaces());
    ed.undo();
    assert_eq!(ed.buffer.contents(), text);
    assert_eq!(ed.convert_indentation(false), 2);
    assert_eq!(ed.buffer.contents(), "a\n\tb\n\t  c\n\td\n");
    assert!(!ed.indents_with_spaces());
    ed.set_indent_spaces(true);
    assert!(ed.indents_with_spaces(), "picked, over what is found");
}

#[test]
fn a_language_picked_highlights_and_comments_so() {
    let mut ed = Editor::new(Buffer::from_str("x = 1\n"));
    assert_eq!(ed.language(), "Plain Text");
    assert_eq!(ed.highlighter().syntax_name(), None);
    ed.set_language("Python");
    assert_eq!(ed.language(), "Python");
    assert_eq!(ed.highlighter().syntax_name(), Some("Python"));
    ed.toggle_comment();
    assert_eq!(ed.buffer.contents(), "# x = 1\n");
    ed.set_language("Plain Text");
    assert_eq!(ed.highlighter().syntax_name(), None);
}

#[test]
fn edits_at_one_place_go_in_in_order() {
    let mut ed = Editor::new(Buffer::from_str("xy"));
    ed.replace_ranges(vec![(1..1, "A".into()), (1..1, "B".into())]);
    assert_eq!(ed.buffer.contents(), "xABy");
    for edits in [
        vec![(1..2, "R".into()), (1..1, "I".into())],
        vec![(1..1, "I".into()), (1..2, "R".into())],
    ] {
        let mut ed = Editor::new(Buffer::from_str("xyz"));
        ed.replace_ranges(edits);
        assert_eq!(ed.buffer.contents(), "xIRz");
    }
    ed.undo();
    assert_eq!(ed.buffer.contents(), "xy", "one step of undo");
}

/// LF for text without a break, so expectations hold on Windows.
fn editor(text: &str) -> Editor {
    let mut buffer = Buffer::from_str(text);
    if !text.contains('\n') {
        buffer.set_line_ending_kind(crate::buffer::LineEnding::Lf);
    }
    Editor::new(buffer)
}

fn pos(line: usize, col: usize) -> Position {
    Position { line, col }
}

#[test]
fn alt_f5_goes_between_changes_wrapping() {
    let mut ed = editor("a\nB\nc\nd\nE\n");
    assert_eq!(ed.go_to_change(true), None, "no base, no changes");
    ed.set_git_base(Some("a\nb\nc\nd\ne\n".into()));
    assert_eq!(ed.go_to_change(true), Some((0, 2)));
    assert_eq!(ed.cursor(), pos(1, 0));
    assert_eq!(ed.go_to_change(true), Some((1, 2)));
    assert_eq!(ed.cursor(), pos(4, 0));
    assert_eq!(ed.go_to_change(true), Some((0, 2)), "wraps");
    assert_eq!(ed.go_to_change(false), Some((1, 2)), "back, wrapping");
    assert_eq!(ed.go_to_change(false), Some((0, 2)));
}

#[test]
fn typing_and_newline() {
    let mut ed = Editor::new(Buffer::from_str(""));
    for c in "hi".chars() {
        ed.insert_char(c);
    }
    ed.insert_newline();
    ed.insert_char('é');
    // An empty file gets the platform break.
    let newline = crate::buffer::LineEnding::NATIVE.as_str();
    assert_eq!(ed.buffer.text(), format!("hi{newline}é"));
    assert_eq!(ed.cursor(), pos(1, 1));
}

#[test]
fn newline_matches_the_document() {
    let mut ed = editor("a\r\nb");
    ed.move_end();
    ed.insert_newline();
    assert_eq!(ed.buffer.text(), "a\r\n\r\nb");
    assert_eq!(ed.cursor(), pos(1, 0));
}

#[test]
fn tab_inserts_a_tab_char() {
    let mut ed = editor("x");
    ed.insert_char('\t');
    assert_eq!(ed.buffer.text(), "\tx");
    assert_eq!(ed.cursor_vcol(), 4);
}

#[test]
fn backspace_joins_lines_including_crlf() {
    let mut ed = editor("ab\r\ncd");
    ed.move_down();
    ed.move_home();
    ed.backspace();
    assert_eq!(ed.buffer.text(), "abcd");
    assert_eq!(ed.cursor(), pos(0, 2));
}

#[test]
fn delete_at_end_of_line_joins_next() {
    let mut ed = editor("ab\ncd");
    ed.move_end();
    ed.delete();
    assert_eq!(ed.buffer.text(), "abcd");
    assert_eq!(ed.cursor(), pos(0, 2));
}

#[test]
fn edits_at_buffer_edges_are_noops() {
    let mut ed = editor("ab");
    ed.backspace();
    ed.move_end();
    ed.delete();
    assert_eq!(ed.buffer.text(), "ab");
    assert!(!ed.buffer.is_dirty());
}

#[test]
fn vertical_movement_remembers_column() {
    let mut ed = editor("long line\nx\nanother line");
    ed.move_end(); // col 9
    ed.move_down();
    assert_eq!(ed.cursor(), pos(1, 1));
    ed.move_down();
    assert_eq!(ed.cursor(), pos(2, 9));
}

#[test]
fn vertical_movement_keeps_visual_column_across_tabs_and_wide_chars() {
    let mut ed = editor("abcdefgh\n\tx\n日本語");
    ed.move_end(); // vcol 8
    ed.move_up();
    ed.move_down();
    assert_eq!(ed.cursor(), pos(1, 2), "tab (4) + x (1): end of line");
    ed.move_up();
    ed.move_home();
    for _ in 0..4 {
        ed.move_right(); // vcol 4
    }
    ed.move_down();
    assert_eq!(ed.cursor(), pos(1, 1), "just after the tab");
    ed.move_down();
    assert_eq!(ed.cursor(), pos(2, 2), "vcol 4 = after two wide chars");
}

#[test]
fn horizontal_movement_wraps_lines() {
    let mut ed = editor("ab\ncd");
    ed.move_end();
    ed.move_right();
    assert_eq!(ed.cursor(), pos(1, 0));
    ed.move_left();
    assert_eq!(ed.cursor(), pos(0, 2));
}

#[test]
fn scroll_follows_cursor() {
    let text = (0..100)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut ed = editor(&text);
    ed.prepare_view(10, 10);
    ed.page_down();
    ed.page_down();
    ed.prepare_view(10, 10);
    assert_eq!(ed.cursor().line, 20);
    assert_eq!(ed.scroll_line(), 11);
    ed.page_up();
    ed.page_up();
    ed.page_up();
    ed.prepare_view(10, 10);
    assert_eq!(ed.cursor().line, 0);
    assert_eq!(ed.scroll_line(), 0);
}

#[test]
fn scrolling_beyond_the_last_line_can_be_turned_off() {
    let text = (0..30)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut ed = editor(&text);
    ed.prepare_view(10, 10);
    ed.scroll_wheel(20);
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), 29, "the last line at the top");
    crate::settings::apply(crate::settings::Settings {
        scroll_beyond_last_line: false,
        ..Default::default()
    });
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), 20, "the last line at the bottom");
    ed.move_doc_end();
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), 20);
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn lines_around_the_cursor_stay_in_view() {
    let text = (0..100)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    crate::settings::apply(crate::settings::Settings {
        cursor_surrounding_lines: 3,
        ..Default::default()
    });
    let mut ed = editor(&text);
    ed.prepare_view(10, 10);
    for _ in 0..7 {
        ed.move_down();
    }
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), 1, "three lines under line 7");
    ed.go_to(50, 0);
    ed.prepare_view(10, 10);
    ed.move_up();
    ed.move_up();
    ed.move_up();
    ed.prepare_view(10, 10);
    let top = ed.scroll_line();
    assert_eq!(top, ed.cursor().line - 3, "three lines over it");
    // A click near the edge doesn't scroll.
    ed.click(9, 0, false);
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), top);
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn wheel_scrolls_without_moving_cursor() {
    let text = (0..100)
        .map(|i| i.to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let mut ed = editor(&text);
    ed.prepare_view(10, 10);
    ed.scroll_wheel(2);
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_line(), 6);
    assert_eq!(ed.cursor(), pos(0, 0));
    ed.scroll_wheel(-5);
    assert_eq!(ed.scroll_line(), 0);

    crate::settings::apply(crate::settings::Settings {
        wheel_sensitivity: 50,
        ..Default::default()
    });
    ed.scroll_wheel(2);
    assert_eq!(ed.scroll_line(), 4, "two lines a notch");
    crate::settings::apply(crate::settings::Settings::default());
}

#[test]
fn the_sideways_wheel_scrolls_without_moving_the_cursor() {
    let mut ed = editor(&format!("{}\nshort\n", "x".repeat(30)));
    ed.prepare_view(10, 10);
    ed.scroll_sideways(6, None);
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_vcol(), 6);
    assert_eq!(ed.cursor(), pos(0, 0));
    assert_eq!(ed.cell_of(0, 0), None, "the cursor's cell is off the view");
    ed.scroll_sideways(60, None);
    assert_eq!(ed.scroll_vcol(), 21, "to the end of the widest line");
    // A move scrolls back to the cursor.
    ed.move_right();
    ed.prepare_view(10, 10);
    assert_eq!(ed.scroll_vcol(), 1);
    // Nothing to the side when wrapped.
    ed.set_wrap(Some(usize::MAX));
    ed.prepare_view(10, 10);
    ed.scroll_sideways(6, None);
    assert_eq!(ed.scroll_vcol(), 0);
}

#[test]
fn click_maps_cells_to_chars() {
    let mut ed = editor("a\tb\n日本");
    ed.prepare_view(20, 5);
    ed.click(0, 4, false);
    assert_eq!(ed.cursor(), pos(0, 2), "cell 4 is b, after the tab");
    ed.click(1, 3, false);
    assert_eq!(ed.cursor(), pos(1, 2), "right half of 本");
    ed.click(9, 0, false);
    assert_eq!(ed.cursor(), pos(1, 0), "below the last line");
}

#[test]
fn changes_stage_and_revert_one_at_a_time() {
    // b changed, d added; base is CRLF without a final break.
    let base = "a\r\nb\r\nc\r\ne";
    let mut ed = editor("a\r\nB\r\nc\r\nd\r\ne");
    ed.set_git_base(Some(base.into()));
    assert_eq!(ed.change_hunks().len(), 2);

    ed.go_to(1, 0);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\r\nB\r\nc\r\ne",
        "only the change at the cursor"
    );
    ed.go_to(3, 0);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\r\nb\r\nc\r\nd\r\ne"
    );

    // A selection over both takes both.
    ed.go_to(0, 0);
    ed.motion(true, Editor::move_doc_end);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\r\nB\r\nc\r\nd\r\ne"
    );

    ed.clear_selection();
    ed.go_to(3, 0);
    assert!(ed.revert_chosen(ed.chosen_changes()));
    assert_eq!(ed.buffer.contents(), "a\r\nB\r\nc\r\ne");
    ed.go_to(0, 0);
    ed.motion(true, Editor::move_doc_end);
    assert!(ed.revert_chosen(ed.chosen_changes()));
    ed.clear_selection();
    assert_eq!(ed.buffer.contents(), base);
    assert!(ed.change_hunks().is_empty());
    ed.undo();
    assert_eq!(
        ed.buffer.contents(),
        "a\r\nB\r\nc\r\ne",
        "one step of undo each"
    );
}

#[test]
fn selected_lines_of_a_change_stage_and_revert_alone() {
    // One change: b and c rewritten, x and y added after them.
    let base = "a\nb\nc\nd\n";
    let mut ed = editor("a\nB\nC\nx\ny\nd\n");
    ed.set_git_base(Some(base.into()));
    assert_eq!(ed.change_hunks().len(), 1);
    // C alone: it takes c's place, B stays b.
    ed.go_to(2, 0);
    ed.motion(true, Editor::move_end);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\nb\nC\nd\n"
    );
    // x and y, chosen as whole lines (ending at d's start leaves d out).
    ed.clear_selection();
    ed.go_to(3, 0);
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_down);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\nb\nc\nx\ny\nd\n"
    );
    // Reverting B alone: b back, the rest as edited.
    ed.clear_selection();
    ed.go_to(1, 0);
    ed.motion(true, Editor::move_end);
    assert!(ed.revert_chosen(ed.chosen_changes()));
    assert_eq!(ed.buffer.contents(), "a\nb\nC\nx\ny\nd\n");

    // Removed lines past a change's new ones go with its last; a removal
    // alone, with the line it is at.
    let mut ed = editor("a\nB\nd\n");
    ed.set_git_base(Some("a\nb\nc\nd\n".into()));
    ed.go_to(1, 0);
    ed.motion(true, Editor::move_end);
    assert_eq!(
        ed.base_with_chosen(ed.chosen_changes()).unwrap(),
        "a\nB\nd\n"
    );
    let mut ed = editor("a\nd\n");
    ed.set_git_base(Some("a\nb\nc\nd\n".into()));
    ed.go_to(1, 0);
    ed.motion(true, Editor::move_end);
    assert_eq!(ed.base_with_chosen(ed.chosen_changes()).unwrap(), "a\nd\n");
    // Lines added after a last line without a break: it gets one.
    let mut ed = editor("a\nb\n");
    ed.set_git_base(Some("a".into()));
    ed.go_to(1, 0);
    ed.motion(true, Editor::move_end);
    assert_eq!(ed.base_with_chosen(ed.chosen_changes()).unwrap(), "a\nb\n");
}

#[test]
fn markers_follow_edits() {
    let mut ed = editor("a\nb\n");
    assert!(ed.line_markers().is_empty(), "untracked: no markers");
    ed.set_git_base(Some("a\nb\n".into()));
    assert_eq!(ed.line_markers(), [None, None, None]);
    ed.move_down();
    ed.insert_char('!');
    assert_eq!(ed.line_markers(), [None, Some(LineMarker::Modified), None]);
}

#[test]
fn document_start_and_end() {
    let mut ed = editor("ab\ncd\nlast");
    ed.move_doc_end();
    assert_eq!((ed.cursor().line, ed.cursor().col), (2, 4));
    ed.move_doc_start();
    assert_eq!((ed.cursor().line, ed.cursor().col), (0, 0));
}

#[test]
fn undo_and_redo_restore_text_cursor_and_saved_state() {
    let mut ed = editor("ab\ncd");
    ed.move_end();
    for c in "xy".chars() {
        ed.insert_char(c);
    }
    ed.insert_newline();
    ed.insert_char('z');
    assert_eq!(ed.buffer.text(), "abxy\nz\ncd");
    assert!(ed.buffer.is_dirty());

    assert!(ed.undo(), "z");
    assert!(ed.undo(), "the newline");
    assert_eq!(ed.buffer.text(), "abxy\ncd");
    assert_eq!(ed.cursor(), pos(0, 4));
    assert!(ed.undo(), "xy, typed as one run");
    assert_eq!(ed.buffer.text(), "ab\ncd");
    assert_eq!(ed.cursor(), pos(0, 2));
    assert!(!ed.buffer.is_dirty(), "back to the opened text");
    assert!(!ed.undo());

    assert!(ed.redo());
    assert_eq!(ed.buffer.text(), "abxy\ncd");
    assert_eq!(ed.cursor(), pos(0, 4));
    assert!(ed.buffer.is_dirty());
}

#[test]
fn undo_joins_and_deletions() {
    let mut ed = editor("ab\ncd");
    ed.move_down();
    ed.backspace(); // joins the lines
    ed.backspace();
    assert_eq!(ed.buffer.text(), "acd");
    ed.undo();
    assert_eq!(ed.buffer.text(), "ab\ncd");
    assert_eq!(ed.cursor(), pos(1, 0));

    ed.move_doc_start();
    ed.delete();
    ed.delete();
    assert_eq!(ed.buffer.text(), "\ncd");
    ed.undo();
    assert_eq!(ed.buffer.text(), "ab\ncd");
    ed.redo();
    assert_eq!(ed.buffer.text(), "\ncd");
}

#[test]
fn line_ending_conversion_undoes_exactly() {
    // Mixed endings survive convert and undo.
    let mut ed = editor("a\r\nb\nc");
    ed.set_line_ending(LineEnding::Lf);
    assert_eq!(ed.buffer.text(), "a\nb\nc");
    ed.undo();
    assert_eq!(ed.buffer.text(), "a\r\nb\nc");
    assert_eq!(ed.buffer.line_ending(), LineEnding::Crlf);
    ed.redo();
    assert_eq!(ed.buffer.line_ending(), LineEnding::Lf);
}

#[test]
fn line_ending_conversion_keeps_bookmarks_and_breakpoints_on_their_lines() {
    let mut ed = editor("a\nb\nc\nd\n");
    ed.prepare_view(80, 24);
    ed.cursor.line = 3;
    ed.toggle_bookmark();
    ed.toggle_breakpoint();
    let lines = |ed: &Editor| {
        let breakpoints: Vec<usize> = ed.breakpoints().iter().map(|b| b.line).collect();
        (ed.bookmarks().to_vec(), breakpoints)
    };
    // An edit not yet followed, made before the conversion.
    ed.cursor.line = 0;
    ed.insert_char('x');
    ed.set_line_ending(LineEnding::Crlf);
    ed.prepare_view(80, 24);
    ed.insert_char('y');
    ed.prepare_view(80, 24);
    assert_eq!(lines(&ed), (vec![3], vec![3]), "after an edit above");
    ed.undo();
    ed.undo();
    ed.prepare_view(80, 24);
    assert_eq!(ed.buffer.text(), "xa\nb\nc\nd\n");
    assert_eq!(
        lines(&ed),
        (vec![3], vec![3]),
        "after undoing the conversion"
    );
    ed.redo();
    ed.prepare_view(80, 24);
    ed.cursor.line = 1;
    ed.cursor.col = 0;
    ed.insert_newline();
    ed.prepare_view(80, 24);
    assert_eq!(
        lines(&ed),
        (vec![4], vec![4]),
        "after redoing it and an edit"
    );
}

#[test]
fn shift_moves_select_and_plain_moves_collapse() {
    let mut ed = editor("hello world");
    ed.right(true);
    ed.right(true);
    assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 2))));
    assert_eq!(ed.selected_chars(), 2);
    ed.left(false);
    assert_eq!(
        (ed.selection(), ed.cursor()),
        (None, pos(0, 0)),
        "collapses to the start"
    );
    ed.motion(true, Editor::move_end);
    ed.right(false);
    assert_eq!(
        (ed.selection(), ed.cursor()),
        (None, pos(0, 11)),
        "collapses to the end"
    );
    ed.motion(true, Editor::move_home);
    ed.motion(false, Editor::move_end);
    assert_eq!(ed.selection(), None, "a plain move drops it");
}

#[test]
fn typing_replaces_the_selection_in_one_undo_step() {
    let mut ed = editor("hello world");
    ed.select_word();
    assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 5))));
    for c in "bye".chars() {
        ed.insert_char(c);
    }
    assert_eq!(ed.buffer.text(), "bye world");
    ed.undo();
    assert_eq!(
        ed.buffer.text(),
        "hello world",
        "the replacement and the typing after it"
    );
    ed.select_all();
    ed.backspace();
    assert_eq!(ed.buffer.text(), "");
    ed.undo();
    assert_eq!(ed.buffer.text(), "hello world");
}

#[test]
fn words_lines_and_clicks() {
    let mut ed = editor("let x = a.b;\nnext");
    ed.click(0, 9, false);
    ed.select_word();
    assert_eq!(
        ed.selection(),
        Some((pos(0, 9), pos(0, 10))),
        "punctuation run"
    );
    ed.click(0, 1, false);
    ed.select_line();
    assert_eq!(
        ed.selection(),
        Some((pos(0, 0), pos(1, 0))),
        "with its line break"
    );
    ed.click(0, 2, false);
    ed.click(1, 2, true);
    assert_eq!(
        ed.selection(),
        Some((pos(0, 2), pos(1, 2))),
        "drag or Shift+click"
    );
}

#[test]
fn tab_indents_and_shift_tab_outdents_selected_lines() {
    let mut ed = editor("a\n\nb\nc");
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_end);
    ed.indent();
    assert_eq!(
        ed.buffer.text(),
        "\ta\n\n\tb\nc",
        "empty lines are left alone"
    );
    assert_eq!(
        ed.selection(),
        Some((pos(0, 0), pos(2, 2))),
        "still selected"
    );
    ed.outdent();
    assert_eq!(ed.buffer.text(), "a\n\nb\nc");
    ed.undo();
    assert_eq!(ed.buffer.text(), "\ta\n\n\tb\nc");
    ed.undo();
    assert_eq!(ed.buffer.text(), "a\n\nb\nc");

    // Spaces up to a tab's width count; no selection: the cursor's line.
    let mut ed = editor("      x");
    ed.outdent();
    assert_eq!(ed.buffer.text(), "  x");
    // Tab replaces a single-line selection.
    let mut ed = editor("abc");
    ed.right(true);
    ed.indent();
    assert_eq!(ed.buffer.text(), "\tbc");
}

#[test]
fn copy_cut_and_paste_a_selection() {
    let mut ed = editor("hello world");
    ed.select_word();
    assert_eq!(
        ed.copy(),
        Clip {
            text: "hello".into(),
            linewise: false
        }
    );
    let clip = ed.cut();
    assert_eq!(ed.buffer.text(), " world");
    ed.motion(false, Editor::move_end);
    ed.paste(&clip);
    assert_eq!(ed.buffer.text(), " worldhello");
    assert_eq!(ed.cursor(), pos(0, 11));
    ed.undo();
    assert_eq!(ed.buffer.text(), " world", "a paste is one step");
}

#[test]
fn without_a_selection_whole_lines_are_copied_and_pasted_above() {
    let mut ed = editor("one\ntwo\nthree");
    ed.move_right();
    let clip = ed.copy();
    assert_eq!(
        clip,
        Clip {
            text: "one\n".into(),
            linewise: true
        }
    );
    ed.motion(false, Editor::move_down);
    ed.paste(&clip);
    assert_eq!(ed.buffer.text(), "one\none\ntwo\nthree");
    assert_eq!(ed.cursor(), pos(2, 1), "still on two, same column");

    // Cutting the last line takes the break before.
    ed.motion(false, Editor::move_doc_end);
    let clip = ed.cut();
    assert_eq!(clip.text, "three\n");
    assert_eq!(ed.buffer.text(), "one\none\ntwo");
    assert_eq!(ed.cursor().line, 2);
    ed.undo();
    assert_eq!(ed.buffer.text(), "one\none\ntwo\nthree");
}

#[test]
fn a_line_cut_with_an_empty_selection_leaves_none() {
    let mut ed = editor("one\ntwo\nthree");
    ed.motion(false, Editor::move_doc_end);
    // Shift+Left, Shift+Right: an anchor where the cursor is.
    ed.motion(true, Editor::move_left);
    ed.motion(true, Editor::move_right);
    ed.cut();
    assert_eq!(ed.buffer.text(), "one\ntwo");
    assert_eq!(ed.invalid_position(), None);
    ed.insert_char('x');
    assert_eq!(ed.buffer.text(), "one\ntwox");
}

#[test]
fn pasted_line_breaks_take_the_files_own() {
    let mut ed = editor("a\r\nb");
    ed.paste(&Clip {
        text: "x\ny\r\n".into(),
        linewise: false,
    });
    assert_eq!(ed.buffer.text(), "x\r\ny\r\na\r\nb");
    assert_eq!(ed.cursor(), pos(2, 0));
}

#[test]
fn word_moves_stop_at_word_and_punctuation_runs() {
    let mut ed = editor("let x = a.b;\nnext");
    let mut stops = Vec::new();
    for _ in 0..8 {
        ed.move_word_right();
        stops.push(ed.cursor());
    }
    assert_eq!(
        stops,
        [
            pos(0, 3),
            pos(0, 5),
            pos(0, 7),
            pos(0, 9),
            pos(0, 10),
            pos(0, 11),
            pos(0, 12),
            pos(1, 0)
        ]
    );
    let mut stops = Vec::new();
    for _ in 0..4 {
        ed.move_word_left();
        stops.push(ed.cursor());
    }
    assert_eq!(stops, [pos(0, 12), pos(0, 11), pos(0, 10), pos(0, 9)]);
}

#[test]
fn word_deletes_and_shift_selects() {
    let mut ed = editor("foo bar baz");
    ed.motion(false, Editor::move_end);
    ed.delete_word_left();
    assert_eq!(ed.buffer.text(), "foo bar ");
    ed.delete_word_left();
    assert_eq!(ed.buffer.text(), "foo ", "spaces and the word before them");
    ed.undo();
    assert_eq!(
        ed.buffer.text(),
        "foo bar baz",
        "one step, as a run of Backspace"
    );

    ed.motion(false, Editor::move_home);
    ed.delete_word_right();
    assert_eq!(ed.buffer.text(), " bar baz");
    ed.motion(true, Editor::move_word_right);
    assert_eq!(ed.selection(), Some((pos(0, 0), pos(0, 4))));

    // At a line's edge the break goes.
    let mut ed = editor("ab\ncd");
    ed.motion(false, Editor::move_down);
    ed.delete_word_left();
    assert_eq!(ed.buffer.text(), "abcd");
}

#[test]
fn alt_arrows_move_and_copy_lines() {
    let mut ed = editor("a\nb\nc\nd");
    ed.motion(false, Editor::move_down);
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_end);
    ed.move_lines(true);
    assert_eq!(ed.buffer.text(), "b\nc\na\nd");
    assert_eq!(
        ed.selection(),
        Some((pos(0, 0), pos(1, 1))),
        "the selection moves along"
    );
    ed.move_lines(true);
    assert_eq!(ed.buffer.text(), "b\nc\na\nd", "nothing above");
    ed.move_lines(false);
    ed.move_lines(false);
    assert_eq!(ed.buffer.text(), "a\nd\nb\nc");
    ed.undo();
    ed.undo();
    ed.undo();
    assert_eq!(ed.buffer.text(), "a\nb\nc\nd");

    let mut ed = editor("x\ny");
    ed.right(false);
    ed.copy_lines(true);
    assert_eq!(ed.buffer.text(), "x\nx\ny");
    assert_eq!(ed.cursor(), pos(1, 1), "on the copy below");
    ed.copy_lines(false);
    assert_eq!(ed.buffer.text(), "x\nx\nx\ny");
    assert_eq!(ed.cursor(), pos(1, 1), "on the copy above");
}

#[test]
fn delete_lines_and_insert_lines() {
    let mut ed = editor("one\n  two\nthree");
    ed.motion(false, Editor::move_down);
    ed.motion(false, Editor::move_end);
    ed.insert_line(true);
    assert_eq!(
        ed.buffer.text(),
        "one\n  two\n  \nthree",
        "keeps the indentation"
    );
    assert_eq!(ed.cursor(), pos(2, 2));
    ed.insert_line(false);
    assert_eq!(ed.buffer.text(), "one\n  two\n  \n  \nthree");
    assert_eq!(ed.cursor(), pos(2, 2));
    ed.undo();
    ed.undo();
    ed.delete_lines();
    assert_eq!(ed.buffer.text(), "one\nthree");
    ed.motion(false, Editor::move_doc_end);
    ed.delete_lines();
    assert_eq!(
        ed.buffer.text(),
        "one",
        "the last line takes the break before"
    );
    ed.delete_lines();
    assert_eq!(ed.buffer.text(), "");
    ed.undo();
    ed.undo();
    ed.undo();
    assert_eq!(ed.buffer.text(), "one\n  two\nthree");
}

#[test]
fn ctrl_slash_toggles_line_and_block_comments() {
    let mut ed = editor("fn a() {\n    x;\n\n    // y;\n}");
    ed.comment = Some(Comment::Line("//"));
    ed.motion(false, Editor::move_down);
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_down);
    ed.motion(true, Editor::move_end);
    ed.toggle_comment();
    assert_eq!(
        ed.buffer.text(),
        "fn a() {\n    // x;\n\n    // // y;\n}",
        "not all commented: all get one, blank lines none"
    );
    ed.toggle_comment();
    assert_eq!(ed.buffer.text(), "fn a() {\n    x;\n\n    // y;\n}");
    ed.clear_selection();
    ed.toggle_comment();
    assert_eq!(
        ed.buffer.text(),
        "fn a() {\n    x;\n\n    y;\n}",
        "the cursor's line"
    );
    ed.undo();
    assert_eq!(ed.buffer.text(), "fn a() {\n    x;\n\n    // y;\n}");

    let mut ed = editor("  <p>hi</p>");
    ed.comment = Some(Comment::Block("<!--", "-->"));
    ed.toggle_comment();
    assert_eq!(ed.buffer.text(), "  <!-- <p>hi</p> -->");
    ed.toggle_comment();
    assert_eq!(ed.buffer.text(), "  <p>hi</p>");

    let ed = Editor::new(Buffer::from_str(""));
    assert_eq!(ed.comment, None, "plain text has no marker");
}

#[test]
fn enter_keeps_indentation_and_indents_after_brackets() {
    let mut ed = editor("    x");
    ed.motion(false, Editor::move_end);
    ed.insert_newline();
    assert_eq!(ed.buffer.text(), "    x\n    ");
    assert_eq!(ed.cursor(), pos(1, 4));

    let mut ed = editor("\tfn a() {}");
    ed.motion(false, Editor::move_end);
    ed.left(false);
    ed.insert_newline();
    assert_eq!(ed.buffer.text(), "\tfn a() {\n\t\t\n\t}", "between a pair");
    assert_eq!(ed.cursor(), pos(1, 2));
    ed.undo();
    assert_eq!(ed.buffer.text(), "\tfn a() {}", "one step");

    // Trailing spaces go; spaces-indented files get spaces.
    let mut ed = editor("if x {   y\n  z");
    ed.click(0, 6, false);
    ed.insert_newline();
    assert_eq!(ed.buffer.text(), "if x {\n    y\n  z");
}

#[test]
fn closing_bracket_outdents_to_its_opener() {
    let mut ed = editor("\tfoo(\n\t\ta,\n\t\t");
    ed.motion(false, Editor::move_doc_end);
    ed.insert_char(')');
    assert_eq!(ed.buffer.text(), "\tfoo(\n\t\ta,\n\t)");
    assert_eq!(ed.cursor(), pos(2, 2));
    ed.insert_char(';');
    ed.undo();
    assert_eq!(ed.buffer.text(), "\tfoo(\n\t\ta,\n\t\t", "typing, one step");

    // Not first on the line: as typed.
    let mut ed = editor("{\n\tx");
    ed.motion(false, Editor::move_doc_end);
    ed.insert_char('}');
    assert_eq!(ed.buffer.text(), "{\n\tx}");
}

#[test]
fn brackets_and_quotes_close_themselves() {
    let mut ed = editor("");
    for c in "f(\"a\")".chars() {
        ed.insert_char(c);
    }
    assert_eq!(
        ed.buffer.text(),
        "f(\"a\")",
        "the closing ones are stepped over"
    );
    assert_eq!(ed.cursor(), pos(0, 6));

    // Not before text, nor a quote after a word.
    let mut ed = editor("x");
    ed.insert_char('(');
    assert_eq!(ed.buffer.text(), "(x");
    let mut ed = editor("");
    ed.insert_char('a');
    ed.insert_char('"');
    assert_eq!(ed.buffer.text(), "a\"");

    // Backspace in an empty pair deletes both.
    let mut ed = editor("");
    ed.insert_char('[');
    ed.backspace();
    assert_eq!(ed.buffer.text(), "");
}

#[test]
fn auto_closing_follows_its_settings() {
    let typed = |brackets: &str, quotes: &str, text: &str, typing: &str| {
        crate::settings::apply(crate::settings::Settings {
            auto_closing_brackets: brackets.into(),
            auto_closing_quotes: quotes.into(),
            ..Default::default()
        });
        let mut ed = editor(text);
        for c in typing.chars() {
            ed.insert_char(c);
        }
        let text = ed.buffer.text();
        crate::settings::apply(crate::settings::Settings::default());
        text
    };
    assert_eq!(
        typed("always", "always", "x", "("),
        "()x",
        "before text too"
    );
    assert_eq!(typed("always", "always", "", "a\""), "a\"\"");
    assert_eq!(typed("beforeWhitespace", "never", ")", "("), "()");
    assert_eq!(typed("beforeWhitespace", "never", " ", "("), "() ");
    assert_eq!(typed("never", "never", "", "(\""), "(\"");
    // Never: a closer already there isn't stepped over.
    assert_eq!(typed("never", "never", ")", ")"), "))");
    assert_eq!(typed("never", "languageDefined", "", "[\"\""), "[\"\"");
}

#[test]
fn single_quotes_pair_by_language_and_selections_get_wrapped() {
    let mut ed = editor("");
    ed.insert_char('\'');
    assert_eq!(ed.buffer.text(), "'", "plain text: an apostrophe");
    let mut ed = editor("");
    ed.comment = Some(Comment::Line("#"));
    ed.insert_char('\'');
    assert_eq!(ed.buffer.text(), "''");

    let mut ed = editor("ab cd");
    ed.select_word();
    ed.insert_char('(');
    assert_eq!(ed.buffer.text(), "(ab) cd");
    assert_eq!(
        ed.selection(),
        Some((pos(0, 1), pos(0, 3))),
        "still selected"
    );
    ed.insert_char('"');
    assert_eq!(ed.buffer.text(), "(\"ab\") cd");
    ed.undo();
    ed.undo();
    assert_eq!(ed.buffer.text(), "ab cd");
}

#[test]
fn the_word_at_the_cursor_is_found_as_a_whole_word() {
    let mut ed = editor("let ab = ab_c + ab;\nab(cab, ab)");
    ed.click(0, 5, false);
    assert_eq!(
        ed.word_occurrences(0..usize::MAX),
        [4..6, 16..18, 20..22, 28..30]
    );
    ed.click(0, 7, false);
    assert!(
        ed.word_occurrences(0..usize::MAX).is_empty(),
        "not in a word"
    );
    ed.click(0, 6, false);
    assert_eq!(ed.word_occurrences(0..usize::MAX).len(), 4, "at its end");
    ed.motion(true, Editor::move_left);
    assert!(
        ed.word_occurrences(0..usize::MAX).is_empty(),
        "not with a selection"
    );
    ed.click(0, 5, false);
    assert_eq!(
        ed.word_occurrences(1..2),
        [20..22, 28..30],
        "the lines asked"
    );
    assert_eq!(ed.word_occurrences(0..1), [4..6, 16..18]);
    assert!(ed.word_occurrences(2..9).is_empty(), "past the end");
}

#[test]
fn indent_guides_run_through_blank_lines() {
    let mut ed = editor("fn a() {\n\tif x {\n\n\t\ty();\n\t}\n  \n}");
    let indents: Vec<usize> = (0..7).map(|l| ed.guide_indent(l)).collect();
    assert_eq!(
        indents,
        [0, 4, 8, 8, 4, 4, 0],
        "blank lines: in their block"
    );
    ed.click(3, 0, false);
    assert_eq!(ed.active_guide(), Some((4, 2..=3)), "the innermost block");
    ed.click(1, 0, false);
    assert_eq!(
        ed.active_guide(),
        Some((4, 2..=3)),
        "a line opening a block: its block"
    );
    ed.click(0, 0, false);
    assert_eq!(ed.active_guide(), Some((0, 1..=5)));
    ed.click(6, 0, false);
    assert_eq!(ed.active_guide(), None);
}

#[test]
fn brackets_pair_up_and_go_to_bracket_jumps() {
    let mut ed = editor("fn a(b: [u8]) {\n    x(1);\n}");
    ed.motion(false, Editor::move_end);
    assert_eq!(
        ed.bracket_pair(),
        Some((pos(0, 14), pos(2, 0))),
        "the brace before"
    );
    ed.go_to_bracket();
    assert_eq!(ed.cursor(), pos(2, 0));
    ed.go_to_bracket();
    assert_eq!(ed.cursor(), pos(0, 14), "and back");
    ed.click(0, 4, false);
    assert_eq!(
        ed.bracket_pair(),
        Some((pos(0, 4), pos(0, 12))),
        "the paren after"
    );
    ed.click(1, 6, false);
    assert_eq!(ed.enclosing_pair(), Some((pos(1, 5), pos(1, 7))));
    ed.click(1, 2, false);
    assert_eq!(ed.bracket_pair(), None);
    assert_eq!(ed.enclosing_pair(), Some((pos(0, 14), pos(2, 0))));
    ed.go_to_bracket();
    assert_eq!(
        ed.cursor(),
        pos(2, 0),
        "away from brackets: the closing one"
    );
    let mut ed = editor("a](b)");
    ed.go_to(0, 2);
    assert_eq!(
        ed.bracket_pair(),
        Some((pos(0, 2), pos(0, 4))),
        "an unmatched one before gives way"
    );
}

#[test]
fn brackets_in_strings_do_not_count() {
    let mut ed = Editor::new(Buffer::from_str("f(\")\", x)"));
    ed.highlighter = Highlighter::new(Some(std::path::Path::new("a.rs")), "");
    ed.highlight(10, Instant::now() + std::time::Duration::from_secs(5));
    ed.click(0, 2, false);
    assert_eq!(
        ed.bracket_pair(),
        Some((pos(0, 1), pos(0, 8))),
        "not the one in quotes"
    );
}

#[test]
fn brackets_are_found_in_lines_edited_since_highlighting() {
    // Highlighting learns of edits as the editor is drawn: before then, the
    // edited lines' brackets it found are out of date.
    let mut ed = Editor::new(Buffer::from_str("fn a() {\n    call(one(two), three);\n}"));
    ed.highlighter = Highlighter::new(Some(std::path::Path::new("a.rs")), "");
    ed.highlight(10, Instant::now() + std::time::Duration::from_secs(5));
    ed.click(1, 0, false);
    ed.cut();
    assert_eq!(ed.buffer.text(), "fn a() {\n}");
    ed.click(1, 0, false);
    ed.go_to_bracket();
    assert_eq!(ed.cursor(), pos(0, 7));
    ed.fold_all();
}

#[test]
fn lines_selected_to_the_last_empty_line_move_down_within_the_text() {
    let mut ed = editor("a\nb\n");
    ed.motion(true, Editor::move_doc_end);
    assert_eq!(ed.selection(), Some((pos(0, 0), pos(2, 0))));
    ed.move_lines(false);
    assert_eq!(ed.buffer.text(), "\na\nb");
    assert_eq!(ed.invalid_position(), None);
    assert_eq!(ed.selection(), Some((pos(1, 0), pos(2, 1))));
    ed.insert_char('x');
    assert_eq!(ed.buffer.text(), "\nx");
}

#[test]
fn a_big_file_s_markers_follow_edits_then_settle_to_a_whole_diff() {
    use crate::git::LineMarker;
    let base: String = (0..20_000).map(|i| format!("line {i}\n")).collect();
    let mut ed = editor(&base);
    ed.set_git_base(Some(base.clone()));
    assert!(ed.line_markers().iter().all(Option::is_none));
    assert_eq!(ed.markers_wait(), None, "diffed whole");
    // Followed after an edit, far into the file.
    ed.go_to(15_000, 0);
    ed.insert_char('x');
    assert_eq!(ed.line_markers()[15_000], Some(LineMarker::Modified));
    assert!(ed.markers_wait().is_some());
    ed.go_to(100, 0);
    ed.insert_newline();
    let followed = ed.line_markers().to_vec();
    assert_eq!(followed[100], Some(LineMarker::Added));
    assert_eq!(followed[15_001], Some(LineMarker::Modified));
    // Settled: a whole diff, the same here.
    ed.settle_markers();
    assert_eq!(ed.markers_wait(), None);
    let whole = crate::git::line_markers(&base, &ed.buffer.text(), ed.buffer.len_lines());
    assert_eq!(ed.line_markers(), whole);
    assert_eq!(followed, whole);
}

#[test]
fn reload_takes_the_disk_text_as_one_undo_step() {
    let dir = std::env::temp_dir().join(format!("vcrust-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.txt");
    std::fs::write(&path, "one\ntwo\nthree\n").unwrap();
    let mut ed = Editor::new(Buffer::open(&path).unwrap());
    ed.motion(false, Editor::move_doc_end);
    std::fs::write(&path, "one\n2\n").unwrap();
    ed.reload().unwrap();
    assert_eq!(ed.buffer.text(), "one\n2\n");
    assert!(!ed.buffer.is_dirty());
    assert_eq!(ed.cursor(), pos(2, 0), "clamped into the shorter text");
    ed.undo();
    assert_eq!(ed.buffer.text(), "one\ntwo\nthree\n");
    assert!(
        ed.buffer.is_dirty(),
        "the text before differs from the file"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_reload_past_the_large_file_limit_makes_it_read_only_and_back() {
    let dir = std::env::temp_dir().join(format!("vcrust-reload-large-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.rs");
    std::fs::write(&path, "fn a() {}\n").unwrap();
    let mut ed = Editor::new(Buffer::open(&path).unwrap());
    assert!(!ed.buffer.is_large());
    assert_eq!(ed.highlighter.syntax_name(), Some("Rust"));
    // Grown past the limit, as a log is written to: as if opened so.
    let big = "// line\n".repeat(crate::buffer::LARGE_FILE / 8 + 1);
    std::fs::write(&path, &big).unwrap();
    ed.reload().unwrap();
    assert!(ed.buffer.is_large());
    assert_eq!(ed.highlighter.syntax_name(), None);
    // Back under it: editable and highlighted again.
    std::fs::write(&path, "fn b() {}\n").unwrap();
    ed.reload().unwrap();
    assert!(!ed.buffer.is_large());
    assert_eq!(ed.highlighter.syntax_name(), Some("Rust"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_encoding_that_cannot_save_leaves_the_file_unmodified() {
    let dir = std::env::temp_dir().join(format!("vcrust-save-with-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.txt");
    std::fs::write(&path, "€\n").unwrap();
    let mut ed = Editor::new(Buffer::open(&path).unwrap());
    assert!(ed.save_with(crate::buffer::Encoding::Latin1).is_err());
    assert_eq!(ed.buffer.encoding(), crate::buffer::Encoding::Utf8);
    assert!(!ed.buffer.is_dirty());
    assert!(ed.save_with(crate::buffer::Encoding::Utf16Le).is_ok());
    assert_eq!(ed.buffer.encoding(), crate::buffer::Encoding::Utf16Le);
    assert!(!ed.buffer.is_dirty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn selection_expands_word_string_brackets_line_block_file_and_shrinks_back() {
    let text = "fn main() {\n    let x = foo(\"hello world\", bar[1]);\n    y();\n}\n";
    let mut ed = editor(text);
    ed.go_to(1, 25);
    let mut steps = Vec::new();
    while ed.expand_selection() {
        steps.push(ed.selected_text().unwrap());
    }
    assert_eq!(
        steps,
        [
            "world",
            "hello world",
            "\"hello world\"",
            "\"hello world\", bar[1]",
            "(\"hello world\", bar[1])",
            "let x = foo(\"hello world\", bar[1]);",
            "\n    let x = foo(\"hello world\", bar[1]);\n    y();\n",
            "{\n    let x = foo(\"hello world\", bar[1]);\n    y();\n}",
            "fn main() {\n    let x = foo(\"hello world\", bar[1]);\n    y();\n}",
            text,
        ]
    );
    // Shrinking retraces them, to the caret where it began.
    for want in steps.iter().rev().skip(1) {
        assert!(ed.shrink_selection());
        assert_eq!(&ed.selected_text().unwrap(), want);
    }
    assert!(ed.shrink_selection());
    assert_eq!(
        (ed.selection(), ed.cursor()),
        (None, Position { line: 1, col: 25 })
    );
    assert!(!ed.shrink_selection());

    // A selection made otherwise starts afresh: nothing to shrink to.
    ed.expand_selection();
    ed.right(true);
    assert!(!ed.shrink_selection());
}

#[test]
fn rust_chars_are_strings_but_lifetimes_are_not() {
    let mut ed = editor("fn f<'a>(s: &'a str) -> char { 'x' }\n");
    ed.set_language("Rust");
    ed.go_to(0, 33);
    ed.expand_selection();
    assert_eq!(ed.selected_text().unwrap(), "x");
    ed.expand_selection();
    assert_eq!(ed.selected_text().unwrap(), "'x'");
    ed.go_to(0, 15);
    ed.expand_selection();
    assert_eq!(ed.selected_text().unwrap(), "a");
    ed.expand_selection();
    assert_eq!(ed.selected_text().unwrap(), "s: &'a str");
}

#[test]
fn server_selection_ranges_join_the_steps() {
    let text = "a = f(b + c)\n";
    let mut ed = editor(text);
    ed.go_to(0, 6);
    let origin = ed.expand_origin();
    assert!(ed.wants_server_selection(origin));
    // `b + c` isn't one of ours; the server's `f(b + c)` call neither.
    ed.set_server_selection(ed.buffer.revision(), origin, vec![6..7, 6..11, 4..12]);
    assert!(!ed.wants_server_selection(origin));
    let mut steps = Vec::new();
    while ed.expand_selection() {
        steps.push(ed.selected_text().unwrap());
    }
    assert_eq!(
        steps,
        ["b", "b + c", "(b + c)", "f(b + c)", "a = f(b + c)", text]
    );
}

#[test]
fn saving_trims_the_blank_lines_at_the_end() {
    let dir = std::env::temp_dir().join(format!("vcrust-trim-final-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.txt");
    let saved = |text: &str, trim_whitespace: bool| {
        crate::settings::apply(crate::settings::Settings {
            trim_final_newlines: true,
            trim_trailing_whitespace: trim_whitespace,
            ..Default::default()
        });
        std::fs::write(&path, text).unwrap();
        let mut ed = Editor::new(Buffer::open(&path).unwrap());
        ed.move_doc_end();
        ed.save().unwrap();
        let after = std::fs::read_to_string(&path).unwrap();
        ed.undo();
        assert_eq!(ed.buffer.contents(), text, "one undo step");
        crate::settings::apply(crate::settings::Settings::default());
        after
    };
    assert_eq!(saved("a\n\n\n", false), "a\n");
    assert_eq!(saved("a\n \n\n", false), "a\n \n", "a space is text");
    assert_eq!(saved("a  \n \n\t\n", true), "a\n");
    assert_eq!(saved("a\n", false), "a\n");
    assert_eq!(saved("a", false), "a");
    assert_eq!(saved("\n\n", false), "\n");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn saving_trims_a_last_line_of_spaces_without_a_break_before_a_final_newline() {
    let dir = std::env::temp_dir().join(format!("vcrust-trim-last-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("a.txt");
    crate::settings::apply(crate::settings::Settings {
        trim_final_newlines: true,
        trim_trailing_whitespace: true,
        insert_final_newline: true,
        ..Default::default()
    });
    let text = "a\n\n  ";
    std::fs::write(&path, text).unwrap();
    let mut ed = Editor::new(Buffer::open(&path).unwrap());
    ed.save().unwrap();
    crate::settings::apply(crate::settings::Settings::default());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "a\n");
    ed.undo();
    assert_eq!(ed.buffer.contents(), text, "one undo step");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn blank_lines_are_enclosed_by_the_blocks_around_them() {
    let ed = editor("fn a() {\n    if x {\n        y();\n\n    }\n\n    z();\n}\n\n\nfn b() {}\n");
    assert_eq!(ed.enclosing(3), [0, 1], "blank, in the if");
    assert_eq!(ed.enclosing(5), [0], "blank, after the if");
    assert!(ed.enclosing(8).is_empty(), "blank, between functions");
    assert!(ed.enclosing(9).is_empty());
    assert_eq!(ed.enclosing(2), [0, 1], "as before for text");
    assert_eq!(ed.enclosing(6), [0], "past a closed block, still in the fn");
}

#[test]
fn carets_pasted_at_in_a_crlf_file_stay_off_its_line_breaks() {
    // Whole lines pasted above a line with two carets: the first caret's
    // place is moved by the second's paste.
    for (clip, linewise) in [
        ("a\nb\r\nc\n", true),
        ("p\nq\n", true),
        ("a\nb\r\nc", false),
    ] {
        for second in [0, 3, 5, 8] {
            let mut ed = editor("abcdefgh\r\nij\r\nkl");
            ed.click(0, 8, false);
            ed.toggle_caret_at(0, second);
            ed.paste_carets(&Clip {
                text: clip.into(),
                linewise,
            });
            assert_eq!(ed.invalid_position(), None, "{clip:?} at {second}");
        }
    }
}

#[test]
fn a_column_box_edited_since_starts_again() {
    // Ctrl+Delete at the box's line ends joins its lines: the carets stay
    // where they were, the box's lines are gone.
    let mut ed = editor("ab\ncd\nef\ngh");
    ed.click(2, 2, false);
    ed.column_select_by(-1, 0);
    ed.each_edit(EditKind::Delete, |ed, _| ed.delete_word_right());
    ed.column_select_by(1, 0);
    assert_eq!(ed.invalid_position(), None, "{:?}", ed.buffer.text());
    ed.column_select_by(1, 0);
    ed.insert_char('x');
}

#[test]
fn the_wheel_scrolls_from_lines_deleted_since_drawing() {
    // The view's top is put back in the text as it is drawn: a wheel before
    // then starts from where the text now ends.
    let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
    let mut ed = editor(&text);
    ed.set_wrap(Some(40));
    ed.prepare_view(10, 40);
    ed.scroll_wheel(5);
    ed.prepare_view(10, 40);
    assert!(ed.scroll_line() > 5, "{}", ed.scroll_line());
    ed.select_all();
    ed.insert_char('x');
    ed.scroll_wheel(-1);
    ed.scroll_wheel(1);
    assert_eq!(ed.scroll_line(), 0);
}

#[test]
fn a_lone_carriage_return_breaks_lines_for_changes_as_for_the_buffer() {
    // The buffer has four lines: `a\r`, `b\n`, `c\n` and an empty last.
    let base = "a\rb\nX\n";
    let mut ed = editor("a\rb\nc\n");
    ed.set_git_base(Some(base.into()));
    let hunks = ed.change_hunks();
    assert_eq!(hunks.len(), 1);
    assert_eq!(hunks[0].line(), 2, "c, not b");
    let markers = ed.line_markers().to_vec();
    assert_eq!(markers[1], None);
    assert!(markers[2].is_some());
    ed.go_to(2, 0);
    assert!(ed.revert_chosen(ed.chosen_changes()));
    assert_eq!(ed.buffer.contents(), base);
}

#[test]
fn overlapping_or_outlying_edits_are_left_out() {
    // A server's overlapping edits: the later one applies, the other is left
    // out, rather than the text torn or the editor brought down.
    let mut ed = editor("0123456789abcdef\n");
    ed.replace_ranges(vec![(0..10, "X".into()), (5..15, "Y".into())]);
    assert_eq!(ed.buffer.contents(), "01234Yf\n");
    // Past the end: left out; the rest applies.
    let mut ed = editor("abc\n");
    ed.replace_ranges(vec![(2..40, "Z".into()), (0..1, "A".into())]);
    assert_eq!(ed.buffer.contents(), "Abc\n");
    // Inserts at one spot, and a replacement there, still all apply.
    let mut ed = editor("ab\n");
    ed.replace_ranges(vec![
        (1..1, "1".into()),
        (1..1, "2".into()),
        (1..2, "B".into()),
    ]);
    assert_eq!(ed.buffer.contents(), "a12B\n");
    ed.undo();
    assert_eq!(ed.buffer.contents(), "ab\n");
}

#[test]
fn a_line_break_typed_as_a_char_is_enter() {
    // Typed as chars, a break used to leave the cursor past its line's end,
    // and the next key panicked.
    for brk in ['\n', '\r'] {
        let mut ed = editor("ab\n");
        ed.go_to(0, 1);
        for c in ['x', brk, 'y', brk, 'z'] {
            ed.each_edit(EditKind::Typing, |ed, _| ed.insert_char(c));
        }
        assert_eq!(ed.buffer.contents(), "ax\ny\nzb\n");
        assert_eq!(ed.invalid_position(), None);
    }
}

#[test]
fn save_as_takes_the_new_names_language() {
    let dir = std::env::temp_dir().join(format!("vcrust-save-as-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ed = editor("x = 1\n");
    ed.set_language("Rust");
    ed.save_as(dir.join("a.py")).unwrap();
    assert_eq!(ed.language(), "Python", "as it is highlighted");
    // Under the same name the language chosen stays.
    ed.set_language("Ruby");
    ed.save_as(dir.join("a.py")).unwrap();
    assert_eq!(ed.language(), "Ruby");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ctrl_d_matches_whole_words_only_from_a_word_it_picked() {
    let mut ed = editor("foo foobar foo");
    assert!(ed.add_next_match() && ed.add_next_match());
    assert_eq!(ed.selection_range(), Some(11..14), "past foobar");
    ed.collapse_carets();
    // The same text selected by hand: anywhere.
    ed.select_range(0..3);
    assert!(ed.add_next_match());
    assert_eq!(ed.selection_range(), Some(4..7));
}
