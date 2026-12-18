//! History for the graph: commits from `HEAD` and its upstream, newest first,
//! paged, with branches and tags.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
};

use gix::{
    ObjectId, object::tree::diff::ChangeDetached, revision::walk::Sorting,
    traverse::commit::simple::CommitTimeOrder,
};

use super::{ChangeKind, Repo, text_of};

/// Label kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RefKind {
    /// Checked-out branch, or detached `HEAD`.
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
    /// The first is the diff base.
    pub parents: Vec<ObjectId>,
    pub author: String,
    pub email: String,
    /// Author time, Unix seconds.
    pub seconds: i64,
    /// First message line.
    pub summary: String,
    pub message: String,
    pub refs: Vec<RefLabel>,
    /// On the upstream, not pulled.
    pub incoming: bool,
}

/// `commits` from the `skip`th.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub skip: usize,
    pub commits: Vec<Commit>,
    /// Older commits exist.
    pub more: bool,
}

/// A file a commit changed, vs. its first parent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitFile {
    /// Absolute in the working tree (may no longer exist).
    pub path: PathBuf,
    /// Pre-rename path.
    pub old_path: Option<PathBuf>,
    pub kind: ChangeKind,
    /// Before/after blobs; `None` if absent.
    pub old: Option<ObjectId>,
    pub new: Option<ObjectId>,
}

/// Max commits marked incoming.
const INCOMING_LIMIT: usize = 1000;

impl Repo {
    /// Up to `limit` commits from the `skip`th, newest first, reachable from
    /// `HEAD` or its upstream. Empty before the first commit.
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
    /// Files `commit` changed vs. its first parent (root: all), by path.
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

    /// Files of a tree diff.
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

    /// A stash's files: changes vs. its base, plus untracked files.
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

    /// A blob's UTF-8 text, or `None`.
    pub fn blob_text(&self, id: ObjectId) -> anyhow::Result<Option<String>> {
        let repo = gix::open(&self.git_dir)?;
        let blob = repo.find_blob(id)?;
        Ok(text_of(blob.data.clone()))
    }
}

/// The fetched upstream commit of the current branch.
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

/// Labels per commit: current branch, local, remote, tags, each by name.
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
        // Skip a remote's `HEAD`.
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

    /// Runs git in `dir`, dating commits `seconds` past a minute from now so
    /// date order is deterministic.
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

        // Paging.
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
        // Upstream: a clone one commit ahead, fetched as `origin`.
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

/// A commit in a file's history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileCommit {
    pub id: ObjectId,
    pub author: String,
    /// Author time, Unix seconds.
    pub seconds: i64,
    pub summary: String,
    /// Path in that commit, absolute.
    pub path: PathBuf,
    /// Path before a rename in this commit.
    pub old_path: Option<PathBuf>,
}

impl Repo {
    /// Commits from `HEAD` touching `file`, newest first, following renames.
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

    /// `file`'s text in `commit`, or its first parent with `before`. `None` if
    /// absent or not text.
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

/// Parses `git log --name-status` with `␞id␟author␟time␟summary` headers.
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
        // `M\tpath`, `R096\told\tnew`.
        let Some(status) = lines.find(|line| !line.trim().is_empty()) else {
            continue;
        };
        let fields: Vec<&str> = status.split('\t').collect();
        let path_of = |field: &str| absolute(&unquote(field));
        let (path, old_path) = match fields[..] {
            [kind, old, new] if kind.starts_with('R') || kind.starts_with('C') => {
                (path_of(new), Some(path_of(old)))
            }
            [_, path, ..] => (path_of(path), None),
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

/// A path as git writes it, quoted as C's strings where it has a quote, a
/// backslash or a control char (`core.quotePath=false` still does).
fn unquote(field: &str) -> String {
    let Some(inner) = field
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return field.to_string();
    };
    let mut bytes = Vec::with_capacity(inner.len());
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            let mut utf8 = [0; 4];
            bytes.extend_from_slice(c.encode_utf8(&mut utf8).as_bytes());
            continue;
        }
        let byte = match chars.next() {
            Some('a') => 7,
            Some('b') => 8,
            Some('t') => b'\t',
            Some('n') => b'\n',
            Some('v') => 11,
            Some('f') => 12,
            Some('r') => b'\r',
            // An octal byte, as git writes those of UTF-8 under quotePath.
            Some(d @ '0'..='7') => {
                let mut value = d.to_digit(8).unwrap_or(0);
                for _ in 0..2 {
                    match chars.peek().and_then(|c| c.to_digit(8)) {
                        Some(digit) => {
                            value = value * 8 + digit;
                            chars.next();
                        }
                        None => break,
                    }
                }
                value as u8
            }
            Some(other) => {
                let mut utf8 = [0; 4];
                bytes.extend_from_slice(other.encode_utf8(&mut utf8).as_bytes());
                continue;
            }
            None => b'\\',
        };
        bytes.push(byte);
    }
    String::from_utf8_lossy(&bytes).into_owned()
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

    #[test]
    fn quoted_paths_are_unquoted() {
        assert_eq!(unquote("plain name.rs"), "plain name.rs");
        assert_eq!(unquote(r#""a\"b.txt""#), r#"a"b.txt"#);
        assert_eq!(unquote(r#""back\\slash\ttab""#), "back\\slash\ttab");
        assert_eq!(unquote(r#""\303\251t\303\251.rs""#), "été.rs");
        let a = "a".repeat(40);
        let out = format!("\u{1e}{a}\u{1f}Ann\u{1f}20\u{1f}Add\n\nA\t\"a\\\"b.txt\"\n");
        let list = parse_file_history(&out, |p| PathBuf::from("/r").join(p));
        assert_eq!(list[0].path, PathBuf::from("/r/a\"b.txt"));
    }
}
