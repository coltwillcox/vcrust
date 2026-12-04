//! The open folder and the documents open in it, in tab order.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{buffer::Buffer, editor::Editor};

pub struct Workspace {
    root: PathBuf,
    docs: Vec<Editor>,
    /// When each document was last activated, by `clock`: closing the active
    /// tab activates the most recently used one (VS Code's
    /// `workbench.editor.focusRecentEditorAfterClose`).
    activated: Vec<u64>,
    clock: u64,
    active: Option<usize>,
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            docs: Vec::new(),
            activated: Vec::new(),
            clock: 0,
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

    pub fn docs(&self) -> &[Editor] {
        &self.docs
    }

    pub fn docs_mut(&mut self) -> &mut [Editor] {
        &mut self.docs
    }

    pub fn active_index(&self) -> Option<usize> {
        self.active
    }

    pub fn activate(&mut self, index: usize) {
        if index < self.docs.len() {
            self.clock += 1;
            self.activated[index] = self.clock;
            self.active = Some(index);
        }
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
            self.activate(i);
            return Ok(());
        }
        self.docs.push(Editor::new(Buffer::open(path)?));
        self.activated.push(0);
        self.activate(self.docs.len() - 1);
        Ok(())
    }

    /// Opens a new untitled document, numbered with the lowest number no
    /// open one has (`Untitled-1`, as VS Code numbers them).
    pub fn new_untitled(&mut self) {
        let number = (1..)
            .find(|&n| {
                !self
                    .docs
                    .iter()
                    .any(|doc| doc.buffer.untitled_number() == Some(n))
            })
            .unwrap_or(1);
        self.docs.push(Editor::new(Buffer::untitled(number)));
        self.activated.push(0);
        self.activate(self.docs.len() - 1);
    }

    /// Where `typed` points: relative paths are in the root.
    pub fn resolve(&self, typed: &str) -> PathBuf {
        let path =
            std::path::absolute(self.root.join(typed)).unwrap_or_else(|_| self.root.join(typed));
        fs::canonicalize(&path).unwrap_or(path)
    }

    /// Saves the active document to `path`. Fails when another tab has
    /// that file open.
    pub fn save_active_as(&mut self, path: PathBuf) -> io::Result<()> {
        let Some(active) = self.active else {
            return Ok(());
        };
        let taken =
            self.docs.iter().enumerate().any(|(i, doc)| {
                i != active && doc.buffer.path().is_some_and(|p| same_file(p, &path))
            });
        if taken {
            return Err(io::Error::other("that file is open in another tab"));
        }
        self.docs[active].save_as(path)
    }

    /// Closes a document, discarding unsaved changes. Closing the active one
    /// activates the most recently used of the rest.
    pub fn close(&mut self, index: usize) {
        if index >= self.docs.len() {
            return;
        }
        self.docs.remove(index);
        self.activated.remove(index);
        self.active = match self.active {
            Some(active) if active == index => {
                (0..self.docs.len()).max_by_key(|&i| self.activated[i])
            }
            Some(active) if active > index => Some(active - 1),
            other => other,
        };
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
            self.activate((i as isize + delta).rem_euclid(len) as usize);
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

    #[test]
    fn close_activates_most_recently_used() {
        let dir = temp_dir("close");
        for name in ["a", "b", "c", "d"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let mut ws = Workspace::new(dir.clone());
        for name in ["a", "b", "c", "d"] {
            ws.open(&dir.join(name)).unwrap();
        }
        let active = |ws: &Workspace| ws.active().unwrap().buffer.name();

        ws.activate(1); // b
        ws.activate(3); // d
        ws.close(3);
        assert_eq!(active(&ws), "b", "b was used before d");

        ws.close(0); // a, in the background
        assert_eq!(active(&ws), "b", "closing another tab keeps the active one");
        assert_eq!(ws.active_index(), Some(0));

        ws.close(0);
        assert_eq!(active(&ws), "c");
        ws.close(0);
        assert!(ws.active().is_none());
        ws.close(0); // nothing left: no panic

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn untitled_documents_and_save_as() {
        let dir = temp_dir("untitled");
        let mut ws = Workspace::new(dir.clone());
        ws.new_untitled();
        ws.new_untitled();
        assert_eq!(ws.active().unwrap().buffer.name(), "Untitled-2");
        ws.close(0);
        ws.new_untitled();
        assert_eq!(
            ws.active().unwrap().buffer.name(),
            "Untitled-1",
            "the lowest free number"
        );

        ws.active_mut().unwrap().insert_char('x');
        let path = ws.resolve("sub/new.rs");
        ws.save_active_as(path.clone()).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "x",
            "folders made as needed"
        );
        let ed = ws.active().unwrap();
        assert_eq!(
            (ed.buffer.name(), ed.buffer.is_dirty()),
            ("new.rs".into(), false)
        );
        assert_eq!(
            ed.highlighter().syntax_name(),
            Some("Rust"),
            "the new name's language"
        );

        ws.activate(0);
        assert!(ws.save_active_as(path).is_err(), "open in the other tab");

        fs::remove_dir_all(&dir).unwrap();
    }
}
