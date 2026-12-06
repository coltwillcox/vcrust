//! Display-width math: maps char columns to terminal cell columns.
//!
//! Tabs expand to the next multiple of [`tab_size`], wide chars (CJK, most
//! emoji) take two cells, combining marks take none. Control chars are shown
//! as one replacement char.

use std::sync::atomic::{AtomicUsize, Ordering};

use unicode_width::UnicodeWidthChar;

/// `editor.tabSize`: read for every tab drawn, so kept on its own.
static TAB_SIZE: AtomicUsize = AtomicUsize::new(4);

pub fn tab_size() -> usize {
    TAB_SIZE.load(Ordering::Relaxed)
}

// Settings put in force by the tests leave it alone.
#[cfg_attr(test, allow(dead_code))]
pub fn set_tab_size(size: usize) {
    TAB_SIZE.store(size.clamp(1, 16), Ordering::Relaxed);
}

/// Cells taken by `c` when it starts at visual column `vcol`.
pub fn char_width(c: char, vcol: usize) -> usize {
    if c == '\t' {
        let tab = tab_size();
        tab - vcol % tab
    } else {
        c.width().unwrap_or(1)
    }
}

/// Visual column where char column `col` starts.
pub fn vcol_of(chars: impl Iterator<Item = char>, col: usize) -> usize {
    chars
        .take(col)
        .fold(0, |vcol, c| vcol + char_width(c, vcol))
}

/// Char column whose boundary is nearest to visual column `target`. Past the
/// end of the line, returns the line length.
pub fn col_at_vcol(chars: impl Iterator<Item = char>, target: usize) -> usize {
    let mut vcol = 0;
    let mut count = 0;
    for (i, c) in chars.enumerate() {
        let width = char_width(c, vcol);
        if target < vcol + width {
            // `target` is a cell inside this char: round to the nearer edge.
            let offset = target - vcol;
            return if 2 * offset + 1 > width { i + 1 } else { i };
        }
        vcol += width;
        count = i + 1;
    }
    count
}

/// The cells of a line between visual columns `start` and `start + width`,
/// as a string ready to render. Tabs become spaces; wide chars cut by either
/// edge become spaces.
#[cfg(test)]
pub fn visible_text(chars: impl Iterator<Item = char>, start: usize, width: usize) -> String {
    visible_runs(chars.map(|c| (c, ())), start, width)
        .into_iter()
        .map(|(text, ())| text)
        .collect()
}

/// Like [`visible_text`], for chars that carry a tag (their style): returns
/// the visible text as runs of chars with equal tags.
/// A view's columns scrolled off to the left, moved `columns` (negative:
/// back): no further right than shows the end of the widest line, of
/// `widest` columns, in a view `width` wide (if already further, not
/// further still).
pub fn scroll_sideways(scroll: usize, columns: isize, widest: usize, width: usize) -> usize {
    let to = scroll.saturating_add_signed(columns);
    if columns > 0 {
        let max = (widest + 1).saturating_sub(width);
        to.min(max.max(scroll))
    } else {
        to
    }
}

pub fn visible_runs<T: Copy + PartialEq>(
    chars: impl Iterator<Item = (char, T)>,
    start: usize,
    width: usize,
) -> Vec<(String, T)> {
    let stop = start + width;
    let mut out: Vec<(String, T)> = Vec::new();
    let mut push = |tag: T, cells: &mut dyn Iterator<Item = char>| match out.last_mut() {
        Some((text, last)) if *last == tag => text.extend(cells),
        _ => out.push((cells.collect(), tag)),
    };
    let mut vcol = 0;
    for (c, tag) in chars {
        let w = char_width(c, vcol);
        let end = vcol + w;
        if vcol < start {
            if end > start {
                push(tag, &mut std::iter::repeat_n(' ', end.min(stop) - start));
            }
        } else if end > stop {
            push(
                tag,
                &mut std::iter::repeat_n(' ', stop.saturating_sub(vcol)),
            );
            break;
        } else if c == '\t' {
            push(tag, &mut std::iter::repeat_n(' ', w));
        } else if c.width().is_none() {
            push(tag, &mut std::iter::once('\u{FFFD}'));
        } else {
            push(tag, &mut std::iter::once(c));
        }
        vcol = end;
    }
    out.retain(|(text, _)| !text.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sideways_scrolls_stop_at_the_widest_line() {
        // 30 columns in a view 10 wide: 21 shows the end, and its cell.
        assert_eq!(scroll_sideways(0, 6, 30, 10), 6);
        assert_eq!(scroll_sideways(18, 6, 30, 10), 21);
        assert_eq!(scroll_sideways(3, -6, 30, 10), 0);
        assert_eq!(scroll_sideways(0, 6, 5, 10), 0, "all of it shows");
        assert_eq!(scroll_sideways(40, 6, 30, 10), 40, "not back, going on");
        assert_eq!(scroll_sideways(40, -6, 30, 10), 34);
    }

    #[test]
    fn tabs_expand_to_tab_stops() {
        assert_eq!(vcol_of("\tx".chars(), 1), 4);
        assert_eq!(vcol_of("ab\tx".chars(), 3), 4);
        assert_eq!(vcol_of("abcd\tx".chars(), 5), 8);
    }

    #[test]
    fn wide_and_zero_width_chars() {
        assert_eq!(vcol_of("日本x".chars(), 2), 4);
        assert_eq!(vcol_of("e\u{301}x".chars(), 2), 1, "combining mark");
    }

    #[test]
    fn col_at_vcol_rounds_to_nearest_boundary() {
        let line = "a日\tb"; // a: 0, 日: 1-2, tab: 3, b: 4
        assert_eq!(col_at_vcol(line.chars(), 0), 0);
        assert_eq!(col_at_vcol(line.chars(), 1), 1);
        assert_eq!(col_at_vcol(line.chars(), 2), 2, "right half of 日");
        assert_eq!(col_at_vcol(line.chars(), 4), 3);
        assert_eq!(col_at_vcol(line.chars(), 99), 4);
    }

    #[test]
    fn visible_text_clips_and_expands() {
        assert_eq!(visible_text("\tab".chars(), 0, 10), "    ab");
        assert_eq!(visible_text("\tab".chars(), 2, 3), "  a");
        assert_eq!(visible_text("日本".chars(), 1, 3), " 本", "cut on the left");
        assert_eq!(
            visible_text("日本".chars(), 0, 3),
            "日 ",
            "cut on the right"
        );
        assert_eq!(visible_text("a\u{1}".chars(), 0, 5), "a\u{FFFD}");
    }

    #[test]
    fn visible_runs_group_equal_tags() {
        let chars = "ab\tc".chars().zip([1, 1, 2, 3]);
        assert_eq!(
            visible_runs(chars, 1, 10),
            [
                ("b".to_owned(), 1),
                ("  ".to_owned(), 2),
                ("c".to_owned(), 3)
            ]
        );
    }
}
