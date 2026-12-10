//! Platform folders for state (sessions) and config (settings, keybindings).

use std::{env, path::PathBuf};

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

pub fn home() -> Option<PathBuf> {
    var("HOME").or_else(|| var("USERPROFILE"))
}

/// `$XDG_STATE_HOME/vcrust` or `~/.local/state/vcrust`; macOS
/// `~/Library/Application Support/vcrust`; Windows `%LOCALAPPDATA%\vcrust`.
pub fn state_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_STATE_HOME").or_else(|| home().map(|home| home.join(".local/state")))
    };
    base.map(|base| base.join("vcrust"))
}

/// `$XDG_CONFIG_HOME/vcrust` or `~/.config/vcrust`; macOS
/// `~/Library/Application Support/vcrust`; Windows `%APPDATA%\vcrust`.
pub fn config_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| home().map(|home| home.join(".config")))
    };
    base.map(|base| base.join("vcrust"))
}

/// Writes via a temporary file renamed over `path`; a symlink's target, so
/// the link stays.
pub fn write_atomically(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, contents)?;
    std::fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn atomic_writes_keep_symlinks() {
        let dir = std::env::temp_dir().join(format!("vcrust-atomic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (target, link) = (dir.join("target.json"), dir.join("link.json"));
        std::fs::write(&target, "{}").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        super::write_atomically(&link, b"{ \"a\": 1 }").unwrap();
        assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "{ \"a\": 1 }");
        super::write_atomically(&dir.join("new.json"), b"x").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("new.json")).unwrap(), "x");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
