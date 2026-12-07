//! Session restore: the workspace's tabs, cursors and scroll positions, the
//! sidebar and the open folders, as they were left, kept per folder in the
//! platform's state directory (`sessions/<hash>.json`).

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use crate::paths;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    /// The folder, to tell sessions apart should two hashes meet.
    pub root: PathBuf,
    pub groups: Vec<GroupState>,
    pub focused: usize,
    pub stacked: bool,
    pub sidebar_visible: bool,
    pub sidebar_width: u16,
    /// `explorer`, `search` or `scm`.
    pub sidebar_view: String,
    /// The explorer's open folders.
    pub expanded: Vec<PathBuf>,
    /// Files opened, the most recent first, for Quick Open.
    pub recent: Vec<PathBuf>,
    /// Whether the Outline follows the cursor (none: it does).
    pub outline_follow_cursor: Option<bool>,
    /// How the Outline sorts: `position` (none too), `name` or `category`.
    pub outline_sort: String,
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
}

/// FNV-1a: a hash that stays the same from one build to the next.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &b| {
        (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The file of `root`'s session in the state directory `dir`.
fn file_in(dir: &Path, root: &Path) -> PathBuf {
    let hash = fnv1a(root.as_os_str().to_string_lossy().as_bytes());
    dir.join("sessions").join(format!("{hash:016x}.json"))
}

/// A folder worked in before: where it is, and when it was left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recent {
    pub root: PathBuf,
    pub left: std::time::SystemTime,
    /// The tabs it was left with.
    pub tabs: usize,
}

/// The folders with a session in the state directory `dir`, the last left
/// first: those that are still there, but `except`.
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

/// Forgets `root`'s session in the state directory `dir`: it is no
/// longer a recent folder, and opens as new.
pub fn forget(dir: &Path, root: &Path) -> std::io::Result<()> {
    fs::remove_file(file_in(dir, root))
}

impl Session {
    /// The session last left in `root`, if any (and readable).
    pub fn load(root: &Path) -> Option<Self> {
        Self::load_from(&paths::state_dir()?, root)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = paths::state_dir()
            .ok_or_else(|| std::io::Error::other("no state directory (HOME is not set)"))?;
        self.save_to(&dir)
    }

    fn load_from(dir: &Path, root: &Path) -> Option<Self> {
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

        // A file under another folder's name (two hashes met) is not it.
        let other = file_in(&dir, Path::new("/work/b"));
        fs::copy(file_in(&dir, Path::new("/work/a")), &other).unwrap();
        assert_eq!(Session::load_from(&dir, Path::new("/work/b")), None);
        // Nor is a file that is not a session.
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
        // `a` left last.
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
