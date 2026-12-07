//! The explorer tree: the workspace's files, loaded one folder at a time as
//! folders are expanded.
//!
//! Follows the user's VS Code settings: folders first, files sorted by type
//! (`explorer.sortOrder: type`), no compact folders, and VS Code's default
//! `files.exclude`. Git-ignored entries stay visible but are marked, as in
//! VS Code. Only loaded folders are watched for changes, so a large ignored
//! folder costs nothing until it is opened.

use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use ignore::WalkBuilder;
use notify::{RecursiveMode, Watcher};

use crate::exclude::Exclude;

/// Mouse wheel step, in rows.
const WHEEL_ROWS: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    /// Matched by a `.gitignore` (or inside an ignored folder).
    pub ignored: bool,
}

/// The buttons of the explorer's header, as VS Code shows over its tree.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    NewFile,
    NewFolder,
    CollapseAll,
}

impl Action {
    pub const ALL: [Self; 3] = [Self::NewFile, Self::NewFolder, Self::CollapseAll];
}

/// One visible line of the tree.
#[derive(Clone, Debug)]
pub struct Row {
    pub entry: Entry,
    pub depth: usize,
    pub expanded: bool,
}

struct Loaded {
    /// Whether the folder itself is ignored: its entries inherit it.
    ignored: bool,
    entries: Vec<Entry>,
}

pub struct Explorer {
    root: PathBuf,
    /// Listings of the folders currently shown (and watched).
    loaded: HashMap<PathBuf, Loaded>,
    /// Expanded folders. Kept when a parent collapses, so re-expanding the
    /// parent restores them.
    expanded: HashSet<PathBuf>,
    rows: Vec<Row>,
    selected: Option<PathBuf>,
    scroll: usize,
    height: usize,
    /// Set by keyboard moves: the next render scrolls the selection into view.
    follow_selection: bool,
    watcher: Option<Box<dyn Watcher>>,
    error: Option<String>,
}

impl Explorer {
    /// `watcher` is told which folders to watch; `None` disables live updates.
    pub fn new(root: PathBuf, watcher: Option<Box<dyn Watcher>>) -> Self {
        let mut explorer = Self {
            root,
            loaded: HashMap::new(),
            expanded: HashSet::new(),
            rows: Vec::new(),
            selected: None,
            scroll: 0,
            height: 1,
            follow_selection: true,
            watcher,
            error: None,
        };
        explorer.rebuild();
        explorer.selected = explorer.rows.first().map(|row| row.entry.path.clone());
        explorer
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn scroll(&self) -> usize {
        self.scroll
    }

    pub fn selected_index(&self) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        self.rows.iter().position(|row| &row.entry.path == selected)
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.selected_index().map(|i| &self.rows[i].entry)
    }

    /// The row drawn at a row of the viewport.
    pub fn row_at(&self, row: usize) -> Option<&Row> {
        self.rows.get(self.scroll + row)
    }

    /// Where a new file or a paste goes: the selected folder, or the folder
    /// of the selected file; the root without a selection.
    pub fn target_dir(&self) -> PathBuf {
        match self.selected_entry() {
            Some(entry) if entry.is_dir => entry.path.clone(),
            Some(entry) => entry
                .path
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf),
            None => self.root.clone(),
        }
    }

    /// The open folders, for the session.
    pub fn expanded(&self) -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = self.expanded.iter().cloned().collect();
        dirs.sort();
        dirs
    }

    /// Opens the folders of a restored session that are still there.
    pub fn restore_expanded(&mut self, dirs: Vec<PathBuf>) {
        self.expanded = dirs
            .into_iter()
            .filter(|dir| dir.starts_with(&self.root) && dir.is_dir())
            .collect();
        self.rebuild();
    }

    /// Collapses every folder, as the header's button does.
    pub fn collapse_all(&mut self) {
        self.expanded.clear();
        let root = self.root.clone();
        let keep = self.loaded.remove(&root);
        self.unload(&root);
        if let Some(keep) = keep {
            self.loaded.insert(root, keep);
        }
        self.rebuild();
        self.follow_selection = true;
    }

    /// Lists every loaded folder again, as `files.exclude` changed.
    pub fn reload(&mut self) {
        let root = self.root.clone();
        self.unload(&root);
        self.rebuild();
    }

    /// The last listing or watching error, for the status bar.
    pub fn take_error(&mut self) -> Option<String> {
        self.error.take()
    }

    // ── Loading ─────────────────────────────────────────────────────────

    fn ensure_loaded(&mut self, dir: &Path, ignored: bool) -> Vec<Entry> {
        if let Some(loaded) = self.loaded.get(dir) {
            return loaded.entries.clone();
        }
        let exclude = Exclude::new(&self.root);
        let entries = list_dir(dir, ignored, &exclude).unwrap_or_else(|err| {
            self.error = Some(format!("Cannot read {}: {err}", dir.display()));
            Vec::new()
        });
        if let Some(watcher) = &mut self.watcher
            && let Err(err) = watcher.watch(dir, RecursiveMode::NonRecursive)
        {
            self.error = Some(format!("Cannot watch {}: {err}", dir.display()));
        }
        self.loaded.insert(
            dir.to_path_buf(),
            Loaded {
                ignored,
                entries: entries.clone(),
            },
        );
        entries
    }

    /// Forgets the listings of `dir` and everything below it.
    fn unload(&mut self, dir: &Path) {
        let gone: Vec<PathBuf> = self
            .loaded
            .keys()
            .filter(|path| path.starts_with(dir))
            .cloned()
            .collect();
        for path in gone {
            self.loaded.remove(&path);
            if let Some(watcher) = &mut self.watcher {
                let _ = watcher.unwatch(&path);
            }
        }
    }

    /// Recomputes the visible rows, loading newly expanded folders.
    fn rebuild(&mut self) {
        let previous = self.selected_index();
        let mut rows = Vec::new();
        let root = self.root.clone();
        self.push_rows(&root, false, 0, &mut rows);
        self.rows = rows;

        // If the selected entry vanished, select whatever took its place.
        if self.selected_index().is_none() {
            let last = self.rows.len().checked_sub(1);
            self.selected = previous
                .zip(last)
                .map(|(i, last)| self.rows[i.min(last)].entry.path.clone());
        }
    }

    fn push_rows(&mut self, dir: &Path, ignored: bool, depth: usize, rows: &mut Vec<Row>) {
        for entry in self.ensure_loaded(dir, ignored) {
            let expanded = entry.is_dir && self.expanded.contains(&entry.path);
            let (path, ignored) = (entry.path.clone(), entry.ignored);
            rows.push(Row {
                entry,
                depth,
                expanded,
            });
            if expanded {
                self.push_rows(&path, ignored, depth + 1, rows);
            }
        }
    }

    /// Reacts to file system events. Returns whether the tree changed.
    pub fn files_changed(&mut self, paths: &[PathBuf]) -> bool {
        // A changed .gitignore can change any listing below it.
        if paths
            .iter()
            .any(|p| p.file_name().is_some_and(|n| n == ".gitignore"))
        {
            let root = self.root.clone();
            self.unload(&root);
            self.rebuild();
            return true;
        }

        let mut dirs = HashSet::new();
        for path in paths {
            if let Some(parent) = path.parent()
                && self.loaded.contains_key(parent)
            {
                dirs.insert(parent.to_path_buf());
            }
            if self.loaded.contains_key(path) {
                dirs.insert(path.clone());
            }
        }
        if dirs.is_empty() {
            return false;
        }

        let exclude = Exclude::new(&self.root);
        for dir in dirs {
            let Some(loaded) = self.loaded.get(&dir) else {
                continue; // Unloaded along with a removed parent.
            };
            match list_dir(&dir, loaded.ignored, &exclude) {
                Ok(entries) => {
                    if let Some(loaded) = self.loaded.get_mut(&dir) {
                        loaded.entries = entries;
                    }
                }
                Err(_) => {
                    // The folder itself is gone.
                    self.expanded.remove(&dir);
                    self.unload(&dir);
                }
            }
        }
        self.rebuild();
        true
    }

    // ── Expanding ───────────────────────────────────────────────────────

    fn set_expanded(&mut self, dir: &Path, expand: bool) {
        if expand {
            self.expanded.insert(dir.to_path_buf());
        } else {
            self.expanded.remove(dir);
            self.unload(dir);
        }
        self.rebuild();
    }

    /// Expands the folders down to `path` and selects it (VS Code's
    /// `explorer.autoReveal`). Paths outside the workspace are ignored.
    pub fn reveal(&mut self, path: &Path) {
        let Some(parent) = path
            .strip_prefix(&self.root)
            .ok()
            .and_then(|relative| relative.parent())
        else {
            return;
        };
        let mut dir = self.root.clone();
        for component in parent.components() {
            dir.push(component);
            self.expanded.insert(dir.clone());
        }
        self.rebuild();
        if self.rows.iter().any(|row| row.entry.path == path) {
            self.selected = Some(path.to_path_buf());
            self.follow_selection = true;
        }
    }

    // ── Selection ───────────────────────────────────────────────────────

    fn select_index(&mut self, index: usize) {
        if let Some(row) = self.rows.get(index) {
            self.selected = Some(row.entry.path.clone());
            self.follow_selection = true;
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let Some(last) = self.rows.len().checked_sub(1) else {
            return;
        };
        let index = match self.selected_index() {
            Some(i) => i.saturating_add_signed(delta).min(last),
            None => 0,
        };
        self.select_index(index);
    }

    pub fn page(&mut self, pages: isize) {
        self.move_selection(pages * self.height as isize);
    }

    pub fn select_first(&mut self) {
        self.select_index(0);
    }

    pub fn select_last(&mut self) {
        self.select_index(self.rows.len().saturating_sub(1));
    }

    /// Right arrow: expands a folder, or steps into an expanded one.
    pub fn expand_or_enter(&mut self) {
        let Some(i) = self.selected_index() else {
            return;
        };
        let row = &self.rows[i];
        if !row.entry.is_dir {
            return;
        }
        if !row.expanded {
            let path = row.entry.path.clone();
            self.set_expanded(&path, true);
        } else if self
            .rows
            .get(i + 1)
            .is_some_and(|next| next.depth > row.depth)
        {
            self.select_index(i + 1);
        }
    }

    /// Left arrow: collapses a folder, or steps out to the parent folder.
    pub fn collapse_or_leave(&mut self) {
        let Some(i) = self.selected_index() else {
            return;
        };
        let row = &self.rows[i];
        if row.expanded {
            let path = row.entry.path.clone();
            self.set_expanded(&path, false);
        } else if let Some(parent) = row.entry.path.parent()
            && parent != self.root
        {
            self.selected = Some(parent.to_path_buf());
            self.follow_selection = true;
        }
    }

    /// Enter or click: toggles a folder, or returns a file to open.
    pub fn activate(&mut self) -> Option<PathBuf> {
        let row = &self.rows[self.selected_index()?];
        let path = row.entry.path.clone();
        if row.entry.is_dir {
            let expand = !row.expanded;
            self.set_expanded(&path, expand);
            None
        } else {
            Some(path)
        }
    }

    /// Selects the entry at a row of the viewport, without opening it (a
    /// right click). Whether there was one.
    pub fn select_row(&mut self, row: usize) -> bool {
        let index = self.scroll + row;
        self.select_index(index);
        index < self.rows.len()
    }

    /// Selects and activates the entry at a row of the viewport.
    pub fn click(&mut self, row: usize) -> Option<PathBuf> {
        let index = self.scroll + row;
        if index >= self.rows.len() {
            return None;
        }
        self.select_index(index);
        self.activate()
    }

    // ── Viewport ────────────────────────────────────────────────────────

    pub fn scroll_wheel(&mut self, delta: isize) {
        let max = self.rows.len().saturating_sub(self.height);
        self.scroll = self
            .scroll
            .saturating_add_signed(delta * WHEEL_ROWS as isize)
            .min(max);
    }

    /// Called by the renderer with the tree's height.
    pub fn prepare_view(&mut self, height: usize) {
        self.height = height.max(1);
        self.scroll = self.scroll.min(self.rows.len().saturating_sub(self.height));
        if !std::mem::take(&mut self.follow_selection) {
            return;
        }
        if let Some(i) = self.selected_index() {
            if i < self.scroll {
                self.scroll = i;
            } else if i >= self.scroll + self.height {
                self.scroll = i + 1 - self.height;
            }
        }
    }
}

/// Lists a folder, sorted, without what `files.exclude` leaves out. Entries
/// matched by a `.gitignore` are marked, as is everything inside an ignored
/// folder.
fn list_dir(dir: &Path, ignored: bool, exclude: &Exclude) -> io::Result<Vec<Entry>> {
    // The `ignore` crate applies .gitignore files (from parent folders too,
    // and only inside a git repository, like git). Whatever it skips is ignored.
    let mut kept = HashSet::new();
    if !ignored {
        let walk = WalkBuilder::new(dir)
            .max_depth(Some(1))
            .hidden(false)
            .ignore(false)
            .build();
        for entry in walk.flatten() {
            if entry.depth() == 1 {
                kept.insert(entry.file_name().to_owned());
            }
        }
    }

    let mut entries = Vec::new();
    for item in fs::read_dir(dir)? {
        let Ok(item) = item else { continue };
        let file_name = item.file_name();
        let name = file_name.to_string_lossy().into_owned();
        let path = item.path();
        if exclude.excludes(&path) {
            continue;
        }
        // Follow symlinks to decide whether an entry is a folder.
        let is_dir = item.file_type().is_ok_and(|t| t.is_dir()) || path.is_dir();
        entries.push(Entry {
            ignored: ignored || !kept.contains(&file_name),
            name,
            path,
            is_dir,
        });
    }
    entries.sort_by(compare_entries);
    Ok(entries)
}

/// Folders first, by name; then files by extension, then name.
fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    b.is_dir.cmp(&a.is_dir).then_with(|| {
        let by_type = if a.is_dir {
            Ordering::Equal
        } else {
            natural_cmp(extension(&a.name), extension(&b.name))
        };
        by_type
            .then_with(|| natural_cmp(&a.name, &b.name))
            .then_with(|| a.name.cmp(&b.name))
    })
}

/// Like Node's `path.extname`: `.gitignore` has none.
fn extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(0) | None => "",
        Some(i) => &name[i + 1..],
    }
}

/// Case-insensitive comparison where runs of digits compare as numbers, so
/// `file2` sorts before `file10`.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut digits = String::new();
                    while let Some(c) = it.next_if(char::is_ascii_digit) {
                        digits.push(c);
                    }
                    digits.trim_start_matches('0').to_owned()
                };
                let (x, y) = (take(&mut a), take(&mut b));
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(&y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
                a.next();
                b.next();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempTree(PathBuf);

    impl TempTree {
        fn new(name: &str, files: &[&str]) -> Self {
            let root =
                std::env::temp_dir().join(format!("vcrust-ex-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for file in files {
                let path = root.join(file);
                if file.ends_with('/') {
                    fs::create_dir_all(&path).unwrap();
                } else {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, "").unwrap();
                }
            }
            Self(fs::canonicalize(root).unwrap())
        }
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(explorer: &Explorer) -> Vec<String> {
        explorer
            .rows()
            .iter()
            .map(|row| format!("{}{}", "  ".repeat(row.depth), row.entry.name))
            .collect()
    }

    #[test]
    fn sorts_by_type_and_hides_excluded() {
        let tree = TempTree::new(
            "sort",
            &[
                "b/",
                "A/",
                ".git/",
                ".DS_Store",
                "z.md",
                "a.rs",
                "c.md",
                "Cargo.toml",
                "LICENSE",
                ".gitignore",
                "file10.rs",
                "file2.rs",
            ],
        );
        let explorer = Explorer::new(tree.0.clone(), None);
        assert_eq!(
            names(&explorer),
            [
                "A",
                "b",
                ".gitignore",
                "LICENSE",
                "c.md",
                "z.md",
                "a.rs",
                "file2.rs",
                "file10.rs",
                "Cargo.toml"
            ]
        );
    }

    #[test]
    fn marks_gitignored_entries_and_their_contents() {
        let tree = TempTree::new(
            "ignored",
            &[".git/", "target/debug/app", "src/main.rs", "notes.log"],
        );
        fs::write(tree.0.join(".gitignore"), "target\n*.log\n").unwrap();
        let mut explorer = Explorer::new(tree.0.clone(), None);
        explorer.reveal(&tree.0.join("target/debug/app"));

        let ignored: Vec<(String, bool)> = explorer
            .rows()
            .iter()
            .map(|row| (row.entry.name.clone(), row.entry.ignored))
            .collect();
        assert_eq!(
            ignored,
            [
                ("src".into(), false),
                ("target".into(), true),
                ("debug".into(), true),
                ("app".into(), true),
                (".gitignore".into(), false),
                ("notes.log".into(), true),
            ]
        );
    }

    #[test]
    fn keyboard_navigation_expands_and_collapses() {
        let tree = TempTree::new("nav", &["src/ui/mod.rs", "src/main.rs", "README.md"]);
        let mut explorer = Explorer::new(tree.0.clone(), None);
        assert_eq!(names(&explorer), ["src", "README.md"]);

        explorer.expand_or_enter(); // expand src
        assert_eq!(names(&explorer), ["src", "  ui", "  main.rs", "README.md"]);
        explorer.expand_or_enter(); // step into src
        assert_eq!(explorer.selected_index(), Some(1));
        explorer.expand_or_enter(); // expand ui
        explorer.move_selection(1);
        assert_eq!(explorer.activate(), Some(tree.0.join("src/ui/mod.rs")));

        explorer.collapse_or_leave(); // file: go to parent ui
        assert_eq!(explorer.selected_index(), Some(1));
        explorer.collapse_or_leave(); // collapse ui
        explorer.collapse_or_leave(); // go to src
        explorer.collapse_or_leave(); // collapse src
        assert_eq!(names(&explorer), ["src", "README.md"]);

        // Re-expanding src restores the state of folders inside it.
        explorer.expand_or_enter(); // expand src
        explorer.move_selection(1); // ui
        explorer.expand_or_enter(); // expand ui
        explorer.move_selection(-1); // src
        explorer.collapse_or_leave(); // collapse src; ui stays expanded
        assert_eq!(names(&explorer), ["src", "README.md"]);
        explorer.expand_or_enter();
        assert_eq!(
            names(&explorer),
            ["src", "  ui", "    mod.rs", "  main.rs", "README.md"]
        );
    }

    #[test]
    fn reveal_expands_ancestors_and_selects() {
        let tree = TempTree::new("reveal", &["a/b/c.txt", "z.txt"]);
        let mut explorer = Explorer::new(tree.0.clone(), None);
        explorer.reveal(&tree.0.join("a/b/c.txt"));
        assert_eq!(names(&explorer), ["a", "  b", "    c.txt", "z.txt"]);
        assert_eq!(explorer.selected_index(), Some(2));

        explorer.reveal(Path::new("/somewhere/else.txt"));
        assert_eq!(
            explorer.selected_index(),
            Some(2),
            "outside paths are ignored"
        );
    }

    #[test]
    fn file_changes_reload_loaded_folders() {
        let tree = TempTree::new("changes", &["a/x.txt", "b.txt"]);
        let mut explorer = Explorer::new(tree.0.clone(), None);
        explorer.select_last();

        fs::write(tree.0.join("c.txt"), "").unwrap();
        assert!(explorer.files_changed(&[tree.0.join("c.txt")]));
        assert_eq!(names(&explorer), ["a", "b.txt", "c.txt"]);

        // Changes inside a folder that is not expanded are not loaded.
        assert!(!explorer.files_changed(&[tree.0.join("a/y.txt")]));

        // Deleting the selected entry selects its neighbour.
        assert_eq!(explorer.selected_index(), Some(1));
        fs::remove_file(tree.0.join("b.txt")).unwrap();
        explorer.files_changed(&[tree.0.join("b.txt")]);
        assert_eq!(names(&explorer), ["a", "c.txt"]);
        assert_eq!(explorer.selected_index(), Some(1));
    }

    #[test]
    fn scroll_keeps_selection_visible() {
        let files: Vec<String> = (0..20).map(|i| format!("f{i:02}.txt")).collect();
        let refs: Vec<&str> = files.iter().map(String::as_str).collect();
        let tree = TempTree::new("scroll", &refs);
        let mut explorer = Explorer::new(tree.0.clone(), None);
        explorer.prepare_view(5);
        explorer.page(1);
        explorer.prepare_view(5);
        assert_eq!(explorer.selected_index(), Some(5));
        assert_eq!(explorer.scroll(), 1);
        explorer.scroll_wheel(10);
        assert_eq!(explorer.scroll(), 15, "clamped to the last page");
        assert_eq!(explorer.click(4), Some(tree.0.join("f19.txt")));
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("file2", "file10"), Ordering::Less);
        assert_eq!(natural_cmp("File", "file"), Ordering::Equal);
        assert_eq!(natural_cmp("a01", "a1"), Ordering::Equal);
        assert_eq!(extension(".gitignore"), "");
        assert_eq!(extension("a.tar.gz"), "gz");
    }
}
