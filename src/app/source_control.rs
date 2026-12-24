//! Source Control actions: stage, unstage and discard files, stage and revert
//! single changes, and commit.

use std::path::PathBuf;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, PromptAction, edit_field};
use crate::{
    diff::{Hunk, Which},
    git::{Change, ChangeKind, Op, OpDone, OpKind, Snapshot, StashAction},
    icons::Activity,
    prompt::Prompt,
    quick::QuickOpen,
    scm_graph::Item,
};

/// Source Control view click targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitAction {
    CheckoutDetached,
    CreateBranch,
    CherryPick,
    Revert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmButton {
    Input,
    Commit,
    StageAll,
    /// Stages (resolves) merge changes.
    StageAllMerge,
    UnstageAll,
    DiscardAll,
    /// File buttons, by list row.
    Stage(usize),
    Unstage(usize),
    Discard(usize),
    /// Stashes the changes.
    Stash,
    /// Pops the newest stash.
    PopLatestStash,
    /// Stash buttons, by list row.
    StashApply(usize),
    StashPop(usize),
    StashDrop(usize),
    /// The selected graph commit's `⋯` menu.
    CommitMenu(u16, u16),
    /// Title: refresh; menu.
    Refresh,
    More(u16, u16),
    /// Graph heading folds it; its button reloads history.
    GraphHeading,
    GraphRefresh,
    GraphFetch,
    GraphPull,
    GraphPush,
    /// The action button as Sync Changes, or Publish Branch.
    Sync,
    Publish,
}

/// What the button under the commit message does, as VS Code's action button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScmAction {
    Commit,
    /// Nothing to commit, the branch `ahead` of its upstream or `behind`.
    Sync {
        ahead: usize,
        behind: usize,
    },
    /// Nothing to commit, the branch not on the remote.
    Publish,
}

/// Commit while anything is committable or a message is typed; else sync a
/// branch ahead or behind, or publish one not on the remote.
pub fn scm_action(snapshot: &Snapshot, message: &str) -> ScmAction {
    let committable = !snapshot.staged.is_empty() || !snapshot.unstaged.is_empty();
    if committable || !message.trim().is_empty() {
        return ScmAction::Commit;
    }
    match &snapshot.upstream {
        Some(up) if up.ahead + up.behind > 0 => ScmAction::Sync {
            ahead: up.ahead,
            behind: up.behind,
        },
        None if snapshot.publishable => ScmAction::Publish,
        _ => ScmAction::Commit,
    }
}

impl App {
    /// In the input: typing, Enter commits, Down to the list. In the list: `+`
    /// stages, `-` unstages, Delete discards (confirmed), Up from the first
    /// row or typing goes to the input; on a heading Enter, Space, Left and
    /// Right fold and unfold its section.
    pub(super) fn on_scm_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        if self.scm.in_input {
            match key.code {
                KeyCode::Esc => self.focus = Focus::Editor,
                KeyCode::Enter => self.commit(),
                KeyCode::Down | KeyCode::Tab => self.scm.in_input = false,
                KeyCode::Char('v') if ctrl => {
                    if let Some(clip) = self.clipboard.paste() {
                        let line = clip.text.split_whitespace().collect::<Vec<_>>().join(" ");
                        self.scm.message.insert(&line);
                    }
                }
                _ => {
                    edit_field(&mut self.scm.message, key);
                }
            }
            return;
        }
        if self.graph.active {
            return self.on_graph_key(key);
        }
        let scm = &mut self.scm;
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Enter if ctrl => self.commit(),
            KeyCode::Up if scm.at_first_row() => {
                scm.in_input = true;
            }
            // Into the graph.
            KeyCode::Tab if self.graph.shows_commits() => self.graph.enter(),
            KeyCode::Down if scm.at_last_row() && self.graph.shows_commits() => {
                self.graph.enter();
            }
            // Shift+F10 / Menu: the file's menu.
            KeyCode::F(10) | KeyCode::Menu
                if key.modifiers.contains(KeyModifiers::SHIFT) || key.code == KeyCode::Menu =>
            {
                let list = self.view.sidebar_list;
                let row = scm
                    .selected_index()
                    .unwrap_or(0)
                    .saturating_sub(scm.scroll()) as u16;
                self.open_change_menu((list.x + 4, list.y + row + 1));
            }
            KeyCode::Up => scm.move_selection(-1),
            KeyCode::Down => scm.move_selection(1),
            KeyCode::PageUp => scm.page(-1),
            KeyCode::PageDown => scm.page(1),
            KeyCode::Home => scm.move_selection(isize::MIN),
            KeyCode::End => scm.move_selection(isize::MAX),
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.open_selected_change(key.code == KeyCode::Enter);
            }
            KeyCode::Char('+') if !ctrl && !alt => {
                if let Some((change, _)) = scm.selected_file() {
                    self.run_git(Op::Stage(vec![change.path]));
                }
            }
            KeyCode::Char('-') if !ctrl && !alt => {
                if let Some((change, true)) = scm.selected_file() {
                    self.run_git(Op::Unstage(vec![change.path]));
                }
            }
            KeyCode::Delete => match scm.selected_row() {
                Some(crate::scm::ScmRow::Stash { stash, .. }) => {
                    let index = stash.index;
                    self.stash_action(index, StashAction::Drop);
                }
                _ => {
                    if let Some((change, false)) = scm.selected_file()
                        && change.kind != ChangeKind::Conflict
                    {
                        self.ask_discard(vec![change]);
                    }
                }
            },
            // Fold and unfold a section or a stash's files; Left from a
            // row goes to its heading.
            KeyCode::Right | KeyCode::Left => {
                let right = key.code == KeyCode::Right;
                let index = scm.selected_index().unwrap_or(0);
                match scm.selected_row() {
                    Some(crate::scm::ScmRow::Header { title, .. }) => {
                        let title = *title;
                        scm.set_section_open(title, right);
                    }
                    Some(crate::scm::ScmRow::Stash { stash, expanded }) if right || *expanded => {
                        let id = stash.id;
                        self.fold_stash(id, right);
                    }
                    Some(crate::scm::ScmRow::StashFile { stash, .. }) if !right => {
                        let id = stash.id;
                        self.fold_stash(id, false);
                    }
                    Some(_) if !right => scm.select_section_of(index),
                    _ => {}
                }
            }
            KeyCode::Char(c) if !ctrl && !alt => {
                scm.in_input = true;
                scm.message.end();
                scm.message.insert(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
    }

    /// Graph keys: Up / Down move (Up from the first returns), Tab returns;
    /// typing goes to the message.
    fn on_graph_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        // Context menu under the selected commit.
        if (key.code == KeyCode::F(10) && shift) || key.code == KeyCode::Menu {
            if let Some(Item::Commit(c)) = self.graph.selected() {
                let list = self.view.graph_list;
                let row = self
                    .graph
                    .items()
                    .iter()
                    .position(|i| *i == Item::Commit(c));
                let row = row.unwrap_or(0).saturating_sub(self.graph.scroll()) as u16;
                self.open_commit_menu((list.x + 2, list.y + row + 1));
            }
            return;
        }
        let graph = &mut self.graph;
        match key.code {
            KeyCode::Esc => self.focus = Focus::Editor,
            KeyCode::Enter if ctrl => self.commit(),
            KeyCode::Up => {
                if !graph.move_selection(-1) {
                    self.leave_graph();
                }
            }
            KeyCode::Down => {
                graph.move_selection(1);
            }
            KeyCode::PageUp => graph.page(-1),
            KeyCode::PageDown => graph.page(1),
            KeyCode::Home => {
                graph.move_selection(isize::MIN);
            }
            KeyCode::End => {
                graph.move_selection(isize::MAX);
            }
            KeyCode::Tab | KeyCode::BackTab => self.leave_graph(),
            // Toggle a commit's files, or open a file's diff.
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(item) = graph.selected() {
                    self.open_graph_item(item, key.code == KeyCode::Enter);
                }
            }
            KeyCode::Right => {
                if let Some(Item::Commit(c)) = graph.selected()
                    && !graph.is_expanded(c)
                {
                    self.toggle_commit(c);
                }
            }
            KeyCode::Left => match graph.selected() {
                Some(Item::Commit(c)) if graph.is_expanded(c) => graph.collapse(c),
                Some(Item::File(c, _)) => graph.collapse(c),
                _ => {}
            },
            KeyCode::Char(c) if !ctrl && !alt => {
                graph.active = false;
                let scm = &mut self.scm;
                scm.in_input = true;
                scm.message.end();
                scm.message.insert(c.encode_utf8(&mut [0; 4]));
            }
            _ => {}
        }
    }

    /// Toggles a commit's files or opens a file's diff (`focus_editor` focuses
    /// it).
    pub(super) fn open_graph_item(&mut self, item: Item, focus_editor: bool) {
        match item {
            Item::Commit(c) => self.toggle_commit(c),
            Item::File(c, f) => self.open_commit_file(c, f, focus_editor),
        }
    }

    /// Toggles a commit's files.
    fn toggle_commit(&mut self, commit: usize) {
        if self.graph.is_expanded(commit) {
            return self.graph.collapse(commit);
        }
        let Some(id) = self.graph.commits.get(commit).map(|c| c.id) else {
            return;
        };
        match self.git.commit_files(id) {
            Ok(files) if files.is_empty() => {
                self.message = Some("The commit changed no files".into());
            }
            Ok(files) => self.graph.expand(commit, files),
            Err(err) => self.message = Some(format!("Cannot read the commit: {err}")),
        }
    }

    /// Opens a commit's file change read-only: `main.rs (2776ab5)`.
    fn open_commit_file(&mut self, commit: usize, file: usize, focus_editor: bool) {
        let (Some(id), Some(file)) = (
            self.graph.commits.get(commit).map(|c| c.id),
            self.graph.file(commit, file).cloned(),
        ) else {
            return;
        };
        self.open_change_of(id, &file, focus_editor);
    }

    /// Opens what `id` (commit or stash) did to `file`, read-only.
    pub(super) fn open_change_of(
        &mut self,
        id: gix::ObjectId,
        file: &crate::git::CommitFile,
        focus_editor: bool,
    ) {
        let text = |blob: Option<gix::ObjectId>| match blob {
            Some(blob) => self.git.blob_text(blob),
            None => Ok(Some(String::new())),
        };
        let name = file
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match (text(file.old), text(file.new)) {
            (Ok(Some(old)), Ok(Some(new))) => {
                self.commit_texts
                    .insert((file.path.clone(), id), (old, new));
                self.workspace.open_commit_diff(&file.path, id);
                self.peek = None;
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            (Err(err), _) | (_, Err(err)) => {
                self.message = Some(format!("Cannot read {name}: {err}"));
            }
            _ => self.message = Some(format!("{name} is not text: no diff to show")),
        }
    }

    /// `Git: View File History`: commits touching the active (or selected)
    /// file, following renames, newest first.
    pub(super) fn view_file_history(&mut self) {
        let Some(path) = self.git_target() else {
            self.message = Some("Open a file to see its history".into());
            return;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let history = match self.git.file_history(&path) {
            Ok(history) => history,
            Err(err) => {
                self.message = Some(err);
                return;
            }
        };
        if history.is_empty() {
            self.message = Some(format!("{name} has no history: it is not committed"));
            return;
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64);
        let root = self.workspace.root().to_path_buf();
        let items = history
            .into_iter()
            .map(|commit| {
                let short = commit.id.to_hex_with_len(7).to_string();
                let ago = crate::git::ago(commit.seconds, now);
                let mut description = format!("{}, {ago} · {short}", commit.author);
                if let Some(old) = &commit.old_path {
                    let from = old.strip_prefix(&root).unwrap_or(old);
                    description += &format!(" · renamed from {}", from.display());
                }
                crate::quick::Item {
                    label: commit.summary,
                    label_hits: Vec::new(),
                    description,
                    description_hits: Vec::new(),
                    key: String::new(),
                    target: crate::quick::Target::CommitFile {
                        commit: commit.id,
                        path: commit.path,
                        old_path: commit.old_path,
                    },
                }
            })
            .collect();
        let title = format!("File History: {name}");
        self.quick = Some(QuickOpen::list(&root, &title, items));
    }

    /// Opens what `commit` did to `path` (`old_path` if renamed), read-only.
    pub(super) fn open_commit_path(
        &mut self,
        commit: gix::ObjectId,
        path: &std::path::Path,
        old_path: Option<&std::path::Path>,
        focus_editor: bool,
    ) {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let old = self.git.text_at(commit, old_path.unwrap_or(path), true);
        let new = self.git.text_at(commit, path, false);
        match (old, new) {
            (Ok(old), Ok(new)) => {
                // Missing: empty; not text: `None`.
                let old = old.unwrap_or_default();
                let new = new.unwrap_or_default();
                self.commit_texts
                    .insert((path.to_path_buf(), commit), (old, new));
                self.workspace.open_commit_diff(path, commit);
                self.peek = None;
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            (Err(err), _) | (_, Err(err)) => {
                self.message = Some(format!("Cannot read {name}: {err}"));
            }
        }
    }

    /// Runs a graph commit action, asking first where needed.
    pub(super) fn commit_action(&mut self, action: CommitAction) {
        let Some(commit) = self.graph.selected_commit() else {
            self.message = Some("Select a commit in the Source Control Graph first".into());
            return;
        };
        let id = commit.id;
        let short = id.to_hex_with_len(7).to_string();
        let summary = commit.summary.clone();
        let merge = commit.parents.len() > 1;
        let branch = self
            .git
            .snapshot
            .branch
            .clone()
            .unwrap_or_else(|| "HEAD".into());
        let (title, choice, op) = match action {
            CommitAction::CreateBranch => {
                self.pick_branch(true);
                if self.quick.is_some() {
                    self.branch_start = Some(id);
                }
                return;
            }
            CommitAction::CheckoutDetached => (
                format!("Checkout {short} \"{summary}\"? HEAD will be on no branch"),
                "Checkout (Detached)",
                Op::CheckoutDetached(id.to_string()),
            ),
            CommitAction::CherryPick => (
                format!("Cherry-pick {short} \"{summary}\" onto {branch}?"),
                "Cherry Pick",
                Op::CherryPick {
                    id: id.to_string(),
                    merge,
                },
            ),
            CommitAction::Revert => (
                format!("Revert {short} \"{summary}\" with a new commit on {branch}?"),
                "Revert",
                Op::Revert {
                    id: id.to_string(),
                    merge,
                },
            ),
        };
        self.prompt = Some(Prompt::choice(title, &[choice, "Cancel"]));
        self.prompt_action = PromptAction::ConfirmGit(op);
    }

    pub(super) fn on_confirm_git_key(&mut self, key: KeyEvent, op: Op) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let run = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if run {
            self.run_git(op);
        }
    }

    /// Source Control focused on a changed file.
    pub(super) fn scm_file_focused(&self) -> bool {
        self.focus == Focus::Sidebar
            && self.sidebar_view == Activity::SourceControl
            && !self.graph.active
            && !self.scm.in_input
            && self.scm.selected_file().is_some()
    }

    /// The selected changed file's menu at `at`.
    pub(super) fn open_change_menu(&mut self, at: (u16, u16)) {
        if let Some((change, staged)) = self.scm.selected_file() {
            let conflict = change.kind == ChangeKind::Conflict;
            self.menu = Some(crate::menu::Menu::change(at, staged, conflict));
        }
    }

    /// A graph commit's menu at `at`.
    pub(super) fn open_commit_menu(&mut self, at: (u16, u16)) {
        if self.graph.selected_commit().is_some() {
            self.menu = Some(crate::menu::Menu::commit(at));
        }
    }

    /// Opens the graph and focuses its selected (or first) commit.
    pub(super) fn focus_graph(&mut self) {
        if !crate::settings::current().show_history_graph {
            self.message = Some("The graph is off (scm.showHistoryGraph)".into());
            return;
        }
        self.show_view(Activity::SourceControl);
        self.focus = Focus::Sidebar;
        self.scm.in_input = false;
        self.graph.collapsed = false;
        self.graph.enter();
    }

    /// Copies the selected commit's ID or message.
    pub(super) fn copy_commit(&mut self, message: bool) {
        let Some(commit) = self.graph.selected_commit() else {
            self.message = Some("Select a commit in the Source Control Graph first".into());
            return;
        };
        let (text, what) = if message {
            (commit.message.clone(), "message")
        } else {
            (commit.id.to_string(), "ID")
        };
        let short = commit.id.to_hex_with_len(7).to_string();
        self.clipboard.copy(crate::clipboard::Clip {
            text,
            linewise: false,
        });
        self.message = Some(format!("Copied the {what} of {short}"));
    }

    /// Leaves the graph for the last changed file, or the message.
    fn leave_graph(&mut self) {
        self.graph.active = false;
        self.scm.move_selection(isize::MAX);
        if self.scm.selected_file().is_none() {
            self.scm.in_input = true;
        }
    }

    pub(super) fn click_scm(&mut self, button: ScmButton) {
        self.show_view(Activity::SourceControl);
        let snapshot = &self.git.snapshot;
        let paths = |changes: &[Change]| changes.iter().map(|c| c.path.clone()).collect();
        match button {
            ScmButton::Input => {
                self.graph.active = false;
                self.scm.in_input = true;
            }
            ScmButton::GraphHeading => {
                let graph = &mut self.graph;
                graph.collapsed = !graph.collapsed;
                graph.active &= !graph.collapsed;
            }
            ScmButton::GraphRefresh => self.graph.reload(&self.git),
            ScmButton::GraphFetch => self.run_command(crate::commands::Command::GitFetch),
            ScmButton::GraphPull => self.run_command(crate::commands::Command::GitPull),
            ScmButton::GraphPush => self.run_command(crate::commands::Command::GitPush),
            ScmButton::Refresh => self.run_command(crate::commands::Command::GitRefresh),
            ScmButton::More(x, y) => self.menu = Some(crate::menu::Menu::source_control((x, y))),
            ScmButton::Stash => self.ask_stash(),
            ScmButton::PopLatestStash => self.stash_action(0, StashAction::Pop),
            ScmButton::CommitMenu(x, y) => {
                self.focus = Focus::Sidebar;
                self.scm.in_input = false;
                self.graph.active = true;
                self.open_commit_menu((x, y));
            }
            ScmButton::Commit => self.commit(),
            ScmButton::Sync => self.confirm_sync(),
            ScmButton::Publish => self.run_git(Op::Publish),
            ScmButton::StageAll => {
                let paths = paths(&crate::scm::unmerged_changes(snapshot));
                self.run_git(Op::Stage(paths));
            }
            ScmButton::StageAllMerge => {
                let paths = paths(&crate::scm::merge_changes(snapshot));
                self.run_git(Op::Stage(paths));
            }
            ScmButton::UnstageAll => {
                let paths = paths(&snapshot.staged);
                self.run_git(Op::Unstage(paths));
            }
            ScmButton::DiscardAll => self.ask_discard(crate::scm::unmerged_changes(snapshot)),
            ScmButton::Stage(row) | ScmButton::Unstage(row) | ScmButton::Discard(row) => {
                let Some((change, _)) = self.scm.file_at(row) else {
                    return;
                };
                match button {
                    ScmButton::Stage(_) => self.run_git(Op::Stage(vec![change.path])),
                    ScmButton::Unstage(_) => self.run_git(Op::Unstage(vec![change.path])),
                    _ => self.ask_discard(vec![change]),
                }
            }
            ScmButton::StashApply(row) | ScmButton::StashPop(row) | ScmButton::StashDrop(row) => {
                let Some(crate::scm::ScmRow::Stash { stash, .. }) = self.scm.row(row) else {
                    return;
                };
                let action = match button {
                    ScmButton::StashApply(_) => StashAction::Apply,
                    ScmButton::StashPop(_) => StashAction::Pop,
                    _ => StashAction::Drop,
                };
                self.stash_action(stash.index, action);
            }
        }
    }

    /// The branch picker; `create_only` just asks a new branch name.
    pub(super) fn pick_branch(&mut self, create_only: bool) {
        self.branch_start = None;
        match self.git.branches() {
            Ok(branches) => {
                let root = self.workspace.root();
                self.quick = Some(QuickOpen::branches(root, branches, create_only));
            }
            Err(err) => self.message = Some(err),
        }
    }

    /// Sync click: confirms first unless `git.confirmSync` is off.
    pub(super) fn confirm_sync(&mut self) {
        let Some(upstream) = &self.git.snapshot.upstream else {
            return;
        };
        if !crate::settings::current().confirm_sync {
            return self.run_git(Op::Sync);
        }
        let commits = |n: usize| match n {
            1 => "1 commit".to_string(),
            n => format!("{n} commits"),
        };
        let what = match (upstream.ahead, upstream.behind) {
            (0, 0) => "Up to date: check it for new commits".to_string(),
            (ahead, 0) => format!("Push {}", commits(ahead)),
            (0, behind) => format!("Pull {}", commits(behind)),
            (ahead, behind) => format!("Pull {} and push {ahead}", commits(behind)),
        };
        self.prompt = Some(Prompt::choice(
            format!("{what}, from and to '{}'?", upstream.name),
            &["Sync", "Cancel"],
        ));
        self.prompt_action = PromptAction::ConfirmSync;
    }

    pub(super) fn on_confirm_sync_key(&mut self, key: KeyEvent) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let sync = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if sync {
            self.run_git(Op::Sync);
        }
    }

    /// Queues an operation. Remote ones show progress.
    pub(super) fn run_git(&mut self, op: Op) {
        let empty = match &op {
            Op::Stage(paths) | Op::Unstage(paths) => paths.is_empty(),
            _ => false,
        };
        let progress = op.progress();
        if progress.is_some() && self.remote_busy {
            self.message = Some("Git: wait for the last push, pull or fetch to finish".into());
        } else if empty {
            self.message = Some("There are no changes there".into());
        } else if let Err(err) = self.git.run(op) {
            self.message = Some(err);
        } else if let Some(progress) = progress {
            self.remote_busy = true;
            self.remote_progress = Some(progress);
            self.message = Some(progress.into());
        }
    }

    /// `git.autofetch`: time till the next fetch, with a repository.
    pub(super) fn autofetch_wait(&self) -> Option<std::time::Duration> {
        let settings = crate::settings::current();
        if !settings.autofetch || !self.git.has_repo() {
            return None;
        }
        let period = std::time::Duration::from_secs(settings.autofetch_period);
        Some(self.fetched_at.map_or(std::time::Duration::ZERO, |at| {
            period.saturating_sub(at.elapsed())
        }))
    }

    /// Fetches in the background, saying nothing of it; tried again a period
    /// later while another push, pull or fetch runs.
    pub(super) fn autofetch(&mut self) {
        self.fetched_at = Some(std::time::Instant::now());
        if !self.remote_busy && self.git.run(Op::Fetch).is_ok() {
            self.remote_busy = true;
            self.autofetching = true;
        }
    }

    /// Operation finished: shows the result and rereads git. Commits clear the
    /// message.
    pub(super) fn git_op_done(&mut self, done: OpDone) {
        if done.kind == OpKind::Remote {
            self.remote_busy = false;
            self.remote_progress = None;
            if std::mem::take(&mut self.autofetching) {
                // Quiet: the counts and graph show what came.
                return self.refresh_git();
            }
        }
        let committed = done.kind == OpKind::Commit && done.result.is_ok();
        match done.result {
            Ok(message) => {
                if done.kind == OpKind::Commit {
                    self.scm.message = Default::default();
                }
                self.message = Some(message);
            }
            Err(err) => self.message = Some(format!("Git: {err}")),
        }
        self.refresh_git();
        // `git.postCommitCommand`.
        if committed {
            match crate::settings::current().post_commit_command.as_str() {
                "push" => self.run_git(Op::Push),
                "sync" => self.run_git(Op::Sync),
                _ => {}
            }
        }
    }

    /// Target for the palette's Stage, Unstage and Discard: the focused Source
    /// Control file, else the active file.
    fn git_target(&self) -> Option<PathBuf> {
        if self.focus == Focus::Sidebar && self.sidebar_view == Activity::SourceControl {
            return self.scm.selected_file().map(|(change, _)| change.path);
        }
        if let Some(entry) = self.explorer_target() {
            return (!entry.is_dir).then(|| entry.path.clone());
        }
        self.workspace
            .active()
            .and_then(|ed| ed.buffer.path())
            .map(PathBuf::from)
    }

    pub(super) fn stage_target(&mut self) {
        let paths = self.git_target().into_iter().collect();
        self.run_git(Op::Stage(paths));
    }

    pub(super) fn unstage_target(&mut self) {
        let paths = self.git_target().into_iter().collect();
        self.run_git(Op::Unstage(paths));
    }

    pub(super) fn discard_target(&mut self) {
        let Some(path) = self.git_target() else {
            return;
        };
        let changes = self
            .git
            .snapshot
            .unstaged
            .iter()
            .filter(|change| change.path == path)
            .cloned()
            .collect();
        self.ask_discard(changes);
    }

    /// Confirms discarding (unless `vcrust.confirmDiscard` is off): tracked
    /// changes are lost, untracked files trashed.
    pub(super) fn ask_discard(&mut self, changes: Vec<Change>) {
        let title = match changes.as_slice() {
            [] => {
                self.message = Some("There are no changes to discard".into());
                return;
            }
            _ if !crate::settings::current().confirm_discard => return self.discard(changes),
            [one] => {
                let name = one.path.file_name().unwrap_or_default().to_string_lossy();
                format!("Discard the changes in '{name}'?")
            }
            many => format!("Discard the changes in {} files?", many.len()),
        };
        let untracked = changes.iter().any(|c| c.kind == ChangeKind::Untracked);
        let tracked = changes.iter().any(|c| c.kind != ChangeKind::Untracked);
        let what = match (tracked, untracked) {
            (true, true) => "Discard Changes (untracked files go to the trash; the rest is lost)",
            (false, _) => "Discard Changes (to the trash)",
            (true, false) => "Discard Changes (they are lost)",
        };
        self.prompt = Some(Prompt::choice(title, &[what, "Cancel"]));
        self.prompt_action = PromptAction::Discard(changes);
    }

    pub(super) fn on_discard_key(&mut self, key: KeyEvent, changes: Vec<Change>) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let discard = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if discard {
            self.discard(changes);
        }
    }

    fn discard(&mut self, changes: Vec<Change>) {
        let (untracked, tracked): (Vec<_>, Vec<_>) = changes
            .into_iter()
            .partition(|change| change.kind == ChangeKind::Untracked);
        let paths = |changes: Vec<Change>| changes.into_iter().map(|c| c.path).collect();
        self.run_git(Op::Discard {
            tracked: paths(tracked),
            untracked: paths(untracked),
        });
    }

    /// Commits the staged changes. With nothing staged, offers to commit
    /// everything.
    pub(super) fn commit(&mut self) {
        if !self.git.has_repo() {
            self.message = Some("The folder currently open doesn't have a git repository".into());
            return;
        }
        let message = self.scm.message.text.trim().to_string();
        if message.is_empty() {
            self.show_view(Activity::SourceControl);
            self.scm.in_input = true;
            self.message = Some("Type a commit message first".into());
            return;
        }
        let snapshot = &self.git.snapshot;
        if !snapshot.staged.is_empty() {
            self.run_git(Op::Commit {
                message,
                stage_all: false,
            });
        } else if snapshot.unstaged.is_empty() {
            self.message = Some("There are no changes to commit".into());
        } else {
            self.prompt = Some(Prompt::choice(
                "There are no staged changes to commit. Stage all your changes and commit them?",
                &["Stage All and Commit", "Cancel"],
            ));
            self.prompt_action = PromptAction::CommitAll;
        }
    }

    pub(super) fn on_commit_all_key(&mut self, key: KeyEvent) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let commit = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if commit {
            let message = self.scm.message.text.trim().to_string();
            self.run_git(Op::Commit {
                message,
                stage_all: true,
            });
        }
    }

    /// The lines of the active file's changes to stage or revert: those the
    /// selection takes (with only a cursor, its line's changes whole); with
    /// `index` (the peek's), of that change only, all of it unless the
    /// selection is in it. `None`, said why, if there are none.
    fn chosen_for(&mut self, index: Option<usize>) -> Option<Chooser> {
        let ed = self.workspace.active()?;
        if ed.git_base().is_none() {
            self.message = Some(format!(
                "{} is not tracked by git: stage it whole from Source Control",
                ed.buffer.name()
            ));
            return None;
        }
        let hunks = ed.change_hunks();
        let selected = ed.chosen_changes();
        let chosen: Chooser = match index.and_then(|i| hunks.get(i).cloned()) {
            Some(peeked) => {
                let in_it = ed.selection().is_some() && chooses_any(&selected, &peeked);
                Box::new(move |hunk: &Hunk, which, line| {
                    *hunk == peeked && (!in_it || selected(hunk, which, line))
                })
            }
            None if index.is_some() => Box::new(|_: &Hunk, _, _| false),
            None => Box::new(selected),
        };
        if !hunks.iter().any(|hunk| chooses_any(&chosen, hunk)) {
            self.message = Some("There are no changes there".into());
            return None;
        }
        Some(chosen)
    }

    /// Stages the chosen lines of the active file's changes, leaving the
    /// rest of the index as is.
    pub(super) fn stage_hunks(&mut self, index: Option<usize>) {
        let Some(chosen) = self.chosen_for(index) else {
            return;
        };
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let (Some(path), Some(text)) = (ed.buffer.path(), ed.base_with_chosen(chosen)) else {
            return;
        };
        let path = path.to_path_buf();
        self.write_index(path, &text, "stage");
    }

    /// Reverts the chosen lines of the active file's changes to the index.
    pub(super) fn revert_hunks(&mut self, index: Option<usize>) {
        if self.refuse_read_only() {
            return;
        }
        let Some(chosen) = self.chosen_for(index) else {
            return;
        };
        if let Some(ed) = self.workspace.active_mut() {
            ed.revert_chosen(chosen);
        }
    }
}

/// Which lines of which changes an action takes.
type Chooser = Box<dyn Fn(&Hunk, Which, usize) -> bool>;

/// Whether `chosen` takes any line of `hunk`.
fn chooses_any(chosen: &impl Fn(&Hunk, Which, usize) -> bool, hunk: &Hunk) -> bool {
    hunk.old.clone().any(|line| chosen(hunk, Which::Old, line))
        || hunk.new.clone().any(|line| chosen(hunk, Which::New, line))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Upstream;

    #[test]
    fn the_action_button_commits_first_then_syncs_or_publishes() {
        let change = Change {
            path: PathBuf::from("/a"),
            kind: ChangeKind::Modified,
        };
        let ahead = |ahead, behind| {
            Some(Upstream {
                name: "origin/main".into(),
                ahead,
                behind,
            })
        };
        let snapshot = |upstream, publishable, staged: bool, unstaged: bool| Snapshot {
            upstream,
            publishable,
            staged: if staged { vec![change.clone()] } else { vec![] },
            unstaged: if unstaged {
                vec![change.clone()]
            } else {
                vec![]
            },
            ..Snapshot::default()
        };
        let sync = |ahead, behind| ScmAction::Sync { ahead, behind };
        // Nothing to commit: sync a branch ahead or behind.
        let behind = snapshot(ahead(1, 2), false, false, false);
        assert_eq!(scm_action(&behind, ""), sync(1, 2));
        assert_eq!(scm_action(&behind, "  "), sync(1, 2), "a blank message");
        // Anything committable, or a message: Commit.
        assert_eq!(scm_action(&behind, "fix"), ScmAction::Commit);
        let staged = snapshot(ahead(1, 0), false, true, false);
        assert_eq!(scm_action(&staged, ""), ScmAction::Commit);
        let unstaged = snapshot(ahead(0, 3), false, false, true);
        assert_eq!(scm_action(&unstaged, ""), ScmAction::Commit);
        // Up to date: Commit, as before.
        let even = snapshot(ahead(0, 0), false, false, false);
        assert_eq!(scm_action(&even, ""), ScmAction::Commit);
        // Not on the remote: Publish, where there is a remote.
        let new = snapshot(None, true, false, false);
        assert_eq!(scm_action(&new, ""), ScmAction::Publish);
        let lone = snapshot(None, false, false, false);
        assert_eq!(scm_action(&lone, ""), ScmAction::Commit, "no remote");
    }
}
