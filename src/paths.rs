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
#[cfg(not(test))]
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

/// Tests' own, never the user's: a test (the fuzzer above all) opening
/// Keyboard Shortcuts and saving wrote the real `keybindings.json`.
#[cfg(test)]
pub fn config_dir() -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("vcrust-test-config-{}", std::process::id()));
    Some(dir)
}

/// Writes via a temporary file renamed over `path`; a symlink's target, so
/// the link stays. The temporary file is this write's own (by process and
/// count), so two instances writing at once (sessions, settings.json) never
/// rename each other's half-written file into place: the last whole one wins.
pub fn write_atomically(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static WRITES: AtomicU64 = AtomicU64::new(0);
    let path = &std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temp = path.as_os_str().to_owned();
    let count = WRITES.fetch_add(1, Ordering::Relaxed);
    temp.push(format!(".{}.{count}.tmp", std::process::id()));
    let temp = PathBuf::from(temp);
    // Windows: one at a time in this process, whose renames over the same
    // file would otherwise refuse each other.
    #[cfg(windows)]
    let _one = {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ONE.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let written = std::fs::write(&temp, contents).and_then(|()| rename_over(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written
}

/// Renames `from` over `to`. Windows refuses while another instance's write
/// renames over it, or a reader or a virus scanner has either file open
/// ("Access is denied", a sharing violation): tried again for a few seconds.
fn rename_over(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut wait = std::time::Duration::from_millis(1);
    let mut waited = std::time::Duration::ZERO;
    loop {
        match std::fs::rename(from, to) {
            Err(err)
                if cfg!(windows)
                    && matches!(err.raw_os_error(), Some(5 | 32))
                    && waited < std::time::Duration::from_secs(5) =>
            {
                std::thread::sleep(wait);
                waited += wait;
                wait = (wait * 2).min(std::time::Duration::from_millis(50));
            }
            result => return result,
        }
    }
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

    #[test]
    fn writes_at_once_never_mix() {
        let dir = std::env::temp_dir().join(format!("vcrust-atomic-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("session.json");
        // Writers of a long file each, as two instances saving at once (on
        // Windows, taking turns).
        let texts: Vec<String> = (0..4).map(|i| i.to_string().repeat(200_000)).collect();
        std::thread::scope(|scope| {
            for text in &texts {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..20 {
                        super::write_atomically(path, text.as_bytes()).unwrap();
                    }
                });
            }
        });
        // One writer's whole text, and no temporary file left.
        let left = std::fs::read_to_string(&path).unwrap();
        assert!(texts.contains(&left), "a mix of {} bytes", left.len());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
