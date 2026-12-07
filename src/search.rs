//! The Search view: search across the workspace's files with ripgrep's
//! engine (grep-searcher and grep-regex over the `ignore` walk, so
//! `.gitignore` rules hold), results grouped by file, each match with its
//! line. The search runs on a thread of its own; every file with matches
//! arrives as an event, and typing again cancels it.

use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc::Sender,
    },
    thread,
};

use grep_matcher::Matcher;
use grep_regex::{RegexMatcher, RegexMatcherBuilder};
use grep_searcher::{BinaryDetection, SearcherBuilder, sinks::UTF8};
use ignore::WalkBuilder;

use crate::{events::AppEvent, exclude::Exclude, field::Field, find::Options};

/// VS Code stops a search at this many results (`search.maxResults`).
pub const LIMIT: usize = 20_000;
/// Chars of a line kept for showing it.
const LINE_CHARS: usize = 250;
/// Mouse wheel step, in rows.
const WHEEL_ROWS: usize = 3;

/// A match: its line and where it is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    /// From 0.
    pub line: usize,
    /// The line's text, up to [`LINE_CHARS`].
    pub text: String,
    /// The match, in chars of the line.
    pub range: Range<usize>,
}

/// A file with matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileResult {
    pub path: PathBuf,
    /// Relative to the workspace.
    pub relative: String,
    pub matches: Vec<LineMatch>,
}

/// What the search thread reports, tagged with the search it belongs to.
pub enum SearchEvent {
    File(u64, FileResult),
    /// The search is over; `true` if it stopped at [`LIMIT`].
    Done(u64, bool),
}

/// The Search view's title buttons, as VS Code's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Refresh,
    Clear,
    /// Collapse All; Expand All when all are.
    CollapseAll,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Refresh, Self::Clear, Self::CollapseAll];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// A file, by index into the results.
    File(usize),
    /// A match: the file's index and the match's.
    Match(usize, usize),
}

#[derive(Default)]
pub struct SearchView {
    pub query: Field,
    pub options: Options,
    /// Whether the keys go to the query (else to the results).
    pub in_input: bool,
    results: Vec<FileResult>,
    /// Files whose matches are hidden.
    collapsed: HashSet<PathBuf>,
    rows: Vec<Row>,
    selected: Option<usize>,
    scroll: usize,
    height: usize,
    follow_selection: bool,
    /// The search running or shown; a newer one makes older events stale.
    generation: Arc<AtomicU64>,
    pub running: bool,
    /// It stopped at [`LIMIT`].
    pub limited: bool,
    /// The query is not a valid regex.
    pub error: Option<String>,
}

impl SearchView {
    pub fn results(&self) -> &[FileResult] {
        &self.results
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    pub fn is_collapsed(&self, file: usize) -> bool {
        self.collapsed.contains(&self.results[file].path)
    }

    /// How many matches, in how many files.
    pub fn counts(&self) -> (usize, usize) {
        let matches = self.results.iter().map(|f| f.matches.len()).sum();
        (matches, self.results.len())
    }

    /// Starts searching `root` for the query, cancelling the search before.
    pub fn start(&mut self, root: &Path, tx: &Sender<AppEvent>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.results.clear();
        self.collapsed.clear();
        self.rows.clear();
        self.selected = None;
        self.scroll = 0;
        self.limited = false;
        self.error = None;
        self.running = false;
        if self.query.text.is_empty() {
            return;
        }
        let matcher = match matcher(&self.query.text, self.options) {
            Ok(matcher) => matcher,
            Err(err) => {
                self.error = Some(err);
                return;
            }
        };
        self.running = true;
        let current = Arc::clone(&self.generation);
        let root = root.to_path_buf();
        let tx = tx.clone();
        // Settings are read here: in tests each thread has its own.
        let exclude = Exclude::new(&root);
        thread::spawn(move || {
            let limited = search(&root, &exclude, &matcher, |file| {
                current.load(Ordering::SeqCst) == generation
                    && tx
                        .send(AppEvent::Search(SearchEvent::File(generation, file)))
                        .is_ok()
            });
            let _ = tx.send(AppEvent::Search(SearchEvent::Done(generation, limited)));
        });
    }

    /// Takes an event of the search thread; stale ones are dropped.
    pub fn on_event(&mut self, event: SearchEvent) {
        let current = self.generation.load(Ordering::SeqCst);
        match event {
            SearchEvent::File(generation, file) if generation == current => {
                self.results.push(file);
                self.rebuild();
            }
            SearchEvent::Done(generation, limited) if generation == current => {
                self.running = false;
                self.limited = limited;
            }
            _ => {}
        }
    }

    fn rebuild(&mut self) {
        let selected = self.selected.and_then(|i| self.rows.get(i).copied());
        self.rows.clear();
        for (f, file) in self.results.iter().enumerate() {
            self.rows.push(Row::File(f));
            if !self.collapsed.contains(&file.path) {
                self.rows
                    .extend((0..file.matches.len()).map(|m| Row::Match(f, m)));
            }
        }
        self.selected = match selected {
            Some(row) => self.rows.iter().position(|&r| r == row).or(Some(0)),
            None => None,
        };
    }

    pub fn row_match(&self, row: Row) -> Option<(&FileResult, &LineMatch)> {
        match row {
            Row::Match(f, m) => {
                let file = &self.results[f];
                Some((file, &file.matches[m]))
            }
            Row::File(_) => None,
        }
    }

    pub fn selected_row(&self) -> Option<Row> {
        self.rows.get(self.selected?).copied()
    }

    /// Down from the input: the first result.
    pub fn enter_results(&mut self) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        self.in_input = false;
        self.selected = Some(self.selected.unwrap_or(0));
        self.follow_selection = true;
        true
    }

    /// Moves the selection; above the first row, the keys go back to the
    /// input.
    pub fn move_selection(&mut self, delta: isize) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        match self.selected {
            Some(0) if delta == -1 => self.in_input = true,
            Some(i) => self.selected = Some(i.saturating_add_signed(delta).min(last)),
            None => self.selected = Some(0),
        }
        self.follow_selection = true;
    }

    pub fn page(&mut self, pages: isize) {
        self.move_selection(pages * self.height.max(1) as isize);
    }

    /// Shows or hides a file's matches.
    pub fn toggle(&mut self, file: usize) {
        let path = self.results[file].path.clone();
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        self.rebuild();
        self.selected = self.rows.iter().position(|&r| r == Row::File(file));
        self.follow_selection = true;
    }

    /// Whether every file's matches are hidden (and there are files).
    pub fn all_collapsed(&self) -> bool {
        !self.results.is_empty()
            && self
                .results
                .iter()
                .all(|f| self.collapsed.contains(&f.path))
    }

    /// Collapse All: every file's matches hidden; when they are, shown.
    pub fn toggle_all(&mut self) {
        if self.all_collapsed() {
            self.collapsed.clear();
        } else {
            self.collapsed = self.results.iter().map(|f| f.path.clone()).collect();
        }
        // The selection stays on its file.
        let file = self.selected_row().map(|row| match row {
            Row::File(file) | Row::Match(file, _) => file,
        });
        self.rebuild();
        self.selected = file.and_then(|file| self.rows.iter().position(|&r| r == Row::File(file)));
        self.follow_selection = true;
    }

    /// Selects the row at a row of the viewport.
    pub fn click(&mut self, row: usize) -> Option<Row> {
        let index = self.scroll + row;
        let row = *self.rows.get(index)?;
        self.selected = Some(index);
        self.in_input = false;
        Some(row)
    }

    pub fn scroll_wheel(&mut self, delta: isize) {
        let max = self.rows.len().saturating_sub(self.height);
        self.scroll = self
            .scroll
            .saturating_add_signed(delta * WHEEL_ROWS as isize)
            .min(max);
    }

    /// Called by the renderer with the list's height.
    pub fn prepare_view(&mut self, height: usize) {
        self.height = height.max(1);
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(self.height));
        if !std::mem::take(&mut self.follow_selection) {
            return;
        }
        if let Some(i) = self.selected {
            if i < self.scroll {
                self.scroll = i;
            } else if i >= self.scroll + self.height {
                self.scroll = i + 1 - self.height;
            }
        }
    }
}

/// The matcher for a query, as the find widget's options make it.
fn matcher(query: &str, options: Options) -> Result<RegexMatcher, String> {
    RegexMatcherBuilder::new()
        .case_insensitive(!options.case)
        .word(options.word)
        .fixed_strings(!options.regex)
        .build(query)
        .map_err(|err| err.to_string())
}

/// Searches the files under `root` (`.gitignore` respected, hidden files
/// included, `files.exclude` skipped, binary files passed over), giving
/// each file with matches to `found`, until it returns `false`. Returns
/// whether it stopped at [`LIMIT`].
fn search(
    root: &Path,
    exclude: &Exclude,
    matcher: &RegexMatcher,
    mut found: impl FnMut(FileResult) -> bool,
) -> bool {
    let mut searcher = SearcherBuilder::new()
        .line_number(true)
        .binary_detection(BinaryDetection::quit(b'\x00'))
        .build();
    let walk = WalkBuilder::new(root)
        .hidden(false)
        .ignore(false)
        .filter_entry({
            let exclude = exclude.clone();
            move |entry| !exclude.excludes(entry.path())
        })
        .sort_by_file_path(|a, b| a.cmp(b))
        .build();
    let mut total = 0;
    for entry in walk.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let mut matches = Vec::new();
        let sink = UTF8(|line_number, line| {
            let line = line.trim_end_matches(['\n', '\r']);
            let _ = matcher.find_iter(line.as_bytes(), |m| {
                matches.push(line_match(
                    line_number as usize - 1,
                    line,
                    m.start()..m.end(),
                ));
                total + matches.len() < LIMIT
            });
            Ok(total + matches.len() < LIMIT)
        });
        // Unreadable files and files that are not UTF-8 are passed over.
        let _ = searcher.search_path(matcher, entry.path(), sink);
        if matches.is_empty() {
            continue;
        }
        total += matches.len();
        let path = entry.into_path();
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .display()
            .to_string();
        if !found(FileResult {
            path,
            relative,
            matches,
        }) {
            return false;
        }
        if total >= LIMIT {
            return true;
        }
    }
    false
}

/// A match in `line` at the byte range `bytes`, in chars.
fn line_match(line_number: usize, line: &str, bytes: Range<usize>) -> LineMatch {
    let start = line[..bytes.start].chars().count();
    let len = line[bytes.clone()].chars().count();
    LineMatch {
        line: line_number,
        text: line.chars().take(LINE_CHARS.max(start + len)).collect(),
        range: start..start + len,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vcrust-search-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        dir
    }

    fn found(root: &Path, query: &str, options: Options) -> Vec<(String, usize, Range<usize>)> {
        let mut out = Vec::new();
        search(
            root,
            &Exclude::new(root),
            &matcher(query, options).unwrap(),
            |file| {
                for m in &file.matches {
                    out.push((file.relative.replace('\\', "/"), m.line, m.range.clone()));
                }
                true
            },
        );
        out
    }

    #[test]
    fn finds_matches_in_files_by_options() {
        let root = temp_dir("options");
        std::fs::write(root.join("src/a.rs"), "let Foo = foo;\nfoobar\n").unwrap();
        std::fs::write(root.join("b.txt"), "ä foo\n").unwrap();
        std::fs::write(root.join("bin"), b"foo\0").unwrap();
        let plain = Options::default();
        assert_eq!(
            found(&root, "foo", plain),
            [
                ("b.txt".into(), 0, 2..5),
                ("src/a.rs".into(), 0, 4..7),
                ("src/a.rs".into(), 0, 10..13),
                ("src/a.rs".into(), 1, 0..3),
            ],
            "binary files skipped, chars not bytes"
        );
        let word_case = Options {
            case: true,
            word: true,
            ..plain
        };
        assert_eq!(found(&root, "foo", word_case).len(), 2);
        let regex = Options {
            regex: true,
            ..plain
        };
        assert_eq!(found(&root, "fo+b", regex), [("src/a.rs".into(), 1, 0..4)]);
        assert!(matcher("(", regex).is_err());
        assert_eq!(found(&root, "(", plain).len(), 0, "a literal paren");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn gitignored_files_are_left_out() {
        let root = temp_dir("ignore");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("target")).unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n").unwrap();
        std::fs::write(root.join("target/x.rs"), "needle\n").unwrap();
        std::fs::write(root.join("src/y.rs"), "needle\n").unwrap();
        let hits = found(&root, "needle", Options::default());
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "src/y.rs");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rows_group_matches_under_files_and_collapse() {
        let mut view = SearchView::default();
        let generation = view.generation.load(Ordering::SeqCst);
        let file = |name: &str, n: usize| FileResult {
            path: PathBuf::from(name),
            relative: name.into(),
            matches: (0..n)
                .map(|line| LineMatch {
                    line,
                    text: "x".into(),
                    range: 0..1,
                })
                .collect(),
        };
        view.on_event(SearchEvent::File(generation, file("a", 2)));
        view.on_event(SearchEvent::File(generation, file("b", 1)));
        view.on_event(SearchEvent::File(generation + 7, file("stale", 1)));
        assert_eq!(view.counts(), (3, 2));
        assert_eq!(
            view.rows(),
            [
                Row::File(0),
                Row::Match(0, 0),
                Row::Match(0, 1),
                Row::File(1),
                Row::Match(1, 0)
            ]
        );
        view.toggle(0);
        assert_eq!(view.rows(), [Row::File(0), Row::File(1), Row::Match(1, 0)]);
        assert_eq!(view.selected_row(), Some(Row::File(0)));
        view.move_selection(-1);
        assert!(view.in_input, "up from the first row");
    }

    #[test]
    fn files_exclude_is_left_out() {
        let root = temp_dir("exclude");
        std::fs::create_dir_all(root.join("skip")).unwrap();
        std::fs::write(root.join("src/a.txt"), "needle\n").unwrap();
        std::fs::write(root.join("skip/b.txt"), "needle\n").unwrap();
        let mut files = Vec::new();
        search(
            &root,
            &Exclude::of(&root, &["**/skip"]),
            &matcher("needle", Options::default()).unwrap(),
            |file| {
                files.push(file.relative.replace('\\', "/"));
                true
            },
        );
        assert_eq!(files, ["src/a.txt"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
