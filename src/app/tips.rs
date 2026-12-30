//! Tooltips: what a button does, and its key.

use ratatui::layout::{Position, Rect};

use std::path::Path;

use super::{App, DiffButton, PanelButton, PeekButton, PeekHit, ScmButton};
use crate::{commands::Command, find::Button, git::ChangeKind, icons::Activity, scm::ScmRow};

/// A change kind in words.
fn kind_words(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Modified => "Modified",
        ChangeKind::Added => "Added",
        ChangeKind::Deleted => "Deleted",
        ChangeKind::Untracked => "Untracked",
        ChangeKind::Renamed => "Renamed",
        ChangeKind::Conflict => "Conflict: not resolved yet",
    }
}

/// `title` plus `command`'s key, if any.
fn with_key(title: &str, command: Command) -> String {
    with_label(title, &command.key_label())
}

/// `title (key)`, or `title` without a key.
fn with_label(title: &str, key: &str) -> String {
    if key.is_empty() {
        title.to_string()
    } else {
        format!("{title} ({key})")
    }
}

fn find_tip(button: Button) -> Option<String> {
    Some(match button {
        Button::FindInput | Button::ReplaceInput => return None,
        Button::ToggleReplace => with_label("Toggle Replace", "Ctrl+H"),
        Button::Case => with_label("Match Case", "Alt+C"),
        Button::Word => with_label("Match Whole Word", "Alt+W"),
        Button::Regex => with_label("Use Regular Expression", "Alt+R"),
        Button::Previous => with_label("Previous Match", "Shift+Enter"),
        Button::Next => with_label("Next Match", "Enter"),
        Button::Close => with_label("Close", "Escape"),
        Button::ReplaceOne => with_label("Replace", "Enter"),
        Button::ReplaceAll => with_label("Replace All", "Ctrl+Alt+Enter"),
    })
}

/// `1 commit`, `2 commits`.
fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn scm_tip(button: ScmButton) -> Option<String> {
    Some(match button {
        ScmButton::Input | ScmButton::GraphHeading => return None,
        ScmButton::Commit => with_key("Commit", Command::GitCommit),
        ScmButton::StageAll => "Stage All Changes".into(),
        ScmButton::StageAllMerge => "Stage All Merge Changes: mark them resolved".into(),
        ScmButton::UnstageAll => "Unstage All Changes".into(),
        ScmButton::DiscardAll => "Discard All Changes".into(),
        ScmButton::Stage(_) => with_label("Stage Changes", "+"),
        ScmButton::Unstage(_) => with_label("Unstage Changes", "-"),
        ScmButton::Discard(_) => with_label("Discard Changes", "Delete"),
        ScmButton::Stash => with_key("Stash", Command::GitStash),
        ScmButton::PopLatestStash => "Pop Latest Stash".into(),
        ScmButton::StashApply(_) => "Apply Stash".into(),
        ScmButton::StashPop(_) => "Pop Stash".into(),
        ScmButton::StashDrop(_) => with_label("Drop Stash", "Delete"),
        ScmButton::CommitMenu(..) => with_label("More Actions...", "Shift+F10"),
        ScmButton::GraphRefresh | ScmButton::Refresh => with_key("Refresh", Command::GitRefresh),
        ScmButton::GraphFetch => with_key("Fetch", Command::GitFetch),
        ScmButton::GraphPull => with_key("Pull", Command::GitPull),
        ScmButton::GraphPush => with_key("Push", Command::GitPush),
        ScmButton::More(..) => "More Actions...".into(),
        ScmButton::Sync => with_key("Synchronize Changes", Command::GitSync),
        ScmButton::Publish => with_key("Publish Branch", Command::GitPublish),
    })
}

fn diff_tip(button: DiffButton) -> String {
    match button {
        DiffButton::OpenFile => with_key("Open File", Command::OpenFileOfDiff),
        DiffButton::ToggleInline => with_key("Toggle Inline View", Command::ToggleInlineDiff),
        DiffButton::History => with_key("View File History", Command::GitViewFileHistory),
        DiffButton::NextChange => with_key("Next Change", Command::NextChange),
        DiffButton::PreviousChange => with_key("Previous Change", Command::PreviousChange),
        DiffButton::Preview => with_key("Open Preview to the Side", Command::MarkdownPreviewToSide),
        DiffButton::PreviewSource => with_key("Open File", Command::MarkdownPreview),
    }
}

fn panel_tip(button: PanelButton) -> Option<String> {
    Some(match button {
        PanelButton::New => with_key("New Terminal", Command::NewTerminal),
        PanelButton::Kill => with_key("Kill Terminal", Command::KillTerminal),
        PanelButton::Close => "Close Panel".into(),
        PanelButton::Maximize => "Maximize Panel Size".into(),
        PanelButton::Restore => "Restore Panel Size".into(),
        PanelButton::Filter => return None,
        PanelButton::Severity(0) => with_label("Show or Hide Errors", "Alt+E"),
        PanelButton::Severity(1) => with_label("Show or Hide Warnings", "Alt+W"),
        PanelButton::Severity(_) => with_label("Show or Hide Infos", "Alt+I"),
    })
}

fn peek_tip(button: PeekButton) -> String {
    match button {
        PeekButton::Stage => "Stage Change".into(),
        PeekButton::Revert => "Revert Change".into(),
        PeekButton::Previous => with_key("Previous Change", Command::PreviousChange),
        PeekButton::Next => with_key("Next Change", Command::NextChange),
        PeekButton::Close => with_label("Close", "Escape"),
    }
}

impl App {
    /// A status bar item's tooltip: full text and click action.
    pub(super) fn status_tip(&self, item: super::StatusItem) -> Vec<String> {
        use super::StatusItem;
        let snapshot = &self.git.snapshot;
        let ed = self.workspace.active();
        match item {
            StatusItem::Badge => match ed {
                _ if self.paused() => vec!["Paused: the terminal is in the background".into()],
                Some(ed) if ed.buffer.is_dirty() => vec![
                    format!("{} has unsaved changes", ed.buffer.name()),
                    with_key("Save", Command::Save),
                ],
                _ => vec!["No unsaved changes".into()],
            },
            StatusItem::Branch => {
                let branch = snapshot.branch.clone().unwrap_or_default();
                let first = match &snapshot.upstream {
                    Some(upstream) => format!("{branch}, tracking {}", upstream.name),
                    None => format!("{branch}, with no upstream"),
                };
                vec![first, "Checkout Branch/Tag...".into()]
            }
            StatusItem::Sync => {
                let Some(upstream) = &snapshot.upstream else {
                    return Vec::new();
                };
                let first = if upstream.ahead + upstream.behind == 0 {
                    format!("Up to date with {}", upstream.name)
                } else {
                    format!(
                        "{} to pull, {} to push ({})",
                        plural(upstream.behind, "commit", "commits"),
                        plural(upstream.ahead, "commit", "commits"),
                        upstream.name
                    )
                };
                vec![first, with_key("Synchronize Changes", Command::GitSync)]
            }
            StatusItem::Publish => vec![
                format!(
                    "{} is not on the remote",
                    snapshot.branch.as_deref().unwrap_or_default()
                ),
                with_key("Publish Branch", Command::GitPublish),
            ],
            StatusItem::Problems => {
                let (errors, warnings) = self.lsp.counts();
                vec![
                    format!(
                        "{}, {}",
                        plural(errors, "error", "errors"),
                        plural(warnings, "warning", "warnings")
                    ),
                    with_key("Toggle Problems", Command::ToggleProblems),
                ]
            }
            StatusItem::Conflicts => vec![
                "Merge conflicts in this file".into(),
                with_key("Next Conflict", Command::MergeNext),
            ],
            StatusItem::Bookmarks => {
                let (total, here) = self.bookmark_counts();
                vec![
                    format!(
                        "{} here, {} in all",
                        plural(here, "bookmark", "bookmarks"),
                        total
                    ),
                    with_key("Show Bookmarks", Command::ShowBookmarks),
                ]
            }
            StatusItem::Blame => self.blame_tip().unwrap_or_default(),
            StatusItem::Position => vec![with_key("Go to Line/Column", Command::GoToLine)],
            StatusItem::Indentation => vec!["Select Indentation".into()],
            StatusItem::Encoding => vec!["Select Encoding".into()],
            StatusItem::LineEnding => {
                let other = match ed.map(|ed| ed.buffer.line_ending().label()) {
                    Some("LF") => "CRLF",
                    _ => "LF",
                };
                vec![
                    "End of Line Sequence".into(),
                    format!("Click to convert to {other}"),
                ]
            }
            StatusItem::Language => {
                vec![with_key(
                    "Select Language Mode",
                    Command::ChangeLanguageMode,
                )]
            }
            StatusItem::Run(command) => vec![with_key(command.title(), command)],
            StatusItem::Progress => self.lsp.progress().into_iter().collect(),
            StatusItem::Notifications => {
                let unseen = self.notifications.unseen(self.message.as_deref());
                let first = match unseen {
                    0 => "No New Notifications".to_string(),
                    n => plural(n, "New Notification", "New Notifications"),
                };
                vec![
                    first,
                    with_key("Show Notifications", Command::ShowNotifications),
                ]
            }
        }
    }

    /// `path` relative to the workspace.
    pub(super) fn relative(&self, path: &Path) -> String {
        path.strip_prefix(self.workspace.root())
            .unwrap_or(path)
            .display()
            .to_string()
    }

    /// Tooltip for the sidebar row at `at`: path and git status.
    pub(super) fn row_tip(&self, at: Position) -> Option<(Rect, Vec<String>)> {
        let list = self.view.sidebar_list;
        let shown = self.view.areas.sidebar.is_some_and(|s| s.contains(at));
        if !shown || !list.contains(at) {
            return None;
        }
        let row = (at.y - list.y) as usize;
        let area = Rect::new(list.x, at.y, list.width, 1);
        let lines = match self.sidebar_view {
            Activity::SourceControl => match self.scm.row(self.scm.scroll() + row)? {
                ScmRow::File { change, staged } => {
                    let mut status = kind_words(change.kind).to_string();
                    if *staged {
                        status.push_str(", staged");
                    }
                    vec![self.relative(&change.path), status]
                }
                ScmRow::Stash { stash, .. } => {
                    let mut lines = vec![stash.message.clone(), stash.name()];
                    match self.scm.stash_files(&stash.id).map(<[_]>::len) {
                        Some(1) => lines.push("1 file".into()),
                        Some(n) => lines.push(format!("{n} files")),
                        None => {}
                    }
                    lines
                }
                ScmRow::StashFile { file, .. } => {
                    vec![self.relative(&file.path), kind_words(file.kind).into()]
                }
                ScmRow::Header { .. } => return None,
            },
            Activity::Search => {
                let search = &self.search;
                let row = *search.rows().get(search.scroll() + row)?;
                match row {
                    crate::search::Row::File(file) => {
                        let result = &search.results()[file];
                        let count = result.matches.len();
                        let noun = if count == 1 { "match" } else { "matches" };
                        vec![result.relative.clone(), format!("{count} {noun}")]
                    }
                    crate::search::Row::Match(..) => {
                        let (result, found) = search.row_match(row)?;
                        vec![
                            found.text.trim().to_string(),
                            format!("{}:{}", result.relative, found.line + 1),
                        ]
                    }
                }
            }
            Activity::Bookmarks => {
                let root = self.workspace.root().to_path_buf();
                match self
                    .bookmark_rows()
                    .get(self.bookmark_list.scroll + row)?
                    .clone()
                {
                    crate::app::BookmarkRow::File(path, count) => vec![
                        path.strip_prefix(&root)
                            .unwrap_or(&path)
                            .display()
                            .to_string(),
                        match count {
                            1 => "1 bookmark".to_string(),
                            n => format!("{n} bookmarks"),
                        },
                    ],
                    crate::app::BookmarkRow::Mark(path, line) => vec![
                        self.cached_bookmark_text(&path, line).trim().to_string(),
                        format!(
                            "{}:{} · Delete removes it",
                            path.strip_prefix(&root).unwrap_or(&path).display(),
                            line + 1
                        ),
                    ],
                }
            }
            Activity::Run => self.run_row_tip(row)?,
            Activity::Outline => {
                let rows = self.outline_rows();
                let (_, symbol) = rows.get(self.outline.scroll + row)?;
                let kind = crate::symbols::kind_name(symbol.kind);
                let (first, last) = (symbol.start.0 + 1, symbol.end.0 + 1);
                let lines = if first == last {
                    format!("{kind}, line {first}")
                } else {
                    format!("{kind}, lines {first}–{last}")
                };
                let mut tip = vec![symbol.name.clone(), lines];
                if !symbol.detail.is_empty() {
                    tip.push(symbol.detail.clone());
                }
                tip
            }
            Activity::Explorer => {
                let entry = &self.explorer.row_at(row)?.entry;
                let mut lines = vec![self.relative(&entry.path)];
                let snapshot = &self.git.snapshot;
                if entry.is_dir {
                    let mut inside: Vec<&Path> = snapshot
                        .staged
                        .iter()
                        .chain(&snapshot.unstaged)
                        .map(|c| c.path.as_path())
                        .filter(|p| p.starts_with(&entry.path))
                        .collect();
                    inside.sort();
                    inside.dedup();
                    match inside.len() {
                        0 => {}
                        1 => lines.push("1 changed file inside".into()),
                        n => lines.push(format!("{n} changed files inside")),
                    }
                } else if let Some(&kind) = snapshot.decorations.get(&entry.path) {
                    lines.push(kind_words(kind).into());
                }
                if entry.ignored {
                    lines.push("Ignored by git".into());
                }
                lines
            }
        };
        Some((area, lines))
    }

    /// A fold chevron's tooltip.
    pub(super) fn chevron_tip(&self, at: Position) -> Option<(Rect, Vec<String>)> {
        let text = self.view.groups.get(self.workspace.focused_group())?.text;
        let column = at.x + 2 == text.x || at.x + 1 == text.x;
        if text.is_empty() || !column || !(text.y..text.bottom()).contains(&at.y) {
            return None;
        }
        let ed = self.workspace.active()?;
        let line = ed.line_on_row((at.y - text.y) as usize)?;
        let end = ed.fold_range(line)?;
        let lines = format!("lines {}–{}", line + 2, end + 1);
        let tip = if ed.is_folded(line) {
            vec![
                with_key("Unfold", Command::ToggleFold),
                format!("{lines} hidden"),
            ]
        } else {
            vec![with_key("Fold", Command::ToggleFold), lines]
        };
        Some((Rect::new(text.x - 2, at.y, 2, 1), tip))
    }

    /// A problem's tooltip: message, source, code and location.
    pub(super) fn problem_tip(&self, at: Position) -> Option<(Rect, Vec<String>)> {
        let &(area, index) = self
            .view
            .problem_rows
            .iter()
            .find(|(r, _)| r.contains(at))?;
        let (path, diagnostic) = self.problem(index)?;
        let mut lines = super::lsp::diagnostic_lines(&diagnostic);
        let (line, col) = diagnostic.start;
        lines.push(format!("{}:{}:{}", self.relative(&path), line + 1, col + 1));
        Some((area, lines))
    }

    /// The button at `at` and its tooltip.
    pub(super) fn button_tip(&self, at: Position) -> Option<(Rect, String)> {
        let view = &self.view;
        let on = |rect: &Rect| rect.contains(at);
        // The find widget and peek overlay the editor, so check them first.
        if let Some(&(rect, button)) = view.find_hits.iter().find(|(r, _)| on(r)) {
            return find_tip(button).map(|tip| (rect, tip));
        }
        if let Some(&(rect, button)) = view.peek_buttons.iter().find(|(r, _)| on(r)) {
            return Some((rect, peek_tip(button)));
        }
        if let Some(&(rect, hit)) = view.location_peek_hits.iter().find(|(r, _)| on(r)) {
            let tip = match hit {
                PeekHit::Previous => with_label("Previous", "Up"),
                PeekHit::Next => with_label("Next", "Down"),
                PeekHit::Close => with_label("Close", "Escape"),
                PeekHit::Direction => {
                    let outgoing = self
                        .location_peek
                        .as_ref()
                        .and_then(|peek| peek.calls.as_ref())
                        .is_some_and(|tree| tree.outgoing);
                    let title = match outgoing {
                        true => "Show Incoming Calls",
                        false => "Show Outgoing Calls",
                    };
                    with_key(title, Command::ShowCallHierarchy)
                }
                // Rows, chevrons and code are plain to see.
                PeekHit::Row(_) | PeekHit::Chevron(_) | PeekHit::Code => return None,
            };
            return Some((rect, tip));
        }
        if let Some(line) = self.breakpoint_cell_line(at) {
            return Some((Rect::new(at.x, at.y, 1, 1), self.breakpoint_tip(line)));
        }
        if let Some(&(rect, button)) = view.block_buttons.iter().find(|(r, _)| on(r)) {
            let tip = match button.action {
                super::BlockAction::Stage => "Stage this change into the index",
                super::BlockAction::Revert => "Revert this change to the index",
                super::BlockAction::Unstage => {
                    "Unstage this change: HEAD's lines back in the index"
                }
            };
            return Some((rect, tip.into()));
        }
        if let Some(&(rect, stage)) = view.line_stage_buttons.iter().find(|(r, _)| on(r)) {
            let tip = match stage.unstage {
                true => "Unstage Line (Selected Rows: Unstage Them)",
                false => "Stage Line (Selected Lines: Stage Them)",
            };
            return Some((rect, tip.into()));
        }
        if let Some(rect) = view.lightbulb.filter(on) {
            return Some((rect, with_key("Show Code Actions", Command::QuickFix)));
        }
        if let Some(&(rect, .., action)) = view.conflict_actions.iter().find(|(r, ..)| on(r)) {
            use crate::editor::{ConflictAction, Resolution};
            let tip = match action {
                ConflictAction::Accept(Resolution::Current) => {
                    with_key("Accept Current Change", Command::MergeAcceptCurrent)
                }
                ConflictAction::Accept(Resolution::Incoming) => {
                    with_key("Accept Incoming Change", Command::MergeAcceptIncoming)
                }
                ConflictAction::Accept(Resolution::Both) => {
                    with_key("Accept Both Changes", Command::MergeAcceptBoth)
                }
                ConflictAction::Compare => with_key("Compare Changes", Command::MergeCompare),
            };
            return Some((rect, tip));
        }
        if let Some(&(rect, _, forward)) = view.nav_arrows.iter().find(|(r, ..)| on(r)) {
            let command = match forward {
                true => Command::GoForward,
                false => Command::GoBack,
            };
            return Some((rect, with_key(command.title(), command)));
        }
        if let Some(&(rect, button)) = view.debug_hits.iter().find(|(r, _)| on(r)) {
            return Some((rect, with_key(button.title(), button.command())));
        }
        if let Some(&(rect, action)) = view.explorer_hits.iter().find(|(r, _)| on(r)) {
            use crate::explorer::Action;
            let tip = match action {
                Action::NewFile => "New File...".into(),
                Action::NewFolder => "New Folder...".into(),
                Action::CollapseAll => "Collapse Folders in Explorer".into(),
            };
            return Some((rect, tip));
        }
        if let Some(&(rect, follow)) = view.outline_hits.iter().find(|(r, _)| on(r)) {
            let tip = if follow {
                "Follow Cursor"
            } else {
                "Sort By..."
            };
            return Some((rect, tip.into()));
        }
        if let Some(&(rect, action)) = view.search_actions.iter().find(|(r, _)| on(r)) {
            use crate::search::Action;
            let tip = match action {
                Action::Refresh => "Refresh".into(),
                Action::Clear => "Clear Search Results".into(),
                Action::CollapseAll if self.search.all_collapsed() => "Expand All".into(),
                Action::CollapseAll => "Collapse All".into(),
            };
            return Some((rect, tip));
        }
        if let Some(&(rect, scope)) = view.search_replace.iter().find(|(r, _)| on(r)) {
            let tip = match scope {
                crate::search::Scope::Match(..) => "Replace",
                _ => "Replace All",
            };
            return Some((rect, with_key(tip, Command::SearchReplace)));
        }
        if let Some(&(rect, button)) = view.search_hits.iter().find(|(r, _)| on(r)) {
            let tip = match button {
                Button::ToggleReplace => Some(with_key("Toggle Replace", Command::ReplaceInFiles)),
                Button::ReplaceAll => Some(with_key("Replace All", Command::SearchReplaceAll)),
                _ => find_tip(button),
            };
            return tip.map(|tip| (rect, tip));
        }
        if let Some(&(rect, button)) = view.scm_hits.iter().find(|(r, _)| on(r)) {
            let snapshot = &self.git.snapshot;
            let tip = match (button, &snapshot.upstream) {
                (ScmButton::Sync, Some(upstream)) => Some(format!(
                    "{}: {} to pull, {} to push ({})",
                    with_key("Synchronize Changes", Command::GitSync),
                    plural(upstream.behind, "commit", "commits"),
                    plural(upstream.ahead, "commit", "commits"),
                    upstream.name
                )),
                (ScmButton::Publish, _) => Some(format!(
                    "{}: {} is not on the remote",
                    with_key("Publish Branch", Command::GitPublish),
                    snapshot.branch.as_deref().unwrap_or_default()
                )),
                _ => scm_tip(button),
            };
            return tip.map(|tip| (rect, tip));
        }
        if let Some(&(rect, _)) = view.split_buttons.iter().find(|(r, _)| on(r)) {
            return Some((rect, with_key("Split Editor Right", Command::SplitEditor)));
        }
        if let Some(&(rect, _, button)) = view.diff_buttons.iter().find(|(r, ..)| on(r)) {
            return Some((rect, diff_tip(button)));
        }
        for bar in &view.tab_bars {
            if let Some((left, right)) = bar.arrows {
                if on(&left) {
                    return Some((left, "Scroll Tabs Left".into()));
                }
                if on(&right) {
                    return Some((right, "Scroll Tabs Right".into()));
                }
            }
        }
        if let Some(&(rect, button)) = view.panel_buttons.iter().find(|(r, _)| on(r)) {
            return panel_tip(button).map(|tip| (rect, tip));
        }
        None
    }
}
