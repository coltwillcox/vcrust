//! Quick Open (Ctrl+P), as VS Code's quick input: every file of the
//! workspace, fuzzy matched as you type, recently opened ones first.
//! `file.rs:42` goes to line 42 of it. Text starting with `:` goes to a line
//! of the active file instead (Ctrl+G), and `>` lists the commands (the
//! command palette, Ctrl+Shift+P). The keyboard shortcuts list (Ctrl+K
//! Ctrl+S) is one too.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use ignore::WalkBuilder;

use crate::{
    commands::{self, Command},
    editor::ViewState,
    field::Field,
    git::Branch,
};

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
    /// `>` - the command palette.
    Commands,
    /// The keyboard shortcuts list: every command with a key.
    Keys,
    /// The branch picker: branches to check out, or a new one to create.
    Branches,
    /// A list given whole (references, definitions), filtered by what is
    /// typed.
    List,
    /// `@` - a symbol of the active file.
    Symbols,
}

/// What a row stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    Command(Command),
    /// A branch to check out.
    Branch {
        name: String,
        remote: bool,
    },
    /// A new branch to create (empty: none typed yet).
    NewBranch(String),
    /// A snippet's body, to insert.
    Snippet(String),
    /// A color theme, by its index in `theme::PALETTES`.
    Theme(usize),
    /// What a commit did to a file, from its history: the file's path
    /// in it, and where it was before when it renamed it.
    CommitFile {
        commit: gix::ObjectId,
        path: PathBuf,
        old_path: Option<PathBuf>,
    },
    /// A stash, to pop, apply or drop.
    Stash {
        index: usize,
        action: crate::git::StashAction,
    },
    /// A language mode for the active document.
    Language(&'static str),
    /// A tab size, for `editor.tabSize`.
    TabSize(usize),
    /// A folder to open in place of this one.
    Folder(PathBuf),
    /// A place in a file (line and char column from 0).
    Location {
        path: PathBuf,
        line: usize,
        col: usize,
    },
}

/// One row of results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// The file name, or the command's title.
    pub label: String,
    /// Which chars of the label the query matched, by index.
    pub label_hits: Vec<usize>,
    /// The folder, relative to the workspace (dimmed).
    pub description: String,
    pub description_hits: Vec<usize>,
    /// A command's key, shown at the right.
    pub key: String,
    pub target: Target,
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
    root: PathBuf,
    /// The workspace's files, listed when first needed.
    files: Option<Vec<File>>,
    /// Recently opened files, the most recent first.
    recent: Vec<PathBuf>,
    /// Commands run from the palette, the most recent first.
    recent_commands: Vec<Command>,
    /// The keyboard shortcuts list, rather than what the text asks for.
    keys: bool,
    /// The branch picker's branches, rather than what the text asks for.
    branches: Option<Vec<Branch>>,
    /// The branch picker only names a new branch.
    create_only: bool,
    /// A list given whole, and what it is (the placeholder).
    list: Option<(String, Vec<Item>)>,
    /// The active file's symbols, for `@` (`None`: still to come).
    symbols: Option<Vec<Item>>,
    /// While going to a line: the active editor's view before, which Esc
    /// brings back.
    pub preview: Option<ViewState>,
}

impl QuickOpen {
    /// Quick Open with `text` typed. `recent` files come first, the most
    /// recent first, and lead the list before anything is typed; so do
    /// `recent_commands` in the palette.
    pub fn new(
        root: &Path,
        text: &str,
        recent: Vec<PathBuf>,
        recent_commands: Vec<Command>,
    ) -> Self {
        let mut quick = Self {
            field: Field::new(text),
            items: Vec::new(),
            selected: 0,
            scroll: 0,
            root: root.to_path_buf(),
            files: None,
            recent,
            recent_commands,
            keys: false,
            branches: None,
            create_only: false,
            list: None,
            symbols: None,
            preview: None,
        };
        quick.update();
        quick
    }

    /// The keyboard shortcuts list: every command with a key, filtered by
    /// words of the title or the key.
    pub fn keyboard_shortcuts(root: &Path) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.keys = true;
        quick.update();
        quick
    }

    /// The branch picker, as VS Code's `Git: Checkout to...`: create a new
    /// branch, then the local branches and the remote ones. With
    /// `create_only` (`Git: Create Branch...`), only the name to type.
    pub fn branches(root: &Path, branches: Vec<Branch>, create_only: bool) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.branches = Some(branches);
        quick.create_only = create_only;
        quick.update();
        quick
    }

    /// A list to pick from, `title` saying what it is.
    pub fn list(root: &Path, title: &str, items: Vec<Item>) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.list = Some((title.to_string(), items));
        quick.update();
        quick
    }

    /// The active file's symbols, for `@`: what is typed after it is
    /// filtered again.
    pub fn set_symbols(&mut self, items: Vec<Item>) {
        self.symbols = Some(items);
        if self.mode() == Mode::Symbols {
            let selected = self.selected;
            self.update();
            self.selected = selected.min(self.items.len().saturating_sub(1));
        }
    }

    /// Whether the symbols have come.
    pub fn has_symbols(&self) -> bool {
        self.symbols.is_some()
    }

    /// A list's title.
    pub fn list_title(&self) -> Option<&str> {
        self.list.as_ref().map(|(title, _)| title.as_str())
    }

    /// Whether the picker only names a new branch.
    pub fn create_only(&self) -> bool {
        self.create_only
    }

    /// Lists the workspace's files, as VS Code's search does: `.gitignore`
    /// rules respected, hidden files kept, `files.exclude` left out.
    fn files(&mut self) -> &[File] {
        let root = &self.root;
        self.files.get_or_insert_with(|| {
            let exclude = crate::exclude::Exclude::new(root);
            WalkBuilder::new(root)
                .hidden(false)
                .ignore(false)
                .filter_entry(move |entry| !exclude.excludes(entry.path()))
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
                .collect()
        })
    }

    /// Filters by what is typed. Files: subsequence matches, best first;
    /// nothing typed lists the recently opened files, the one before the
    /// current first, so Enter goes back to it. Commands: those with every
    /// word typed, recently run ones first, then the rest alphabetically.
    pub fn update(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        match self.mode() {
            Mode::Line => self.items.clear(),
            Mode::Commands => self.update_commands(),
            Mode::Keys => self.update_keys(),
            Mode::Branches => self.update_branches(),
            Mode::List => self.update_list(),
            Mode::Symbols => self.update_symbols(),
            Mode::Files => self.update_files(),
        }
    }

    /// The name typed: a new branch first, unless one has that name; then
    /// the branches it matches, best first (in order when nothing is typed).
    fn update_branches(&mut self) {
        let query = self.field.text.trim().to_string();
        let branches = self.branches.as_deref().unwrap_or_default();
        let mut items = Vec::new();
        let exists = branches.iter().any(|b| !b.remote && b.name == query);
        if !exists && (!query.is_empty() || !self.create_only) {
            let label = match query.as_str() {
                "" => "+ Create new branch...".to_string(),
                name => format!("+ Create new branch '{name}'"),
            };
            items.push(Item {
                label,
                label_hits: Vec::new(),
                description: String::new(),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::NewBranch(query.clone()),
            });
        }
        if self.create_only {
            self.items = items;
            return;
        }
        let query: String = query.chars().filter(|c| !c.is_whitespace()).collect();
        let mut scored: Vec<(i64, usize, Vec<usize>)> = branches
            .iter()
            .enumerate()
            .filter_map(|(i, branch)| {
                if query.is_empty() {
                    return Some((0, i, Vec::new()));
                }
                let (score, hits) = score_path(&query, &branch.name)?;
                Some((score, i, hits))
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        items.extend(scored.into_iter().take(KEPT).map(|(_, i, hits)| {
            let branch = &branches[i];
            let key = match (branch.current, branch.remote) {
                (true, _) => "current",
                (false, true) => "remote",
                (false, false) => "",
            };
            Item {
                label: branch.name.clone(),
                label_hits: hits,
                description: format!("{} {}", branch.id, branch.summary)
                    .trim()
                    .to_string(),
                description_hits: Vec::new(),
                key: key.into(),
                target: Target::Branch {
                    name: branch.name.clone(),
                    remote: branch.remote,
                },
            }
        }));
        self.items = items;
    }

    fn update_files(&mut self) {
        let (query, _) = split_line(&self.field.text);
        let query: String = query.chars().filter(|c| !c.is_whitespace()).collect();
        if query.is_empty() {
            self.items = self
                .recent
                .iter()
                .map(|path| {
                    let relative = path.strip_prefix(&self.root).unwrap_or(path);
                    file_item(path, &relative.display().to_string(), Vec::new())
                })
                .collect();
            self.selected = (self.items.len() > 1) as usize;
            return;
        }
        let recent = std::mem::take(&mut self.recent);
        let mut scored: Vec<(i64, &File, Vec<usize>)> = self
            .files()
            .iter()
            .filter_map(|file| {
                let (mut score, hits) = score_path(&query, &file.relative)?;
                if let Some(rank) = recent.iter().position(|p| p == &file.path) {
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
        let items = scored
            .into_iter()
            .take(KEPT)
            .map(|(_, file, hits)| file_item(&file.path, &file.relative, hits))
            .collect();
        self.items = items;
        self.recent = recent;
    }

    fn update_commands(&mut self) {
        let query = self.field.text.strip_prefix('>').unwrap_or_default();
        let mut rest: Vec<Command> = Command::ALL
            .into_iter()
            .filter(|c| !self.recent_commands.contains(c))
            .collect();
        rest.sort_by_key(|c| c.title());
        self.items = self
            .recent_commands
            .iter()
            .chain(&rest)
            .filter_map(|&command| {
                let hits = commands::match_words(query, command.title())?;
                Some(command_item(command, hits))
            })
            .collect();
    }

    fn update_keys(&mut self) {
        let query = &self.field.text;
        self.items = Command::ALL
            .into_iter()
            .filter(|c| !c.key_label().is_empty())
            .filter_map(|command| {
                let text = format!("{} {}", command.title(), command.key_label());
                let hits = commands::match_words(query, &text)?;
                let in_title = command.title().chars().count();
                let hits = hits.into_iter().filter(|&i| i < in_title).collect();
                Some(command_item(command, hits))
            })
            .collect();
    }

    /// The list's items the words typed match (label and description),
    /// in its order.
    fn update_list(&mut self) {
        let Some((_, items)) = &self.list else {
            return;
        };
        let query = self.field.text.clone();
        self.items = items
            .iter()
            .filter_map(|item| {
                let text = format!("{} {}", item.label, item.description);
                let hits = commands::match_words(&query, &text)?;
                let in_label = item.label.chars().count();
                let mut item = item.clone();
                item.label_hits = hits.into_iter().filter(|&i| i < in_label).collect();
                Some(item)
            })
            .collect();
    }

    /// The symbols the words typed after `@` match, in the file's order.
    fn update_symbols(&mut self) {
        let query = self.field.text.strip_prefix('@').unwrap_or_default();
        self.items = self
            .symbols
            .iter()
            .flatten()
            .filter_map(|item| {
                let hits = commands::match_words(query, &item.label)?;
                let mut item = item.clone();
                item.label_hits = hits;
                Some(item)
            })
            .collect();
    }

    pub fn mode(&self) -> Mode {
        if self.keys {
            return Mode::Keys;
        }
        if self.list.is_some() {
            return Mode::List;
        }
        if self.branches.is_some() {
            return Mode::Branches;
        }
        match self.field.text.chars().next() {
            Some(':') => Mode::Line,
            Some('>') => Mode::Commands,
            Some('@') => Mode::Symbols,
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

fn command_item(command: Command, hits: Vec<usize>) -> Item {
    Item {
        label: command.title().into(),
        label_hits: hits,
        description: String::new(),
        description_hits: Vec::new(),
        key: command.key_label(),
        target: Target::Command(command),
    }
}

/// A row for `relative`, with the hits (char indexes into it) split between
/// the name and the folder.
fn file_item(path: &Path, relative: &str, hits: Vec<usize>) -> Item {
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
        key: String::new(),
        target: Target::File(path.to_path_buf()),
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
    fn palette_lists_recent_commands_first_and_narrows_by_words() {
        let root = Path::new(".");
        let quick = QuickOpen::new(root, ">", Vec::new(), vec![Command::Save]);
        assert_eq!(quick.mode(), Mode::Commands);
        assert_eq!(quick.items.len(), Command::ALL.len());
        assert_eq!(quick.items[0].target, Target::Command(Command::Save));
        assert_eq!(
            quick.items[1].label, "Change End of Line Sequence",
            "then by title"
        );
        let quick = QuickOpen::new(root, ">line del", Vec::new(), Vec::new());
        let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Delete Line"]);
        let mut keys = QuickOpen::keyboard_shortcuts(root);
        keys.field.insert("ctrl+shift");
        keys.update();
        assert!(keys.items.iter().all(|i| i.key.contains("Ctrl+Shift")));
        assert!(!keys.items.is_empty());
    }

    #[test]
    fn items_split_name_and_folder() {
        let it = file_item(Path::new("/w/src/app.rs"), "src/app.rs", vec![0, 4, 5]);
        assert_eq!(
            (it.label.as_str(), it.description.as_str()),
            ("app.rs", "src")
        );
        assert_eq!((it.label_hits, it.description_hits), (vec![0, 1], vec![0]));
    }
}
