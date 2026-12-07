//! The current line's blame, as GitLens shows it: who last changed the line
//! and when, faded at the end of the line, once the cursor rests on it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use super::App;
use crate::git::{self, LineCommit};

/// How long the cursor rests on a line before its blame is looked up.
const BLAME_DELAY: Duration = Duration::from_millis(300);

/// Where the cursor rests: the file, the line, the buffer's revision.
type Spot = (PathBuf, usize, u64);

#[derive(Default)]
pub struct LineBlame {
    /// Where the cursor rests, and since when.
    at: Option<(Spot, Instant)>,
    /// Whether the line there was looked up.
    looked: bool,
    /// The line there as committed, while its commit is asked of git.
    asked: Option<(PathBuf, usize)>,
    /// What to show at the end of the line there.
    text: Option<String>,
    /// The commit shown, for a click on it (`None` with a changed line).
    commit: Option<LineCommit>,
    /// Commits found, by file and committed line; emptied when git changes.
    found: HashMap<(PathBuf, usize), Option<LineCommit>>,
}

impl App {
    /// Follows the cursor: a new line, or an edit, waits for its blame
    /// again. Nothing without the setting, a repository, or a file in it.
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

    /// How long until the line's blame is looked up; `None` when it was.
    pub(super) fn blame_wait(&self) -> Option<Duration> {
        let (_, since) = self.blame.at.as_ref().filter(|_| !self.blame.looked)?;
        Some(BLAME_DELAY.saturating_sub(since.elapsed()))
    }

    /// The cursor rested: a changed line is the user's own, uncommitted;
    /// another one's commit is asked of git, unless already known.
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
        let key = (path, base_line);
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

    /// A line's commit came: kept, and shown if it is the line asked for.
    /// Whether to draw again.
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

    /// Git changed (a commit, a checkout): lines are looked up again.
    pub(super) fn forget_blame(&mut self) {
        self.blame.found.clear();
        self.blame.looked = false;
    }

    /// A click on the blame: what its commit did to the file; on the
    /// user's own changes, the file's changes.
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

    /// The blame's hover: its commit in full (as the graph's hover, when
    /// the graph has it), and what a click opens.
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

    /// What to show at the end of the cursor's line, if it is known.
    pub fn blame_text(&self) -> Option<&str> {
        self.blame.text.as_deref()
    }
}

/// `Colt Willcox, 3 days ago • Fix the diff click`.
fn blame_text(commit: &LineCommit) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let ago = git::ago(commit.seconds, now);
    format!("{}, {ago} • {}", commit.author, commit.summary)
}
