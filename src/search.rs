//! The Search view: ripgrep's engine over the `ignore` walk (`.gitignore`
//! respected), results by file, open files as edited. Runs on its own thread,
//! one event per file; typing cancels it. With its replace input, Replace in
//! Files.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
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

use crate::{
    events::AppEvent,
    exclude::Exclude,
    field::Field,
    find::{Options, Replacer, is_whole_word},
};

/// `search.maxResults`.
pub const LIMIT: usize = 20_000;
/// Chars kept per line.
const LINE_CHARS: usize = 250;
/// Rows per wheel step.
const WHEEL_ROWS: usize = 3;

/// A match: line and range.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    /// From 0.
    pub line: usize,
    /// Up to [`LINE_CHARS`].
    pub text: String,
    /// In chars.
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

/// Search thread events, tagged with their search.
pub enum SearchEvent {
    File(u64, FileResult),
    /// Finished; `true` if it hit [`LIMIT`].
    Done(u64, bool),
}

/// Title buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Refresh,
    Clear,
    /// Expand All when all are collapsed.
    CollapseAll,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::Refresh, Self::Clear, Self::CollapseAll];
}

/// What a replace covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// File index, match index.
    Match(usize, usize),
    /// A file's matches.
    File(usize),
    /// Every file's.
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// Index into the results.
    File(usize),
    /// File index, match index.
    Match(usize, usize),
}

#[derive(Default)]
pub struct SearchView {
    pub query: Field,
    pub options: Options,
    pub replacement: Field,
    /// The replace input shows.
    pub replacing: bool,
    /// Keys go to an input, else the results.
    pub in_input: bool,
    /// The input is the replacement's.
    pub in_replace: bool,
    results: Vec<FileResult>,
    /// Files with matches hidden.
    collapsed: HashSet<PathBuf>,
    rows: Vec<Row>,
    selected: Option<usize>,
    scroll: usize,
    height: usize,
    follow_selection: bool,
    /// Row to select again once the search rerun after a replace has it.
    reselect: Option<usize>,
    /// Current search; older events are stale.
    generation: Arc<AtomicU64>,
    pub running: bool,
    /// Hit [`LIMIT`].
    pub limited: bool,
    /// Invalid regex.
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

    /// Matches and files.
    pub fn counts(&self) -> (usize, usize) {
        let matches = self.results.iter().map(|f| f.matches.len()).sum();
        (matches, self.results.len())
    }

    /// The focused input.
    pub fn field(&mut self) -> &mut Field {
        if self.in_replace && self.replacing {
            &mut self.replacement
        } else {
            &mut self.query
        }
    }

    /// Shows or hides the replace input; hiding it moves typing to the query.
    pub fn toggle_replace(&mut self) {
        self.replacing = !self.replacing;
        self.in_replace = false;
    }

    /// The replacer while the replace input shows; `None` without a query or
    /// with an invalid regex.
    pub fn replacer(&self) -> Option<Replacer> {
        if !self.replacing {
            return None;
        }
        Replacer::new(&self.query.text, self.options, &self.replacement.text)
    }

    /// The selected row's match or file.
    pub fn selected_scope(&self) -> Option<Scope> {
        Some(match self.selected_row()? {
            Row::File(file) => Scope::File(file),
            Row::Match(file, m) => Scope::Match(file, m),
        })
    }

    /// Searches `root`, cancelling any previous search. `unsaved` holds open
    /// files' text, searched in place of what is on disk.
    pub fn start(&mut self, root: &Path, tx: &Sender<AppEvent>, unsaved: HashMap<PathBuf, String>) {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        // From the results (after a replace), come back to the same row.
        self.reselect = self.selected.filter(|_| !self.in_input);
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
        // Read here: tests have per-thread settings.
        let exclude = Exclude::for_search(&root);
        let word = self.options.word;
        thread::spawn(move || {
            let limited = search(&root, &exclude, (&matcher, word), &unsaved, |file| {
                current.load(Ordering::SeqCst) == generation
                    && tx
                        .send(AppEvent::Search(SearchEvent::File(generation, file)))
                        .is_ok()
            });
            let _ = tx.send(AppEvent::Search(SearchEvent::Done(generation, limited)));
        });
    }

    /// Handles a search event; drops stale ones.
    pub fn on_event(&mut self, event: SearchEvent) {
        let current = self.generation.load(Ordering::SeqCst);
        match event {
            SearchEvent::File(generation, file) if generation == current => {
                self.results.push(file);
                self.rebuild();
                if let Some(row) = self.reselect
                    && row < self.rows.len()
                {
                    self.reselect = None;
                    self.selected = Some(row);
                    self.follow_selection = true;
                }
            }
            SearchEvent::Done(generation, limited) if generation == current => {
                self.running = false;
                self.limited = limited;
                // Fewer rows now: the last.
                if self.reselect.take().is_some() && !self.rows.is_empty() {
                    self.selected = Some(self.rows.len() - 1);
                    self.follow_selection = true;
                }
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

    /// Down from the input: first result.
    pub fn enter_results(&mut self) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        self.in_input = false;
        self.selected = Some(self.selected.unwrap_or(0));
        self.follow_selection = true;
        true
    }

    /// Moves the selection; above the top returns to the input.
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

    /// Toggles a file's matches.
    pub fn toggle(&mut self, file: usize) {
        let path = self.results[file].path.clone();
        if !self.collapsed.remove(&path) {
            self.collapsed.insert(path);
        }
        self.rebuild();
        self.selected = self.rows.iter().position(|&r| r == Row::File(file));
        self.follow_selection = true;
    }

    /// Whether there are files and all are collapsed.
    pub fn all_collapsed(&self) -> bool {
        !self.results.is_empty()
            && self
                .results
                .iter()
                .all(|f| self.collapsed.contains(&f.path))
    }

    /// Collapses all, or expands if all are collapsed.
    pub fn toggle_all(&mut self) {
        if self.all_collapsed() {
            self.collapsed.clear();
        } else {
            self.collapsed = self.results.iter().map(|f| f.path.clone()).collect();
        }
        // Keep the selection on its file.
        let file = self.selected_row().map(|row| match row {
            Row::File(file) | Row::Match(file, _) => file,
        });
        self.rebuild();
        self.selected = file.and_then(|file| self.rows.iter().position(|&r| r == Row::File(file)));
        self.follow_selection = true;
    }

    /// Selects `row`, in the results.
    pub fn select_row(&mut self, row: Row) {
        if let Some(index) = self.rows.iter().position(|&r| r == row) {
            self.selected = Some(index);
            self.in_input = false;
            self.follow_selection = true;
        }
    }

    /// Selects the item at viewport `row`.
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

    /// Called with the list height.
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

/// A matcher for `query` with the find options.
fn matcher(query: &str, options: Options) -> Result<RegexMatcher, String> {
    if options.regex {
        // As typed first, for its errors. Then with `$` before a `\r\n` too:
        // the searcher leaves the `\r` on the line.
        build(query, options)?;
        return build(&format!("(?mR){query}"), options);
    }
    build(query, options)
}

fn build(query: &str, options: Options) -> Result<RegexMatcher, String> {
    RegexMatcherBuilder::new()
        .case_insensitive(!options.case)
        .fixed_strings(!options.regex)
        .build(query)
        .map_err(|err| err.to_string())
}

/// Searches `root` (gitignore respected, hidden included, `files.exclude` and
/// binaries skipped), the text in `unsaved` in place of those files', passing
/// files with matches to `found` until it returns `false`. With `word`, only
/// whole words, as Find and Replace tell them. Returns whether it hit
/// [`LIMIT`].
fn search(
    root: &Path,
    exclude: &Exclude,
    (matcher, word): (&RegexMatcher, bool),
    unsaved: &HashMap<PathBuf, String>,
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
                // As Find: empty ones aren't matches (and may split a char).
                if m.is_empty() || (word && !is_whole_word(line, m.start(), m.end())) {
                    return true;
                }
                matches.push(line_match(
                    line_number as usize - 1,
                    line,
                    m.start()..m.end(),
                ));
                total + matches.len() < LIMIT
            });
            Ok(total + matches.len() < LIMIT)
        });
        // Skip unreadable and non-UTF-8 files.
        let _ = match unsaved.get(entry.path()) {
            Some(text) => searcher.search_slice(matcher, text.as_bytes(), sink),
            None => searcher.search_path(matcher, entry.path(), sink),
        };
        if matches.is_empty() {
            continue;
        }
        // The searcher breaks lines at `\n` alone; the buffer at a lone `\r`
        // too. A file with one (rare) is matched again by the buffer's lines,
        // for the results to open where they are.
        let text = match unsaved.get(entry.path()) {
            Some(text) => Some(Cow::Borrowed(text.as_str())),
            None => std::fs::read(entry.path())
                .ok()
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .map(Cow::Owned),
        };
        if let Some(text) = text.filter(|text| has_lone_cr(text.as_bytes())) {
            matches = matches_by_lines(matcher, word, &text, LIMIT - total);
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

/// Whether `bytes` break a line at a lone `\r`.
fn has_lone_cr(bytes: &[u8]) -> bool {
    memchr::memchr_iter(b'\r', bytes).any(|at| bytes.get(at + 1) != Some(&b'\n'))
}

/// `matcher`'s matches in `text`, by lines as the buffer breaks them, at
/// most `room`.
fn matches_by_lines(matcher: &RegexMatcher, word: bool, text: &str, room: usize) -> Vec<LineMatch> {
    let mut matches = Vec::new();
    for (number, line) in crate::diff::unbroken_lines(text).enumerate() {
        if matches.len() >= room {
            break;
        }
        let _ = matcher.find_iter(line.as_bytes(), |m| {
            if !m.is_empty() && (!word || is_whole_word(line, m.start(), m.end())) {
                matches.push(line_match(number, line, m.start()..m.end()));
            }
            matches.len() < room
        });
    }
    matches
}

/// A match at byte range `bytes`, in chars.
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
            &Exclude::for_search(root),
            (&matcher(query, options).unwrap(), options.word),
            &HashMap::new(),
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
        // `$` before either line break.
        std::fs::write(root.join("dos.txt"), "a foo\r\nfoo b\r\n").unwrap();
        assert_eq!(
            found(&root, "foo;?$", regex),
            [
                ("b.txt".into(), 0, 2..5),
                ("dos.txt".into(), 0, 2..5),
                ("src/a.rs".into(), 0, 10..14),
            ]
        );
        std::fs::remove_file(root.join("dos.txt")).unwrap();
        // A lone `\r` breaks a line, as in the buffer.
        std::fs::write(root.join("mac.txt"), "a\rfoo\r\nb foo\n").unwrap();
        let mac: Vec<_> = found(&root, "foo", plain)
            .into_iter()
            .filter(|(file, ..)| file == "mac.txt")
            .collect();
        assert_eq!(
            mac,
            [("mac.txt".into(), 1, 0..3), ("mac.txt".into(), 2, 2..5)]
        );
        std::fs::remove_file(root.join("mac.txt")).unwrap();
        assert_eq!(
            found(&root, "x*", regex),
            [],
            "empty matches don't count, as in Find"
        );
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
    fn search_exclude_is_left_out_of_search_only() {
        let root = temp_dir("search-exclude");
        std::fs::create_dir_all(root.join("node_modules")).unwrap();
        std::fs::create_dir_all(root.join("gen")).unwrap();
        std::fs::write(root.join("node_modules/m.txt"), "needle\n").unwrap();
        std::fs::write(root.join("gen/g.txt"), "needle\n").unwrap();
        let files = || {
            let mut files: Vec<String> = found(&root, "needle", Options::default())
                .into_iter()
                .map(|(file, ..)| file.replace('\\', "/"))
                .collect();
            files.dedup();
            files
        };
        assert_eq!(files(), ["gen/g.txt"], "node_modules by default");
        let mut settings = crate::settings::Settings::default();
        settings.search_exclude.insert("**/gen".into(), true.into());
        settings
            .search_exclude
            .insert("**/node_modules".into(), false.into());
        crate::settings::apply(settings);
        assert_eq!(files(), ["node_modules/m.txt"]);
        assert!(!crate::exclude::Exclude::new(&root).excludes(&root.join("gen")));
        crate::settings::apply(crate::settings::Settings::default());
        let _ = std::fs::remove_dir_all(&root);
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
            (&matcher("needle", Options::default()).unwrap(), false),
            &HashMap::new(),
            |file| {
                files.push(file.relative.replace('\\', "/"));
                true
            },
        );
        assert_eq!(files, ["src/a.txt"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn whole_words_are_those_replaced() {
        let root = temp_dir("whole-words");
        // The second file by the buffer's lines, for its lone `\r`.
        std::fs::write(root.join("a.txt"), "a-foo x.foo -food\n").unwrap();
        std::fs::write(root.join("b.txt"), "one\ra-foo\n").unwrap();
        let word = Options {
            word: true,
            ..Options::default()
        };
        assert_eq!(
            found(&root, "-foo", word),
            [("a.txt".into(), 0, 1..5), ("b.txt".into(), 1, 1..5)]
        );
        let replacer = Replacer::new("-foo", word, "+").unwrap();
        assert_eq!(replacer.line("a-foo x.foo -food"), [(1..5, "+".into())]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
