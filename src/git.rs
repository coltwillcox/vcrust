//! Git state of the workspace's repository, read with gix (pure Rust).
//!
//! A status run happens on a background thread and its [`Snapshot`] arrives
//! as an app event. Writing (staging, committing) is [`ops`]'s, through the
//! git binary.

use std::{
    collections::HashMap,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Arc, mpsc::Sender},
    thread,
};

use gix::{
    bstr::{BStr, ByteSlice},
    diff::blob::{Algorithm, Diff, InternedInput},
    status::{UntrackedFiles, index_worktree::iter::Summary},
};
use ratatui::style::Color;

use crate::{events::AppEvent, theme};

mod history;
mod ops;

pub use history::{Commit, CommitFile, FileCommit, Page, RefKind};
pub use ops::{Op, OpDone, OpKind, StashAction};

/// How a file differs, as VS Code's git decorations show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ChangeKind {
    // Declared from least to most important: a folder shows the most
    // important kind found inside it.
    Deleted,
    Untracked,
    Added,
    Renamed,
    Modified,
    Conflict,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            Self::Modified => "M",
            Self::Added => "A",
            Self::Deleted => "D",
            Self::Untracked => "U",
            Self::Renamed => "R",
            Self::Conflict => "!",
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::Modified => theme::palette().git_modified,
            Self::Added => theme::palette().git_added,
            Self::Deleted => theme::palette().git_deleted,
            Self::Untracked | Self::Renamed => theme::palette().git_untracked,
            Self::Conflict => theme::palette().git_conflict,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Absolute path in the working tree.
    pub path: PathBuf,
    pub kind: ChangeKind,
}

/// The result of one status run.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// The checked-out branch, or the short commit id when detached.
    pub branch: Option<String>,
    /// The branch's upstream, when it has one that was fetched.
    pub upstream: Option<Upstream>,
    /// On a branch without an upstream, in a repository with a remote: it
    /// can be published.
    pub publishable: bool,
    /// Changes between `HEAD` and the index.
    pub staged: Vec<Change>,
    /// Changes between the index and the working tree, untracked files included.
    pub unstaged: Vec<Change>,
    /// The decoration of each changed file and of each folder containing one.
    pub decorations: HashMap<PathBuf, ChangeKind>,
    /// The indexed content of each requested file: what its line markers
    /// compare against. `None` if the file is not tracked.
    pub bases: HashMap<PathBuf, Option<String>>,
    /// The content at `HEAD` of each requested file, for staged diffs.
    /// `None` if it is not in `HEAD`.
    pub heads: HashMap<PathBuf, Option<String>>,
    /// Changes when `HEAD`, a branch or a tag moves: the history is read
    /// again.
    pub refs_stamp: u64,
    /// The stashes, newest (`stash@{0}`) first.
    pub stashes: Vec<Stash>,
}

/// A stash, as `git stash list` shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stash {
    /// Its place in the list: `stash@{index}`.
    pub index: usize,
    /// Its commit (the working tree's state, on the commit it was made on).
    pub id: gix::ObjectId,
    /// `On main: message`, or `WIP on main: 2776ab5 summary`.
    pub message: String,
}

impl Stash {
    /// `stash@{0}`.
    pub fn name(&self) -> String {
        format!("stash@{{{}}}", self.index)
    }
}

/// The stashes: the reflog of `refs/stash`, newest first.
fn stashes(repo: &gix::Repository) -> anyhow::Result<Vec<Stash>> {
    let Some(reference) = repo.try_find_reference("refs/stash")? else {
        return Ok(Vec::new());
    };
    let mut platform = reference.log_iter();
    let Some(lines) = platform.rev()? else {
        return Ok(Vec::new());
    };
    let mut stashes = Vec::new();
    for (index, line) in lines.enumerate() {
        let line = line?;
        stashes.push(Stash {
            index,
            id: line.new_oid,
            message: line.message.to_string(),
        });
    }
    Ok(stashes)
}

/// How the branch stands against its upstream, as VS Code's sync item
/// shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Upstream {
    /// `origin/main`.
    pub name: String,
    /// Commits to push: on the branch, not on the upstream.
    pub ahead: usize,
    /// Commits to pull: on the upstream, not on the branch.
    pub behind: usize,
}

impl Snapshot {
    /// Files with changes, counted once even when staged and changed again.
    pub fn change_count(&self) -> usize {
        let mut paths: Vec<&Path> = self
            .staged
            .iter()
            .chain(&self.unstaged)
            .map(|change| change.path.as_path())
            .collect();
        paths.sort();
        paths.dedup();
        paths.len()
    }
}

/// Where the repository is. Each status run opens it afresh on its own
/// thread (without gix's `parallel` feature, an open repository stays on the
/// thread that opened it).
pub struct Repo {
    git_dir: PathBuf,
    /// Canonical, so paths compare equal to the workspace's.
    workdir: PathBuf,
}

impl Repo {
    /// The repository containing `dir`, if any (bare repositories have no
    /// working tree and are skipped).
    pub fn discover(dir: &Path) -> Option<Self> {
        let repo = gix::discover(dir).ok()?;
        Some(Self {
            workdir: fs::canonicalize(repo.workdir()?).ok()?,
            git_dir: repo.git_dir().to_path_buf(),
        })
    }

    /// The `.git` folder: index and `HEAD` changes show up there.
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    fn absolute(&self, relative: &BStr) -> PathBuf {
        let mut path = self.workdir.clone();
        // Git paths use `/`; push each part so Windows verbatim paths
        // (`\\?\C:\...`), which do not accept `/`, stay valid.
        for part in relative.split_str("/") {
            path.push(part.to_str_lossy().as_ref());
        }
        path
    }

    /// The `/`-separated path git uses for `path`, if inside the working tree.
    fn relative(&self, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(&self.workdir).ok()?;
        let parts: Vec<_> = relative
            .components()
            .map(|c| match c {
                Component::Normal(part) => Some(part.to_string_lossy()),
                _ => None,
            })
            .collect::<Option<_>>()?;
        Some(parts.join("/"))
    }

    /// Runs `git status` (with every untracked file listed, as VS Code does)
    /// and reads the indexed content of `files`.
    pub fn snapshot(&self, files: &[PathBuf]) -> anyhow::Result<Snapshot> {
        let repo = gix::open(&self.git_dir)?;
        let branch = match repo.head_name()? {
            Some(name) => Some(name.shorten().to_string()),
            None => repo.head_id().ok().map(|id| id.shorten_or_id().to_string()),
        };
        let publishable = match repo.head_name()? {
            Some(head) => {
                !repo.remote_names().is_empty()
                    && repo
                        .branch_remote_ref_name(head.as_ref(), gix::remote::Direction::Fetch)
                        .is_none()
            }
            None => false,
        };
        let mut snapshot = Snapshot {
            branch,
            publishable,
            refs_stamp: refs_stamp(&repo),
            // A broken upstream (a config typo, a pruned ref) is not worth
            // losing the status over.
            upstream: upstream(&repo).ok().flatten(),
            ..Snapshot::default()
        };

        let status = repo
            .status(gix::progress::Discard)?
            .untracked_files(UntrackedFiles::Files)
            .into_iter(Vec::new())?;
        for item in status {
            match item? {
                gix::status::Item::IndexWorktree(item) => {
                    let kind = match item.summary() {
                        None => continue,
                        Some(Summary::Removed) => ChangeKind::Deleted,
                        Some(Summary::Added) => ChangeKind::Untracked,
                        Some(Summary::IntentToAdd) => ChangeKind::Added,
                        Some(Summary::Modified | Summary::TypeChange) => ChangeKind::Modified,
                        Some(Summary::Renamed | Summary::Copied) => ChangeKind::Renamed,
                        Some(Summary::Conflict) => ChangeKind::Conflict,
                    };
                    snapshot.unstaged.push(Change {
                        path: self.absolute(item.rela_path()),
                        kind,
                    });
                }
                gix::status::Item::TreeIndex(change) => {
                    use gix::diff::index::ChangeRef;
                    let kind = match change {
                        ChangeRef::Addition { .. } => ChangeKind::Added,
                        ChangeRef::Deletion { .. } => ChangeKind::Deleted,
                        ChangeRef::Modification { .. } => ChangeKind::Modified,
                        ChangeRef::Rewrite { .. } => ChangeKind::Renamed,
                    };
                    snapshot.staged.push(Change {
                        path: self.absolute(change.location()),
                        kind,
                    });
                }
            }
        }
        for changes in [&mut snapshot.staged, &mut snapshot.unstaged] {
            changes.sort_by(|a, b| a.path.cmp(&b.path));
            // A conflict is reported once per conflict stage.
            changes.dedup_by(|a, b| a.path == b.path);
        }
        snapshot.decorations = decorations(&snapshot, &self.workdir);
        // A broken reflog is not worth losing the status over.
        snapshot.stashes = stashes(&repo).unwrap_or_default();

        let index = repo.index_or_empty()?;
        let head_tree = repo.head_tree().ok();
        for file in files {
            let head = head_tree.as_ref().and_then(|tree| {
                let relative = self.relative(file)?;
                let entry = tree.lookup_entry_by_path(&relative).ok()??;
                let data = entry.object().ok()?.detach().data;
                text_of(data)
            });
            snapshot.heads.insert(file.clone(), head);
            let base = self.relative(file).and_then(|relative| {
                let entry = index.entry_by_path(relative.as_bytes().as_bstr())?;
                let data = repo.find_object(entry.id).ok()?.detach().data;
                text_of(data)
            });
            snapshot.bases.insert(file.clone(), base);
        }
        Ok(snapshot)
    }
}

/// A hash of where `HEAD` and every reference point.
fn refs_stamp(repo: &gix::Repository) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    if let Ok(Some(name)) = repo.head_name() {
        name.as_bstr().hash(&mut hasher);
    }
    if let Ok(id) = repo.head_id() {
        id.detach().hash(&mut hasher);
    }
    if let Ok(platform) = repo.references()
        && let Ok(all) = platform.all()
    {
        for reference in all.flatten() {
            reference.name().as_bstr().hash(&mut hasher);
            match reference.target() {
                gix::refs::TargetRef::Object(id) => id.hash(&mut hasher),
                gix::refs::TargetRef::Symbolic(name) => name.as_bstr().hash(&mut hasher),
            }
        }
    }
    hasher.finish()
}

/// The checked-out branch's upstream and the commits each side has that
/// the other has not. `None` when detached, or with no upstream fetched.
fn upstream(repo: &gix::Repository) -> anyhow::Result<Option<Upstream>> {
    let Some(head) = repo.head_name()? else {
        return Ok(None);
    };
    let Some(tracking) =
        repo.branch_remote_tracking_ref_name(head.as_ref(), gix::remote::Direction::Fetch)
    else {
        return Ok(None);
    };
    let tracking = tracking?;
    let Some(mut reference) = repo.try_find_reference(tracking.as_ref())? else {
        return Ok(None);
    };
    let theirs = reference.peel_to_id()?.detach();
    let Ok(ours) = repo.head_id() else {
        return Ok(None);
    };
    let ours = ours.detach();
    let count = |from: gix::ObjectId, hidden: gix::ObjectId| -> anyhow::Result<usize> {
        let walk = repo.rev_walk([from]).with_hidden([hidden]).all()?;
        let mut n = 0;
        for info in walk {
            info?;
            n += 1;
        }
        Ok(n)
    };
    Ok(Some(Upstream {
        name: tracking.shorten().to_string(),
        ahead: count(ours, theirs)?,
        behind: count(theirs, ours)?,
    }))
}

/// A branch, for the branch picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Branch {
    /// `main`, or a remote one's `origin/main`.
    pub name: String,
    pub remote: bool,
    /// The one checked out.
    pub current: bool,
    /// Its commit, abbreviated, and the commit's summary.
    pub id: String,
    pub summary: String,
}

impl Repo {
    /// The local branches, then the remote ones, each by name; remotes'
    /// `HEAD` left out.
    pub fn branches(&self) -> anyhow::Result<Vec<Branch>> {
        let repo = gix::open(&self.git_dir)?;
        let current = repo.head_name()?.map(|name| name.as_bstr().to_owned());
        let platform = repo.references()?;
        let mut branches = Vec::new();
        for (refs, remote) in [
            (platform.local_branches()?, false),
            (platform.remote_branches()?, true),
        ] {
            let mut found = Vec::new();
            for reference in refs.flatten() {
                let name = reference.name().shorten().to_string();
                if remote && name.ends_with("/HEAD") {
                    continue;
                }
                let is_current = current.as_ref() == Some(&reference.name().as_bstr().to_owned());
                let mut reference = reference;
                let (id, summary) = match reference.peel_to_id() {
                    Ok(id) => {
                        let summary = repo
                            .find_commit(id)
                            .ok()
                            .and_then(|c| c.message().ok().map(|m| m.summary().to_string()))
                            .unwrap_or_default();
                        (id.shorten_or_id().to_string(), summary)
                    }
                    Err(_) => (String::new(), String::new()),
                };
                found.push(Branch {
                    name,
                    remote,
                    current: is_current,
                    id,
                    summary,
                });
            }
            found.sort_by(|a, b| a.name.cmp(&b.name));
            branches.extend(found);
        }
        Ok(branches)
    }
}

/// The commit that last changed a line, for the gutter marker's hover.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineCommit {
    /// Abbreviated, as `git log --oneline` shows it.
    pub id: String,
    /// Whole, to open the commit.
    pub full_id: gix::ObjectId,
    pub author: String,
    /// When it was authored, in seconds since the epoch.
    pub seconds: i64,
    pub summary: String,
}

impl Repo {
    /// Blames one line of `file` as committed at `HEAD` (0-based).
    /// `None` when the file or the line is not in `HEAD`.
    pub fn blame_line(&self, file: &Path, line: usize) -> anyhow::Result<Option<LineCommit>> {
        let repo = gix::open(&self.git_dir)?;
        let Some(relative) = self.relative(file) else {
            return Ok(None);
        };
        let Ok(head) = repo.head_id() else {
            return Ok(None);
        };
        let n = line as u32 + 1;
        let options = gix::repository::blame_file::Options {
            ranges: gix::blame::BlameRanges::from_one_based_inclusive_range(n..=n)?,
            ..Default::default()
        };
        let Ok(outcome) = repo.blame_file(relative.as_bytes().as_bstr(), head.detach(), options)
        else {
            return Ok(None);
        };
        let Some(entry) = outcome.entries.first() else {
            return Ok(None);
        };
        let commit = repo.find_commit(entry.commit_id)?;
        let author = commit.author()?;
        let seconds = author.time().map(|time| time.seconds).unwrap_or_default();
        let summary = commit.message()?.summary().to_string();
        Ok(Some(LineCommit {
            id: entry.commit_id.to_hex_with_len(8).to_string(),
            full_id: entry.commit_id,
            author: author.name.to_string(),
            seconds,
            summary,
        }))
    }
}

/// A blob's text, without the byte order mark (the editor does not show it
/// either); `None` if it is not UTF-8.
fn text_of(data: Vec<u8>) -> Option<String> {
    let text = String::from_utf8(data).ok()?;
    Some(
        text.strip_prefix('\u{FEFF}')
            .map(str::to_owned)
            .unwrap_or(text),
    )
}

/// Decorations for changed files (a working tree change wins over a staged
/// one) and for the folders above them, up to the working tree root.
fn decorations(snapshot: &Snapshot, workdir: &Path) -> HashMap<PathBuf, ChangeKind> {
    let mut decorations = HashMap::new();
    for change in snapshot.staged.iter().chain(&snapshot.unstaged) {
        decorations.insert(change.path.clone(), change.kind);
    }
    let files: Vec<(PathBuf, ChangeKind)> = decorations.clone().into_iter().collect();
    for (path, kind) in files {
        for folder in path.ancestors().skip(1) {
            if !folder.starts_with(workdir) || folder == workdir {
                break;
            }
            let entry = decorations.entry(folder.to_path_buf()).or_insert(kind);
            *entry = (*entry).max(kind);
        }
    }
    decorations
}

/// Starts status runs in the background, one at a time: a refresh asked for
/// while one is running is done right after it.
pub struct Git {
    repo: Option<Arc<Repo>>,
    tx: Sender<AppEvent>,
    running: bool,
    /// Files whose indexed content to load in the next run.
    queued: Option<Vec<PathBuf>>,
    /// Where operations go, once the first one starts their thread.
    ops: Option<Sender<Op>>,
    pub snapshot: Snapshot,
}

impl Git {
    pub fn new(repo: Option<Repo>, tx: Sender<AppEvent>) -> Self {
        Self {
            repo: repo.map(Arc::new),
            tx,
            running: false,
            queued: None,
            ops: None,
            snapshot: Snapshot::default(),
        }
    }

    /// The working tree's root, for showing paths relative to it.
    pub fn workdir(&self) -> Option<&Path> {
        self.repo.as_deref().map(|repo| repo.workdir.as_path())
    }

    /// Whether the workspace is in a repository.
    pub fn has_repo(&self) -> bool {
        self.repo.is_some()
    }

    /// The files a commit changed, read now (a tree diff).
    pub fn commit_files(&self, commit: gix::ObjectId) -> Result<Vec<CommitFile>, String> {
        match &self.repo {
            Some(repo) => repo.commit_files(commit).map_err(|err| err.to_string()),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// The files a stash holds, read now.
    pub fn stash_files(&self, stash: gix::ObjectId) -> Result<Vec<CommitFile>, String> {
        match &self.repo {
            Some(repo) => repo.stash_files(stash).map_err(|err| err.to_string()),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// A blob's text, read now; `None` if it is not text.
    pub fn blob_text(&self, id: gix::ObjectId) -> Result<Option<String>, String> {
        match &self.repo {
            Some(repo) => repo.blob_text(id).map_err(|err| err.to_string()),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// The commits that changed `file`, its renames followed, read now.
    pub fn file_history(&self, file: &Path) -> Result<Vec<FileCommit>, String> {
        match &self.repo {
            Some(repo) => repo.file_history(file),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// `file`'s text in `commit`, or (`before`) in its first parent.
    pub fn text_at(
        &self,
        commit: gix::ObjectId,
        file: &Path,
        before: bool,
    ) -> Result<Option<String>, String> {
        match &self.repo {
            Some(repo) => repo
                .text_at(commit, file, before)
                .map_err(|err| err.to_string()),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// The repository's branches, read now (a quick read of the refs).
    pub fn branches(&self) -> Result<Vec<Branch>, String> {
        match &self.repo {
            Some(repo) => repo.branches().map_err(|err| err.to_string()),
            None => Err("The folder currently open doesn't have a git repository".into()),
        }
    }

    /// Queues an operation on the repository; its outcome comes back as
    /// [`AppEvent::GitOp`]. Returns whether there is a repository to run
    /// it on.
    pub fn run(&mut self, op: Op) -> bool {
        let Some(repo) = &self.repo else {
            return false;
        };
        let tx = &self.tx;
        let ops = self
            .ops
            .get_or_insert_with(|| ops::start(Arc::clone(repo), tx.clone()));
        ops.send(op).is_ok()
    }

    /// Asks for a new snapshot that includes the bases of `files`.
    pub fn refresh(&mut self, files: Vec<PathBuf>) {
        let Some(repo) = &self.repo else {
            return;
        };
        if self.running {
            self.queued = Some(files);
            return;
        }
        self.running = true;
        let (repo, tx) = (Arc::clone(repo), self.tx.clone());
        thread::spawn(move || {
            let result = repo.snapshot(&files).map_err(|err| err.to_string());
            let _ = tx.send(AppEvent::GitStatus(result));
        });
    }

    /// Blames a line on a thread of its own; the answer comes back as
    /// [`AppEvent::Blame`].
    pub fn blame(&self, file: PathBuf, line: usize) {
        let Some(repo) = &self.repo else {
            return;
        };
        let (repo, tx) = (Arc::clone(repo), self.tx.clone());
        thread::spawn(move || {
            let result = repo.blame_line(&file, line).map_err(|err| err.to_string());
            let _ = tx.send(AppEvent::Blame { file, line, result });
        });
    }

    /// Reads a page of the history on a thread of its own; it comes back
    /// as [`AppEvent::History`].
    pub fn history(&self, generation: u64, skip: usize, limit: usize) {
        let Some(repo) = &self.repo else {
            return;
        };
        let (repo, tx) = (Arc::clone(repo), self.tx.clone());
        thread::spawn(move || {
            let result = repo.log(skip, limit).map_err(|err| err.to_string());
            let _ = tx.send(AppEvent::History { generation, result });
        });
    }

    /// Takes a finished run's result. Returns the error message of a failed run.
    pub fn finished(&mut self, result: Result<Snapshot, String>) -> Option<String> {
        self.running = false;
        if let Some(files) = self.queued.take() {
            self.refresh(files);
        }
        match result {
            Ok(snapshot) => {
                self.snapshot = snapshot;
                None
            }
            Err(err) => Some(format!("Git status failed: {err}")),
        }
    }
}

/// A change marker in the line-number gutter (VS Code's quick diff).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMarker {
    Added,
    Modified,
    /// Lines were removed just above this line.
    DeletedAbove,
    /// Lines were removed just below this (last) line.
    DeletedBelow,
}

/// Compares a file's indexed content with its current text, line by line.
/// Returns a marker (or `None`) for each line of `current`.
/// Where an unchanged `line` of `current` stands in `base`: moved by the
/// lines added and removed above it. `None` for a changed line.
pub fn unchanged_line(base: &str, current: &str, line: usize) -> Option<usize> {
    let input = InternedInput::new(base, current);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    let mut shift = 0isize;
    for hunk in diff.hunks() {
        let (after, before) = (hunk.after, hunk.before);
        if (after.start..after.end).contains(&(line as u32)) {
            return None;
        }
        if after.start as usize > line {
            break;
        }
        shift += before.len() as isize - after.len() as isize;
    }
    line.checked_add_signed(shift)
}

pub fn line_markers(base: &str, current: &str, line_count: usize) -> Vec<Option<LineMarker>> {
    let mut markers = vec![None; line_count];
    let input = InternedInput::new(base, current);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    for hunk in diff.hunks() {
        let (start, end) = (hunk.after.start as usize, hunk.after.end as usize);
        if hunk.after.is_empty() {
            if start < line_count {
                markers[start].get_or_insert(LineMarker::DeletedAbove);
            } else if let Some(last) = markers.last_mut() {
                last.get_or_insert(LineMarker::DeletedBelow);
            }
            continue;
        }
        let marker = if hunk.before.is_empty() {
            LineMarker::Added
        } else {
            LineMarker::Modified
        };
        for slot in markers.iter_mut().take(end).skip(start) {
            *slot = Some(marker);
        }
    }
    markers
}

/// Where a marked line of `current` stood in `base`: the line it replaced,
/// or the first of the lines deleted at it. `None` for an added or unmarked
/// line.
pub fn base_line(base: &str, current: &str, line: usize, line_count: usize) -> Option<usize> {
    let input = InternedInput::new(base, current);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    for hunk in diff.hunks() {
        let (after, before) = (hunk.after.clone(), hunk.before.clone());
        if before.is_empty() {
            continue;
        }
        let (start, end) = (after.start as usize, after.end as usize);
        if after.is_empty() {
            let at_end = start >= line_count && line + 1 == line_count;
            if start == line || at_end {
                return Some(before.start as usize);
            }
        } else if (start..end).contains(&line) {
            let offset = (line - start).min((before.end - before.start) as usize - 1);
            return Some(before.start as usize + offset);
        }
    }
    None
}

/// How long ago, as VS Code's hovers say it: `3 days ago`.
pub fn ago(seconds: i64, now: i64) -> String {
    let elapsed = (now - seconds).max(0);
    let units = [
        (365 * 86400, "year"),
        (30 * 86400, "month"),
        (7 * 86400, "week"),
        (86400, "day"),
        (3600, "hour"),
        (60, "minute"),
    ];
    for (size, unit) in units {
        let n = elapsed / size;
        if n >= 1 {
            let s = if n == 1 { "" } else { "s" };
            return format!("{n} {unit}{s} ago");
        }
    }
    "just now".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_lines_move_with_the_changes_above() {
        let base = "a\nb\nc\nd\n";
        let current = "new\na\nc\nD\n";
        // `a` moved down one, `b` is gone, `c` moved back, `D` changed.
        let lines: Vec<_> = (0..4).map(|l| unchanged_line(base, current, l)).collect();
        assert_eq!(lines, [None, Some(0), Some(2), None]);
    }

    #[test]
    fn marked_lines_map_back_to_the_base() {
        let base = "a\nb\nc\nd\n";
        assert_eq!(base_line(base, "a\nB\nc\nd\n", 1, 5), Some(1), "modified");
        assert_eq!(base_line(base, "a\nb\nx\nc\nd\n", 2, 6), None, "added");
        assert_eq!(
            base_line(base, "a\nd\n", 1, 3),
            Some(1),
            "b and c deleted above d"
        );
        assert_eq!(
            base_line(base, "a\nB\nC\nX\nd\n", 3, 6),
            Some(2),
            "past the old lines"
        );
        assert_eq!(ago(0, 3 * 86400 + 5), "3 days ago");
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(0, 3600), "1 hour ago");
    }

    #[test]
    fn markers_for_added_modified_and_deleted_lines() {
        use LineMarker::*;
        let base = "a\nb\nc\nd\n";
        // b changed, x added after c, d removed.
        let current = "a\nB\nc\nx\n";
        assert_eq!(
            line_markers(base, current, 5),
            [None, Some(Modified), None, Some(Modified), None]
        );
        assert_eq!(
            line_markers("a\nb\n", "a\nb\nc\n", 4),
            [None, None, Some(Added), None]
        );
        assert_eq!(
            line_markers("a\nb\nc\n", "a\nc\n", 3),
            [None, Some(DeletedAbove), None]
        );
        assert_eq!(
            line_markers("a\nb\n", "a\n", 2),
            [None, Some(DeletedAbove)],
            "removed at the end: marked on the empty last line"
        );
        assert_eq!(line_markers("same\n", "same\n", 2), [None, None]);
    }

    #[test]
    fn folders_take_the_most_important_change() {
        let root = PathBuf::from("/repo");
        let snapshot = Snapshot {
            unstaged: vec![
                Change {
                    path: root.join("src/a.rs"),
                    kind: ChangeKind::Untracked,
                },
                Change {
                    path: root.join("src/b.rs"),
                    kind: ChangeKind::Modified,
                },
            ],
            staged: vec![Change {
                path: root.join("src/a.rs"),
                kind: ChangeKind::Added,
            }],
            ..Snapshot::default()
        };
        let decorations = decorations(&snapshot, &root);
        assert_eq!(decorations[&root.join("src")], ChangeKind::Modified);
        assert_eq!(
            decorations[&root.join("src/a.rs")],
            ChangeKind::Untracked,
            "the working tree change wins"
        );
        assert!(!decorations.contains_key(&root));
        assert_eq!(snapshot.change_count(), 2);
    }
}
