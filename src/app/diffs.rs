//! Git snapshots and diff tabs: opening changes and moving between them.

use std::path::PathBuf;

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers},
    layout::Position,
};

use crate::{
    diff::{DiffKind, Which},
    git::ChangeKind,
};

use super::{
    App, BlockAction, BlockButton, DIFF_READ_ONLY, Focus, LineStage, Peek, key_changes_text,
    read_only_message,
};

impl App {
    /// Runs git status, loading open files' index content for markers.
    pub(super) fn refresh_git(&mut self) {
        let files = self
            .workspace
            .docs()
            .iter()
            .filter_map(|doc| doc.buffer.path().map(PathBuf::from))
            .collect();
        self.git.refresh(files);
    }

    pub(super) fn apply_git_snapshot(&mut self) {
        self.forget_blame();
        self.graph
            .refs_changed(self.git.snapshot.refs_stamp, &self.git);
        let snapshot = &self.git.snapshot;
        for doc in self.workspace.docs_mut() {
            if let Some(base) = doc.buffer.path().and_then(|p| snapshot.bases.get(p)) {
                doc.set_git_base(base.clone());
            }
        }
        self.scm.update(snapshot);
    }

    /// Opens the selected change: a diff (staged: index vs. `HEAD`), or a new
    /// file itself. Deleted files open nothing.
    pub(super) fn open_selected_change(&mut self, focus_editor: bool) {
        // A heading folds or unfolds its section.
        if let Some(crate::scm::ScmRow::Header { title, .. }) = self.scm.selected_row() {
            let title = *title;
            return self.scm.toggle_section(title);
        }
        if self.open_stash_row(focus_editor) {
            return;
        }
        let Some((change, staged)) = self.scm.selected_file() else {
            return;
        };
        let path = change.path;
        if !path.exists() {
            let name = path.file_name().unwrap_or(path.as_os_str());
            self.message = Some(format!("{} is deleted", name.to_string_lossy()));
            return;
        }
        let kind = match change.kind {
            // Conflicts are resolved in the file itself.
            ChangeKind::Conflict if !staged => None,
            ChangeKind::Modified | ChangeKind::Renamed | ChangeKind::Conflict => Some(if staged {
                DiffKind::Staged
            } else {
                DiffKind::WorkingTree
            }),
            ChangeKind::Added if staged => Some(DiffKind::Staged),
            _ => None,
        };
        match kind {
            Some(kind) => self.open_diff(path, kind, focus_editor),
            None => self.open_file(path, focus_editor),
        }
    }

    /// Opens a diff tab.
    pub(super) fn open_diff(&mut self, path: PathBuf, kind: DiffKind, focus_editor: bool) {
        match self.workspace.open_diff(&path, kind) {
            Ok(()) => {
                self.peek = None;
                self.reveal_active();
                self.refresh_git();
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// File and kind of `group`'s active diff.
    pub(super) fn diff_key(&self, group: usize) -> Option<(PathBuf, DiffKind)> {
        let kind = self.workspace.group_diff(group)?;
        Some((self.workspace.group_diff_path(group)?, kind))
    }

    /// The active file vs. the index.
    pub(super) fn open_changes(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        match (ed.buffer.path(), ed.git_base()) {
            (Some(path), Some(_)) => {
                let path = path.to_path_buf();
                self.open_diff(path, DiffKind::WorkingTree, true);
            }
            _ => self.message = Some(format!("{} is not tracked by git", ed.buffer.name())),
        }
    }

    /// From a diff, the file at the shown line.
    pub(super) fn open_file_of_diff(&mut self) {
        let group = self.workspace.focused_group();
        let Some(key) = self.diff_key(group) else {
            self.message = Some("Git: Open File works from a diff".into());
            return;
        };
        let line = match key.1 {
            DiffKind::WorkingTree => self.workspace.active().map(|ed| ed.cursor().line),
            DiffKind::Staged | DiffKind::Commit(_) | DiffKind::Conflicts => {
                self.diffs.get(&key).and_then(|doc| {
                    let row = doc.current.unwrap_or(doc.scroll);
                    doc.rows[row.min(doc.rows.len().saturating_sub(1))..]
                        .iter()
                        .find_map(|row| row.new)
                })
            }
        };
        self.open_file(key.0, true);
        if let (Some(line), Some(ed)) = (line, self.workspace.active_mut()) {
            ed.go_to(line, 0);
        }
    }

    /// Alt+F5 / Shift+Alt+F5; the peek follows if open.
    pub(super) fn go_to_change(&mut self, forward: bool) {
        let group = self.workspace.focused_group();
        if self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            let Some(doc) = self
                .diff_key(group)
                .and_then(|key| self.diffs.get_mut(&key))
            else {
                return;
            };
            let starts = doc.hunk_rows();
            let (Some(&first), Some(&last)) = (starts.first(), starts.last()) else {
                self.message = Some("No changes".into());
                return;
            };
            let row = match (doc.current, forward) {
                (None, true) => first,
                (None, false) => last,
                (Some(at), true) => starts.iter().copied().find(|&r| r > at).unwrap_or(first),
                (Some(at), false) => starts.iter().copied().rfind(|&r| r < at).unwrap_or(last),
            };
            doc.reveal(row);
            return;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match ed.go_to_change(forward) {
            Some((index, _)) => {
                if let Some(peek) = &mut self.peek {
                    peek.hunk = index;
                }
            }
            None => self.message = Some("No changes".into()),
        }
    }

    /// Click on the chevron column (or the space after): toggles the fold
    /// there.
    pub(super) fn press_chevron(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(text) = self.view.groups.get(group).map(|g| g.text) else {
            return false;
        };
        let column = at.x + 2 == text.x || at.x + 1 == text.x;
        if text.is_empty() || !column || !(text.y..text.bottom()).contains(&at.y) {
            return false;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        match ed.line_on_row((at.y - text.y) as usize) {
            Some(line) => ed.toggle_fold_at(line),
            None => false,
        }
    }

    /// Click on a gutter marker: peeks at the change (again: closes it).
    pub(super) fn press_marker(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(text) = self.view.groups.get(group).map(|g| g.text) else {
            return false;
        };
        if text.is_empty() || at.x + 3 != text.x || !(text.y..text.bottom()).contains(&at.y) {
            return false;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let Some(line) = ed.line_on_row((at.y - text.y) as usize) else {
            return false;
        };
        if ed.line_markers().get(line).copied().flatten().is_none() {
            return false;
        }
        let lines = ed.buffer.len_lines();
        let Some(hunk) = ed
            .change_hunks()
            .iter()
            .position(|h| h.touches(line, lines))
        else {
            return false;
        };
        let Some(path) = ed.buffer.path().map(PathBuf::from) else {
            return false;
        };
        let peek = Peek { path, hunk };
        self.peek = (self.peek.as_ref() != Some(&peek)).then_some(peek);
        self.location_peek = None;
        true
    }

    /// Click in a read-only diff: selects the row (Shift, or a drag: on to
    /// it). Returns whether it was one.
    pub(super) fn click_read_only_diff(&mut self, row: usize, extend: bool) -> bool {
        let group = self.workspace.focused_group();
        if !self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            return false;
        }
        if let Some(doc) = self
            .diff_key(group)
            .and_then(|key| self.diffs.get_mut(&key))
        {
            doc.select_row(doc.scroll + row, extend);
        }
        true
    }

    /// Git: Unstage Selected Ranges (Ctrl+K Ctrl+N), in a staged diff: the
    /// selected rows' lines back as `HEAD` has them in the index, or with
    /// one row (or none: the change last gone to), its change.
    pub(super) fn unstage_ranges(&mut self) {
        let group = self.workspace.focused_group();
        let Some(key) = self
            .diff_key(group)
            .filter(|(_, kind)| *kind == DiffKind::Staged)
        else {
            self.message = Some(
                "Git: Unstage Selected Ranges works in a staged diff (Index vs. HEAD): open the file's staged change from Source Control".into(),
            );
            return;
        };
        let Some(doc) = self.diffs.get_mut(&key) else {
            return;
        };
        if doc.cursor.is_none() {
            let Some(row) = doc.current.or_else(|| doc.hunk_rows().first().copied()) else {
                self.message = Some("There are no staged changes".into());
                return;
            };
            doc.select_row(row, false);
        }
        let Some(rows) = doc.selected_rows() else {
            return;
        };
        let whole = rows.start() == rows.end();
        self.unstage_rows(key, rows, whole);
    }

    /// Unstages the lines `rows` of the staged diff `key` take (`whole`: all
    /// of the changes they touch), the file kept.
    fn unstage_rows(
        &mut self,
        key: (PathBuf, DiffKind),
        rows: std::ops::RangeInclusive<usize>,
        whole: bool,
    ) {
        let Some(doc) = self.diffs.get_mut(&key) else {
            return;
        };
        let chosen = doc.chosen_in(rows, whole);
        let (Some(old), Some(new)) = (&doc.old, &doc.new) else {
            return;
        };
        let (head, index) = (old.text(), new.text());
        let any = doc.hunks.iter().any(|hunk| {
            hunk.old.clone().any(|l| chosen(hunk, Which::Old, l))
                || hunk.new.clone().any(|l| chosen(hunk, Which::New, l))
        });
        if !any {
            self.message = Some("There are no changes there".into());
            return;
        }
        let text = crate::diff::mix(head, index, &doc.hunks, chosen, false);
        (doc.anchor, doc.cursor) = (None, None);
        self.write_index(key.0, &text, "unstage");
    }

    /// Puts `text` in the index as `path`'s content, in the open file's
    /// encoding (else UTF-8).
    pub(super) fn write_index(&mut self, path: PathBuf, text: &str, verb: &str) {
        let encoding = self
            .doc_index(&path)
            .map(|i| self.workspace.docs()[i].buffer.encoding())
            .unwrap_or(crate::buffer::Encoding::Utf8);
        match encoding.encode(text) {
            Ok(content) => self.run_git(crate::git::Op::StageContent { path, content }),
            Err(err) => self.message = Some(format!("Cannot {verb}: {err}")),
        }
    }

    /// The changed block of a working tree or staged diff at `at`: its group
    /// and index.
    pub(super) fn block_under(&self, at: Position) -> Option<(usize, usize)> {
        let hit = self
            .view
            .diff_hits
            .iter()
            .find(|hit| hit.area.contains(at))?;
        let (path, kind) = self.diff_key(hit.group)?;
        if !matches!(kind, DiffKind::WorkingTree | DiffKind::Staged) || at.y < hit.text.y {
            return None;
        }
        let doc = self.diffs.get(&(path, kind))?;
        let (block, _) = doc.block_at(doc.scroll + (at.y - hit.text.y) as usize)?;
        Some((hit.group, block))
    }

    /// A click on Stage / Revert / Unstage Block. Returns whether it was one.
    pub(super) fn press_block_button(&mut self, at: Position) -> bool {
        let Some(&(_, button)) = self.view.block_buttons.iter().find(|(r, _)| r.contains(at))
        else {
            return false;
        };
        self.block_action(button);
        true
    }

    /// Stages, reverts or unstages a diff's whole changed block.
    pub(super) fn block_action(&mut self, button: BlockButton) {
        let Some(key) = self.diff_key(button.group) else {
            return;
        };
        let Some(doc) = self.diffs.get(&key) else {
            return;
        };
        let Some(rows) = doc.block_rows(button.block) else {
            return;
        };
        let chosen = doc.chosen_in(rows.clone(), true);
        match button.action {
            BlockAction::Unstage => self.unstage_rows(key, rows, true),
            BlockAction::Stage => {
                let text = self
                    .workspace
                    .active()
                    .and_then(|ed| ed.base_with_chosen(chosen));
                if let Some(text) = text {
                    self.write_index(key.0, &text, "stage");
                }
            }
            BlockAction::Revert => {
                if let Some(ed) = self.workspace.active_mut() {
                    ed.revert_chosen(chosen);
                }
            }
        }
    }

    /// A click on a diff row's `+` (working tree: stage) or `−` (staged:
    /// unstage). Returns whether it was one.
    pub(super) fn press_line_stage(&mut self, at: Position) -> bool {
        let Some(&(_, stage)) = self
            .view
            .line_stage_buttons
            .iter()
            .find(|(r, _)| r.contains(at))
        else {
            return false;
        };
        self.line_stage(stage);
        true
    }

    /// A row's lines staged or unstaged, or the selection's if the row is in
    /// it.
    pub(super) fn line_stage(&mut self, stage: LineStage) {
        let Some(key) = self.diff_key(stage.group) else {
            return;
        };
        let Some(doc) = self.diffs.get(&key) else {
            return;
        };
        if stage.unstage {
            let rows = doc
                .selected_rows()
                .filter(|rows| rows.contains(&stage.row))
                .unwrap_or(stage.row..=stage.row);
            return self.unstage_rows(key, rows, false);
        }
        let Some(row) = doc.rows.get(stage.row).copied() else {
            return;
        };
        let chosen = doc.chosen_in(stage.row..=stage.row, false);
        let Some(ed) = self.workspace.active() else {
            return;
        };
        // On a selected line: the selection's lines.
        let (first, last, cursor_only) = ed.change_lines();
        if !cursor_only && row.new.is_some_and(|line| (first..=last).contains(&line)) {
            return self.stage_hunks(None);
        }
        if let Some(text) = ed.base_with_chosen(chosen) {
            self.write_index(key.0, &text, "stage");
        }
    }

    /// Staged diffs are read-only: keys scroll or move between changes.
    pub(super) fn on_staged_diff_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let group = self.workspace.focused_group();
        let Some(doc) = self
            .diff_key(group)
            .and_then(|key| self.diffs.get_mut(&key))
        else {
            return;
        };
        let page = doc.height.max(2) as isize - 1;
        let shift = key.modifiers.contains(KeyModifiers::SHIFT);
        // Shift+arrows select rows, for Unstage Selected Ranges; from the
        // change last gone to, else the top row.
        let from = doc.cursor.or(doc.current).unwrap_or(doc.scroll);
        match key.code {
            KeyCode::Up if shift => doc.select_row(from.saturating_sub(1), doc.cursor.is_some()),
            KeyCode::Down if shift => doc.select_row(
                from + usize::from(doc.cursor.is_some()),
                doc.cursor.is_some(),
            ),
            KeyCode::PageUp if shift => doc.select_row(from.saturating_sub(page as usize), true),
            KeyCode::PageDown if shift => doc.select_row(from + page as usize, true),
            KeyCode::Esc if doc.cursor.is_some() => (doc.anchor, doc.cursor) = (None, None),
            KeyCode::Up => doc.scroll_by(-1),
            KeyCode::Down => doc.scroll_by(1),
            KeyCode::PageUp => doc.scroll_by(-page),
            KeyCode::PageDown => doc.scroll_by(page),
            KeyCode::Home if ctrl => doc.scroll = 0,
            KeyCode::End if ctrl => doc.scroll_by(isize::MAX / 2),
            KeyCode::Left => doc.scroll_vcol = doc.scroll_vcol.saturating_sub(4),
            KeyCode::Right => doc.scroll_vcol += 4,
            KeyCode::Home => doc.scroll_vcol = 0,
            _ if key_changes_text(key) => {
                self.message = Some(DIFF_READ_ONLY.into());
            }
            _ => {}
        }
    }

    /// Refuses edits to read-only large files. Returns whether refused.
    pub(super) fn refuse_read_only(&mut self) -> bool {
        if self
            .workspace
            .active_diff()
            .is_some_and(DiffKind::read_only)
        {
            self.message = Some(DIFF_READ_ONLY.into());
            return true;
        }
        match self.workspace.active() {
            Some(ed) if ed.buffer.is_large() => {
                self.message = Some(read_only_message(ed));
                true
            }
            _ => false,
        }
    }
}
