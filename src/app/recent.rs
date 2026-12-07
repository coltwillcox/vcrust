//! Other folders worked in before, as VS Code's File: Open Recent
//! (`Ctrl+R`): each opens in place of this one, VCRust starting over in it
//! (`main` builds the app again, the terminal staying as it is).

use std::{
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use super::App;
use crate::{
    quick::{self, QuickOpen},
    session::{self, Recent},
};

/// `path`, with the home folder as `~`.
pub fn tilde(path: &Path) -> String {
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

impl App {
    /// The other folders with a session, the last left first.
    pub fn recent_folders(&self) -> Vec<Recent> {
        self.state_dir
            .as_deref()
            .map(|dir| session::recent_folders(dir, self.workspace.root()))
            .unwrap_or_default()
    }

    /// Ctrl+R: the folders to open, in Quick Open.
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

    /// Opens `folder` in place of this one: VCRust ends here and starts
    /// over there. With unsaved changes, only when asked twice.
    pub fn open_folder(&mut self, folder: PathBuf) {
        if folder == self.workspace.root() {
            self.message = Some("That folder is open".into());
            return;
        }
        if !folder.is_dir() {
            self.message = Some(format!("{} is not there anymore", tilde(&folder)));
            return;
        }
        if self.workspace.any_dirty() && self.open_armed.as_ref() != Some(&folder) {
            self.message =
                Some("Unsaved changes! Open the folder again to leave them anyway".into());
            self.open_armed = Some(folder);
            return;
        }
        self.reopen = Some(folder);
        self.should_quit = true;
    }
}
