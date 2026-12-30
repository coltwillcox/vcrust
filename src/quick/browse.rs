//! Open File (Ctrl+O) and Open Folder (Ctrl+K Ctrl+O): the disk browsed in
//! Quick Open, as VS Code's simple file dialog. The input is a path: its last
//! name filters the folder before it, listed below.

use std::{
    fs,
    path::{Component, MAIN_SEPARATOR, Path, PathBuf},
};

use super::{Item, QuickOpen, Target, is_separator, score_path};
use crate::{app::tilde, field::Field};

pub(super) struct Browse {
    /// Picks a folder; only folders are listed then.
    folders: bool,
    /// The folder listed, and its entries or why it can't be read.
    listed: Option<(PathBuf, Result<Vec<Entry>, String>)>,
}

struct Entry {
    name: String,
    path: PathBuf,
    is_dir: bool,
}

impl QuickOpen {
    /// Browses from `folder` for a file, or with `folders` for a folder.
    pub fn browse(root: &Path, folder: &Path, folders: bool) -> Self {
        let mut quick = Self::new(root, "", Vec::new(), Vec::new());
        quick.browse = Some(Browse {
            folders,
            listed: None,
        });
        quick.enter(folder);
        quick
    }

    /// The browser's title.
    pub fn browse_title(&self) -> Option<&'static str> {
        self.browse.as_ref().map(|browse| match browse.folders {
            true => "Open Folder",
            false => "Open File",
        })
    }

    /// The folder being browsed.
    pub fn browsed_folder(&self) -> Option<&Path> {
        let (folder, _) = self.browse.as_ref()?.listed.as_ref()?;
        Some(folder)
    }

    /// Why the folder can't be read.
    pub fn browse_error(&self) -> Option<&str> {
        let (_, entries) = self.browse.as_ref()?.listed.as_ref()?;
        entries.as_ref().err().map(String::as_str)
    }

    /// Lists `folder`; going up, with the folder left selected.
    pub fn enter(&mut self, folder: &Path) {
        let left = self
            .browsed_folder()
            .filter(|left| left.parent() == Some(folder))
            .map(Path::to_path_buf);
        self.field = Field::new(with_separator(tilde(folder)));
        self.update();
        let left = left.and_then(|left| {
            self.items
                .iter()
                .position(|item| matches!(&item.target, Target::Directory(path) if *path == left))
        });
        if let Some(left) = left {
            self.selected = left;
        }
    }

    /// Tab: goes into the selected folder, or fills in the file's name.
    pub fn complete_path(&mut self) {
        match self.selected_item().map(|item| item.target.clone()) {
            Some(Target::Directory(folder)) => self.enter(&folder),
            Some(Target::File(file)) => {
                self.field = Field::new(tilde(&file));
                self.update();
            }
            _ => {}
        }
    }

    /// Pastes text; a whole path takes the place of the one there.
    pub fn paste(&mut self, text: &str) {
        if self.browse.is_some() {
            let text = text.trim().lines().next().unwrap_or_default();
            let whole = Path::new(text).is_absolute() || text == "~" || text.starts_with("~/");
            if whole {
                self.field = Field::default();
            }
            self.field.insert(text);
        } else {
            self.field.insert(text);
        }
        self.update();
    }

    /// The typed path's folder, and the name after it.
    fn typed_path(&self) -> (PathBuf, String) {
        let text = &self.field.text;
        let home = crate::paths::home();
        if text == "~"
            && let Some(home) = home
        {
            return (home, String::new());
        }
        let split = text.rfind(is_separator).map_or(0, |i| i + 1);
        let (folder, name) = text.split_at(split);
        let folder = match (folder.strip_prefix('~'), home) {
            (Some(rest), Some(home)) if rest.starts_with(is_separator) => {
                home.join(rest.trim_start_matches(is_separator))
            }
            _ => self.root.join(folder),
        };
        (without_dots(&folder), name.to_string())
    }

    /// The folder's entries matching the name typed: exact, then starting with
    /// it, then fuzzy. Without a name all but hidden ones, folders first,
    /// under the folder itself (to open) and its parent.
    pub(super) fn update_browse(&mut self) {
        if self.field.cursor == self.field.text.chars().count()
            && let Some(at) = restart(&self.field.text)
        {
            self.field = Field::new(&self.field.text[at..]);
        }
        let (folder, name) = self.typed_path();
        let Some(browse) = &mut self.browse else {
            return;
        };
        if browse.listed.as_ref().is_none_or(|(at, _)| *at != folder) {
            let entries = read_folder(&folder).map_err(|err| err.to_string());
            browse.listed = Some((folder.clone(), entries));
        }
        let entries = match &browse.listed {
            Some((_, Ok(entries))) => entries.as_slice(),
            _ => &[],
        };
        let readable = matches!(&browse.listed, Some((_, Ok(_))));
        let shown = entries.iter().filter(|entry| {
            (entry.is_dir || !browse.folders)
                && (name.starts_with('.') || !entry.name.starts_with('.'))
        });

        let mut items = Vec::new();
        if name.is_empty() {
            if browse.folders && readable {
                items.push(row(
                    "Open this folder".into(),
                    tilde(&folder),
                    Target::Folder(folder.clone()),
                ));
            }
            if let Some(parent) = folder.parent() {
                items.push(row(
                    "..".into(),
                    tilde(parent),
                    Target::Directory(parent.to_path_buf()),
                ));
            }
            // A file to pick comes before the way up.
            self.selected = usize::from(!browse.folders && !items.is_empty());
            items.extend(shown.map(|entry| entry.item(Vec::new())));
            self.selected = self.selected.min(items.len().saturating_sub(1));
        } else {
            let query: String = name.chars().filter(|c| !c.is_whitespace()).collect();
            let lower = name.to_lowercase();
            let mut scored: Vec<_> = shown
                .filter_map(|entry| {
                    let (score, hits) = score_path(&query, &entry.name)?;
                    let starts = entry.name.to_lowercase().starts_with(&lower);
                    Some(((entry.name == name, starts, score), entry.item(hits)))
                })
                .collect();
            scored.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
            items.extend(scored.into_iter().map(|(_, item)| item));
        }
        self.items = items;
    }
}

impl Entry {
    fn item(&self, label_hits: Vec<usize>) -> Item {
        let (label, target) = match self.is_dir {
            true => (
                format!("{}{MAIN_SEPARATOR}", self.name),
                Target::Directory(self.path.clone()),
            ),
            false => (self.name.clone(), Target::File(self.path.clone())),
        };
        Item {
            label_hits,
            ..row(label, String::new(), target)
        }
    }
}

fn row(label: String, description: String, target: Target) -> Item {
    Item {
        label,
        label_hits: Vec::new(),
        description,
        description_hits: Vec::new(),
        key: String::new(),
        target,
    }
}

/// Folders and files (links followed; no sockets, pipes or devices), folders
/// first, by name.
fn read_folder(folder: &Path) -> std::io::Result<Vec<Entry>> {
    let mut entries: Vec<Entry> = fs::read_dir(folder)?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let mut kind = entry.file_type().ok()?;
            if kind.is_symlink() {
                kind = fs::metadata(&path).ok()?.file_type();
            }
            (kind.is_dir() || kind.is_file()).then(|| Entry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path,
                is_dir: kind.is_dir(),
            })
        })
        .collect();
    entries.sort_by_cached_key(|e| (!e.is_dir, e.name.to_lowercase(), e.name.clone()));
    Ok(entries)
}

fn with_separator(mut path: String) -> String {
    if !path.ends_with(is_separator) {
        path.push(MAIN_SEPARATOR);
    }
    path
}

/// `path` with its `.` and `..` resolved by name.
fn without_dots(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// Where a new path starts after another: `/` or `~/` typed right after a
/// separator (`~/code//etc`, `/usr/~/notes`).
fn restart(text: &str) -> Option<usize> {
    let root = match cfg!(windows) {
        true => None,
        false => text.rfind("//"),
    };
    let home = text
        .rmatch_indices("~/")
        .map(|(at, _)| at)
        .find(|&at| text[..at].ends_with(is_separator));
    root.map(|at| at + 1).max(home)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(quick: &QuickOpen) -> Vec<String> {
        let label = |item: &Item| item.label.replace(MAIN_SEPARATOR, "/");
        quick.items.iter().map(label).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vcrust-browse-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/deep")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();
        for file in ["Zed.txt", "a.rs", "main.rs", "src/lib.rs", ".hidden"] {
            fs::write(dir.join(file), "").unwrap();
        }
        dir
    }

    #[test]
    fn files_are_listed_filtered_and_completed() {
        let dir = scratch("files");
        let mut quick = QuickOpen::browse(&dir, &dir, false);
        assert_eq!(labels(&quick), ["..", "src/", "a.rs", "main.rs", "Zed.txt"]);
        assert_eq!(quick.selected, 1, "not the way up");

        // The name filters, the best first; hidden ones only after a dot.
        quick.paste("m");
        assert_eq!(labels(&quick), ["main.rs"]);
        quick.field.backspace();
        quick.paste(".");
        assert_eq!(labels(&quick)[..2], [".git/", ".hidden"]);
        quick.field.backspace();
        quick.paste("zzz");
        assert!(quick.items.is_empty());
        assert_eq!(quick.browse_error(), None);

        // Tab goes into a folder and fills in a file's name.
        quick.enter(&dir);
        quick.complete_path();
        assert_eq!(quick.browsed_folder(), Some(dir.join("src").as_path()));
        assert_eq!(labels(&quick), ["..", "deep/", "lib.rs"]);
        quick.paste("li");
        quick.complete_path();
        assert!(quick.field.text.ends_with("lib.rs"));
        assert_eq!(labels(&quick), ["lib.rs"]);

        // Up again, on the folder left.
        quick.enter(&dir);
        assert_eq!(
            quick
                .selected_item()
                .unwrap()
                .label
                .trim_end_matches(is_separator),
            "src"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folders_list_only_folders_and_themselves() {
        let dir = scratch("folders");
        let mut quick = QuickOpen::browse(&dir, &dir, true);
        assert_eq!(labels(&quick), ["Open this folder", "..", "src/"]);
        assert_eq!(
            quick.selected_item().unwrap().target,
            Target::Folder(dir.clone())
        );
        quick.paste("src/../src/");
        assert_eq!(quick.browsed_folder(), Some(dir.join("src").as_path()));
        // One that isn't there: said, and not offered.
        quick.paste("gone/");
        assert!(quick.browse_error().is_some());
        assert_eq!(labels(&quick), [".."]);
        // A whole path pasted takes the place of the one there.
        quick.paste(&format!("{}\n", dir.display()));
        assert_eq!(quick.field.text, dir.display().to_string());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_new_path_starts_after_a_separator() {
        assert_eq!(restart("~/code"), None);
        assert_eq!(restart("/usr/lib/"), None);
        assert_eq!(restart("/usr/~/"), Some(5));
        assert_eq!(restart("/usr/a~/"), None);
        if cfg!(unix) {
            assert_eq!(restart("~/code//"), Some(7));
            assert_eq!(restart("~/code//etc"), Some(7));
        }
    }
}
