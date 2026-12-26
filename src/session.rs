//! Session restore: tabs, cursors, scroll, sidebar and folded views, saved
//! per folder as `sessions/<hash>.json` in the state dir.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// Guards against hash collisions.
    pub root: PathBuf,
    pub groups: Vec<GroupState>,
    pub focused: usize,
    pub stacked: bool,
    pub sidebar_visible: bool,
    pub sidebar_width: u16,
    /// The panel shown, and on Problems rather than the terminal.
    pub panel_visible: bool,
    pub panel_problems: bool,
    /// Its dragged height (0: a third).
    pub panel_height: u16,
    /// Shells' working folders, reopened as fresh shells, and the active one.
    pub terminals: Vec<PathBuf>,
    pub terminal_active: usize,
    /// `explorer`, `search` or `scm`.
    pub sidebar_view: String,
    /// Expanded explorer folders.
    pub expanded: Vec<PathBuf>,
    /// Opened files, most recent first.
    pub recent: Vec<PathBuf>,
    /// Commands run from the palette, most recent first, by VS Code id.
    pub recent_commands: Vec<String>,
    /// `None` means yes.
    pub outline_follow_cursor: Option<bool>,
    /// `position` (or empty), `name` or `category`.
    pub outline_sort: String,
    /// The Source Control Graph is folded to its heading.
    pub graph_collapsed: bool,
    /// Its dragged height, heading included (0: by its commits).
    pub graph_height: u16,
    /// Source Control sections folded to their heading, by title.
    pub scm_folded: Vec<String>,
    /// Problems view severities shown: errors, warnings, infos (`None`: all).
    pub problem_severities: Option<[bool; 3]>,
    /// Diffs show inline rather than side by side.
    pub diff_inline: bool,
    /// The find widget's case, whole word and regex toggles.
    pub find_options: crate::find::Options,
    /// The Search view's.
    pub search_options: crate::find::Options,
    /// Bookmarked lines by file.
    pub bookmarks: std::collections::BTreeMap<PathBuf, Vec<usize>>,
    /// Breakpoints by file.
    pub breakpoints: std::collections::BTreeMap<PathBuf, Vec<crate::editor::Breakpoint>>,
    /// Run and Debug's watch expressions.
    pub watches: Vec<String>,
    /// Exception entries turned on or off, by id.
    pub exceptions: std::collections::BTreeMap<String, bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupState {
    pub tabs: Vec<TabState>,
    pub active: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TabState {
    pub path: PathBuf,
    pub line: usize,
    pub col: usize,
    pub scroll_line: usize,
    pub scroll_col: usize,
    /// The Settings editor rather than a file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub settings: bool,
}

/// FNV-1a: stable across builds.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// `root`'s session file in `dir`.
fn file_in(dir: &Path, root: &Path) -> PathBuf {
    let hash = fnv1a(root.as_os_str().to_string_lossy().as_bytes());
    dir.join("sessions").join(format!("{hash:016x}.json"))
}

/// A previously opened folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub root: PathBuf,
    pub left: std::time::SystemTime,
    /// Open tabs.
    pub tabs: usize,
}

/// Existing folders with a session in `dir`, most recent first, except
/// `except`.
pub fn recent_folders(dir: &Path, except: &Path) -> Vec<Recent> {
    let Ok(entries) = fs::read_dir(dir.join("sessions")) else {
        return Vec::new();
    };
    let mut folders: Vec<Recent> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "json"))
        .filter_map(|entry| {
            let left = entry.metadata().ok()?.modified().ok()?;
            let text = fs::read_to_string(entry.path()).ok()?;
            let session: Session = serde_json::from_str(&text).ok()?;
            Some(Recent {
                tabs: session.groups.iter().map(|g| g.tabs.len()).sum(),
                root: session.root,
                left,
            })
        })
        .filter(|recent| recent.root != except && recent.root.is_dir())
        .collect();
    folders.sort_by(|a, b| b.left.cmp(&a.left).then_with(|| a.root.cmp(&b.root)));
    folders
}

/// Deletes `root`'s session.
pub fn forget(dir: &Path, root: &Path) -> std::io::Result<()> {
    fs::remove_file(file_in(dir, root))
}

impl Session {
    /// `root`'s saved session, if readable.
    pub fn load(root: &Path) -> Option<Self> {
        Self::load_from(&paths::state_dir()?, root)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = paths::state_dir()
            .ok_or_else(|| std::io::Error::other("no state directory (HOME is not set)"))?;
        self.save_to(&dir)
    }

    pub fn load_from(dir: &Path, root: &Path) -> Option<Self> {
        let text = fs::read_to_string(file_in(dir, root)).ok()?;
        let session: Self = serde_json::from_str(&text).ok()?;
        (session.root == root).then_some(session)
    }

    pub fn save_to(&self, dir: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        paths::write_atomically(&file_in(dir, &self.root), json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_back_what_it_wrote_and_fills_in_what_is_missing() {
        let session = Session {
            root: PathBuf::from("/w"),
            groups: vec![GroupState {
                tabs: vec![TabState {
                    path: PathBuf::from("/w/a.rs"),
                    line: 3,
                    ..TabState::default()
                }],
                active: Some(0),
            }],
            sidebar_view: "explorer".into(),
            ..Session::default()
        };
        let json = serde_json::to_string(&session).unwrap();
        assert_eq!(serde_json::from_str::<Session>(&json).unwrap(), session);
        let old: Session = serde_json::from_str(r#"{"root": "/w", "focused": 1}"#).unwrap();
        assert_eq!((old.focused, old.groups.len()), (1, 0));
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn saves_to_a_file_per_folder_and_loads_it_back() {
        let dir = std::env::temp_dir().join(format!("vcrust-session-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let session = Session {
            root: PathBuf::from("/work/a"),
            sidebar_visible: true,
            recent: vec![PathBuf::from("/work/a/main.rs")],
            ..Session::default()
        };
        session.save_to(&dir).unwrap();
        assert_eq!(
            Session::load_from(&dir, Path::new("/work/a")),
            Some(session)
        );
        assert_eq!(Session::load_from(&dir, Path::new("/work/b")), None);

        // A colliding file for another folder doesn't count.
        let other = file_in(&dir, Path::new("/work/b"));
        fs::copy(file_in(&dir, Path::new("/work/a")), &other).unwrap();
        assert_eq!(Session::load_from(&dir, Path::new("/work/b")), None);
        // Nor does a non-session file.
        fs::write(&other, "not json").unwrap();
        assert_eq!(Session::load_from(&dir, Path::new("/work/b")), None);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn recent_folders_are_those_still_there_the_last_left_first() {
        let dir = std::env::temp_dir().join(format!("vcrust-recent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let folder = |name: &str| {
            let path = dir.join(name);
            fs::create_dir_all(&path).unwrap();
            path
        };
        let (a, b, here) = (folder("a"), folder("b"), folder("here"));
        for root in [&a, &b, &here, &dir.join("gone")] {
            Session {
                root: root.clone(),
                ..Session::default()
            }
            .save_to(&dir)
            .unwrap();
        }
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        fs::File::options()
            .write(true)
            .open(file_in(&dir, &a))
            .unwrap()
            .set_modified(later)
            .unwrap();
        let roots: Vec<PathBuf> = recent_folders(&dir, &here)
            .into_iter()
            .map(|r| r.root)
            .collect();
        assert_eq!(roots, [a, b]);
        assert_eq!(recent_folders(&dir.join("none"), &here), []);
        fs::remove_dir_all(&dir).unwrap();
    }
}
