//! Finding text in a buffer: words, needles and line prefixes.

use super::*;

impl Buffer {
    /// Lines starting with one of `firsts`, numbered, as their first `take`
    /// chars (with the break, if that short): one pass, for scans of a whole
    /// file where few lines match.
    pub fn lines_starting_with<'a>(
        &'a self,
        firsts: &'a [char],
        take: usize,
    ) -> impl Iterator<Item = (usize, String)> + 'a {
        self.text.lines().enumerate().filter_map(move |(i, line)| {
            let first = line.chars().next()?;
            firsts
                .contains(&first)
                .then(|| (i, line.chars().take(take).collect()))
        })
    }

    /// Char ranges where `word` appears as a whole word, at most `limit`.
    pub fn whole_words(&self, word: &str, limit: usize) -> Vec<Range<usize>> {
        self.whole_words_in(word, 0..self.len_lines(), limit)
    }

    /// [`Buffer::whole_words`] in `lines` alone.
    pub fn whole_words_in(
        &self,
        word: &str,
        lines: Range<usize>,
        limit: usize,
    ) -> Vec<Range<usize>> {
        let line_start = |line: usize| match line < self.len_lines() {
            true => self.text.line_to_char(line),
            false => self.len_chars(),
        };
        let (from, to) = (line_start(lines.start), line_start(lines.end));
        if from >= to {
            return Vec::new();
        }
        let word: Vec<char> = word.chars().collect();
        let is_word = |c: char| c.is_alphanumeric() || c == '_';
        let mut found = Vec::new();
        let (mut start, mut run) = (0, Vec::new());
        let chars = self.text.slice(from..to).chars();
        for (i, c) in (from..).zip(chars.chain(std::iter::once(' '))) {
            if is_word(c) {
                if run.is_empty() {
                    start = i;
                }
                run.push(c);
                continue;
            }
            if run == word {
                found.push(start..i);
                if found.len() >= limit {
                    break;
                }
            }
            run.clear();
        }
        found
    }

    /// Char ranges where `needle` appears, case and all, at most `limit`.
    pub fn find_all(&self, needle: &str, limit: usize) -> Vec<Range<usize>> {
        let len = needle.chars().count();
        if len == 0 {
            return Vec::new();
        }
        let text = self.text.to_string();
        let (mut chars, mut from) = (0, 0);
        text.match_indices(needle)
            .take(limit)
            .map(|(byte, _)| {
                chars += text[from..byte].chars().count();
                from = byte;
                chars..chars + len
            })
            .collect()
    }

    /// Whether `needle` is anywhere in the text: a fast check before slower
    /// scans.
    pub fn contains(&self, needle: &str) -> bool {
        let needle = needle.as_bytes();
        let finder = memchr::memmem::Finder::new(needle);
        let keep = needle.len().saturating_sub(1);
        // The previous chunks' last bytes, for a match across chunks.
        let mut tail: Vec<u8> = Vec::new();
        for chunk in self.text.chunks() {
            let bytes = chunk.as_bytes();
            if finder.find(bytes).is_some() {
                return true;
            }
            tail.extend_from_slice(&bytes[..bytes.len().min(keep)]);
            if finder.find(&tail).is_some() {
                return true;
            }
            tail.truncate(tail.len() - bytes.len().min(keep));
            tail.extend_from_slice(bytes);
            let cut = tail.len().saturating_sub(keep);
            tail.drain(..cut);
        }
        false
    }
}
