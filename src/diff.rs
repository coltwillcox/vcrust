//! Diff model: working tree vs. index, or index vs. `HEAD`; side by side
//! aligned, or inline.

use std::{ops::Range, path::Path, time::Instant};

use gix::diff::blob::{Algorithm, Diff, InternedInput, TokenSource};

use crate::{buffer::Buffer, editor::Editor, syntax::Highlighter};

/// What a diff tab compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiffKind {
    /// Index vs. working tree; the right side is the editable file.
    WorkingTree,
    /// `HEAD` vs. index; read-only.
    Staged,
    /// A commit vs. its first parent; read-only, file needn't exist.
    Commit(gix::ObjectId),
    /// Conflicts resolved as current vs. as incoming; read-only.
    Conflicts,
}

impl DiffKind {
    /// Tab label: `main.rs (Working Tree)`, `main.rs (2776ab5)`.
    pub fn label(self) -> String {
        match self {
            Self::WorkingTree => "Working Tree".into(),
            Self::Staged => "Index".into(),
            Self::Commit(id) => id.to_hex_with_len(7).to_string(),
            Self::Conflicts => "Current ↔ Incoming".into(),
        }
    }

    /// Both sides from git: keys scroll, nothing edits.
    pub fn read_only(self) -> bool {
        !matches!(self, Self::WorkingTree)
    }
}

/// 0-based lines `old` became `new`; one is empty for pure adds or removes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

impl Hunk {
    /// Its line in the new text (for removals, the following line).
    pub fn line(&self) -> usize {
        self.new.start
    }

    /// Whether new `line` is in it (or carries a removal marker).
    pub fn touches(&self, line: usize, line_count: usize) -> bool {
        if self.new.is_empty() {
            let at = self.new.start.min(line_count.saturating_sub(1));
            line == at
        } else {
            self.new.contains(&line)
        }
    }
}

/// `text`'s lines as the buffer (and language servers) break them: at
/// `\r\n`, `\n` and a lone `\r`, each with its break. Diffs count lines so,
/// for their line numbers to be the buffer's.
pub fn split_lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let end = match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => i + 2,
            b'\r' | b'\n' => i + 1,
            _ => {
                i += 1;
                continue;
            }
        };
        lines.push(&text[start..end]);
        start = end;
        i = end;
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

/// [`split_lines`] without the breaks: what `str::lines` gives, but with a
/// lone `\r` a break too, for line numbers to be the buffer's.
pub fn unbroken_lines(text: &str) -> impl Iterator<Item = &str> {
    split_lines(text)
        .into_iter()
        .map(|line| line.trim_end_matches(['\r', '\n']))
}

/// Whether `line` ends with a break.
fn ends_broken(line: &str) -> bool {
    line.ends_with(['\n', '\r'])
}

/// A text diffed by its lines, as [`split_lines`] breaks them.
pub struct Lines<'a>(pub &'a str);

impl<'a> TokenSource for Lines<'a> {
    type Token = &'a str;
    type Tokenizer = std::vec::IntoIter<&'a str>;

    fn tokenize(&self) -> Self::Tokenizer {
        split_lines(self.0).into_iter()
    }

    fn estimate_tokens(&self) -> u32 {
        (self.0.len() / 40 + 1).min(u32::MAX as usize) as u32
    }
}

/// Line changes from `old` to `new` (histogram diff).
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    let input = InternedInput::new(Lines(old), Lines(new));
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff.hunks()
        .map(|hunk| Hunk {
            old: hunk.before.start as usize..hunk.before.end as usize,
            new: hunk.after.start as usize..hunk.after.end as usize,
        })
        .collect()
}

/// A fixed base's hunks against a text being edited, kept up to date by
/// diffing again only around what changed since the last update: the lines
/// before and after are as they were, and so are their hunks. The gutter's
/// markers of a big file, after every key.
pub struct LiveDiff {
    /// Byte starts of the base's lines, and its end.
    base_starts: Vec<usize>,
    /// The text last diffed, and its hunks.
    text: ropey::Rope,
    hunks: Vec<Hunk>,
}

impl LiveDiff {
    /// `base` against `text`, diffed whole.
    pub fn new(base: &str, text: &ropey::Rope) -> Self {
        let mut base_starts = vec![0];
        base_starts.extend(split_lines(base).iter().scan(0, |end, line| {
            *end += line.len();
            Some(*end)
        }));
        Self {
            base_starts,
            text: text.clone(),
            hunks: hunks(base, &text.to_string()),
        }
    }

    pub fn hunks(&self) -> &[Hunk] {
        &self.hunks
    }

    /// Follows `text`, against the same `base` as before.
    pub fn update(&mut self, base: &str, text: &ropey::Rope) {
        self.hunks = self
            .updated(base, text)
            .unwrap_or_else(|| hunks(base, &text.to_string()));
        self.text = text.clone();
    }

    /// The hunks for `text`, the changed lines and the hunks they touch
    /// diffed again; `None` to diff it whole.
    fn updated(&self, base: &str, text: &ropey::Rope) -> Option<Vec<Hunk>> {
        let old = &self.text;
        let (old_lines, new_lines) = (diff_line_count(old), diff_line_count(text));
        let prefix = common_bytes(old, text, false);
        let suffix =
            common_bytes(old, text, true).min(old.len_bytes().min(text.len_bytes()) - prefix);
        // Whole lines alike before and after, one spared on each side: a `\r`
        // and a `\n` after it make one break, and may be split there.
        let before = old.byte_to_line(prefix).saturating_sub(1);
        let after = old_lines
            .saturating_sub(old.byte_to_line(old.len_bytes() - suffix) + 1)
            .saturating_sub(1)
            .min(old_lines.min(new_lines).saturating_sub(before));
        // The changed lines of the old text, with the hunks they touch.
        let (mut lo, mut hi) = (before, old_lines - after);
        loop {
            let (from, to) = (lo, hi);
            for hunk in &self.hunks {
                if hunk.new.start <= hi && hunk.new.end >= lo {
                    lo = lo.min(hunk.new.start);
                    hi = hi.max(hunk.new.end);
                }
            }
            if (lo, hi) == (from, to) {
                break;
            }
        }
        let first = self.hunks.partition_point(|h| h.new.end < lo);
        let last = self.hunks.partition_point(|h| h.new.start <= hi);
        let growth = |hunks: &[Hunk]| -> isize {
            hunks
                .iter()
                .map(|h| h.new.len() as isize - h.old.len() as isize)
                .sum()
        };
        // The same lines of the base: lines outside hunks pair one for one.
        let base_lo = lo.checked_add_signed(-growth(&self.hunks[..first]))?;
        let base_hi = hi.checked_add_signed(-growth(&self.hunks[..last]))?;
        let new_hi = (hi + new_lines).checked_sub(old_lines)?;
        if base_lo > base_hi || base_hi + 1 > self.base_starts.len() || new_hi > new_lines {
            return None;
        }
        let base_part = base.get(self.base_starts[base_lo]..self.base_starts[base_hi])?;
        let text_part = text
            .byte_slice(text.line_to_byte(lo)..text.line_to_byte(new_hi))
            .to_string();
        let shift = new_lines as isize - old_lines as isize;
        let mut updated = self.hunks[..first].to_vec();
        updated.extend(hunks(base_part, &text_part).into_iter().map(|h| Hunk {
            old: h.old.start + base_lo..h.old.end + base_lo,
            new: h.new.start + lo..h.new.end + lo,
        }));
        for h in &self.hunks[last..] {
            let new =
                h.new.start.checked_add_signed(shift)?..h.new.end.checked_add_signed(shift)?;
            updated.push(Hunk {
                old: h.old.clone(),
                new,
            });
        }
        Some(updated)
    }
}

/// `text`'s lines as [`split_lines`] counts them: no empty last line after
/// a final break.
fn diff_line_count(text: &ropey::Rope) -> usize {
    let lines = text.len_lines();
    match text.line(lines - 1).len_bytes() {
        0 => lines - 1,
        _ => lines,
    }
}

/// Bytes alike at the start of `a` and `b`, or at the end (`from_end`).
fn common_bytes(a: &ropey::Rope, b: &ropey::Rope, from_end: bool) -> usize {
    fn chunks(text: &ropey::Rope, from_end: bool) -> ropey::iter::Chunks<'_> {
        let at = if from_end { text.len_bytes() } else { 0 };
        let chunks = text.chunks_at_byte(at).0;
        if from_end { chunks.reversed() } else { chunks }
    }
    let (mut a_chunks, mut b_chunks) = (chunks(a, from_end), chunks(b, from_end));
    let (mut x, mut y): (&[u8], &[u8]) = (&[], &[]);
    let mut same = 0;
    loop {
        if x.is_empty() {
            match a_chunks.next() {
                Some(chunk) => x = chunk.as_bytes(),
                None => return same,
            }
            continue;
        }
        if y.is_empty() {
            match b_chunks.next() {
                Some(chunk) => y = chunk.as_bytes(),
                None => return same,
            }
            continue;
        }
        let n = x.len().min(y.len());
        let (xs, ys) = match from_end {
            false => (&x[..n], &y[..n]),
            true => (&x[x.len() - n..], &y[y.len() - n..]),
        };
        if xs != ys {
            let alike = match from_end {
                false => xs.iter().zip(ys).take_while(|(p, q)| p == q).count(),
                true => xs
                    .iter()
                    .rev()
                    .zip(ys.iter().rev())
                    .take_while(|(p, q)| p == q)
                    .count(),
            };
            return same + alike;
        }
        same += n;
        (x, y) = match from_end {
            false => (&x[n..], &y[n..]),
            true => (&x[..x.len() - n], &y[..y.len() - n]),
        };
    }
}

/// A diff row: old and new line (`None`: filler).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub changed: bool,
}

/// Rows for `hunks`. Side by side pairs changed lines; inline lists removals
/// then additions.
pub fn rows(hunks: &[Hunk], old_lines: usize, new_lines: usize, inline: bool) -> Vec<Row> {
    let mut rows = Vec::with_capacity(old_lines.max(new_lines));
    let (mut old, mut new) = (0, 0);
    let same = |old: usize, new: usize, rows: &mut Vec<Row>| {
        rows.push(Row {
            old: (old < old_lines).then_some(old),
            new: (new < new_lines).then_some(new),
            changed: false,
        });
    };
    for hunk in hunks {
        while old < hunk.old.start && new < hunk.new.start {
            same(old, new, &mut rows);
            (old, new) = (old + 1, new + 1);
        }
        let changed = |old: Option<usize>, new: Option<usize>| Row {
            old,
            new,
            changed: true,
        };
        if inline {
            rows.extend(hunk.old.clone().map(|line| changed(Some(line), None)));
            rows.extend(hunk.new.clone().map(|line| changed(None, Some(line))));
        } else {
            for i in 0..hunk.old.len().max(hunk.new.len()) {
                let old = (i < hunk.old.len()).then_some(hunk.old.start + i);
                let new = (i < hunk.new.len()).then_some(hunk.new.start + i);
                rows.push(changed(old, new));
            }
        }
        (old, new) = (hunk.old.end, hunk.new.end);
    }
    while old < old_lines || new < new_lines {
        same(old, new, &mut rows);
        (old, new) = (old + 1, new + 1);
    }
    rows
}

/// Which side of a hunk a line is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Old,
    New,
}

/// `old` with some of the changes to `new` made (`to_new`), or `new` with
/// some taken back (not `to_new`): line by line, as side by side pairs them
/// (old line i of a hunk beside new line i). A line `chosen` changes; the
/// rest stay as they were.
pub fn mix(
    old: &str,
    new: &str,
    hunks: &[Hunk],
    chosen: impl Fn(&Hunk, Which, usize) -> bool,
    to_new: bool,
) -> String {
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    let mut hunks = hunks.to_vec();
    hunks.sort_by_key(|hunk| hunk.old.start);
    let mut text = String::with_capacity(old.len().max(new.len()));
    let mut at = 0;
    for hunk in &hunks {
        for line in &old_lines[at..hunk.old.start] {
            push_line(&mut text, line);
        }
        mix_hunk(&mut text, &old_lines, &new_lines, hunk, &chosen, to_new);
        at = hunk.old.end;
    }
    for line in &old_lines[at.min(old_lines.len())..] {
        push_line(&mut text, line);
    }
    text
}

/// One hunk's lines as [`mix`] makes them, on the end of `text`.
pub fn mix_hunk(
    text: &mut String,
    old: &[&str],
    new: &[&str],
    hunk: &Hunk,
    chosen: &impl Fn(&Hunk, Which, usize) -> bool,
    to_new: bool,
) {
    for i in 0..hunk.old.len().max(hunk.new.len()) {
        let line = hunk.old.start + i;
        if i < hunk.old.len() && chosen(hunk, Which::Old, line) != to_new {
            push_line(text, old[line]);
        }
        let line = hunk.new.start + i;
        if i < hunk.new.len() && chosen(hunk, Which::New, line) == to_new {
            push_line(text, new[line]);
        }
    }
}

/// Appends a line, breaking the one before if it was a text's last,
/// unbroken line.
fn push_line(text: &mut String, line: &str) {
    if !text.is_empty() && !ends_broken(text) {
        text.push('\n');
    }
    text.push_str(line);
}

/// The lines of changes a selection of new lines `first..=last` takes
/// (`whole`: every line of each change it touches, as with only a cursor).
/// A removed line goes with the new line beside it, or past a change's last
/// new line, with that; a removal alone, with the line it is at.
pub fn chosen_by_lines(
    first: usize,
    last: usize,
    whole: bool,
    line_count: usize,
) -> impl Fn(&Hunk, Which, usize) -> bool {
    let picked = move |line: usize| (first..=last).contains(&line);
    move |hunk: &Hunk, which: Which, line: usize| {
        let touched = match hunk.new.is_empty() {
            true => picked(hunk.new.start.min(line_count.saturating_sub(1))),
            false => hunk.new.start <= last && hunk.new.end > first,
        };
        if !touched || whole || hunk.new.is_empty() {
            return touched;
        }
        match which {
            Which::New => picked(line),
            Which::Old => {
                let i = line - hunk.old.start;
                picked((hunk.new.start + i).min(hunk.new.end - 1))
            }
        }
    }
}

/// A side's text and highlighting.
pub struct Side {
    pub buffer: Buffer,
    pub highlighter: Highlighter,
    text: String,
}

impl Side {
    fn new(text: &str, path: &Path) -> Self {
        let buffer = Buffer::from_str(text);
        let first_line: String = buffer.line_chars(0).collect();
        Self {
            highlighter: Highlighter::new(Some(path), &first_line),
            buffer,
            text: text.to_string(),
        }
    }

    /// Its whole text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Highlights up to `end`. Returns whether done by `deadline`.
    pub fn highlight(&mut self, end: usize, deadline: Instant) -> bool {
        self.highlighter
            .highlight_until(&self.buffer, end, deadline)
    }
}

/// Diff tab state.
#[derive(Default)]
pub struct DiffDoc {
    pub old: Option<Side>,
    /// The index text for staged diffs (the working tree uses the editor).
    pub new: Option<Side>,
    pub rows: Vec<Row>,
    pub hunks: Vec<Hunk>,
    /// Editor revision and layout the rows were built from.
    made_from: Option<(u64, bool)>,
    /// First visible row.
    pub scroll: usize,
    /// Horizontal scroll of a staged diff.
    pub scroll_vcol: usize,
    /// Cursor at last draw; the view follows its moves.
    pub last_cursor: Option<(usize, usize)>,
    /// Visible rows at last draw, for paging.
    pub height: usize,
    /// Text columns per side at last draw.
    pub width: usize,
    /// First row of the last change visited (Alt+F5).
    pub current: Option<usize>,
    /// A read-only diff's selected rows: where it started, and the row
    /// Shift+arrows or a click moved to.
    pub anchor: Option<usize>,
    pub cursor: Option<usize>,
}

impl DiffDoc {
    /// Updates sides and rows for `old` and the new text (the editor's, or
    /// `index` when staged).
    pub fn update(
        &mut self,
        old: &str,
        index: Option<&str>,
        ed: &Editor,
        path: &Path,
        inline: bool,
    ) {
        let mut stale = false;
        if self.old.as_ref().is_none_or(|side| side.text != old) {
            self.old = Some(Side::new(old, path));
            stale = true;
        }
        match index {
            Some(index) if self.new.as_ref().is_none_or(|side| side.text != index) => {
                self.new = Some(Side::new(index, path));
                stale = true;
            }
            Some(_) => {}
            None => self.new = None,
        }
        let made_from = (ed.buffer.revision(), inline);
        if stale || self.made_from != Some(made_from) {
            self.made_from = Some(made_from);
            let new_text;
            let (new, new_lines) = match &self.new {
                Some(side) => (side.text.as_str(), side.buffer.len_lines()),
                None => {
                    new_text = ed.buffer.contents();
                    (new_text.as_str(), ed.buffer.len_lines())
                }
            };
            let old_lines = self.old.as_ref().map_or(1, |side| side.buffer.len_lines());
            self.hunks = hunks(old, new);
            self.rows = rows(&self.hunks, old_lines, new_lines, inline);
        }
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(1));
    }

    /// The selected rows, first to last.
    pub fn selected_rows(&self) -> Option<std::ops::RangeInclusive<usize>> {
        let cursor = self.cursor?;
        let anchor = self.anchor.unwrap_or(cursor);
        let last = self.rows.len().checked_sub(1)?;
        Some(anchor.min(cursor).min(last)..=anchor.max(cursor).min(last))
    }

    /// Moves the row cursor to `row`, keeping the anchor (`extend`) or
    /// starting there, and scrolls to it.
    pub fn select_row(&mut self, row: usize, extend: bool) {
        let row = row.min(self.rows.len().saturating_sub(1));
        match (extend, self.cursor) {
            (true, Some(cursor)) => {
                self.anchor.get_or_insert(cursor);
            }
            _ => self.anchor = Some(row),
        }
        self.cursor = Some(row);
        if row < self.scroll {
            self.scroll = row;
        } else if self.height > 0 && row >= self.scroll + self.height {
            self.scroll = row + 1 - self.height;
        }
    }

    /// Which lines of the changes `rows` take: those on them, or `whole`,
    /// all of each change they touch.
    pub fn chosen_in(
        &self,
        rows: std::ops::RangeInclusive<usize>,
        whole: bool,
    ) -> impl Fn(&Hunk, Which, usize) -> bool + use<> {
        let last = self.rows.len().saturating_sub(1);
        let rows = (*rows.start()).min(last)..=(*rows.end()).min(last);
        let picked: Vec<Row> = self.rows.get(rows).map(<[Row]>::to_vec).unwrap_or_default();
        move |hunk: &Hunk, which: Which, line: usize| {
            picked.iter().any(|row| match whole {
                // The row's change: one of its lines on the row.
                true => {
                    row.old.is_some_and(|l| hunk.old.contains(&l))
                        || row.new.is_some_and(|l| hunk.new.contains(&l))
                        || (row.changed && hunk.old.is_empty() && row.new.is_none())
                }
                false => match which {
                    Which::Old => row.old == Some(line),
                    Which::New => row.new == Some(line),
                },
            })
        }
    }

    /// Row showing new `line`.
    pub fn row_of(&self, line: usize) -> Option<usize> {
        self.rows.iter().position(|row| row.new == Some(line))
    }

    /// The changed block (a run of changed rows, one per hunk) at `row`:
    /// its index and rows.
    pub fn block_at(&self, row: usize) -> Option<(usize, std::ops::RangeInclusive<usize>)> {
        if !self.rows.get(row)?.changed {
            return None;
        }
        let starts = self.hunk_rows();
        let index = starts.iter().rposition(|&start| start <= row)?;
        Some((index, self.block_rows(index)?))
    }

    /// Rows of changed block `index`.
    pub fn block_rows(&self, index: usize) -> Option<std::ops::RangeInclusive<usize>> {
        let start = *self.hunk_rows().get(index)?;
        let len = self.rows[start..]
            .iter()
            .take_while(|row| row.changed)
            .count();
        Some(start..=start + len - 1)
    }

    /// First row of each change.
    pub fn hunk_rows(&self) -> Vec<usize> {
        (0..self.rows.len())
            .filter(|&i| self.rows[i].changed && (i == 0 || !self.rows[i - 1].changed))
            .collect()
    }

    /// Scrolls `row` to a third of the way down.
    pub fn reveal(&mut self, row: usize) {
        self.current = Some(row);
        self.scroll = row.saturating_sub(self.height / 3);
    }

    /// Widest visible line, in columns; the working tree side is `editor`.
    pub fn widest_in_view(&self, editor: &Buffer) -> usize {
        let width = |buffer: &Buffer, line: usize| {
            if line < buffer.len_lines() {
                crate::text::vcol_of(buffer.line_chars(line), buffer.line_len(line))
            } else {
                0
            }
        };
        let new = self.new.as_ref().map_or(editor, |side| &side.buffer);
        self.rows
            .iter()
            .skip(self.scroll)
            .take(self.height)
            .flat_map(|row| {
                let old = self
                    .old
                    .as_ref()
                    .zip(row.old)
                    .map(|(side, line)| width(&side.buffer, line));
                [old, row.new.map(|line| width(new, line))]
            })
            .flatten()
            .max()
            .unwrap_or(0)
    }

    /// Scrolls a read-only diff `columns` sideways.
    pub fn scroll_sideways(&mut self, columns: isize, editor: &Buffer) {
        let widest = self.widest_in_view(editor);
        self.scroll_vcol =
            crate::text::scroll_sideways(self.scroll_vcol, columns, widest, self.width);
    }

    pub fn scroll_by(&mut self, rows: isize) {
        let max = self.rows.len().saturating_sub(1);
        self.scroll = self.scroll.saturating_add_signed(rows).min(max);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_live_diff_of_repeated_lines_pairs_only_equal_ones() {
        // Repeated lines may pair otherwise than in a whole diff, but only
        // equal lines pair, and every line is accounted for.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let pieces = ["}\n", "\n", "    x;\n", "{\n", "\r\n", "a\r"];
        let base: String = (0..400).map(|i| pieces[i * 7 % pieces.len()]).collect();
        let base_lines = super::split_lines(&base);
        let mut text = ropey::Rope::from_str(&base);
        let mut live = super::LiveDiff::new(&base, &text);
        for step in 0..600 {
            let at = next(text.len_chars() + 1);
            match next(3) {
                0 => text.insert(at, pieces[next(pieces.len())]),
                1 => {
                    let end = (at + next(12)).min(text.len_chars());
                    text.remove(at.min(end)..end);
                }
                _ => text.insert(at, "y"),
            }
            live.update(&base, &text);
            let current = text.to_string();
            let lines = super::split_lines(&current);
            // Outside the hunks, line for line alike, all lines accounted.
            let (mut old, mut new) = (0, 0);
            for hunk in live.hunks() {
                assert_eq!(hunk.old.start - old, hunk.new.start - new, "step {step}");
                while old < hunk.old.start {
                    assert_eq!(base_lines[old], lines[new], "step {step}");
                    (old, new) = (old + 1, new + 1);
                }
                (old, new) = (hunk.old.end, hunk.new.end);
            }
            assert_eq!(base_lines.len() - old, lines.len() - new, "step {step}");
            assert_eq!(base_lines[old..], lines[new..], "step {step}");
        }
    }

    #[test]
    fn a_live_diff_follows_edits_as_a_whole_diff_does() {
        // xorshift: replayable.
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        for round in 0..20 {
            // Unique lines, for one best diff; edits every so often.
            let base: String = (0..300).map(|i| format!("line {i}\n")).collect();
            let mut text = ropey::Rope::from_str(&base);
            let mut live = super::LiveDiff::new(&base, &text);
            for step in 0..150 {
                let chars = text.len_chars();
                let at = next(chars + 1);
                match next(6) {
                    0 => text.insert(at, &format!("new {round} {step}\n")),
                    1 if chars > 0 => {
                        let end = (at + next(40)).min(chars);
                        text.remove(at.min(end)..end);
                    }
                    2 => text.insert(at, "\r"),
                    3 => text.insert(at, "\n"),
                    4 => text.insert(at, "x"),
                    _ => {
                        let line = next(text.len_lines());
                        let start = text.line_to_char(line);
                        let end = text.line_to_char((line + 1).min(text.len_lines()));
                        text.remove(start..end);
                    }
                }
                let whole = super::hunks(&base, &text.to_string());
                let updated = live.updated(&base, &text);
                assert_eq!(updated.as_ref(), Some(&whole), "round {round}, step {step}");
                live.update(&base, &text);
            }
        }
    }

    #[test]
    fn lines_break_as_the_buffer_breaks_them() {
        assert_eq!(split_lines("a\r\nb\nc\rd"), ["a\r\n", "b\n", "c\r", "d"]);
        assert_eq!(split_lines("a\n"), ["a\n"]);
        assert_eq!(split_lines("\r\r\n\n"), ["\r", "\r\n", "\n"]);
        assert!(split_lines("").is_empty());
        // Mixed back together, a lone `\r` keeps its line its own.
        let hunks = hunks("a\rb\n", "a\rc\n");
        assert_eq!(
            hunks,
            [Hunk {
                old: 1..2,
                new: 1..2
            }]
        );
        assert_eq!(
            mix("a\rb\n", "a\rc\n", &hunks, |_, _, _| true, true),
            "a\rc\n"
        );
    }

    use super::*;

    fn lines(rows: &[Row]) -> Vec<(Option<usize>, Option<usize>, bool)> {
        rows.iter().map(|r| (r.old, r.new, r.changed)).collect()
    }

    #[test]
    fn a_read_only_diff_scrolls_sideways_to_its_widest_line_in_view() {
        let wide = "y".repeat(40);
        let ed = Editor::new(Buffer::from_str(""));
        let mut doc = DiffDoc::default();
        let new = format!("a\n{wide}\n");
        doc.update("a\nb\n", Some(&new), &ed, Path::new("a.txt"), false);
        (doc.height, doc.width) = (10, 10);
        assert_eq!(doc.widest_in_view(&ed.buffer), 40);
        doc.scroll_sideways(6, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 6);
        doc.scroll_sideways(100, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 31);
        doc.scroll_sideways(-100, &ed.buffer);
        assert_eq!(doc.scroll_vcol, 0);
    }

    #[test]
    fn rows_align_changed_lines() {
        // a b c d -> a B x c (b changed, x added, d removed)
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nx\nc\n";
        let hunks = hunks(old, new);
        let side = rows(&hunks, 5, 5, false);
        assert_eq!(
            lines(&side),
            [
                (Some(0), Some(0), false),
                (Some(1), Some(1), true),
                (None, Some(2), true),
                (Some(2), Some(3), false),
                (Some(3), None, true),
                (Some(4), Some(4), false),
            ]
        );
        let inline = rows(&hunks, 5, 5, true);
        assert_eq!(
            lines(&inline)[1..4],
            [
                (Some(1), None, true),
                (None, Some(1), true),
                (None, Some(2), true)
            ]
        );
        assert!(
            hunks[1].touches(4, 5),
            "removed d is marked on the line after it"
        );
    }

    #[test]
    fn a_new_file_is_one_added_hunk_and_the_same_text_none() {
        assert_eq!(
            hunks("", "a\nb\n"),
            [Hunk {
                old: 0..0,
                new: 0..2
            }]
        );
        assert_eq!(hunks("a\nb\n", "a\nb\n"), []);
    }

    #[test]
    fn a_doc_makes_its_rows_from_the_editor_and_scrolls_within_them() {
        // b became B, d removed.
        let ed = Editor::new(Buffer::from_str("a\nB\nc\nd\n"));
        let mut doc = DiffDoc::default();
        doc.update("a\nb\nc\n", None, &ed, Path::new("t.txt"), false);
        assert_eq!(
            lines(&doc.rows),
            [
                (Some(0), Some(0), false),
                (Some(1), Some(1), true),
                (Some(2), Some(2), false),
                (None, Some(3), true),
                (Some(3), Some(4), false),
            ]
        );
        assert_eq!(doc.row_of(3), Some(3));
        assert_eq!(doc.hunk_rows(), [1, 3]);

        // Revealed a third of the way down.
        doc.height = 3;
        doc.reveal(3);
        assert_eq!((doc.current, doc.scroll), (Some(3), 2));
        doc.scroll_by(10);
        assert_eq!(doc.scroll, 4, "no further than the last row");
        doc.scroll_by(-10);
        assert_eq!(doc.scroll, 0);

        // Inline: removal before its replacement.
        doc.update("a\nb\nc\n", None, &ed, Path::new("t.txt"), true);
        assert_eq!(doc.rows.len(), 6);
        assert_eq!(doc.row_of(1), Some(2));
        assert_eq!(doc.hunk_rows(), [1, 4]);
    }
}
