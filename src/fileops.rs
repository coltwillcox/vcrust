//! The explorer's file operations: new file and folder, rename, move,
//! copy, delete to the trash, and undoing them (Ctrl+Z in the explorer),
//! as VS Code's explorer does.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// How to take an operation back.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    /// Created (a new file or folder, or a copy): to the trash again.
    Remove(PathBuf),
    /// Renamed or moved from `from` to `to`: back.
    Rename { from: PathBuf, to: PathBuf },
    /// Moved to the trash: restored, where the platform can.
    Restore(PathBuf),
}

/// Operations kept for undo.
const KEEP: usize = 50;

#[derive(Default)]
pub struct FileOps {
    undo: Vec<Undo>,
}

/// What an operation changed, for the app to follow: open tabs and the
/// explorer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    Created(PathBuf),
    Moved { from: PathBuf, to: PathBuf },
    Removed(PathBuf),
}

impl FileOps {
    fn record(&mut self, undo: Undo) {
        if self.undo.len() >= KEEP {
            self.undo.remove(0);
        }
        self.undo.push(undo);
    }

    /// A new empty file, its missing folders with it.
    pub fn new_file(&mut self, path: &Path) -> io::Result<Done> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        self.record(Undo::Remove(path.to_path_buf()));
        Ok(Done::Created(path.to_path_buf()))
    }

    pub fn new_folder(&mut self, path: &Path) -> io::Result<Done> {
        if path.exists() {
            return Err(already_exists(path));
        }
        fs::create_dir_all(path)?;
        self.record(Undo::Remove(path.to_path_buf()));
        Ok(Done::Created(path.to_path_buf()))
    }

    /// Renames or moves `from` to `to`, which must not exist (a change of
    /// case only is a rename of the same file).
    pub fn rename(&mut self, from: &Path, to: &Path) -> io::Result<Done> {
        if to.starts_with(from) && to != from {
            return Err(io::Error::other("cannot move a folder into itself"));
        }
        if to != from && is_taken(to, from) {
            return Err(already_exists(to));
        }
        if let Some(parent) = to.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(from, to)?;
        self.record(Undo::Rename {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        });
        Ok(Done::Moved {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
        })
    }

    /// Moves `from` into the folder `dir`, keeping its name.
    pub fn move_into(&mut self, from: &Path, dir: &Path) -> io::Result<Done> {
        let name = from
            .file_name()
            .ok_or_else(|| io::Error::other("no name"))?;
        self.rename(from, &dir.join(name))
    }

    /// Copies `from` (a folder with all it holds) into the folder `dir`;
    /// where its name is taken, as `name copy.ext`, `name copy 2.ext`.
    pub fn copy_into(&mut self, from: &Path, dir: &Path) -> io::Result<Done> {
        if dir.starts_with(from) {
            return Err(io::Error::other("cannot copy a folder into itself"));
        }
        let name = from
            .file_name()
            .ok_or_else(|| io::Error::other("no name"))?
            .to_string_lossy();
        let to = free_name(dir, &name, from.is_dir());
        if let Err(err) = copy_all(from, &to) {
            // Not half a copy left behind.
            let _ = remove_all(&to);
            return Err(err);
        }
        self.record(Undo::Remove(to.clone()));
        Ok(Done::Created(to))
    }

    /// To the trash (the Recycle Bin on Windows).
    pub fn trash(&mut self, path: &Path) -> io::Result<Done> {
        trash::delete(path).map_err(io::Error::other)?;
        self.record(Undo::Restore(path.to_path_buf()));
        Ok(Done::Removed(path.to_path_buf()))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Takes the last operation back. `Ok(None)` when there is none; on
    /// failure it stays, to try again.
    pub fn undo(&mut self) -> io::Result<Option<Done>> {
        let Some(undo) = self.undo.last() else {
            return Ok(None);
        };
        let done = match undo {
            Undo::Remove(path) => {
                trash::delete(path).map_err(io::Error::other)?;
                Done::Removed(path.clone())
            }
            Undo::Rename { from, to } => {
                if is_taken(from, to) {
                    return Err(already_exists(from));
                }
                fs::rename(to, from)?;
                Done::Moved {
                    from: to.clone(),
                    to: from.clone(),
                }
            }
            Undo::Restore(path) => {
                restore(path)?;
                Done::Created(path.clone())
            }
        };
        self.undo.pop();
        Ok(Some(done))
    }
}

fn already_exists(path: &Path) -> io::Error {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{name} already exists"),
    )
}

fn same_name_ignoring_case(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Whether `path` is a file other than `own`. Only a change of case apart,
/// they are the same file where names ignore case (Windows, macOS), where
/// the folder lists `own`'s name only; where names keep case it may list
/// both, and `path` is another file.
fn is_taken(path: &Path, own: &Path) -> bool {
    if !path.exists() {
        return false;
    }
    if !same_name_ignoring_case(path, own) {
        return true;
    }
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return true;
    };
    match fs::read_dir(dir) {
        Ok(entries) => entries.flatten().any(|entry| entry.file_name() == name),
        Err(_) => true,
    }
}

/// A name in `dir` not taken yet: `name`, then `stem copy.ext`, then
/// `stem copy 2.ext` and on, as VS Code names a pasted copy.
fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let candidate = dir.join(name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if dot > 0 && !is_dir => (&name[..dot], &name[dot..]),
        _ => (name, ""),
    };
    (1..)
        .map(|n| match n {
            1 => dir.join(format!("{stem} copy{ext}")),
            n => dir.join(format!("{stem} copy {n}{ext}")),
        })
        .find(|path| !path.exists())
        .unwrap_or(candidate)
}

/// Copies a file, or a folder with all it holds. Links are copied as
/// links, never followed: one to a folder above would copy it into itself
/// on and on.
fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_symlink() {
        copy_link(from, to)
    } else if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_all(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        fs::copy(from, to).map(|_| ())
    }
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(windows)]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::fs::{FileTypeExt, symlink_dir, symlink_file};
    let target = fs::read_link(from)?;
    if fs::symlink_metadata(from)?.file_type().is_symlink_dir() {
        symlink_dir(target, to)
    } else {
        symlink_file(target, to)
    }
}

#[cfg(not(any(unix, windows)))]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to).map(|_| ())
}

/// Deletes a file, a link or a folder with all it holds (links in it
/// deleted, not followed).
fn remove_all(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Brings `path` back from the trash: the item deleted from there last.
#[cfg(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
))]
fn restore(path: &Path) -> io::Result<()> {
    let items = trash::os_limited::list().map_err(io::Error::other)?;
    let item = items
        .into_iter()
        // The explorer's paths are canonical, on Windows verbatim
        // (`\\?\C:\x`); the Recycle Bin keeps them plain (`C:\x`).
        .filter(|item| without_verbatim(&item.original_path()) == without_verbatim(path))
        .max_by_key(|item| item.time_deleted)
        .ok_or_else(|| io::Error::other("it is no longer in the trash"))?;
    trash::os_limited::restore_all([item]).map_err(io::Error::other)
}

/// `path` without Windows' verbatim prefix: `\\?\C:\x` as `C:\x`,
/// `\\?\UNC\server\share` as `\\server\share`.
pub fn without_verbatim(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(rest),
        },
        None => path.to_path_buf(),
    }
}

/// The macOS Trash cannot be read back through its API: Finder's Put Back
/// restores it.
#[cfg(not(any(
    target_os = "windows",
    all(
        unix,
        not(target_os = "macos"),
        not(target_os = "ios"),
        not(target_os = "android")
    )
)))]
fn restore(_path: &Path) -> io::Result<()> {
    Err(io::Error::other("restore it from the Trash with Put Back"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("vcrust-fileops-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_renames_and_undoes() {
        let dir = scratch("rename");
        let mut ops = FileOps::default();
        let file = dir.join("a/b.txt");
        ops.new_file(&file).unwrap();
        assert!(file.is_file(), "with its folder");
        assert!(ops.new_file(&file).is_err(), "not over a file");
        let moved = dir.join("c.txt");
        ops.rename(&file, &moved).unwrap();
        assert!(moved.is_file() && !file.exists());
        ops.undo().unwrap();
        assert!(file.is_file() && !moved.exists(), "renamed back");
        assert!(ops.rename(&dir.join("a"), &dir.join("a/inner")).is_err());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_undo_that_fails_can_be_tried_again() {
        let dir = scratch("undo-again");
        let mut ops = FileOps::default();
        let (file, moved) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&file, "a").unwrap();
        ops.rename(&file, &moved).unwrap();
        // Moved on by another program: the rename back fails.
        let away = dir.join("away.txt");
        fs::rename(&moved, &away).unwrap();
        assert!(ops.undo().is_err());
        assert!(ops.can_undo(), "kept");
        fs::rename(&away, &moved).unwrap();
        assert!(ops.undo().unwrap().is_some());
        assert!(file.is_file() && !ops.can_undo());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_change_of_case_never_renames_over_another_file() {
        let dir = scratch("case");
        let mut ops = FileOps::default();
        let (lower, upper) = (dir.join("a.txt"), dir.join("A.txt"));
        fs::write(&lower, "lower").unwrap();
        // A case-sensitive file system (Linux), where both can exist.
        if fs::write(&upper, "UPPER").is_ok() && fs::read_dir(&dir).unwrap().count() == 2 {
            assert!(ops.rename(&lower, &upper).is_err());
            assert_eq!(fs::read_to_string(&upper).unwrap(), "UPPER");
            fs::remove_file(&upper).unwrap();
            // Undo does not rename over a file that took the old name.
            ops.rename(&lower, &upper).unwrap();
            fs::write(&lower, "new").unwrap();
            assert!(ops.undo().is_err());
            assert_eq!(fs::read_to_string(&lower).unwrap(), "new");
            assert_eq!(fs::read_to_string(&upper).unwrap(), "lower");
        } else {
            // One file under either name: a change of case is a rename.
            fs::write(&lower, "lower").unwrap();
            ops.rename(&lower, &upper).unwrap();
            let names: Vec<_> = fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .collect();
            assert_eq!(names, ["A.txt"]);
            ops.undo().unwrap();
            let names: Vec<_> = fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name())
                .collect();
            assert_eq!(names, ["a.txt"]);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verbatim_paths_match_plain_ones() {
        let plain = |text: &str| without_verbatim(Path::new(text));
        assert_eq!(plain(r"\\?\C:\code\a.rs"), plain(r"C:\code\a.rs"));
        assert_eq!(
            plain(r"\\?\UNC\server\share\a"),
            PathBuf::from(r"\\server\share\a")
        );
        assert_eq!(plain("/home/me/a.rs"), PathBuf::from("/home/me/a.rs"));
    }

    #[test]
    fn copies_take_a_free_name() {
        let dir = scratch("copy");
        let mut ops = FileOps::default();
        fs::write(dir.join("x.rs"), "fn x() {}").unwrap();
        fs::create_dir(dir.join("d")).unwrap();
        fs::write(dir.join("d/y"), "y").unwrap();
        let first = ops.copy_into(&dir.join("x.rs"), &dir).unwrap();
        let second = ops.copy_into(&dir.join("x.rs"), &dir).unwrap();
        assert_eq!(first, Done::Created(dir.join("x copy.rs")));
        assert_eq!(second, Done::Created(dir.join("x copy 2.rs")));
        ops.copy_into(&dir.join("d"), &dir).unwrap();
        assert_eq!(fs::read_to_string(dir.join("d copy/y")).unwrap(), "y");
        assert!(ops.copy_into(&dir.join("d"), &dir.join("d")).is_err());
        assert_eq!(free_name(&dir, ".env", false), dir.join(".env"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn copies_keep_links_and_leave_nothing_when_they_fail() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = scratch("links");
        let mut ops = FileOps::default();
        let d = dir.join("d");
        fs::create_dir(&d).unwrap();
        fs::write(d.join("f"), "f").unwrap();
        symlink("..", d.join("up")).unwrap();
        symlink("f", d.join("lnk")).unwrap();
        ops.copy_into(&d, &dir).unwrap();
        let copy = dir.join("d copy");
        assert_eq!(fs::read_link(copy.join("up")).unwrap(), Path::new(".."));
        assert_eq!(fs::read_link(copy.join("lnk")).unwrap(), Path::new("f"));
        assert_eq!(fs::read_to_string(copy.join("f")).unwrap(), "f");

        // An unreadable file fails the copy: nothing of it stays.
        let locked = d.join("locked");
        fs::write(&locked, "x").unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
        if fs::read(&locked).is_err() {
            assert!(ops.copy_into(&d, &dir).is_err());
            assert!(!dir.join("d copy 2").exists());
        }
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o644)).unwrap();
        fs::remove_dir_all(&dir).unwrap();
    }
}
