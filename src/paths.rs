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

/// Writes via a temporary file renamed over `path`.
pub fn write_atomically(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, contents)?;
    std::fs::rename(&temp, path)
}
