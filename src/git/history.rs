//! The repository's history, for the Source Control Graph: the commits
//! from `HEAD` and from its upstream, newest first, a page at a time,
//! each with the branches and tags at it.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use gix::{
    ObjectId, object::tree::diff::ChangeDetached, revision::walk::Sorting,
    traverse::commit::simple::CommitTimeOrder,
};

use super::{ChangeKind, Repo, text_of};

/// What a label at a commit names, as VS Code colors them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefKind {
    /// The branch checked out (or `HEAD`, detached).
    Head,
    Branch,
    Remote,
    Tag,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefLabel {
    /// `main`, `origin/main`, `v0.9.1`.
    pub name: String,
    pub kind: RefKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    pub id: ObjectId,
    /// The first one is the parent its changes are against.
    pub parents: Vec<ObjectId>,
    pub author: String,
    pub email: String,
    /// When it was authored, in seconds since the epoch.
    pub seconds: i64,
    /// The message's first line.
    pub summary: String,
    pub message: String,
    pub refs: Vec<RefLabel>,
    /// On the upstream, not yet pulled.
    pub incoming: bool,
}

/// Some of the history: `commits` from the `skip`th on.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub skip: usize,
    pub commits: Vec<Commit>,
    /// Whether there are older ones.
    pub more: bool,
}

/// A file a commit changed, against its first parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    /// Absolute, in the working tree (where it may no longer be).
    pub path: PathBuf,
    /// Where a renamed file was.
    pub old_path: Option<PathBuf>,
    pub kind: ChangeKind,
    /// Its content before and after; `None` where it was not.
    pub old: Option<ObjectId>,
    pub new: Option<ObjectId>,
}

/// At most this many commits are marked incoming.
const INCOMING_LIMIT: usize = 1000;

impl Repo {
    /// Up to `limit` commits from the `skip`th on, newest first: those
    /// reachable from `HEAD` and from its upstream. Empty before the first
    /// commit.
    pub fn log(&self, skip: usize, limit: usize) -> anyhow::Result<Page> {
        let repo = gix::open(&self.git_dir)?;
        let Ok(head) = repo.head_id() else {
            return Ok(Page {
                skip,
                ..Page::default()
            });
        };
        let head = head.detach();
        let upstream = upstream_id(&repo)?;

        let mut tips = vec![head];
        let mut incoming = HashSet::new();
        if let Some(theirs) = upstream.filter(|theirs| *theirs != head) {
            tips.push(theirs);
            let walk = repo.rev_walk([theirs]).with_hidden([head]).all()?;
            for info in walk.take(INCOMING_LIMIT) {
                incoming.insert(info?.id);
            }
        }

        let labels = labels(&repo, head)?;
        let walk = repo
            .rev_walk(tips)
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()?;
        let mut commits = Vec::new();
        let mut more = false;
        for info in walk.skip(skip) {
            let info = info?;
            if commits.len() == limit {
                more = true;
                break;
            }
            let commit = info.object()?;
            let author = commit.author()?;
            let message = commit.message_raw()?.to_string();
            commits.push(Commit {
                id: info.id,
                parents: info.parent_ids().map(|id| id.detach()).collect(),
                author: author.name.to_string(),
                email: author.email.to_string(),
                seconds: author.time().map(|time| time.seconds).unwrap_or_default(),
                summary: commit.message()?.summary().to_string(),
                message: message.trim_end().to_string(),
                refs: labels.get(&info.id).cloned().unwrap_or_default(),
                incoming: incoming.contains(&info.id),
            });
        }
        Ok(Page {
            skip,
            commits,
            more,
        })
    }
}

impl Repo {
    /// The files `commit` changed against its first parent (the first
    /// commit: everything it added), by path.
    pub fn commit_files(&self, commit: ObjectId) -> anyhow::Result<Vec<CommitFile>> {
        let repo = gix::open(&self.git_dir)?;
        let commit = repo.find_commit(commit)?;
        let tree = commit.tree()?;
        let parent = match commit.parent_ids().next() {
            Some(id) => Some(repo.find_commit(id)?.tree()?),
            None => None,
        };
        let changes = repo.diff_tree_to_tree(parent.as_ref(), Some(&tree), None)?;
        let mut files = self.files_of(changes);
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(files)
    }

    /// The files of a tree diff's changes.
    fn files_of(&self, changes: Vec<ChangeDetached>) -> Vec<CommitFile> {
        changes
            .into_iter()
            .filter(|change| !change.entry_mode().is_tree())
            .map(|change| match change {
                ChangeDetached::Addition { location, id, .. } => CommitFile {
                    path: self.absolute(location.as_ref()),
                    old_path: None,
                    kind: ChangeKind::Added,
                    old: None,
                    new: Some(id),
                },
                ChangeDetached::Deletion { location, id, .. } => CommitFile {
                    path: self.absolute(location.as_ref()),
                    old_path: None,
                    kind: ChangeKind::Deleted,
                    old: Some(id),
                    new: None,
                },
                ChangeDetached::Modification {
                    location,
                    previous_id,
                    id,
                    ..
                } => CommitFile {
                    path: self.absolute(location.as_ref()),
                    old_path: None,
                    kind: ChangeKind::Modified,
                    old: Some(previous_id),
                    new: Some(id),
                },
                ChangeDetached::Rewrite {
                    source_location,
                    source_id,
                    location,
                    id,
                    copy,
                    ..
                } => CommitFile {
                    path: self.absolute(location.as_ref()),
                    old_path: Some(self.absolute(source_location.as_ref())),
                    kind: if copy {
                        ChangeKind::Added
                    } else {
                        ChangeKind::Renamed
                    },
                    old: Some(source_id),
                    new: Some(id),
                },
            })
            .collect()
    }

    /// The files a stash holds: what it changed against the commit it was
    /// made on, and the untracked files it took (`--include-untracked`).
    pub fn stash_files(&self, stash: ObjectId) -> anyhow::Result<Vec<CommitFile>> {
        let mut files = self.commit_files(stash)?;
        let repo = gix::open(&self.git_dir)?;
        let commit = repo.find_commit(stash)?;
        if let Some(untracked) = commit.parent_ids().nth(2) {
            let tree = repo.find_commit(untracked)?.tree()?;
            let changes = repo.diff_tree_to_tree(None, Some(&tree), None)?;
            files.extend(self.files_of(changes).into_iter().map(|file| CommitFile {
                kind: ChangeKind::Untracked,
                ..file
            }));
            files.sort_by(|a, b| a.path.cmp(&b.path));
        }
        Ok(files)
    }

    /// A blob's text; `None` if it is not text (UTF-8).
    pub fn blob_text(&self, id: ObjectId) -> anyhow::Result<Option<String>> {
        let repo = gix::open(&self.git_dir)?;
        let blob = repo.find_blob(id)?;
        Ok(text_of(blob.data.clone()))
    }
}

/// The checked-out branch's upstream's commit, when it has one fetched.
fn upstream_id(repo: &gix::Repository) -> anyhow::Result<Option<ObjectId>> {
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
    Ok(Some(reference.peel_to_id()?.detach()))
}

/// The labels at each commit: the branch checked out first, then local
/// branches, remote ones and tags, each by name.
fn labels(
    repo: &gix::Repository,
    head: ObjectId,
) -> anyhow::Result<HashMap<ObjectId, Vec<RefLabel>>> {
    let current = repo.head_name()?;
    let mut labels: HashMap<ObjectId, Vec<RefLabel>> = HashMap::new();
    if current.is_none() {
        labels.entry(head).or_default().push(RefLabel {
            name: "HEAD".into(),
            kind: RefKind::Head,
        });
    }
    let platform = repo.references()?;
    for reference in platform.all()?.flatten() {
        let name = reference.name();
        let category = name.category();
        let kind = match category {
            Some(gix::reference::Category::LocalBranch) => {
                if current.as_ref().map(|c| c.as_bstr()) == Some(name.as_bstr()) {
                    RefKind::Head
                } else {
                    RefKind::Branch
                }
            }
            Some(gix::reference::Category::RemoteBranch) => RefKind::Remote,
            Some(gix::reference::Category::Tag) => RefKind::Tag,
            _ => continue,
        };
        let short = name.shorten().to_string();
        // A remote's `HEAD` only says which of its branches is the main one.
        if kind == RefKind::Remote && short.ends_with("/HEAD") {
            continue;
        }
        let mut reference = reference;
        let Ok(id) = reference.peel_to_id() else {
            continue;
        };
        labels
            .entry(id.detach())
            .or_default()
            .push(RefLabel { name: short, kind });
    }
    for at in labels.values_mut() {
        at.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    }
    Ok(labels)
}

#[cfg(test)]
mod tests {
    use std::{fs, process::Command};

    use super::*;
    use crate::git::ops::tests::{git_path, repo};

    /// Runs git in `dir`, its commits dated `seconds` after a minute from
    /// now (after the first commit: the order by date is the one meant).
    fn git(dir: &std::path::Path, seconds: u64, args: &[&str]) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let date = format!("{} +0000", now + 60 + seconds);
        let out = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
    }

    fn summaries(page: &Page) -> Vec<&str> {
        page.commits.iter().map(|c| c.summary.as_str()).collect()
    }

    #[test]
    fn the_history_with_its_branches_tags_and_merges() {
        let Some((repo, dir)) = repo("history") else {
            return;
        };
        // First (main) ── Second ─────── Merge (main, v1)
        //            └─── Side (side) ──┘
        fs::write(dir.join("a.txt"), "a\nb\n").unwrap();
        git(&dir, 10, &["commit", "-qam", "Second\n\nIts body."]);
        git(&dir, 20, &["checkout", "-qb", "side", "HEAD~1"]);
        fs::write(dir.join("s.txt"), "s\n").unwrap();
        git(&dir, 20, &["add", "s.txt"]);
        git(&dir, 30, &["commit", "-qm", "Side"]);
        git(&dir, 40, &["checkout", "-q", "main"]);
        git(&dir, 50, &["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
        git(&dir, 50, &["tag", "v1"]);

        let page = repo.log(0, 10).unwrap();
        assert_eq!(summaries(&page), ["Merge", "Side", "Second", "First"]);
        assert!(!page.more);
        let merge = &page.commits[0];
        assert_eq!(merge.parents.len(), 2);
        assert_eq!(merge.parents[1], page.commits[1].id, "the side branch");
        let names: Vec<_> = merge
            .refs
            .iter()
            .map(|r| (r.name.as_str(), r.kind))
            .collect();
        assert_eq!(names, [("main", RefKind::Head), ("v1", RefKind::Tag)]);
        assert_eq!(page.commits[1].refs[0].name, "side");
        assert_eq!(page.commits[2].message, "Second\n\nIts body.");
        assert_eq!(page.commits[3].author, "Test");
        assert_eq!(page.commits[3].email, "test@example.com");
        assert!(page.commits.iter().all(|c| !c.incoming));

        // A page at a time.
        let page = repo.log(1, 2).unwrap();
        assert_eq!(summaries(&page), ["Side", "Second"]);
        assert!(page.more);
        assert_eq!(page.skip, 1);
    }

    #[test]
    fn a_commits_files_and_their_texts() {
        let Some((repo, dir)) = repo("history-files") else {
            return;
        };
        fs::create_dir(dir.join("src")).unwrap();
        fs::write(dir.join("src/new.rs"), "fn main() {}\n").unwrap();
        fs::write(dir.join("a.txt"), "a\nb\n").unwrap();
        git(&dir, 10, &["add", "-A"]);
        git(&dir, 10, &["commit", "-qm", "Second"]);
        git(&dir, 20, &["mv", "src/new.rs", "src/moved.rs"]);
        git(&dir, 20, &["commit", "-qm", "Moved"]);
        git(&dir, 30, &["rm", "-q", "a.txt"]);
        git(&dir, 30, &["commit", "-qm", "Gone"]);

        let page = repo.log(0, 10).unwrap();
        let files = |i: usize| repo.commit_files(page.commits[i].id).unwrap();
        let kinds = |i: usize| -> Vec<(String, ChangeKind)> {
            files(i)
                .iter()
                .map(|f| {
                    let name = f.path.strip_prefix(&dir).unwrap();
                    (name.to_string_lossy().replace('\\', "/"), f.kind)
                })
                .collect()
        };
        assert_eq!(kinds(0), [("a.txt".into(), ChangeKind::Deleted)]);
        assert_eq!(kinds(1), [("src/moved.rs".into(), ChangeKind::Renamed)]);
        assert_eq!(files(1)[0].old_path, Some(dir.join("src").join("new.rs")));
        assert_eq!(
            kinds(2),
            [
                ("a.txt".into(), ChangeKind::Modified),
                ("src/new.rs".into(), ChangeKind::Added)
            ]
        );
        assert_eq!(kinds(3), [("a.txt".into(), ChangeKind::Added)], "the first");

        let changed = &files(2)[0];
        let text = |id| repo.blob_text(id).unwrap().unwrap();
        assert_eq!(text(changed.old.unwrap()), "a\n");
        assert_eq!(text(changed.new.unwrap()), "a\nb\n");
        assert_eq!(files(0)[0].new, None);
    }

    #[test]
    fn commits_to_pull_are_incoming() {
        let Some((repo, dir)) = repo("history-incoming") else {
            return;
        };
        // The upstream: a clone a commit ahead, fetched back as `origin`.
        let other = dir.with_extension("upstream");
        let _ = fs::remove_dir_all(&other);
        git(&dir, 0, &["clone", "-q", ".", git_path(&other)]);
        for args in [
            ["config", "user.name", "Other"],
            ["config", "user.email", "other@example.com"],
        ] {
            git(&other, 0, &args);
        }
        fs::write(other.join("a.txt"), "theirs\n").unwrap();
        git(&other, 100, &["commit", "-qam", "Theirs"]);
        git(&dir, 0, &["remote", "add", "origin", git_path(&other)]);
        git(&dir, 0, &["fetch", "-q", "origin"]);
        git(&dir, 0, &["branch", "-q", "-u", "origin/main"]);
        fs::write(dir.join("a.txt"), "ours\n").unwrap();
        git(&dir, 50, &["commit", "-qam", "Ours"]);

        let page = repo.log(0, 10).unwrap();
        assert_eq!(summaries(&page), ["Theirs", "Ours", "First"]);
        let incoming: Vec<_> = page.commits.iter().map(|c| c.incoming).collect();
        assert_eq!(incoming, [true, false, false]);
        assert_eq!(page.commits[0].refs[0].name, "origin/main");
        assert_eq!(page.commits[0].refs[0].kind, RefKind::Remote);
        let _ = fs::remove_dir_all(&other);
    }
}

/// A commit that changed a file, for its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCommit {
    pub id: ObjectId,
    pub author: String,
    /// When it was authored, in seconds since the epoch.
    pub seconds: i64,
    pub summary: String,
    /// The file's path in that commit, absolute in the working tree.
    pub path: PathBuf,
    /// Where it was before, when the commit renamed it there.
    pub old_path: Option<PathBuf>,
}

impl Repo {
    /// The commits from `HEAD` that changed `file`, newest first, followed
    /// across renames (`git log --follow`).
    pub fn file_history(&self, file: &std::path::Path) -> Result<Vec<FileCommit>, String> {
        let relative = self
            .relative(file)
            .ok_or_else(|| format!("{} is not in the repository", file.display()))?;
        let out = super::ops::git(
            self,
            &[
                "-c",
                "core.quotePath=false",
                "log",
                "--follow",
                "--name-status",
                "--format=%x1e%H%x1f%an%x1f%at%x1f%s",
                "--",
            ],
            &[relative],
            None,
        )?;
        Ok(parse_file_history(&out, |p| {
            self.absolute(p.as_bytes().as_bstr())
        }))
    }

    /// `file`'s text in `commit` (`None`: not there, or not text); with
    /// `before`, in the commit's first parent.
    pub fn text_at(
        &self,
        commit: ObjectId,
        file: &std::path::Path,
        before: bool,
    ) -> anyhow::Result<Option<String>> {
        let repo = gix::open(&self.git_dir)?;
        let mut commit = repo.find_commit(commit)?;
        if before {
            let parent = commit.parent_ids().next().map(|id| id.detach());
            match parent {
                Some(parent) => commit = repo.find_commit(parent)?,
                None => return Ok(None),
            }
        }
        let Some(relative) = self.relative(file) else {
            return Ok(None);
        };
        let Some(entry) = commit.tree()?.lookup_entry_by_path(&relative)? else {
            return Ok(None);
        };
        Ok(text_of(entry.object()?.detach().data))
    }
}

use gix::bstr::ByteSlice;

/// `git log --name-status` with each commit as `␞id␟author␟time␟summary`.
fn parse_file_history(out: &str, absolute: impl Fn(&str) -> PathBuf) -> Vec<FileCommit> {
    let mut commits = Vec::new();
    for record in out.split('\u{1e}').filter(|r| !r.trim().is_empty()) {
        let mut lines = record.lines();
        let header: Vec<&str> = lines.next().unwrap_or_default().split('\u{1f}').collect();
        let [id, author, seconds, summary] = header[..] else {
            continue;
        };
        let Ok(id) = ObjectId::from_hex(id.as_bytes()) else {
            continue;
        };
        // The status line: `M\tpath`, `R096\told\tnew`.
        let Some(status) = lines.find(|line| !line.trim().is_empty()) else {
            continue;
        };
        let fields: Vec<&str> = status.split('\t').collect();
        let (path, old_path) = match fields[..] {
            [kind, old, new] if kind.starts_with('R') || kind.starts_with('C') => {
                (absolute(new), Some(absolute(old)))
            }
            [_, path, ..] => (absolute(path), None),
            _ => continue,
        };
        commits.push(FileCommit {
            id,
            author: author.to_string(),
            seconds: seconds.parse().unwrap_or_default(),
            summary: summary.to_string(),
            path,
            old_path,
        });
    }
    commits
}

#[cfg(test)]
mod file_history_tests {
    use super::*;

    #[test]
    fn the_log_is_read_with_its_renames() {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let out = format!(
            "\u{1e}{a}\u{1f}Ann\u{1f}20\u{1f}Rename it\n\nR096\told name.rs\tsrc/new.rs\n\
             \u{1e}{b}\u{1f}Bob\u{1f}10\u{1f}First\n\nA\told name.rs\n"
        );
        let list = parse_file_history(&out, |p| PathBuf::from("/r").join(p));
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].summary, "Rename it");
        assert_eq!(list[0].path, PathBuf::from("/r/src/new.rs"));
        assert_eq!(list[0].old_path, Some(PathBuf::from("/r/old name.rs")));
        assert_eq!((list[1].author.as_str(), list[1].seconds), ("Bob", 10));
        assert_eq!(list[1].path, PathBuf::from("/r/old name.rs"));
        assert_eq!(list[1].old_path, None);
    }
}
