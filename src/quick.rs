//! Quick Open (Ctrl+P), as VS Code's quick input: every file of the
//! workspace, fuzzy matched as you type, recently opened ones first.
//! `file.rs:42` goes to line 42 of it. Text starting with `:` goes to a line
//! of the active file instead (Ctrl+G).

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use ignore::WalkBuilder;

use crate::{editor::ViewState, explorer::EXCLUDED, field::Field};

/// Rows of results shown at most.
pub const SHOWN: usize = 15;
/// Results kept at most, best first.
const KEPT: usize = 500;
/// Files listed at most, so a huge folder cannot stall the editor.
const MAX_FILES: usize = 200_000;

/// What the text typed asks for, by its first char, as in VS Code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Files,
    /// `:` - a line of the active file.
    Line,
}

/// One row of results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The file name.
    pub label: String,
    /// Which chars of the label the query matched, by index.
    pub label_hits: Vec<usize>,
    /// The folder, relative to the workspace (dimmed).
    pub description: String,
    pub description_hits: Vec<usize>,
    pub path: PathBuf,
}

/// A file of the workspace.
struct File {
    path: PathBuf,
    /// Relative to the workspace, as shown and matched.
    relative: String,
}

pub struct QuickOpen {
    pub field: Field,
    pub items: Vec<Item>,
    pub selected: usize,
    /// The first row shown.
    pub scroll: usize,
    files: Vec<File>,
    /// Recently opened files, the most recent first.
    recent: Vec<PathBuf>,
    /// While going to a line: the active editor's view before, which Esc
    /// brings back.
    pub preview: Option<ViewState>,
}

impl QuickOpen {
    /// Lists the workspace's files, as VS Code's search does: `.gitignore`
    /// rules respected, hidden files kept, `files.exclude` left out.
    /// `recent` comes first, the most recent first, and leads the list
    /// before anything is typed.
    pub fn new(root: &Path, recent: Vec<PathBuf>) -> Self {
        let files = WalkBuilder::new(root)
            .hidden(false)
            .ignore(false)
            .filter_entry(|entry| !EXCLUDED.contains(&entry.file_name().to_string_lossy().as_ref()))
            .build()
            .flatten()
            .filter(|entry| entry.file_type().is_some_and(|t| t.is_file()))
            .take(MAX_FILES)
            .map(|entry| {
                let path = entry.into_path();
                let relative = path
                    .strip_prefix(root)
                    .unwrap_or(&path)
                    .display()
                    .to_string();
                File { path, relative }
            })
            .collect();
        let mut quick = Self {
            field: Field::default(),
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            files,
            recent,
            preview: None,
        };
        quick.update();
        quick
    }

    /// Filters the files by what is typed: subsequence matches, best
    /// first. Nothing typed lists the recently opened files, the one before
    /// the current first, so Enter goes back to it.
    pub fn update(&mut self) {
        if self.mode() == Mode::Line {
            self.items.clear();
            return;
        }
        let (query, _) = split_line(&self.field.text);
        let query: String = query.chars().filter(|c| !c.is_whitespace()).collect();
        self.selected = 0;
        self.scroll = 0;
        if query.is_empty() {
            self.items = self
                .recent
                .iter()
                .map(|path| item(path, &relative_to_files(&self.files, path), Vec::new()))
                .collect();
            self.selected = (self.items.len() > 1) as usize;
            return;
        }
        let mut scored: Vec<(i64, &File, Vec<usize>)> = self
            .files
            .iter()
            .filter_map(|file| {
                let (mut score, hits) = score_path(&query, &file.relative)?;
                if let Some(rank) = self.recent.iter().position(|p| p == &file.path) {
                    score += 200 - rank.min(100) as i64;
                }
                Some((score, file, hits))
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.relative.len().cmp(&b.1.relative.len()))
                .then_with(|| a.1.relative.cmp(&b.1.relative))
        });
        self.items = scored
            .into_iter()
            .take(KEPT)
            .map(|(_, file, hits)| item(&file.path, &file.relative, hits))
            .collect();
    }

    pub fn mode(&self) -> Mode {
        match self.field.text.chars().next() {
            Some(':') => Mode::Line,
            _ => Mode::Files,
        }
    }

    /// In line mode: the line and column typed (from 0) in a file of
    /// `total` lines.
    pub fn target_line(&self, total: usize) -> Option<(usize, Option<usize>)> {
        let text = self.field.text.strip_prefix(':')?;
        parse_go_to(text, total)
    }

    /// The line (and column) typed after the name, as `main.rs:42:7`, from 1.
    pub fn line(&self) -> Option<(usize, Option<usize>)> {
        split_line(&self.field.text).1
    }

    /// Up / Down / PageUp / PageDown, wrapping at the ends as VS Code does
    /// for single steps.
    pub fn move_selection(&mut self, delta: isize) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        self.selected = if delta.abs() == 1 {
            (self.selected as isize + delta).rem_euclid(len as isize) as usize
        } else {
            self.selected.saturating_add_signed(delta).min(len - 1)
        };
    }

    /// Keeps the selected row among the `height` shown.
    pub fn prepare_view(&mut self, height: usize) {
        let height = height.max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + height {
            self.scroll = self.selected + 1 - height;
        }
    }

    pub fn scroll_wheel(&mut self, delta: isize, height: usize) {
        let max = self.items.len().saturating_sub(height);
        self.scroll = self.scroll.saturating_add_signed(delta * 3).min(max);
        self.selected = self
            .selected
            .clamp(self.scroll, self.scroll + height.max(1) - 1);
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.items.get(self.selected)
    }
}

/// The path shown for a recent file: relative where it is in the workspace.
fn relative_to_files(files: &[File], path: &Path) -> String {
    files
        .iter()
        .find(|file| file.path == path)
        .map_or_else(|| path.display().to_string(), |file| file.relative.clone())
}

/// A row for `relative`, with the hits (char indexes into it) split between
/// the name and the folder.
fn item(path: &Path, relative: &str, hits: Vec<usize>) -> Item {
    let chars: Vec<char> = relative.chars().collect();
    let name_start = chars
        .iter()
        .rposition(|&c| is_separator(c))
        .map_or(0, |i| i + 1);
    let folder_end = name_start.saturating_sub(1);
    Item {
        label: chars[name_start..].iter().collect(),
        label_hits: hits
            .iter()
            .filter(|&&i| i >= name_start)
            .map(|i| i - name_start)
            .collect(),
        description: chars[..folder_end].iter().collect(),
        description_hits: hits.into_iter().filter(|&i| i < folder_end).collect(),
        path: path.to_path_buf(),
    }
}

fn is_separator(c: char) -> bool {
    c == '/' || c == MAIN_SEPARATOR
}

/// `line`, `line:column` or `line,column` (from 1) as a line and column
/// from 0. A negative line counts from the end, `-1` the last one.
fn parse_go_to(text: &str, total: usize) -> Option<(usize, Option<usize>)> {
    let text = text.trim();
    let (line, col) = match text.split_once([':', ',']) {
        Some((line, col)) => (line.trim(), Some(col.trim())),
        None => (text, None),
    };
    let line: isize = line.parse().ok()?;
    let line = match line {
        0 => return None,
        n if n > 0 => (n as usize - 1).min(total.saturating_sub(1)),
        n => total.saturating_sub(n.unsigned_abs()),
    };
    let col = match col {
        None | Some("") => None,
        Some(col) => Some(col.parse::<usize>().ok().filter(|&c| c > 0)? - 1),
    };
    Some((line, col))
}

/// What the line mode says: where the cursor is and what to type, or
/// where Enter goes (`line` and `col` from 0; `total` lines).
pub fn go_to_message(
    target: Option<(usize, Option<usize>)>,
    line: usize,
    col: usize,
    total: usize,
) -> String {
    match target {
        Some((line, Some(col))) => format!("Go to line {}, character {}.", line + 1, col + 1),
        Some((line, None)) => format!("Go to line {}.", line + 1),
        None => format!(
            "Current Line: {}, Character: {}. Type a line number between 1 and {total} to navigate to.",
            line + 1,
            col + 1
        ),
    }
}

/// Splits `name:line` or `name:line:column` (VS Code's go to line in Quick
/// Open). Lines and columns count from 1.
pub fn split_line(text: &str) -> (&str, Option<(usize, Option<usize>)>) {
    let number = |s: &str| s.parse::<usize>().ok().filter(|&n| n > 0);
    let mut parts = text.rsplitn(3, ':');
    let last = parts.next().unwrap_or_default();
    let middle = parts.next();
    let first = parts.next();
    match (first, middle.and_then(number), number(last)) {
        (Some(name), Some(line), Some(col)) => (name, Some((line, Some(col)))),
        _ => match text.rsplit_once(':') {
            Some((name, line)) if number(line).is_some() => {
                (name, Some((number(line).unwrap_or(1), None)))
            }
            Some((name, "")) => (name, None),
            _ => (text, None),
        },
    }
}

/// Matches `query` against a path, ignoring case: first within the file
/// name, which scores far higher, else along the whole path. Returns the
/// score and the matched char indexes into `path`.
pub fn score_path(query: &str, path: &str) -> Option<(i64, Vec<usize>)> {
    let chars: Vec<char> = path.chars().collect();
    let name_start = chars
        .iter()
        .rposition(|&c| is_separator(c))
        .map_or(0, |i| i + 1);
    if let Some((score, hits)) = fuzzy(query, &chars[name_start..]) {
        let hits = hits.into_iter().map(|i| i + name_start).collect();
        // A shorter name is a closer fit.
        let fit = 20 - (chars.len() - name_start).min(20) as i64;
        return Some((1000 + score + fit, hits));
    }
    fuzzy(query, &chars)
}

/// Subsequence match, ignoring case. Each query char takes the best place
/// it can after the previous one: the start of a word (after a separator,
/// `_`, `-`, `.` or a lowercase letter before an uppercase one) or right
/// after the previous match. Runs and word starts score; gaps cost.
fn fuzzy(query: &str, target: &[char]) -> Option<(i64, Vec<usize>)> {
    let query: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let lower: Vec<char> = target
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let starts_word = |i: usize| {
        i == 0
            || matches!(target[i - 1], '/' | '\\' | '_' | '-' | '.' | ' ')
            || (target[i - 1].is_lowercase() && target[i].is_uppercase())
    };
    // Every query char must be found, in order, at all.
    let mut at = 0;
    for &q in &query {
        at = lower[at..].iter().position(|&c| c == q)? + at + 1;
    }

    let mut hits: Vec<usize> = Vec::with_capacity(query.len());
    let mut score = 0;
    let mut from = 0;
    for (n, &q) in query.iter().enumerate() {
        // The furthest this char may go and still leave room for the rest.
        let rest = &query[n + 1..];
        let mut limit = lower.len();
        for &r in rest.iter().rev() {
            limit = lower[..limit].iter().rposition(|&c| c == r)?;
        }
        let candidates = (from..limit).filter(|&i| lower[i] == q);
        let follows = |i: usize| hits.last().is_some_and(|&last| last + 1 == i);
        let best = candidates
            .max_by_key(|&i| {
                let mut s = 0;
                if follows(i) {
                    s += 6;
                }
                if starts_word(i) {
                    s += 8;
                }
                (s, std::cmp::Reverse(i))
            })
            .or_else(|| (from..lower.len()).find(|&i| lower[i] == q))?;
        score += 1;
        if follows(best) {
            score += 6;
        } else if let Some(&last) = hits.last() {
            score -= (best - last - 1).min(10) as i64;
        }
        if starts_word(best) {
            score += 8;
        }
        if target[best] == query[n] {
            score += 1;
        }
        hits.push(best);
        from = best + 1;
    }
    Some((score, hits))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_finds_subsequences_and_prefers_word_starts() {
        assert_eq!(
            fuzzy("mr", &"main.rs".chars().collect::<Vec<_>>())
                .unwrap()
                .1,
            [0, 5]
        );
        assert!(fuzzy("xyz", &"main.rs".chars().collect::<Vec<_>>()).is_none());
        let (_, hits) = fuzzy("ws", &"workspace.rs".chars().collect::<Vec<_>>()).unwrap();
        assert_eq!(hits, [0, 4], "the run after w");
        let (_, hits) = fuzzy("gs", &"getStatus".chars().collect::<Vec<_>>()).unwrap();
        assert_eq!(hits, [0, 3], "camel case word start");
    }

    #[test]
    fn names_beat_folders() {
        let (name, _) = score_path("app", "src/app.rs").unwrap();
        let (folder, _) = score_path("app", "apps/main.rs").unwrap();
        assert!(name > folder);
        let (exact, _) = score_path("ui", "src/ui.rs").unwrap();
        let (longer, _) = score_path("ui", "src/ui_tests_helper.rs").unwrap();
        assert!(exact > longer, "the shorter name fits better");
        let (_, hits) = score_path("srcmain", "src/main.rs").unwrap();
        assert_eq!(hits, [0, 1, 2, 4, 5, 6, 7], "across the path");
    }

    #[test]
    fn line_suffix() {
        assert_eq!(split_line("main.rs:42"), ("main.rs", Some((42, None))));
        assert_eq!(split_line("main.rs:42:7"), ("main.rs", Some((42, Some(7)))));
        assert_eq!(split_line("main.rs:"), ("main.rs", None));
        assert_eq!(split_line("main.rs"), ("main.rs", None));
        assert_eq!(split_line("C:\\x:3"), ("C:\\x", Some((3, None))));
    }

    #[test]
    fn go_to_lines_and_columns() {
        assert_eq!(parse_go_to("42", 100), Some((41, None)));
        assert_eq!(parse_go_to("42:7", 100), Some((41, Some(6))));
        assert_eq!(parse_go_to(" 42,7 ", 100), Some((41, Some(6))));
        assert_eq!(parse_go_to("500", 100), Some((99, None)), "clamped");
        assert_eq!(parse_go_to("-1", 100), Some((99, None)), "from the end");
        assert_eq!(parse_go_to("0", 100), None);
        assert_eq!(parse_go_to("x", 100), None);
        assert_eq!(parse_go_to("", 100), None);
    }

    #[test]
    fn items_split_name_and_folder() {
        let it = item(Path::new("/w/src/app.rs"), "src/app.rs", vec![0, 4, 5]);
        assert_eq!(
            (it.label.as_str(), it.description.as_str()),
            ("app.rs", "src")
        );
        assert_eq!((it.label_hits, it.description_hits), (vec![0, 1], vec![0]));
    }
}
