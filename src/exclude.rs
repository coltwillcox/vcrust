//! `files.exclude`, as VS Code's: glob patterns, from the workspace's
//! folder, of files and folders the explorer, Quick Open and search leave
//! out (a folder left out takes what is in it along). `*` stays within a
//! name, `**` goes through folders, `{a,b}` is either.

use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};
use serde_json::{Map, Value};

/// VS Code's default `files.exclude`.
pub const DEFAULTS: &[&str] = &[
    "**/.git",
    "**/.svn",
    "**/.hg",
    "**/CVS",
    "**/.DS_Store",
    "**/Thumbs.db",
];

/// The default patterns, each on.
pub fn defaults() -> Map<String, Value> {
    DEFAULTS
        .iter()
        .map(|pattern| (pattern.to_string(), Value::Bool(true)))
        .collect()
}

/// The patterns of `files.exclude` that are on: `true` (VS Code's `when`
/// conditions on siblings are not followed: they stay out of force).
pub fn patterns(map: &Map<String, Value>) -> Vec<&str> {
    map.iter()
        .filter(|(_, on)| on.as_bool() == Some(true))
        .map(|(pattern, _)| pattern.as_str())
        .collect()
}

/// What is left out under a folder.
#[derive(Clone, Debug)]
pub struct Exclude {
    root: PathBuf,
    set: GlobSet,
}

impl Exclude {
    /// The patterns in force, from `root`.
    pub fn new(root: &Path) -> Self {
        Self::of(root, &patterns(&crate::settings::current().files_exclude))
    }

    /// `patterns` from `root`; one that is not a glob is passed over.
    pub fn of(root: &Path, patterns: &[&str]) -> Self {
        let mut set = GlobSetBuilder::new();
        for pattern in patterns {
            let pattern = pattern.trim_start_matches("./");
            if let Ok(glob) = GlobBuilder::new(pattern).literal_separator(true).build() {
                set.add(glob);
            }
        }
        Self {
            root: root.to_path_buf(),
            set: set.build().unwrap_or_else(|_| GlobSet::empty()),
        }
    }

    /// Whether `path`, under the root, is left out.
    pub fn excludes(&self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        let relative: Vec<String> = relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        !relative.is_empty() && self.set.is_match(relative.join("/"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_match_from_the_root_as_vs_code_globs() {
        let root = Path::new("/w");
        let exclude = Exclude::of(
            root,
            &["**/.git", "build", "**/*.pyc", "docs/*.tmp", "{a,b}.log"],
        );
        let excluded = |path: &str| exclude.excludes(&root.join(path));
        assert!(excluded(".git"));
        assert!(excluded("sub/deep/.git"));
        assert!(excluded("build"), "at the root");
        assert!(!excluded("sub/build"), "only there");
        assert!(excluded("x.pyc") && excluded("a/b/x.pyc"));
        assert!(excluded("docs/a.tmp"));
        assert!(!excluded("docs/sub/a.tmp"), "* stays within a name");
        assert!(excluded("a.log") && excluded("b.log") && !excluded("c.log"));
        assert!(!excluded("src/main.rs"));
        assert!(!exclude.excludes(Path::new("/elsewhere/.git")));
    }

    #[test]
    fn only_patterns_set_true_are_in_force() {
        let mut map = defaults();
        map.insert("**/.git".into(), Value::Bool(false));
        map.insert("*.ts".into(), serde_json::json!({"when": "$(basename).js"}));
        let on = patterns(&map);
        assert!(!on.contains(&"**/.git"));
        assert!(!on.contains(&"*.ts"));
        assert!(on.contains(&"**/.hg"));
    }
}
