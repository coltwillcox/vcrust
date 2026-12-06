//! What VCRust writes to the repository, as VS Code does it: by running the
//! `git` binary, so hooks, signing and the user's configuration apply as
//! they do on the command line. Operations run one at a time, in order, on
//! a thread of their own; each one's outcome comes back as an app event.

use std::{
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        mpsc::{self, Sender},
    },
    thread,
};

use super::Repo;
use crate::events::AppEvent;

/// An operation on the repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    /// Files' changes into the index (a deleted file's deletion too).
    Stage(Vec<PathBuf>),
    /// Files' staged changes out of the index, back to `HEAD`.
    Unstage(Vec<PathBuf>),
    /// Tracked files back to their indexed content; untracked ones to the
    /// trash.
    Discard {
        tracked: Vec<PathBuf>,
        untracked: Vec<PathBuf>,
    },
    /// A file's indexed content set to `content`: some of its changes
    /// staged, from the gutter.
    StageContent { path: PathBuf, content: Vec<u8> },
    /// A commit of the staged changes; with `stage_all`, every change is
    /// staged first.
    Commit { message: String, stage_all: bool },
    /// The branch `name` checked out; a remote one (`origin/main`) through
    /// a new local branch that tracks it.
    Checkout { name: String, remote: bool },
    /// A new branch at `HEAD`, checked out.
    CreateBranch(String),
}

/// What an operation was, for the app to follow up on its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Stage,
    Unstage,
    Discard,
    Commit,
    Checkout,
}

impl Op {
    pub fn kind(&self) -> OpKind {
        match self {
            Self::Stage(_) | Self::StageContent { .. } => OpKind::Stage,
            Self::Unstage(_) => OpKind::Unstage,
            Self::Discard { .. } => OpKind::Discard,
            Self::Commit { .. } => OpKind::Commit,
            Self::Checkout { .. } | Self::CreateBranch(_) => OpKind::Checkout,
        }
    }
}

/// An operation's outcome: what to say in the status bar, or why it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpDone {
    pub kind: OpKind,
    pub result: Result<String, String>,
}

/// Starts the thread that runs operations; it ends with the app.
pub(super) fn start(repo: Arc<Repo>, tx: Sender<AppEvent>) -> Sender<Op> {
    let (ops, queue) = mpsc::channel::<Op>();
    thread::Builder::new()
        .name("git".into())
        .spawn(move || {
            for op in queue {
                let kind = op.kind();
                let result = run(&repo, op);
                if tx.send(AppEvent::GitOp(OpDone { kind, result })).is_err() {
                    return;
                }
            }
        })
        .expect("failed to start the git thread");
    ops
}

/// Runs `op`; the message to show, or the error.
pub fn run(repo: &Repo, op: Op) -> Result<String, String> {
    match op {
        Op::Stage(paths) => {
            let relative = relative_paths(repo, &paths)?;
            git(repo, &["add", "-A", "--"], &relative, None)?;
            Ok(format!("Staged {}", count(&paths)))
        }
        Op::Unstage(paths) => {
            let relative = relative_paths(repo, &paths)?;
            // Before the first commit there is no HEAD to reset to: the
            // files leave the index instead.
            if git(repo, &["rev-parse", "--verify", "-q", "HEAD"], &[], None).is_ok() {
                git(repo, &["reset", "-q", "HEAD", "--"], &relative, None)?;
            } else {
                git(repo, &["rm", "--cached", "-r", "-q", "--"], &relative, None)?;
            }
            Ok(format!("Unstaged {}", count(&paths)))
        }
        Op::Discard { tracked, untracked } => {
            if !tracked.is_empty() {
                let relative = relative_paths(repo, &tracked)?;
                git(repo, &["checkout", "-q", "--"], &relative, None)?;
            }
            if !untracked.is_empty() {
                trash::delete_all(&untracked).map_err(|err| err.to_string())?;
            }
            let all: Vec<PathBuf> = tracked.into_iter().chain(untracked).collect();
            Ok(format!("Discarded the changes in {}", count(&all)))
        }
        Op::StageContent { path, content } => {
            let relative = relative_paths(repo, std::slice::from_ref(&path))?;
            let relative = &relative[0];
            // The mode the index has for it (executable or not), else a
            // plain file's.
            let listed = git(
                repo,
                &["ls-files", "-s", "--"],
                std::slice::from_ref(relative),
                None,
            )?;
            let mode = listed
                .split_whitespace()
                .next()
                .unwrap_or("100644")
                .to_string();
            let path_arg = format!("--path={relative}");
            let id = git(
                repo,
                &["hash-object", "-w", "--stdin", &path_arg],
                &[],
                Some(&content),
            )?;
            let info = format!("{mode},{},{relative}", id.trim());
            git(
                repo,
                &["update-index", "--add", "--cacheinfo", &info],
                &[],
                None,
            )?;
            Ok(format!("Staged the change in {}", name(&path)))
        }
        Op::Commit { message, stage_all } => {
            if stage_all {
                git(repo, &["add", "-A"], &[], None)?;
            }
            git(
                repo,
                &["commit", "-q", "-F", "-"],
                &[],
                Some(message.as_bytes()),
            )?;
            let id = git(repo, &["rev-parse", "--short", "HEAD"], &[], None)?;
            let summary = message.lines().next().unwrap_or_default();
            Ok(format!("Committed {} {summary}", id.trim()))
        }
        Op::Checkout {
            name,
            remote: false,
        } => {
            git(repo, &["checkout", "-q", &name, "--"], &[], None)?;
            Ok(format!("Switched to branch '{name}'"))
        }
        Op::Checkout { name, remote: true } => {
            git(repo, &["checkout", "-q", "--track", &name, "--"], &[], None)?;
            let local = name.split_once('/').map_or(name.as_str(), |(_, rest)| rest);
            Ok(format!("Switched to branch '{local}', tracking '{name}'"))
        }
        Op::CreateBranch(name) => {
            git(repo, &["checkout", "-q", "-b", &name, "--"], &[], None)?;
            Ok(format!("Switched to a new branch '{name}'"))
        }
    }
}

/// Runs `git args... paths...` in the working tree, with `input` on its
/// stdin. Its output, or its error message.
pub(super) fn git(
    repo: &Repo,
    args: &[&str],
    paths: &[String],
    input: Option<&[u8]>,
) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        // Paths are files, never patterns, whatever chars they hold.
        .arg("--literal-pathspecs")
        .args(args)
        .args(paths)
        .current_dir(&repo.workdir)
        // Never ask for a password or open an editor: there is no terminal
        // to do it on.
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|err| match err.kind() {
        std::io::ErrorKind::NotFound => {
            "git was not found: install it to change the repository".to_string()
        }
        _ => format!("git failed to start: {err}"),
    })?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin
            .write_all(input)
            .map_err(|err| format!("git: {err}"))?;
    }
    let output = child
        .wait_with_output()
        .map_err(|err| format!("git: {err}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    // Git's own words, a hook's included, on one line.
    let stderr = String::from_utf8_lossy(&output.stderr);
    let words: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    Err(match words.as_slice() {
        [] => format!("git {} failed ({})", args[0], output.status),
        _ => words.join(" "),
    })
}

/// The paths as git names them, relative to the working tree.
fn relative_paths(repo: &Repo, paths: &[PathBuf]) -> Result<Vec<String>, String> {
    paths
        .iter()
        .map(|path| {
            repo.relative(path)
                .ok_or_else(|| format!("{} is outside the repository", path.display()))
        })
        .collect()
}

fn name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// `main.rs`, or `3 files`.
fn count(paths: &[PathBuf]) -> String {
    match paths {
        [one] => name(one),
        _ => format!("{} files", paths.len()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;

    use super::*;
    use crate::git::Upstream;

    /// A repository with one commit of `a.txt` (`a\n`), in a folder of its
    /// own; `None` where git is not installed.
    pub fn repo(name: &str) -> Option<(Repo, PathBuf)> {
        let dir = std::env::temp_dir().join(format!("vcrust-git-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        let run = |args: &[&str]| Command::new("git").args(args).current_dir(&dir).output();
        run(&["init", "-q", "-b", "main"]).ok()?;
        for args in [
            ["config", "user.name", "Test"],
            ["config", "user.email", "test@example.com"],
            ["config", "commit.gpgsign", "false"],
        ] {
            run(&args).unwrap();
        }
        fs::write(dir.join("a.txt"), "a\n").unwrap();
        run(&["add", "a.txt"]).unwrap();
        let commit = run(&["commit", "-q", "-m", "First"]).unwrap();
        assert!(commit.status.success(), "{commit:?}");
        Some((Repo::discover(&dir).unwrap(), dir))
    }

    #[test]
    fn stage_unstage_discard_and_commit() {
        let Some((repo, dir)) = repo("ops") else {
            return;
        };
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&a, "a\nmore\n").unwrap();
        fs::write(&b, "new\n").unwrap();
        let staged = |repo: &Repo| {
            let snapshot = repo.snapshot(&[]).unwrap();
            let names = |changes: &[super::super::Change]| -> Vec<String> {
                changes.iter().map(|c| name(&c.path)).collect()
            };
            (names(&snapshot.staged), names(&snapshot.unstaged))
        };

        assert_eq!(
            run(&repo, Op::Stage(vec![a.clone(), b.clone()])),
            Ok("Staged 2 files".into())
        );
        assert_eq!(
            staged(&repo),
            (vec!["a.txt".into(), "b.txt".into()], vec![])
        );
        run(&repo, Op::Unstage(vec![a.clone()])).unwrap();
        assert_eq!(staged(&repo), (vec!["b.txt".into()], vec!["a.txt".into()]));

        let message = run(
            &repo,
            Op::Commit {
                message: "Add b\n\nWith a body".into(),
                stage_all: false,
            },
        )
        .unwrap();
        assert!(
            message.starts_with("Committed ") && message.ends_with(" Add b"),
            "{message}"
        );
        assert_eq!(staged(&repo), (vec![], vec!["a.txt".into()]));

        fs::write(dir.join("c.txt"), "untracked\n").unwrap();
        run(
            &repo,
            Op::Discard {
                tracked: vec![a.clone()],
                untracked: vec![],
            },
        )
        .unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "a\n");
        assert_eq!(staged(&repo), (vec![], vec!["c.txt".into()]));

        // Committing everything stages the untracked file too.
        run(
            &repo,
            Op::Commit {
                message: "All".into(),
                stage_all: true,
            },
        )
        .unwrap();
        assert_eq!(staged(&repo), (vec![], vec![]));

        let failed = run(
            &repo,
            Op::Commit {
                message: "Nothing".into(),
                stage_all: false,
            },
        );
        assert!(failed.is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn branches_are_listed_created_and_checked_out() {
        let Some((repo, dir)) = repo("branches") else {
            return;
        };
        let names = |repo: &Repo| -> Vec<(String, bool)> {
            let branches = repo.branches().unwrap();
            branches.into_iter().map(|b| (b.name, b.current)).collect()
        };
        assert_eq!(names(&repo), [("main".into(), true)]);
        assert_eq!(
            run(&repo, Op::CreateBranch("feature".into())),
            Ok("Switched to a new branch 'feature'".into())
        );
        assert_eq!(
            names(&repo),
            [("feature".into(), true), ("main".into(), false)]
        );
        let main = &repo.branches().unwrap()[1];
        assert_eq!(main.summary, "First");
        run(
            &repo,
            Op::Checkout {
                name: "main".into(),
                remote: false,
            },
        )
        .unwrap();
        assert_eq!(repo.snapshot(&[]).unwrap().branch.as_deref(), Some("main"));
        let taken = run(&repo, Op::CreateBranch("feature".into()));
        assert!(taken.unwrap_err().contains("already exists"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn commits_ahead_and_behind_the_upstream_are_counted() {
        let Some((_, origin)) = repo("origin") else {
            return;
        };
        let clone = origin.with_file_name(format!("{}-clone", name(&origin)));
        let _ = fs::remove_dir_all(&clone);
        let git_in = |dir: &Path, args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        };
        git_in(
            origin.parent().unwrap(),
            &["clone", "-q", name(&origin).as_str(), name(&clone).as_str()],
        );
        for args in [
            ["config", "user.name", "Test"],
            ["config", "user.email", "test@example.com"],
            ["config", "commit.gpgsign", "false"],
        ] {
            git_in(&clone, &args);
        }
        let repo = Repo::discover(&clone).unwrap();
        let upstream = || repo.snapshot(&[]).unwrap().upstream.unwrap();
        assert_eq!(
            upstream(),
            Upstream {
                name: "origin/main".into(),
                ahead: 0,
                behind: 0
            }
        );

        git_in(&clone, &["commit", "-q", "--allow-empty", "-m", "Mine"]);
        git_in(&origin, &["commit", "-q", "--allow-empty", "-m", "Theirs"]);
        git_in(
            &origin,
            &["commit", "-q", "--allow-empty", "-m", "Theirs again"],
        );
        git_in(&clone, &["fetch", "-q"]);
        assert_eq!((upstream().ahead, upstream().behind), (1, 2));

        // A branch without one has no sync item.
        git_in(&clone, &["checkout", "-q", "-b", "local"]);
        assert_eq!(repo.snapshot(&[]).unwrap().upstream, None);
        fs::remove_dir_all(&clone).unwrap();
        fs::remove_dir_all(&origin).unwrap();
    }

    #[test]
    fn staged_content_goes_into_the_index_only() {
        let Some((repo, dir)) = repo("content") else {
            return;
        };
        let a = dir.join("a.txt");
        fs::write(&a, "a\nb\nc\n").unwrap();
        run(
            &repo,
            Op::StageContent {
                path: a.clone(),
                content: b"a\nb\n".to_vec(),
            },
        )
        .unwrap();
        let snapshot = repo.snapshot(std::slice::from_ref(&a)).unwrap();
        assert_eq!(snapshot.bases[&a].as_deref(), Some("a\nb\n"));
        assert_eq!(
            fs::read_to_string(&a).unwrap(),
            "a\nb\nc\n",
            "the file is left"
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
