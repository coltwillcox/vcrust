//! Hover tooltips: what the mouse rests on, and when to show it.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use ratatui::layout::{Position, Rect};

use crate::{
    git::{self, LineCommit, LineMarker},
    icons::Activity,
    settings,
};

use super::App;

impl App {
    /// Mouse moved: a new target restarts the wait; leaving hides. Returns
    /// whether to redraw.
    pub(super) fn hover_at(&mut self, at: Position) -> bool {
        let target = self.hover_target(at);
        if let (Some(hover), Some(target)) = (&self.hover, &target)
            && &hover.target == target
        {
            return false;
        }
        let was_shown = self.hover.as_ref().is_some_and(|hover| hover.shown);
        self.hover = target.map(|target| Hover {
            target,
            at,
            since: Instant::now(),
            shown: false,
            lines: Vec::new(),
        });
        was_shown
    }

    /// The hover target at `at`, if its kind is enabled.
    pub(super) fn hover_target(&mut self, at: Position) -> Option<HoverTarget> {
        let target = self.find_hover_target(at)?;
        let settings = self
            .workspace
            .active()
            .map_or_else(settings::current, |ed| ed.settings());
        let shown = match target {
            HoverTarget::Text { .. } => settings.editor_hover,
            _ => settings.workbench_hovers,
        };
        shown.then_some(target)
    }

    fn find_hover_target(&mut self, at: Position) -> Option<HoverTarget> {
        if self.quick.is_some()
            || self.prompt.is_some()
            || self.menu.is_some()
            || self.about.is_some()
        {
            return None;
        }
        let bar = self.view.areas.activity_bar;
        if bar.contains(at)
            && let Some(hit) = crate::ui::activity_at(bar, at, self.open_view())
        {
            return Some(HoverTarget::Activity(hit));
        }
        if let Some((area, text)) = self.button_tip(at) {
            return Some(HoverTarget::Tip {
                area,
                lines: vec![text],
            });
        }
        if let Some((area, lines)) = self.tape_tip(at) {
            return Some(HoverTarget::Tip { area, lines });
        }
        // Nothing hides under the peeks.
        if self.view.location_peek.contains(at) || self.view.peek.contains(at) {
            return None;
        }
        if let Some(area) = self.view.blame.filter(|r| r.contains(at))
            && let Some(lines) = self.blame_tip()
        {
            return Some(HoverTarget::Tip { area, lines });
        }
        if let Some((area, lines)) = self
            .row_tip(at)
            .or_else(|| self.problem_tip(at))
            .or_else(|| self.chevron_tip(at))
        {
            return Some(HoverTarget::Tip { area, lines });
        }
        if let Some(&(area, item)) = self.view.status_items.iter().find(|(r, _)| r.contains(at)) {
            let lines = self.status_tip(item);
            if !lines.is_empty() {
                return Some(HoverTarget::Tip { area, lines });
            }
        }
        let graph = self.view.graph_list;
        if self.sidebar_view == Activity::SourceControl
            && graph.contains(at)
            && let Some(crate::scm_graph::Item::Commit(i)) =
                self.graph.item_at((at.y - graph.y) as usize)
        {
            return Some(HoverTarget::Commit(self.graph.commits[i].id));
        }
        if let Some(tab) = self.view.tabs.iter().find(|tab| tab.area.contains(at)) {
            return Some(HoverTarget::Tab {
                group: tab.group,
                index: tab.index,
            });
        }
        if let Some((_, path)) = self.view.breadcrumbs.iter().find(|(r, _)| r.contains(at)) {
            return Some(HoverTarget::Breadcrumb(path.clone()));
        }
        // Text with server info or diagnostics, or any while paused.
        if let Some((path, line, col)) = self.text_at(at)
            && (self.lsp.has_server(&path)
                || !self.lsp.diagnostics(&path).is_empty()
                || self.dap.state() == Some(crate::dap::State::Stopped))
        {
            return Some(HoverTarget::Text { path, line, col });
        }
        // Marker column: between numbers and chevrons.
        let (group, hit) = self.view.groups.iter().enumerate().find(|(_, g)| {
            !g.text.is_empty()
                && at.x + 3 == g.text.x
                && (g.text.y..g.text.bottom()).contains(&at.y)
        })?;
        let row = (at.y - hit.text.y) as usize;
        let (file, marker, base_line) = self
            .workspace
            .with_group(group, |ed| {
                let line = ed.line_on_row(row)?;
                let marker = ed.line_markers().get(line).copied().flatten()?;
                Some((
                    ed.buffer.path()?.to_path_buf(),
                    marker,
                    ed.git_base_line(line),
                ))
            })
            .flatten()?;
        // Blame reads HEAD; a staged base line has no commit to name.
        let base_line = base_line.and_then(|line| self.head_line(&file, line));
        Some(HoverTarget::Marker {
            file,
            marker,
            base_line,
        })
    }

    /// Time until the pending hover shows.
    pub(super) fn hover_wait(&self) -> Option<Duration> {
        let hover = self.hover.as_ref().filter(|hover| !hover.shown)?;
        // Text uses `editor.hover.delay`, the rest `workbench.hover.delay`.
        let settings = self
            .workspace
            .active()
            .map_or_else(settings::current, |ed| ed.settings());
        let delay = match hover.target {
            HoverTarget::Text { .. } => settings.editor_hover_delay,
            _ => settings.workbench_hover_delay,
        };
        Some(Duration::from_millis(delay).saturating_sub(hover.since.elapsed()))
    }

    /// Shows the hover; a marker requests its commit from git.
    pub(super) fn show_hover(&mut self) {
        let hidden = crate::ui::bar_layout(self.view.areas.activity_bar, self.open_view()).hidden;
        let Some(hover) = &mut self.hover else {
            return;
        };
        hover.shown = true;
        if let HoverTarget::Text { path, line, col } = hover.target.clone() {
            let lines = self.text_hover_lines(&path, line, col);
            if let Some(hover) = &mut self.hover {
                hover.lines = lines;
            }
            return;
        }
        hover.lines = match &hover.target {
            HoverTarget::Text { .. } => Vec::new(),
            HoverTarget::Tab { group, index } => {
                let tab = self.workspace.group_tabs(*group).get(*index).copied();
                match tab {
                    Some(Some(doc)) => match self.workspace.docs()[doc].buffer.path() {
                        Some(path) => vec![path.display().to_string()],
                        None => {
                            let name = self.workspace.docs()[doc].buffer.name();
                            vec![format!("{name} (not saved yet)")]
                        }
                    },
                    // Commit file: path and commit.
                    Some(None) if let Some(tab) = self.workspace.tab_commit(*group, *index) => {
                        let summary = self
                            .graph
                            .commits
                            .iter()
                            .find(|c| c.id == tab.commit)
                            .map(|c| c.summary.clone())
                            .unwrap_or_default();
                        vec![
                            format!("{} ({})", tab.path.display(), tab.commit.to_hex_with_len(7)),
                            summary,
                        ]
                    }
                    // Settings: its file.
                    Some(None) => match &self.settings_path {
                        Some(path) => vec!["Settings".into(), path.display().to_string()],
                        None => vec!["Settings".into()],
                    },
                    None => Vec::new(),
                }
            }
            HoverTarget::Breadcrumb(path) => vec![path.display().to_string()],
            HoverTarget::Tip { lines, .. } => lines.clone(),
            HoverTarget::Activity(hit) => {
                let mut lines = vec![
                    match hit {
                        crate::ui::ActivityHit::View(activity) => activity.title(),
                        crate::ui::ActivityHit::More => "More Views",
                        crate::ui::ActivityHit::Manage => "Manage",
                    }
                    .to_string(),
                ];
                // The views it holds.
                if *hit == crate::ui::ActivityHit::More {
                    lines.extend(hidden.iter().map(|a| a.title().to_string()));
                }
                // What the badge counts.
                let count = self.git.snapshot.change_count();
                if *hit == crate::ui::ActivityHit::View(Activity::SourceControl) && count > 0 {
                    let noun = if count == 1 { "change" } else { "changes" };
                    lines.push(format!("{count} pending {noun}"));
                }
                lines
            }
            HoverTarget::Commit(id) => match self.graph.commits.iter().find(|c| c.id == *id) {
                Some(commit) => commit_lines(commit),
                None => Vec::new(),
            },
            HoverTarget::Marker {
                file,
                marker,
                base_line,
            } => {
                let what = match marker {
                    LineMarker::Added => "Added",
                    LineMarker::Modified => "Changed",
                    LineMarker::DeletedAbove | LineMarker::DeletedBelow => "Lines deleted",
                };
                let mut lines = vec![format!("{what}, not committed yet")];
                if let Some(line) = *base_line {
                    lines.push("Looking for the commit...".into());
                    self.git.blame(file.clone(), line);
                }
                lines
            }
        };
    }

    /// A line's commit arrived for a pending hover.
    pub(super) fn blamed(
        &mut self,
        file: PathBuf,
        line: usize,
        result: Result<Option<LineCommit>, String>,
    ) -> bool {
        let Some(hover) = &mut self.hover else {
            return false;
        };
        let HoverTarget::Marker {
            file: hovered,
            base_line,
            ..
        } = &hover.target
        else {
            return false;
        };
        if *hovered != file || *base_line != Some(line) || hover.lines.len() < 2 {
            return false;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        hover.lines.truncate(1);
        match result {
            Ok(Some(commit)) => {
                hover.lines.push(format!(
                    "Was {} by {}, {}",
                    commit.id,
                    commit.author,
                    git::ago(commit.seconds, now)
                ));
                hover.lines.push(commit.summary);
            }
            Ok(None) => hover.lines.push("Was not committed either".into()),
            Err(err) => hover.lines.push(format!("Blame failed: {err}")),
        }
        true
    }
}

/// A hover target.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HoverTarget {
    Tab {
        group: usize,
        index: usize,
    },
    Breadcrumb(PathBuf),
    /// An activity bar icon.
    Activity(crate::ui::ActivityHit),
    /// Text: diagnostics and the server's hover.
    Text {
        path: PathBuf,
        line: usize,
        col: usize,
    },
    /// A graph commit.
    Commit(gix::ObjectId),
    /// A button tooltip.
    Tip {
        area: Rect,
        lines: Vec<String>,
    },
    /// A gutter change marker.
    Marker {
        file: PathBuf,
        marker: LineMarker,
        /// What the line was, at its place in `HEAD`, for blame.
        base_line: Option<usize>,
    },
}

/// A commit tooltip: summary, author and date, id, message start, refs.
pub fn commit_lines(commit: &crate::git::Commit) -> Vec<String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64);
    let mut lines = vec![
        commit.summary.clone(),
        format!(
            "{} <{}>, {}",
            commit.author,
            commit.email,
            crate::git::ago(commit.seconds, now)
        ),
        commit.id.to_string(),
    ];
    if commit.incoming {
        lines.push("Incoming: not pulled yet".into());
    }
    if !commit.refs.is_empty() {
        let names: Vec<&str> = commit.refs.iter().map(|r| r.name.as_str()).collect();
        lines.push(names.join(", "));
    }
    const BODY: usize = 10;
    let body: Vec<&str> = commit
        .message
        .lines()
        .skip(1)
        .skip_while(|l| l.trim().is_empty())
        .collect();
    if !body.is_empty() {
        lines.push(String::new());
        lines.extend(body.iter().take(BODY).map(|l| l.to_string()));
        if body.len() > BODY {
            lines.push("...".into());
        }
    }
    lines.push(String::new());
    lines.push("Right click, ⋯ or Shift+F10: checkout, branch, cherry-pick, revert".into());
    lines
}

/// A hover: target, mouse position, and lines once shown.
#[derive(Clone, Debug)]
pub struct Hover {
    pub target: HoverTarget,
    pub at: Position,
    pub(super) since: Instant,
    pub shown: bool,
    pub lines: Vec<String>,
}
