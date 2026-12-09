//! File: Open Recent (Ctrl+R). Opening a folder restarts the app in it (`main`
//! rebuilds it).

use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::App;
use crate::{
    quick::{self, QuickOpen},
    session::{self, Recent},
};

/// `path` with `~` for home, and without Windows' `\\?\` prefix.
pub fn tilde(path: &Path) -> String {
    let path = &crate::fileops::without_verbatim(path);
    match crate::paths::home().and_then(|home| path.strip_prefix(&home).ok().map(Path::to_path_buf))
    {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// How long ago `recent` was left, in words.
pub fn left_ago(recent: &Recent) -> String {
    let secs = |t: std::time::SystemTime| {
        t.duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as i64)
    };
    crate::git::ago(secs(recent.left), secs(std::time::SystemTime::now()))
}

/// The checked-out branch, if `root` is a repository's top.
fn branch_of(root: &Path) -> Option<String> {
    let head = std::fs::read_to_string(root.join(".git").join("HEAD")).ok()?;
    let branch = head.trim().strip_prefix("ref: refs/heads/")?;
    Some(branch.to_owned())
}

impl App {
    /// A tape's tooltip: folder, when left, and branch.
    pub(super) fn tape_tip(
        &self,
        at: ratatui::layout::Position,
    ) -> Option<(ratatui::layout::Rect, Vec<String>)> {
        let (area, root) = self.view.tapes.iter().find(|(r, _)| r.contains(at))?;
        let recent = self.welcome_recent.iter().find(|r| &r.root == root)?;
        let mut lines = vec![tilde(root), format!("Left {}", left_ago(recent))];
        match recent.tabs {
            0 => {}
            1 => lines.push("1 tab open".into()),
            n => lines.push(format!("{n} tabs open")),
        }
        if let Some(branch) = branch_of(root) {
            lines.push(format!("On {branch}"));
        }
        lines.push("Click to open it here (Ctrl+R: all of them)".into());
        Some((*area, lines))
    }

    /// Runs a tape menu action.
    pub(super) fn tape_action(&mut self, action: crate::menu::TapeAction) {
        use crate::menu::TapeAction;
        let Some(root) = self.menu_tape.take() else {
            return;
        };
        match action {
            TapeAction::Open => self.open_folder(root),
            TapeAction::CopyPath => {
                let text = crate::fileops::without_verbatim(&root)
                    .display()
                    .to_string();
                self.clipboard.copy(crate::clipboard::Clip {
                    text: text.clone(),
                    linewise: false,
                });
                self.message = Some(format!("Copied {text}"));
            }
            TapeAction::Remove => {
                let removed = self
                    .state_dir
                    .as_deref()
                    .map(|dir| session::forget(dir, &root));
                match removed {
                    Some(Ok(())) => {
                        self.welcome_recent.retain(|r| r.root != root);
                        self.message =
                            Some(format!("Removed {} from Recently Opened", tilde(&root)));
                    }
                    Some(Err(err)) => {
                        self.message = Some(format!("Could not remove it: {err}"));
                    }
                    None => {}
                }
            }
        }
    }

    /// Clicking a tape opens its folder.
    pub(super) fn press_tape(&mut self, at: ratatui::layout::Position) -> bool {
        let Some((_, root)) = self.view.tapes.iter().find(|(r, _)| r.contains(at)) else {
            return false;
        };
        self.open_folder(root.clone());
        true
    }

    /// Other folders with a session, most recent first.
    pub fn recent_folders(&self) -> Vec<Recent> {
        self.state_dir
            .as_deref()
            .map(|dir| session::recent_folders(dir, self.workspace.root()))
            .unwrap_or_default()
    }

    /// Ctrl+R: recent folders in Quick Open.
    pub(super) fn pick_recent_folder(&mut self) {
        let folders = self.recent_folders();
        if folders.is_empty() {
            self.message = Some("Open Recent: no other folders yet".into());
            return;
        }
        let items = folders
            .iter()
            .map(|recent| quick::Item {
                label: recent
                    .root
                    .file_name()
                    .map_or_else(|| tilde(&recent.root), |n| n.to_string_lossy().into_owned()),
                label_hits: Vec::new(),
                description: format!(
                    "{} · {}",
                    recent.root.parent().map_or_else(String::new, tilde),
                    left_ago(recent)
                ),
                description_hits: Vec::new(),
                key: String::new(),
                target: quick::Target::Folder(recent.root.clone()),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, "Open Recent", items));
    }

    /// Restarts the app in `folder`. With unsaved changes, asks twice.
    pub fn open_folder(&mut self, folder: PathBuf) {
        if folder == self.workspace.root() {
            self.message = Some("That folder is open".into());
            return;
        }
        if !folder.is_dir() {
            self.message = Some(format!("{} is not there anymore", tilde(&folder)));
            return;
        }
        let revisions: Vec<u64> = self
            .workspace
            .docs()
            .iter()
            .map(|ed| ed.buffer.revision())
            .collect();
        let armed = (folder, revisions);
        if self.workspace.any_dirty() && self.open_armed.as_ref() != Some(&armed) {
            self.message =
                Some("Unsaved changes! Open the folder again to leave them anyway".into());
            self.open_armed = Some(armed);
            return;
        }
        let (folder, _) = armed;
        self.reopen = Some(folder);
        self.should_quit = true;
    }
}
