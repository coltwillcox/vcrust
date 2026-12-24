//! Current-line blame: author and age, faded after the line once the cursor
//! rests.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::App;
use crate::git::{self, LineCommit};

/// Rest time before looking up blame.
const BLAME_DELAY: Duration = Duration::from_millis(300);

/// File, line, buffer revision.
type Spot = (PathBuf, usize, u64);

#[derive(Default)]
pub struct LineBlame {
    /// Resting spot and since when.
    at: Option<(Spot, Instant)>,
    /// Whether it was looked up.
    looked: bool,
    /// The committed line being asked of git.
    asked: Option<(PathBuf, usize)>,
    /// Text shown after the line.
    text: Option<String>,
    /// For clicks; `None` on a changed line.
    commit: Option<LineCommit>,
    /// Cache by file and committed line; cleared when git changes.
    found: HashMap<(PathBuf, usize), Option<LineCommit>>,
}

impl App {
    /// Follows the cursor; a move or edit restarts the wait. Off without the
    /// setting or a tracked file.
    pub(super) fn track_blame(&mut self) {
        let spot = self.blame_spot();
        let blame = &mut self.blame;
        if blame.at.as_ref().map(|(spot, _)| spot) != spot.as_ref() {
            blame.at = spot.map(|spot| (spot, Instant::now()));
            blame.looked = false;
            blame.text = None;
            blame.commit = None;
        }
    }

    fn blame_spot(&self) -> Option<Spot> {
        if !crate::settings::current().blame || !self.git.has_repo() {
            return None;
        }
        let ed = self.workspace.active()?;
        ed.git_base()?;
        let path = ed.buffer.path()?.to_path_buf();
        Some((path, ed.cursor().line, ed.buffer.revision()))
    }

    /// Time until lookup; `None` once done.
    pub(super) fn blame_wait(&self) -> Option<Duration> {
        let (_, since) = self.blame.at.as_ref().filter(|_| !self.blame.looked)?;
        Some(BLAME_DELAY.saturating_sub(since.elapsed()))
    }

    /// Changed lines are uncommitted; others are asked of git unless cached.
    pub(super) fn look_up_blame(&mut self) {
        self.blame.looked = true;
        let Some(((path, line, _), _)) = self.blame.at.clone() else {
            return;
        };
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        if ed.line_markers().get(line).copied().flatten().is_some() {
            self.blame.text = Some("You, Uncommitted changes".into());
            return;
        }
        let Some(base_line) = ed.git_unchanged_line(line) else {
            return;
        };
        let Some(head_line) = self.head_line(&path, base_line) else {
            self.blame.text = Some("You, Uncommitted changes".into());
            return;
        };
        let key = (path, head_line);
        match self.blame.found.get(&key) {
            Some(commit) => {
                self.blame.text = commit.as_ref().map(blame_text);
                self.blame.commit = commit.clone();
            }
            None => {
                self.git.blame(key.0.clone(), key.1);
                self.blame.asked = Some(key);
            }
        }
    }

    /// Stores a line's commit and shows it if still current. Returns whether to
    /// redraw.
    pub(super) fn blamed_line(
        &mut self,
        file: &Path,
        line: usize,
        commit: Option<LineCommit>,
    ) -> bool {
        let key = (file.to_path_buf(), line);
        let shown = self.blame.asked.as_ref() == Some(&key);
        if shown {
            self.blame.asked = None;
            self.blame.text = commit.as_ref().map(blame_text);
            self.blame.commit = commit.clone();
        }
        self.blame.found.insert(key, commit);
        shown
    }

    /// A line of `path`'s git base (the index) at its place in `HEAD`, which
    /// blame reads; `None` if staged, so not committed.
    pub(super) fn head_line(&self, path: &Path, base_line: usize) -> Option<usize> {
        let base = self
            .workspace
            .docs()
            .iter()
            .find(|ed| ed.buffer.path() == Some(path))
            .and_then(|ed| ed.git_base());
        // Blame counts lines by `\n` alone, the buffer a lone `\r` too.
        match (self.git.snapshot.heads.get(path), base) {
            (Some(Some(head)), Some(base)) => {
                git::unchanged_line(head, base, base_line).map(|line| git::git_line(head, line))
            }
            (Some(None), _) => None,
            (_, Some(base)) => Some(git::git_line(base, base_line)),
            (_, None) => Some(base_line),
        }
    }

    /// Git changed: clear the cache.
    pub(super) fn forget_blame(&mut self) {
        self.blame.found.clear();
        self.blame.looked = false;
    }

    /// Click: opens the commit's diff for the file, or the working changes.
    pub(super) fn open_blame(&mut self) {
        let Some(path) = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path().map(Path::to_path_buf))
        else {
            return;
        };
        match self.blame.commit.clone() {
            Some(commit) => self.open_commit_path(commit.full_id, &path, None, true),
            None => self.run_command(crate::commands::Command::OpenChanges),
        }
    }

    /// Tooltip: the full commit and what a click opens.
    pub(super) fn blame_tip(&self) -> Option<Vec<String>> {
        self.blame.text.as_ref()?;
        let Some(commit) = &self.blame.commit else {
            return Some(vec![
                "Not committed yet".into(),
                "Click to open the file's changes".into(),
            ]);
        };
        let mut lines = match self.graph.commits.iter().find(|c| c.id == commit.full_id) {
            Some(full) => super::commit_lines(full),
            None => {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64);
                vec![
                    commit.summary.clone(),
                    format!("{}, {}", commit.author, git::ago(commit.seconds, now)),
                    commit.full_id.to_string(),
                ]
            }
        };
        lines.push("Click to open what it did to the file".into());
        Some(lines)
    }

    /// The text after the cursor line, if known.
    pub fn blame_text(&self) -> Option<&str> {
        self.blame.text.as_deref()
    }
}

/// `git.blame.editorDecoration.template` filled in, by default `Colt Willcox,
/// 3 days ago • Fix the diff click`.
fn blame_text(commit: &LineCommit) -> String {
    let now = gix::date::Time::now_local_or_utc();
    let template = &crate::settings::current().blame_template;
    fill_blame_template(template, commit, now.seconds, now.offset)
}

/// VS Code's `${name}` variables: `authorName`, `authorDateAgo`, `authorDate`
/// (`2026-12-11`, in the zone `offset` seconds east of UTC), `subject`, `hash`
/// and `hashShort`. Others stay as typed.
fn fill_blame_template(template: &str, commit: &LineCommit, now: i64, offset: i32) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find('}') else {
            rest = &rest[start..];
            break;
        };
        let value = match &after[..end] {
            "authorName" => commit.author.clone(),
            "authorDateAgo" => git::ago(commit.seconds, now),
            "authorDate" => {
                let local = commit.seconds + i64::from(offset);
                let (year, month, day) = crate::snippet::civil_from_days(local.div_euclid(86_400));
                format!("{year}-{month:02}-{day:02}")
            }
            "subject" => commit.summary.clone(),
            "hash" => commit.full_id.to_string(),
            "hashShort" => commit.id.clone(),
            _ => rest[start..start + end + 3].to_string(),
        };
        out.push_str(&value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_blame_template_fills_in_the_commit() {
        let commit = LineCommit {
            id: "abc1234".into(),
            full_id: gix::ObjectId::empty_tree(gix::hash::Kind::Sha1),
            author: "Ada".into(),
            seconds: 86_400 * 365,
            summary: "Fix it".into(),
        };
        let now = 86_400 * 366;
        let default = crate::settings::Settings::default().blame_template;
        assert_eq!(
            fill_blame_template(&default, &commit, now, 0),
            "Ada, 1 day ago • Fix it"
        );
        assert_eq!(
            fill_blame_template(
                "${hashShort} ${authorDate} ${nope} ${subject",
                &commit,
                now,
                0
            ),
            "abc1234 1971-01-01 ${nope} ${subject"
        );
        assert!(fill_blame_template("${hash}", &commit, now, 0).starts_with("4b825dc"));
        // Midnight UTC is the evening before west of it.
        let west = fill_blame_template("${authorDate}", &commit, now, -3600);
        assert_eq!(west, "1970-12-31");
    }
}
