//! Quick Open (Ctrl+P): workspace files, fuzzy matched, recent first;
//! `file.rs:42` jumps to a line. `:` goes to a line (Ctrl+G), `>` lists
//! commands (Ctrl+Shift+P), `@` the file's symbols, `#` the workspace's. Also hosts the keyboard shortcuts list and other
//! pickers.

use std::path::{MAIN_SEPARATOR, Path, PathBuf};

use ignore::WalkBuilder;

use crate::{
    commands::{self, Command},
    editor::ViewState,
    field::Field,
    git::Branch,
};

mod browse;

/// Max result rows.
pub const SHOWN: usize = 15;
/// Max results kept, best first.
const KEPT: usize = 500;
/// Max files listed, so huge folders can't stall.
const MAX_FILES: usize = 200_000;

/// Mode, by the first typed char.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Files,
    /// `:` line of the active file.
    Line,
    /// `>` command palette.
    Commands,
    /// Keyboard shortcuts list.
    Keys,
    /// Branch picker.
    Branches,
    /// A fixed list (references, definitions), filtered by typing.
    List,
    /// `@` symbol of the active file.
    Symbols,
    /// `#` symbol anywhere in the workspace, from the language servers.
    WorkspaceSymbols,
    /// Open File or Open Folder, browsing the disk.
    Browse,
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
    /// A branch to create (empty: none typed).
    NewBranch(String),
    /// A snippet body.
    Snippet(String),
    /// Index into `theme::PALETTES`.
    Theme(usize),
    /// A commit's change to a file: its path then, and before a rename.
    CommitFile {
        commit: gix::ObjectId,
        path: PathBuf,
        old_path: Option<PathBuf>,
    },
    /// A stash to pop, apply or drop.
    Stash {
        index: usize,
        action: crate::git::StashAction,
    },
    /// A launch configuration, by index in the list shown.
    Launch(usize),
    /// A built executable to debug, by index.
    Artifact(usize),
    /// A language mode.
    Language(&'static str),
    /// An `editor.tabSize`.
    TabSize(usize),
    /// A folder to go into, browsing.
    Directory(PathBuf),
    /// A folder to switch to.
    Folder(PathBuf),
    /// A notification's text, to copy.
    Notification(String),
    /// A file position (0-based line and char column).
    Location {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    /// A position as a language server gave it, its column in the server's
    /// units: placed once the file is open, so unopened files aren't read
    /// for every result.
    ServerLocation {
        path: PathBuf,
        line: usize,
        character: usize,
        encoding: crate::lsp::PosEncoding,
    },
    /// A code lens of `path` to run.
    CodeLens {
        path: PathBuf,
        index: usize,
    },
}

/// A result row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// File name or command title.
    pub label: String,
    /// Matched label char indexes.
    pub label_hits: Vec<usize>,
    /// Dimmed folder, relative to the workspace.
    pub description: String,
    pub description_hits: Vec<usize>,
    /// A command's key, right-aligned.
    pub key: String,
    pub target: Target,
}

/// `#`'s results.
struct WorkspaceSymbols {
    /// The query asked.
    query: String,
    /// What has arrived for it.
    items: Vec<Item>,
    /// The last query's, shown until the first answer.
    previous: Vec<Item>,
    /// Servers asked, and yet to answer.
    asked: usize,
    waiting: usize,
}

/// A workspace file.
struct File {
    path: PathBuf,
    /// Relative path, shown and matched.
    relative: String,
}

pub struct QuickOpen {
    pub field: Field,
    pub items: Vec<Item>,
    pub selected: usize,
    /// First visible row.
    pub scroll: usize,
    root: PathBuf,
    /// Workspace files, listed on demand.
    files: Option<Vec<File>>,
    /// Recent files, newest first.
    recent: Vec<PathBuf>,
    /// Recent palette commands, newest first.
    recent_commands: Vec<Command>,
    /// Showing the shortcuts list.
    keys: bool,
    /// Showing the branch picker.
    branches: Option<Vec<Branch>>,
    /// Branch picker only asks a new name.
    create_only: bool,
    /// A fixed list and its placeholder.
    list: Option<(String, Vec<Item>)>,
    /// Browsing the disk.
    browse: Option<browse::Browse>,
    /// Symbols for `@` (`None`: pending).
    symbols: Option<Vec<Item>>,
    /// Symbols for `#`: the query asked, what has arrived for it, and how
    /// many servers have yet to answer.
    workspace_symbols: Option<WorkspaceSymbols>,
    /// Going to a line: the view before, restored by Esc.
    pub preview: Option<ViewState>,
}

impl QuickOpen {
    /// Quick Open with `text`. `recent` files (and `recent_commands` in the
    /// palette) lead, newest first.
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
            browse: None,
            symbols: None,
            workspace_symbols: None,
            preview: None,
        };
        quick.update();
        quick
    }

    /// Shortcuts list, filtered by title or key words.
    pub fn keyboard_shortcuts(root: &Path) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.keys = true;
        quick.update();
        quick
    }

    /// Branch picker: create, then local and remote branches. `create_only`
    /// just asks a name.
    pub fn branches(root: &Path, branches: Vec<Branch>, create_only: bool) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.branches = Some(branches);
        quick.create_only = create_only;
        quick.update();
        quick
    }

    /// A list to pick from, titled `title`.
    pub fn list(root: &Path, title: &str, items: Vec<Item>) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.list = Some((title.to_string(), items));
        quick.update();
        quick
    }

    /// Sets `@` symbols and refilters.
    pub fn set_symbols(&mut self, items: Vec<Item>) {
        self.symbols = Some(items);
        if self.mode() == Mode::Symbols {
            let selected = self.selected;
            self.update();
            self.selected = selected.min(self.items.len().saturating_sub(1));
        }
    }

    /// `#`'s query: the text after it, trimmed (`None` in other modes).
    pub fn workspace_query(&self) -> Option<&str> {
        (self.mode() == Mode::WorkspaceSymbols)
            .then(|| self.field.text.strip_prefix('#').unwrap_or_default().trim())
    }

    /// The query last asked of the servers.
    pub fn asked_query(&self) -> Option<&str> {
        self.workspace_symbols.as_ref().map(|w| w.query.as_str())
    }

    /// `query` was asked of `servers` servers: what arrives for it is kept,
    /// the last query's results shown (filtered) meanwhile.
    pub fn ask_workspace_symbols(&mut self, query: &str, servers: usize) {
        let previous = self.workspace_symbols.take();
        self.workspace_symbols = Some(WorkspaceSymbols {
            query: query.to_string(),
            items: Vec::new(),
            previous: previous.map(|w| w.items).unwrap_or_default(),
            asked: servers,
            waiting: servers,
        });
        self.refilter();
    }

    /// A server's symbols for `query` (dropped if another was asked since).
    pub fn add_workspace_symbols(&mut self, query: &str, items: Vec<Item>) {
        let Some(found) = &mut self.workspace_symbols else {
            return;
        };
        if found.query != query {
            return;
        }
        found.items.extend(items);
        found.waiting = found.waiting.saturating_sub(1);
        // The old results go once the first answer is in.
        found.previous.clear();
        self.refilter();
    }

    /// Servers asked for `#`'s query, and those yet to answer; `None`
    /// before asking.
    pub fn workspace_servers(&self) -> Option<(usize, usize)> {
        self.workspace_symbols
            .as_ref()
            .map(|w| (w.asked, w.waiting))
    }

    /// Refilters in place, keeping the selected row's place.
    fn refilter(&mut self) {
        let selected = self.selected;
        let scroll = self.scroll;
        self.update();
        self.selected = selected.min(self.items.len().saturating_sub(1));
        self.scroll = scroll.min(self.selected);
    }

    /// Symbols have arrived.
    pub fn has_symbols(&self) -> bool {
        self.symbols.is_some()
    }

    /// The list's title.
    pub fn list_title(&self) -> Option<&str> {
        self.list.as_ref().map(|(title, _)| title.as_str())
    }

    /// Picker only names a new branch.
    pub fn create_only(&self) -> bool {
        self.create_only
    }

    /// Lists workspace files: gitignore respected, hidden kept, `files.exclude`
    /// skipped.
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

    /// Filters by the text. Files: fuzzy, best first; empty text lists recent
    /// files with the previous one first, so Enter returns to it. Commands: all
    /// words match, recent first, then alphabetical.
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
            Mode::WorkspaceSymbols => self.update_workspace_symbols(),
            Mode::Files => self.update_files(),
            Mode::Browse => self.update_browse(),
        }
    }

    /// A new branch first unless the name exists, then matching branches best
    /// first (listed in order when empty).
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

    /// Every command, with its ID (for `keybindings.json`) beside the title;
    /// the query matches the title, the ID or the key.
    fn update_keys(&mut self) {
        let query = &self.field.text;
        self.items = Command::ALL
            .into_iter()
            .filter_map(|command| {
                let text = format!(
                    "{} {} {}",
                    command.title(),
                    command.id(),
                    command.key_label()
                );
                let hits = commands::match_words(query, &text)?;
                let in_title = command.title().chars().count();
                let in_id = in_title + 1 + command.id().chars().count();
                let mut item = command_item(command, Vec::new());
                for i in hits {
                    if i < in_title {
                        item.label_hits.push(i);
                    } else if i > in_title && i < in_id {
                        item.description_hits.push(i - in_title - 1);
                    }
                }
                item.description = command.id().into();
                Some(item)
            })
            .collect();
    }

    /// The selected row's command, in the keybindings list.
    pub fn selected_command(&self) -> Option<Command> {
        match self.items.get(self.selected)?.target {
            Target::Command(command) => Some(command),
            _ => None,
        }
    }

    /// Items matching all words (label and description), in order.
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

    /// Symbols matching the words after `@`, in file order.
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

    /// The servers' symbols (or, while they search, the last query's) that
    /// fuzzy match the query, best first, the servers' order kept between
    /// equals; the servers' own matches that don't are kept last.
    fn update_workspace_symbols(&mut self) {
        let query: String = self
            .field
            .text
            .strip_prefix('#')
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let Some(found) = &self.workspace_symbols else {
            self.items.clear();
            return;
        };
        if query.is_empty() {
            self.items.clear();
            return;
        }
        let answered = found
            .query
            .chars()
            .filter(|c| !c.is_whitespace())
            .eq(query.chars());
        let mut scored: Vec<(Option<i64>, Item)> = found
            .items
            .iter()
            .chain(&found.previous)
            .filter_map(|item| {
                let mut item = item.clone();
                match score_path(&query, &item.label) {
                    Some((score, hits)) => {
                        item.label_hits = hits;
                        Some((Some(score), item))
                    }
                    None if answered => {
                        item.label_hits.clear();
                        Some((None, item))
                    }
                    None => None,
                }
            })
            .collect();
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        self.items = scored
            .into_iter()
            .take(KEPT)
            .map(|(_, item)| item)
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
        if self.browse.is_some() {
            return Mode::Browse;
        }
        match self.field.text.chars().next() {
            Some(':') => Mode::Line,
            Some('>') => Mode::Commands,
            Some('@') => Mode::Symbols,
            Some('#') => Mode::WorkspaceSymbols,
            _ => Mode::Files,
        }
    }

    /// Line mode: 0-based line and column typed, in a file of `total` lines.
    pub fn target_line(&self, total: usize) -> Option<(usize, Option<usize>)> {
        let text = self.field.text.strip_prefix(':')?;
        parse_go_to(text, total)
    }

    /// 1-based line (and column) after the name: `main.rs:42:7`.
    pub fn line(&self) -> Option<(usize, Option<usize>)> {
        split_line(&self.field.text).1
    }

    /// Up / Down / PageUp / PageDown; single steps wrap.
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

    /// Keeps the selection within `height` rows.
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

/// A row for `relative`, splitting `hits` between name and folder.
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

/// Parses 1-based `line`, `line:column` or `line,column` to 0-based. Negative
/// lines count from the end.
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

/// Line mode hint: current position, or where Enter goes (0-based; `total`
/// lines).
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

/// Splits `name:line[:column]` (1-based).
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

/// Case-insensitive match against the file name (scored much higher), else the
/// whole path. Returns score and char indexes.
pub fn score_path(query: &str, path: &str) -> Option<(i64, Vec<usize>)> {
    let chars: Vec<char> = path.chars().collect();
    let name_start = chars
        .iter()
        .rposition(|&c| is_separator(c))
        .map_or(0, |i| i + 1);
    if let Some((score, hits)) = fuzzy(query, &chars[name_start..]) {
        let hits = hits.into_iter().map(|i| i + name_start).collect();
        // Shorter names fit better.
        let fit = 20 - (chars.len() - name_start).min(20) as i64;
        return Some((1000 + score + fit, hits));
    }
    fuzzy(query, &chars)
}

/// Case-insensitive subsequence match. Each char takes the best spot after the
/// previous: a word start (after a separator, `_`, `-`, `.`, or a lower-upper
/// change) or adjacent. Runs and word starts score; gaps cost.
fn fuzzy(query: &str, target: &[char]) -> Option<(i64, Vec<usize>)> {
    // One char for one, alike on both sides: `İ` lowercases to two.
    let lower_char = |c: char| c.to_lowercase().next().unwrap_or(c);
    let query: Vec<char> = query.chars().map(lower_char).collect();
    let lower: Vec<char> = target.iter().copied().map(lower_char).collect();
    let starts_word = |i: usize| {
        i == 0
            || matches!(target[i - 1], '/' | '\\' | '_' | '-' | '.' | ' ')
            || (target[i - 1].is_lowercase() && target[i].is_uppercase())
    };
    // All chars must match, in order.
    let mut at = 0;
    for &q in &query {
        at = lower[at..].iter().position(|&c| c == q)? + at + 1;
    }

    let mut hits: Vec<usize> = Vec::with_capacity(query.len());
    let mut score = 0;
    let mut from = 0;
    for (n, &q) in query.iter().enumerate() {
        // Latest position leaving room for the rest.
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
        // A char lowercasing to two matches itself, either case.
        let (_, hits) = fuzzy("İz", &"İzmir.txt".chars().collect::<Vec<_>>()).unwrap();
        assert_eq!(hits, [0, 1]);
        assert!(fuzzy("iz", &"İzmir.txt".chars().collect::<Vec<_>>()).is_some());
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
        assert_eq!(quick.items[1].label, "Add Cursor Above", "then by title");
        let quick = QuickOpen::new(root, ">line delete", Vec::new(), Vec::new());
        let labels: Vec<&str> = quick.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Delete Line"]);
        let mut keys = QuickOpen::keyboard_shortcuts(root);
        keys.field.insert("ctrl+shift");
        keys.update();
        assert!(keys.items.iter().all(|i| i.key.contains("Ctrl+Shift")));
        assert!(!keys.items.is_empty());

        // Every command, keyed or not, with its ID; the ID matches too.
        let mut keys = QuickOpen::keyboard_shortcuts(root);
        assert_eq!(keys.items.len(), Command::ALL.len());
        assert!(keys.items.iter().any(|i| i.key.is_empty()));
        keys.field.insert("copylinesdown");
        keys.update();
        let item = &keys.items[0];
        assert_eq!(item.description, "editor.action.copyLinesDownAction");
        assert_eq!(item.description_hits.len(), "copylinesdown".len());
        assert_eq!(keys.selected_command(), Some(Command::CopyLineDown));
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
