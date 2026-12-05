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

fn file_for(root: &Path) -> Option<PathBuf> {
    let hash = fnv1a(root.as_os_str().to_string_lossy().as_bytes());
    paths::state_dir().map(|dir| dir.join("sessions").join(format!("{hash:016x}.json")))
}

impl Session {
    /// The session last left in `root`, if any (and readable).
    pub fn load(root: &Path) -> Option<Self> {
        let text = fs::read_to_string(file_for(root)?).ok()?;
        let session: Self = serde_json::from_str(&text).ok()?;
        (session.root == root).then_some(session)
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = file_for(&self.root)
            .ok_or_else(|| std::io::Error::other("no state directory (HOME is not set)"))?;
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        paths::write_atomically(&path, json.as_bytes())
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
}
