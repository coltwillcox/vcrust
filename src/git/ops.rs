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
    /// A new branch at `HEAD` (or at the commit `at`), checked out.
    CreateBranch { name: String, at: Option<String> },
    /// A commit checked out, on no branch.
    CheckoutDetached(String),
    /// A commit's changes applied as a new commit on the branch (`merge`:
    /// a merge commit's, against its first parent).
    CherryPick { id: String, merge: bool },
    /// A new commit undoing a commit's changes.
    Revert { id: String, merge: bool },
    /// The changes, untracked files included, put away in a new stash
    /// (`message`: its own, else git's `WIP on main: ...`).
    Stash { message: String },
    /// `stash@{index}` applied to the working tree; `pop`: then dropped.
    StashApply { index: usize, pop: bool },
    /// `stash@{index}` deleted.
    StashDrop(usize),
    /// The branch's commits pushed to its upstream; without one, published.
    Push,
    /// The upstream's commits pulled into the branch.
    Pull,
    /// The remotes' commits fetched.
    Fetch,
    /// Pull, then push, as VS Code's sync; without an upstream, publish.
    Sync,
    /// The branch pushed to the remote and made to track it there.
    Publish,
}

/// What is done with a stash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StashAction {
    Pop,
    Apply,
    Drop,
}

/// What an operation was, for the app to follow up on its outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Stage,
    Unstage,
    Discard,
    Commit,
    Checkout,
    /// Talking to a remote: push, pull, fetch.
    Remote,
}

impl Op {
    pub fn kind(&self) -> OpKind {
        match self {
            Self::Stage(_) | Self::StageContent { .. } => OpKind::Stage,
            Self::Unstage(_) => OpKind::Unstage,
            Self::Discard { .. } => OpKind::Discard,
            Self::Commit { .. } => OpKind::Commit,
            Self::Checkout { .. }
            | Self::CreateBranch { .. }
            | Self::CheckoutDetached(_)
            | Self::CherryPick { .. }
            | Self::Revert { .. }
            | Self::Stash { .. }
            | Self::StashApply { .. }
            | Self::StashDrop(_) => OpKind::Checkout,
            Self::Push | Self::Pull | Self::Fetch | Self::Sync | Self::Publish => OpKind::Remote,
        }
    }

    /// What it is doing, while it does it (a remote is slow).
    pub fn progress(&self) -> Option<&'static str> {
        Some(match self {
            Self::Push => "Pushing...",
            Self::Pull => "Pulling...",
            Self::Fetch => "Fetching...",
            Self::Sync => "Syncing...",
            Self::Publish => "Publishing the branch...",
            _ => return None,
        })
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
        Op::CreateBranch { name, at } => {
            let mut args = vec!["checkout", "-q", "-b", &name];
            args.extend(at.as_deref());
            args.push("--");
            git(repo, &args, &[], None)?;
            Ok(format!("Switched to a new branch '{name}'"))
        }
        Op::CheckoutDetached(id) => {
            git(repo, &["checkout", "-q", "--detach", &id, "--"], &[], None)?;
            Ok(format!("HEAD is now at {}, on no branch", short(&id)))
        }
        Op::CherryPick { id, merge } => {
            let mut args = vec!["cherry-pick"];
            if merge {
                args.extend(["-m", "1"]);
            }
            args.push(&id);
            git(repo, &args, &[], None).map_err(|err| conflicted(err, "cherry-pick"))?;
            Ok(format!("Cherry-picked {}", short(&id)))
        }
        Op::Revert { id, merge } => {
            let mut args = vec!["revert", "--no-edit"];
            if merge {
                args.extend(["-m", "1"]);
            }
            args.push(&id);
            git(repo, &args, &[], None).map_err(|err| conflicted(err, "revert"))?;
            Ok(format!("Reverted {}", short(&id)))
        }
        Op::Stash { message } => {
            let mut args = vec!["push", "--include-untracked"];
            if !message.trim().is_empty() {
                args.extend(["-m", message.trim()]);
            }
            let out = git_stash(repo, &args)?;
            if out.contains("No local changes") {
                return Err("There are no local changes to stash".into());
            }
            Ok("Stashed the changes".into())
        }
        Op::StashApply { index, pop } => {
            let name = format!("stash@{{{index}}}");
            let verb = if pop { "pop" } else { "apply" };
            git_stash(repo, &[verb, "-q", &name]).map_err(|err| {
                if err.contains("onflict") {
                    let kept = if pop { ", and the stash is kept" } else { "" };
                    format!("{name} left conflicts: resolve them under Merge Changes{kept}")
                } else {
                    err
                }
            })?;
            Ok(if pop {
                format!("Popped {name}")
            } else {
                format!("Applied {name}")
            })
        }
        Op::StashDrop(index) => {
            let name = format!("stash@{{{index}}}");
            git_stash(repo, &["drop", "-q", &name])?;
            Ok(format!("Dropped {name}"))
        }
        Op::Push => match upstream_of(repo) {
            Some(upstream) => {
                remote_git(repo, &["push", "-q"])?;
                Ok(format!("Pushed to {upstream}"))
            }
            None => publish(repo),
        },
        Op::Pull => {
            let upstream = upstream_of(repo).ok_or_else(no_upstream)?;
            remote_git(repo, &["pull", "-q"])?;
            Ok(format!("Pulled from {upstream}"))
        }
        Op::Fetch => {
            remote_git(repo, &["fetch", "-q"])?;
            Ok(match upstream_of(repo) {
                Some(upstream) => format!("Fetched {upstream}"),
                None => "Fetched".into(),
            })
        }
        Op::Sync => match upstream_of(repo) {
            Some(upstream) => {
                remote_git(repo, &["pull", "-q"])?;
                remote_git(repo, &["push", "-q"])?;
                Ok(format!("Synced with {upstream}"))
            }
            None => publish(repo),
        },
        Op::Publish => publish(repo),
    }
}

/// The branch's upstream (`origin/main`), if it has one.
fn upstream_of(repo: &Repo) -> Option<String> {
    let args = [
        "rev-parse",
        "--abbrev-ref",
        "--symbolic-full-name",
        "@{upstream}",
    ];
    let name = git(repo, &args, &[], None).ok()?;
    Some(name.trim().to_string()).filter(|name| !name.is_empty())
}

fn no_upstream() -> String {
    "The branch has no upstream branch: publish it first".into()
}

/// Pushes the branch to its remote (`origin`, or the only one) and makes it
/// track the branch there, as VS Code's Publish Branch.
fn publish(repo: &Repo) -> Result<String, String> {
    let branch = git(repo, &["symbolic-ref", "-q", "--short", "HEAD"], &[], None)
        .map_err(|_| "Not on a branch: check one out to publish it".to_string())?;
    let branch = branch.trim();
    let remotes = git(repo, &["remote"], &[], None)?;
    let remotes: Vec<&str> = remotes
        .lines()
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .collect();
    let remote = match remotes.as_slice() {
        [] => return Err("The repository has no remote to publish to".into()),
        [only] => *only,
        _ if remotes.contains(&"origin") => "origin",
        _ => return Err("Several remotes and none is 'origin': publish from the terminal".into()),
    };
    remote_git(repo, &["push", "-q", "-u", remote, branch])?;
    Ok(format!("Published '{branch}' to {remote}"))
}

/// Runs a git command that talks to a remote. ssh is told never to ask
/// (a passphrase, a host key): it would ask on this very terminal, under
/// the editor. An agent, a credential helper or a known host is needed.
fn remote_git(repo: &Repo, args: &[&str]) -> Result<String, String> {
    let ssh = std::env::var("GIT_SSH_COMMAND")
        .ok()
        .or_else(|| {
            let configured = git(repo, &["config", "--get", "core.sshCommand"], &[], None).ok()?;
            Some(configured.trim().to_string()).filter(|c| !c.is_empty())
        })
        .unwrap_or_else(|| "ssh".into());
    let ssh = format!("{ssh} -o BatchMode=yes");
    git_env(repo, args, &[], None, &[("GIT_SSH_COMMAND", &ssh)])
}

/// A commit's short ID, as git shows it.
fn short(id: &str) -> &str {
    &id[..id.len().min(7)]
}

/// A cherry-pick or revert that stopped on conflicts says where they are.
fn conflicted(err: String, what: &str) -> String {
    if err.contains("conflict") {
        format!(
            "{what} stopped on conflicts: resolve them under Merge Changes, stage them and commit"
        )
    } else {
        err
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
    git_env(repo, args, paths, input, &[])
}

/// [`git`], with `env` set for it.
fn git_env(
    repo: &Repo,
    args: &[&str],
    paths: &[String],
    input: Option<&[u8]>,
    env: &[(&str, &str)],
) -> Result<String, String> {
    // Paths are files, never patterns, whatever chars they hold.
    let mut all = vec!["--literal-pathspecs"];
    all.extend(args);
    git_command(repo, &all, paths, input, env)
}

/// `git stash`, which takes no paths: under `--literal-pathspecs`,
/// `--include-untracked` leaves the untracked files where they are (its
/// clean's own `:/` is taken as a file's name).
fn git_stash(repo: &Repo, args: &[&str]) -> Result<String, String> {
    let mut all = vec!["stash"];
    all.extend(args);
    git_command(repo, &all, &[], None, &[])
}

/// Runs `git args... paths...` as it is.
fn git_command(
    repo: &Repo,
    args: &[&str],
    paths: &[String],
    input: Option<&[u8]>,
    env: &[(&str, &str)],
) -> Result<String, String> {
    let mut command = Command::new("git");
    command.envs(env.iter().copied());
    command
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

    /// `path` as git takes it: without Windows' verbatim prefix
    /// (`\\?\C:\`), which canonical paths carry and git reads as a host
    /// name, or cannot make a folder at.
    pub fn git_path(path: &Path) -> &str {
        let path = path.to_str().unwrap();
        path.strip_prefix(r"\\?\").unwrap_or(path)
    }

    /// A repository with one commit of `a.txt` (`a\n`), in a folder of its
    /// own; `None` where git is not installed.
    pub fn repo(name: &str) -> Option<(Repo, PathBuf)> {
        let dir = std::env::temp_dir().join(format!("vcrust-git-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let dir = fs::canonicalize(&dir).unwrap();
        let run = |args: &[&str]| Command::new("git").args(args).current_dir(&dir).output();
        run(&["init", "-q", "-b", "main"]).ok()?;
        // Files as written, whatever line endings git is set to check out
        // (Windows runners convert to CRLF).
        for args in [
            ["config", "user.name", "Test"],
            ["config", "user.email", "test@example.com"],
            ["config", "commit.gpgsign", "false"],
            ["config", "core.autocrlf", "false"],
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
            run(
                &repo,
                Op::CreateBranch {
                    name: "feature".into(),
                    at: None
                }
            ),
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
        let taken = run(
            &repo,
            Op::CreateBranch {
                name: "feature".into(),
                at: None,
            },
        );
        assert!(taken.unwrap_err().contains("already exists"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn commits_are_checked_out_branched_from_cherry_picked_and_reverted() {
        let Some((repo, dir)) = repo("commit-actions") else {
            return;
        };
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&dir)
                .output()
                .unwrap();
            String::from_utf8(out.stdout).unwrap().trim().to_string()
        };
        let first = git(&["rev-parse", "HEAD"]);
        // On a branch of its own, a commit to pick onto main.
        git(&["checkout", "-q", "-b", "feature"]);
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        git(&["add", "b.txt"]);
        git(&["commit", "-q", "-m", "Add b"]);
        let picked = git(&["rev-parse", "HEAD"]);
        git(&["checkout", "-q", "main"]);

        let short = &picked[..7];
        assert_eq!(
            run(
                &repo,
                Op::CherryPick {
                    id: picked.clone(),
                    merge: false
                }
            ),
            Ok(format!("Cherry-picked {short}"))
        );
        assert_eq!(git(&["log", "-1", "--format=%s"]), "Add b");
        assert!(dir.join("b.txt").exists());

        let head = git(&["rev-parse", "HEAD"]);
        let reverted = run(
            &repo,
            Op::Revert {
                id: head.clone(),
                merge: false,
            },
        );
        assert_eq!(reverted, Ok(format!("Reverted {}", &head[..7])));
        assert_eq!(git(&["log", "-1", "--format=%s"]), "Revert \"Add b\"");
        assert!(!dir.join("b.txt").exists());

        // A branch at a commit, then the commit itself, on no branch.
        let branch = Op::CreateBranch {
            name: "old".into(),
            at: Some(first.clone()),
        };
        run(&repo, branch).unwrap();
        assert_eq!(git(&["rev-parse", "HEAD"]), first);
        assert_eq!(git(&["branch", "--show-current"]), "old");
        let detached = run(&repo, Op::CheckoutDetached(picked.clone()));
        assert_eq!(
            detached,
            Ok(format!("HEAD is now at {short}, on no branch"))
        );
        assert_eq!(git(&["branch", "--show-current"]), "");

        // A pick that conflicts stops, saying where to resolve it.
        git(&["checkout", "-q", "main"]);
        fs::write(dir.join("b.txt"), "other\n").unwrap();
        git(&["add", "b.txt"]);
        git(&["commit", "-q", "-m", "Other b"]);
        let err = run(
            &repo,
            Op::CherryPick {
                id: picked,
                merge: false,
            },
        )
        .unwrap_err();
        assert!(err.contains("Merge Changes"), "{err}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn changes_are_stashed_listed_applied_popped_and_dropped() {
        let Some((repo, dir)) = repo("stash") else {
            return;
        };
        let stash = |message: &str| Op::Stash {
            message: message.into(),
        };
        assert!(
            run(&repo, stash(""))
                .unwrap_err()
                .contains("no local changes")
        );
        fs::write(dir.join("a.txt"), "a\nb\n").unwrap();
        fs::write(dir.join("new.txt"), "new\n").unwrap();
        assert_eq!(
            run(&repo, stash("Half done")),
            Ok("Stashed the changes".into())
        );
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a\n");
        assert!(!dir.join("new.txt").exists(), "untracked files go too");

        fs::write(dir.join("a.txt"), "a\nc\n").unwrap();
        run(&repo, stash("")).unwrap();
        let stashes = repo.snapshot(&[]).unwrap().stashes;
        let messages: Vec<&str> = stashes.iter().map(|s| s.message.as_str()).collect();
        assert_eq!(messages.len(), 2);
        assert!(messages[0].starts_with("WIP on main: "), "{messages:?}");
        assert_eq!(messages[1], "On main: Half done");
        assert_eq!(stashes[1].name(), "stash@{1}");

        // Its files: the changed and the untracked ones, each with its text.
        let files = repo.stash_files(stashes[1].id).unwrap();
        let kinds: Vec<_> = files.iter().map(|f| (name(&f.path), f.kind)).collect();
        assert_eq!(
            kinds,
            [
                ("a.txt".into(), crate::git::ChangeKind::Modified),
                ("new.txt".into(), crate::git::ChangeKind::Untracked)
            ]
        );
        let new = repo.blob_text(files[1].new.unwrap()).unwrap();
        assert_eq!(new.as_deref(), Some("new\n"));

        let apply = |index, pop| Op::StashApply { index, pop };
        assert_eq!(run(&repo, apply(1, false)), Ok("Applied stash@{1}".into()));
        assert!(dir.join("new.txt").exists());
        assert_eq!(
            repo.snapshot(&[]).unwrap().stashes.len(),
            2,
            "applied: kept"
        );
        run(
            &repo,
            Op::Discard {
                tracked: vec![dir.join("a.txt")],
                untracked: Vec::new(),
            },
        )
        .unwrap();
        fs::remove_file(dir.join("new.txt")).unwrap();
        assert_eq!(run(&repo, apply(0, true)), Ok("Popped stash@{0}".into()));
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "a\nc\n");
        assert_eq!(run(&repo, Op::StashDrop(0)), Ok("Dropped stash@{0}".into()));
        assert!(repo.snapshot(&[]).unwrap().stashes.is_empty());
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
            ["config", "core.autocrlf", "false"],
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
    fn publish_push_fetch_pull_and_sync() {
        let Some((repo, work)) = repo("remote-work") else {
            return;
        };
        let git_in = |dir: &Path, args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(dir)
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
        };
        let parent = work.parent().unwrap().to_path_buf();
        let bare = parent.join(format!("{}-bare.git", name(&work)));
        let other = parent.join(format!("{}-other", name(&work)));
        let _ = fs::remove_dir_all(&bare);
        let _ = fs::remove_dir_all(&other);
        git_in(
            &parent,
            &["clone", "-q", "--bare", &name(&work), &name(&bare)],
        );
        // Merges on pull, whatever the user's own `pull.rebase` says.
        git_in(&work, &["config", "pull.rebase", "false"]);

        // No remote: nothing to publish to.
        assert!(!repo.snapshot(&[]).unwrap().publishable);
        assert!(run(&repo, Op::Push).unwrap_err().contains("no remote"));
        git_in(&work, &["remote", "add", "origin", git_path(&bare)]);
        assert!(repo.snapshot(&[]).unwrap().publishable);
        assert!(run(&repo, Op::Pull).unwrap_err().contains("no upstream"));
        // Push without an upstream publishes.
        assert_eq!(
            run(&repo, Op::Push),
            Ok("Published 'main' to origin".into())
        );
        let snapshot = repo.snapshot(&[]).unwrap();
        assert!(!snapshot.publishable);
        let upstream = || repo.snapshot(&[]).unwrap().upstream.unwrap();
        assert_eq!(upstream().name, "origin/main");

        git_in(&work, &["commit", "-q", "--allow-empty", "-m", "Mine"]);
        assert_eq!(upstream().ahead, 1);
        assert_eq!(run(&repo, Op::Push), Ok("Pushed to origin/main".into()));
        assert_eq!((upstream().ahead, upstream().behind), (0, 0));

        // Someone else pushes: fetch sees it, pull takes it.
        git_in(&parent, &["clone", "-q", &name(&bare), &name(&other)]);
        for args in [
            ["config", "user.name", "Other"],
            ["config", "user.email", "other@example.com"],
            ["config", "commit.gpgsign", "false"],
            ["config", "core.autocrlf", "false"],
        ] {
            git_in(&other, &args);
        }
        let theirs = |message: &str| {
            git_in(&other, &["commit", "-q", "--allow-empty", "-m", message]);
            git_in(&other, &["push", "-q"]);
        };
        theirs("Theirs");
        assert_eq!(run(&repo, Op::Fetch), Ok("Fetched origin/main".into()));
        assert_eq!(upstream().behind, 1);
        assert_eq!(run(&repo, Op::Pull), Ok("Pulled from origin/main".into()));
        assert_eq!((upstream().ahead, upstream().behind), (0, 0));

        // Both sides moved: sync merges theirs and pushes ours.
        theirs("Theirs again");
        git_in(
            &work,
            &["commit", "-q", "--allow-empty", "-m", "Mine again"],
        );
        run(&repo, Op::Fetch).unwrap();
        assert_eq!((upstream().ahead, upstream().behind), (1, 1));
        assert_eq!(run(&repo, Op::Sync), Ok("Synced with origin/main".into()));
        assert_eq!((upstream().ahead, upstream().behind), (0, 0));

        for dir in [&work, &bare, &other] {
            fs::remove_dir_all(dir).unwrap();
        }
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
