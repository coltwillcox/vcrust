//! The open folder and the documents open in it.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{buffer::Buffer, editor::Editor};

pub struct Workspace {
    root: PathBuf,
    docs: Vec<Editor>,
    active: Option<usize>,
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            docs: Vec::new(),
            active: None,
        }
    }

    /// Folder name shown in the title bar and sidebar.
    pub fn root_name(&self) -> String {
        match self.root.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            // A filesystem root such as `/` or `C:\`. On Windows the root
            // was canonicalized to a verbatim path (`\\?\C:\`): hide that.
            None => {
                let path = self.root.display().to_string();
                path.strip_prefix(r"\\?\")
                    .map(str::to_owned)
                    .unwrap_or(path)
            }
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Opens `path`, or switches to it if it is already open. Opened
    /// documents go to the end (VS Code's `openPositioning: last`). Paths
    /// are stored absolute, so the explorer can find them in its tree.
    pub fn open(&mut self, path: &Path) -> io::Result<()> {
        let path = &fs::canonicalize(path).or_else(|_| std::path::absolute(path))?;
        if let Some(i) = self
            .docs
            .iter()
            .position(|doc| doc.buffer.path().is_some_and(|p| same_file(p, path)))
        {
            self.active = Some(i);
            return Ok(());
        }
        self.docs.push(Editor::new(Buffer::open(path)?));
        self.active = Some(self.docs.len() - 1);
        Ok(())
    }

    pub fn active(&self) -> Option<&Editor> {
        self.active.map(|i| &self.docs[i])
    }

    pub fn active_mut(&mut self) -> Option<&mut Editor> {
        self.active.map(|i| &mut self.docs[i])
    }

    /// Activates the next (`delta > 0`) or previous document, wrapping.
    pub fn cycle(&mut self, delta: isize) {
        if let Some(i) = self.active {
            let len = self.docs.len() as isize;
            self.active = Some((i as isize + delta).rem_euclid(len) as usize);
        }
    }

    pub fn any_dirty(&self) -> bool {
        self.docs.iter().any(|doc| doc.buffer.is_dirty())
    }
}

/// Whether two paths name the same file. Falls back to comparing the paths
/// themselves when either does not exist yet.
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vcrust-ws-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn open_reuses_existing_document_and_cycles() {
        let dir = temp_dir("open");
        fs::write(dir.join("a.txt"), "a").unwrap();
        fs::write(dir.join("b.txt"), "b").unwrap();

        let mut ws = Workspace::new(dir.clone());
        assert!(ws.active().is_none());
        ws.open(&dir.join("a.txt")).unwrap();
        ws.open(&dir.join("b.txt")).unwrap();
        assert_eq!(ws.active().unwrap().buffer.name(), "b.txt");

        // Same file through a different path: no new document.
        ws.open(&dir.join(".").join("a.txt")).unwrap();
        assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");
        assert_eq!(ws.docs.len(), 2);

        ws.cycle(-1);
        assert_eq!(ws.active().unwrap().buffer.name(), "b.txt");
        ws.cycle(1);
        assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");

        fs::remove_dir_all(&dir).unwrap();
    }
}
