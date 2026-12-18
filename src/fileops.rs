//! Explorer file operations (new, rename, move, copy, trash) and their undo.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// How to undo an operation.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Undo {
    /// Created: trash it.
    Remove(PathBuf),
    /// Renamed: rename back.
    Rename { from: PathBuf, to: PathBuf },
    /// Trashed: restore where supported.
    Restore(PathBuf),
}

/// Undo depth.
const KEEP: usize = 50;

#[derive(Default)]
pub struct FileOps {
    undo: Vec<Undo>,
}

/// What changed, so tabs and explorer can follow.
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

    /// Creates an empty file and missing folders.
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
        if present(path) {
            return Err(already_exists(path));
        }
        fs::create_dir_all(path)?;
        self.record(Undo::Remove(path.to_path_buf()));
        Ok(Done::Created(path.to_path_buf()))
    }

    /// Renames or moves to `to`, which must not exist (case-only renames
    /// allowed).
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

    /// Moves `from` into `dir`.
    pub fn move_into(&mut self, from: &Path, dir: &Path) -> io::Result<Done> {
        let name = from
            .file_name()
            .ok_or_else(|| io::Error::other("no name"))?;
        self.rename(from, &dir.join(name))
    }

    /// Copies `from` (recursively) into `dir`, as `name copy.ext`, `name copy
    /// 2.ext` if taken.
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
            // No partial copies.
            let _ = remove_all(&to);
            return Err(err);
        }
        self.record(Undo::Remove(to.clone()));
        Ok(Done::Created(to))
    }

    /// Moves to the trash.
    pub fn trash(&mut self, path: &Path) -> io::Result<Done> {
        trash::delete(path).map_err(io::Error::other)?;
        self.record(Undo::Restore(path.to_path_buf()));
        Ok(Done::Removed(path.to_path_buf()))
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Undoes the last operation. `Ok(None)` if none; kept on failure for
    /// retry.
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

/// Whether `path` is a file other than `own`. On case-insensitive systems a
/// case-only difference is the same file (the folder lists only `own`).
fn is_taken(path: &Path, own: &Path) -> bool {
    if !present(path) {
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

/// Whether anything is at `path`, a link to nothing too (`exists` follows
/// links: renaming onto a dangling one would replace it).
fn present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// A free name in `dir`: `name`, `stem copy.ext`, `stem copy 2.ext`...
fn free_name(dir: &Path, name: &str, is_dir: bool) -> PathBuf {
    let candidate = dir.join(name);
    if !present(&candidate) {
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
        .find(|path| !present(path))
        .unwrap_or(candidate)
}

/// Copies recursively. Links are copied, not followed, to avoid copying into
/// itself.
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

/// Deletes recursively, without following links.
fn remove_all(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

/// Restores `path` from the trash (its latest deletion).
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
        // Explorer paths are verbatim on Windows (`\\?\C:\x`); the Recycle
        // Bin's aren't.
        .filter(|item| without_verbatim(&item.original_path()) == without_verbatim(path))
        .max_by_key(|item| item.time_deleted)
        .ok_or_else(|| io::Error::other("it is no longer in the trash"))?;
    trash::os_limited::restore_all([item]).map_err(io::Error::other)
}

/// Strips `\\?\` (`\\?\UNC\` becomes `\\`).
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

/// macOS Trash can't be read back; use Finder's Put Back.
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

    /// A link to nothing is there: not renamed over, nor copied onto.
    #[cfg(unix)]
    #[test]
    fn dangling_links_take_their_names() {
        let dir = scratch("dangling");
        let mut ops = FileOps::default();
        let file = dir.join("a.txt");
        fs::write(&file, "a").unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(dir.join("nowhere"), &link).unwrap();
        assert!(ops.rename(&file, &link).is_err());
        assert!(file.is_file() && fs::symlink_metadata(&link).is_ok());
        assert!(ops.new_folder(&link).is_err());
        let other = dir.join("other");
        fs::create_dir(&other).unwrap();
        std::os::unix::fs::symlink(dir.join("nowhere"), other.join("a.txt")).unwrap();
        ops.copy_into(&file, &other).unwrap();
        assert!(other.join("a copy.txt").is_file());
        assert!(
            !dir.join("nowhere").exists(),
            "not written through the link"
        );
        fs::remove_dir_all(&dir).unwrap();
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
        // Moved by another program: undo fails.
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
        // Case-sensitive file system.
        if fs::write(&upper, "UPPER").is_ok() && fs::read_dir(&dir).unwrap().count() == 2 {
            assert!(ops.rename(&lower, &upper).is_err());
            assert_eq!(fs::read_to_string(&upper).unwrap(), "UPPER");
            fs::remove_file(&upper).unwrap();
            // Undo won't overwrite a file at the old name.
            ops.rename(&lower, &upper).unwrap();
            fs::write(&lower, "new").unwrap();
            assert!(ops.undo().is_err());
            assert_eq!(fs::read_to_string(&lower).unwrap(), "new");
            assert_eq!(fs::read_to_string(&upper).unwrap(), "lower");
        } else {
            // Case-only change of the same file.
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

        // A failed copy leaves nothing.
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
