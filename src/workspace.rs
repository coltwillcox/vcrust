//! The open folder and its documents, in tab order.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    buffer::Buffer,
    diff::DiffKind,
    editor::{Editor, ViewState},
};

mod groups;
#[cfg(test)]
mod tests;
mod views;

/// A group's saved tabs (file and view each) and active index.
pub type GroupLayout = (Vec<SavedTab>, Option<usize>);

/// A tab as the session keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SavedTab {
    /// A file and its view.
    File(PathBuf, ViewState),
    /// The Settings editor.
    Settings,
}

/// Max editor groups.
pub const MAX_GROUPS: usize = 4;
/// Closed tabs kept for Reopen Closed Editor.
const CLOSED_KEPT: usize = 20;

/// Tab content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Content {
    /// A document, or its git diff with `diff`.
    Doc { doc: usize, diff: Option<DiffKind> },
    /// The (single) Settings editor.
    Settings,
    /// A commit's file change, by index into the commit diffs.
    Commit(usize),
    /// A Markdown document's preview: read-only, following its edits.
    Markdown(usize),
}

/// Where a dragged tab lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabDrop {
    /// Into `group`'s tabs, before tab `index` (the count: after the last).
    Tabs { group: usize, index: usize },
    /// A new group before or `after` `group`, side by side or `stacked`.
    Split {
        group: usize,
        after: bool,
        stacked: bool,
    },
}

/// A commit diff tab's file and commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitTab {
    pub path: PathBuf,
    pub commit: gix::ObjectId,
}

/// A tab, with the group's own view of its document.
#[derive(Clone, Debug)]
struct Tab {
    content: Content,
    view: Option<ViewState>,
    /// Last activation time; closing the active tab activates the most recent.
    activated: u64,
    /// A preview tab, replaced by the next preview until kept.
    preview: bool,
    /// A Markdown preview's first row shown.
    scroll: usize,
}

impl Tab {
    fn new(content: Content) -> Self {
        Self {
            content,
            view: None,
            activated: 0,
            preview: false,
            scroll: 0,
        }
    }

    /// Its document, as a document or a diff: what editing keys reach.
    fn doc(&self) -> Option<usize> {
        match self.content {
            Content::Doc { doc, .. } => Some(doc),
            Content::Settings | Content::Commit(_) | Content::Markdown(_) => None,
        }
    }

    /// The document it shows, a preview's included: what keeps it open.
    fn shown_doc(&self) -> Option<usize> {
        match self.content {
            Content::Doc { doc, .. } | Content::Markdown(doc) => Some(doc),
            Content::Settings | Content::Commit(_) => None,
        }
    }

    fn diff(&self) -> Option<DiffKind> {
        match self.content {
            Content::Doc { diff, .. } => diff,
            // Commit diffs: see [`Workspace::tab_diff`].
            Content::Settings | Content::Commit(_) | Content::Markdown(_) => None,
        }
    }

    /// Shows `doc` as a document, not a diff.
    fn is_doc(&self, doc: usize) -> bool {
        self.content == Content::Doc { doc, diff: None }
    }
}

/// An editor group: tabs and the active one.
#[derive(Clone, Debug, Default)]
struct Group {
    tabs: Vec<Tab>,
    active: Option<usize>,
}

pub struct Workspace {
    root: PathBuf,
    /// Open documents, once each, shared across groups.
    docs: Vec<Editor>,
    groups: Vec<Group>,
    focused: usize,
    /// Groups stack vertically.
    stacked: bool,
    clock: u64,
    /// Commit diff tabs' files and commits, deduplicated.
    commit_tabs: Vec<CommitTab>,
    /// Closed file tabs and their views, the last closed last.
    closed: Vec<(PathBuf, ViewState)>,
}

impl Workspace {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            docs: Vec::new(),
            groups: vec![Group::default()],
            focused: 0,
            stacked: false,
            clock: 0,
            commit_tabs: Vec::new(),
            closed: Vec::new(),
        }
    }

    /// Folder name for the title bar and sidebar.
    pub fn root_name(&self) -> String {
        match self.root.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            // A filesystem root (`/`, `C:\`); hide Windows' `\\?\` prefix.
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

    /// Open documents, unordered.
    pub fn docs(&self) -> &[Editor] {
        &self.docs
    }

    pub fn docs_mut(&mut self) -> &mut [Editor] {
        &mut self.docs
    }

    // ── Groups ──────────────────────────────────────────────────────────

    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    pub fn focused_group(&self) -> usize {
        self.focused
    }

    pub fn stacked(&self) -> bool {
        self.stacked
    }

    /// A group's tab documents, in order; `None` for Settings.
    pub fn group_tabs(&self, group: usize) -> Vec<Option<usize>> {
        self.groups
            .get(group)
            .map_or_else(Vec::new, |g| g.tabs.iter().map(Tab::doc).collect())
    }

    /// A group's active tab.
    pub fn group_active(&self, group: usize) -> Option<usize> {
        self.groups.get(group)?.active
    }

    /// Documents shown: each group's active tab's.
    pub fn shown_docs(&self) -> Vec<usize> {
        self.groups
            .iter()
            .filter_map(|g| g.tabs.get(g.active?)?.doc())
            .collect()
    }

    /// Documents in a tab of their own that no group shows, each with the
    /// first line its tabs would show (the furthest down, if several): their
    /// saved views, a restored session's too.
    pub fn hidden_docs(&self) -> Vec<(usize, usize)> {
        let shown = self.shown_docs();
        let mut hidden: Vec<(usize, usize)> = Vec::new();
        for tab in self.groups.iter().flat_map(|g| &g.tabs) {
            let Some(doc) = tab
                .doc()
                .filter(|&doc| tab.is_doc(doc) && !shown.contains(&doc))
            else {
                continue;
            };
            let top = tab
                .view
                .map_or_else(|| self.docs[doc].scroll_line(), |view| view.scroll().0);
            match hidden.iter_mut().find(|(d, _)| *d == doc) {
                Some((_, furthest)) => *furthest = (*furthest).max(top),
                None => hidden.push((doc, top)),
            }
        }
        hidden
    }

    pub fn group_editor(&self, group: usize) -> Option<&Editor> {
        let g = self.groups.get(group)?;
        Some(&self.docs[g.tabs[g.active?].doc()?])
    }

    // ── The focused group's tabs ────────────────────────────────────────

    /// Focused group's active tab.
    pub fn active_index(&self) -> Option<usize> {
        self.groups[self.focused].active
    }

    pub fn tab_count(&self) -> usize {
        self.groups[self.focused].tabs.len()
    }

    /// A focused group tab's document.
    pub fn tab_doc(&self, tab: usize) -> Option<&Editor> {
        let tab = self.groups[self.focused].tabs.get(tab)?;
        Some(&self.docs[tab.doc()?])
    }

    /// Whether another tab shows this tab's document, so closing keeps it open.
    pub fn tab_shared(&self, tab: usize) -> bool {
        let Some(doc) = self.groups[self.focused].tabs.get(tab).and_then(Tab::doc) else {
            return false;
        };
        self.groups
            .iter()
            .flat_map(|g| &g.tabs)
            .filter(|t| t.doc() == Some(doc))
            .count()
            > 1
    }

    pub fn activate(&mut self, tab: usize) {
        if tab < self.groups[self.focused].tabs.len() {
            self.leave();
            self.groups[self.focused].active = Some(tab);
            self.enter();
        }
    }

    /// Shows `doc`: its tab in the focused group, else another group's
    /// (focusing it), else a new tab.
    pub fn activate_doc(&mut self, doc: usize) {
        let is_doc = |t: &Tab| t.is_doc(doc);
        if let Some(tab) = self.groups[self.focused].tabs.iter().position(is_doc) {
            return self.activate(tab);
        }
        for group in 0..self.groups.len() {
            if let Some(tab) = self.groups[group].tabs.iter().position(is_doc) {
                self.focus_group(group);
                return self.activate(tab);
            }
        }
        self.add_tab(Content::Doc { doc, diff: None });
    }

    /// `path`'s document, opening it if needed.
    fn doc_for(&mut self, path: &Path) -> io::Result<usize> {
        let path = &fs::canonicalize(path).or_else(|_| std::path::absolute(path))?;
        if let Some(doc) = self
            .docs
            .iter()
            .position(|doc| doc.buffer.path().is_some_and(|p| same_file(p, path)))
        {
            return Ok(doc);
        }
        self.docs.push(Editor::new(Buffer::open(path)?));
        Ok(self.docs.len() - 1)
    }

    /// Adds and activates a tab at the end of the focused group.
    fn add_tab(&mut self, content: Content) {
        self.leave();
        let g = &mut self.groups[self.focused];
        g.tabs.push(Tab::new(content));
        g.active = Some(g.tabs.len() - 1);
        self.enter();
        self.keep_to_limit();
    }

    /// `workbench.editor.limit`: past it, closes the focused group's least
    /// recently used tabs, never the active one or one with unsaved changes.
    fn keep_to_limit(&mut self) {
        let settings = crate::settings::current();
        if !settings.editor_limit {
            return;
        }
        loop {
            let g = &self.groups[self.focused];
            if g.tabs.len() <= settings.editor_limit_value {
                return;
            }
            let dirty = |tab: &Tab| {
                tab.doc()
                    .is_some_and(|doc| self.docs[doc].buffer.is_dirty())
            };
            let oldest = (0..g.tabs.len())
                .filter(|&i| g.active != Some(i) && !dirty(&g.tabs[i]))
                .min_by_key(|&i| g.tabs[i].activated);
            match oldest {
                Some(tab) => self.close(tab),
                None => return,
            }
        }
    }

    /// Opens or switches to `path` in the focused group (keeping a preview).
    /// Files open elsewhere share the document. Paths are absolute, matching
    /// the explorer.
    pub fn open(&mut self, path: &Path) -> io::Result<()> {
        let doc = self.doc_for(path)?;
        match self.groups[self.focused]
            .tabs
            .iter()
            .position(|t| t.is_doc(doc))
        {
            Some(tab) => {
                self.groups[self.focused].tabs[tab].preview = false;
                self.activate(tab);
            }
            None => self.add_tab(Content::Doc { doc, diff: None }),
        }
        Ok(())
    }

    /// Opens `path` in the next group, creating one if the focused is last and
    /// room allows. Focus follows.
    pub fn open_beside(&mut self, path: &Path) -> io::Result<()> {
        // Read first, so a failure leaves no empty group.
        self.doc_for(path)?;
        let next = self.focused + 1;
        if next < self.groups.len() {
            self.focus_group(next);
        } else if self.groups[self.focused].active.is_some() && self.groups.len() < MAX_GROUPS {
            self.leave();
            self.groups.insert(
                next,
                Group {
                    tabs: Vec::new(),
                    active: None,
                },
            );
            self.focused = next;
        }
        self.open(path)
    }

    /// Opens `path` as a preview, replacing the focused group's preview tab
    /// (closing its document if unshown). Existing tabs are just activated.
    pub fn open_preview(&mut self, path: &Path) -> io::Result<()> {
        // Edited previews are kept, never closed.
        self.keep_edited();
        let doc = self.doc_for(path)?;
        let g = &self.groups[self.focused];
        if let Some(tab) = g.tabs.iter().position(|t| t.is_doc(doc)) {
            self.activate(tab);
            return Ok(());
        }
        let Some(tab) = g.tabs.iter().position(|t| t.preview) else {
            self.add_tab(Content::Doc { doc, diff: None });
            let g = &mut self.groups[self.focused];
            if let Some(active) = g.active {
                g.tabs[active].preview = true;
            }
            return Ok(());
        };
        self.leave();
        let g = &mut self.groups[self.focused];
        let old = g.tabs[tab].doc();
        g.tabs[tab] = Tab {
            preview: true,
            ..Tab::new(Content::Doc { doc, diff: None })
        };
        g.active = Some(tab);
        if let Some(old) = old {
            self.close_doc_if_unshown(old);
        }
        self.enter();
        Ok(())
    }

    /// Whether a tab is a preview.
    pub fn tab_preview(&self, group: usize, tab: usize) -> bool {
        self.groups
            .get(group)
            .and_then(|g| g.tabs.get(tab))
            .is_some_and(|t| t.preview)
    }

    /// Pins a focused group tab.
    pub fn keep(&mut self, tab: usize) {
        if let Some(t) = self.groups[self.focused].tabs.get_mut(tab) {
            t.preview = false;
        }
    }

    /// Moves the views groups keep of documents (other than the focused
    /// group's) with the edits made since.
    fn follow_view_edits(&mut self) {
        for (doc, ed) in self.docs.iter_mut().enumerate() {
            let edits = ed.take_view_edits();
            if edits.is_empty() {
                continue;
            }
            for tab in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
                if tab.doc() == Some(doc)
                    && let Some(view) = &mut tab.view
                {
                    view.follow_edits(&edits);
                }
            }
        }
    }

    /// Pins previews whose documents were edited.
    pub fn keep_edited(&mut self) {
        let docs = &self.docs;
        for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
            if t.preview && t.doc().is_some_and(|doc| docs[doc].buffer.is_dirty()) {
                t.preview = false;
            }
        }
    }

    /// Opens `Untitled-N` with the lowest free N.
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
        self.add_tab(Content::Doc {
            doc: self.docs.len() - 1,
            diff: None,
        });
    }

    /// Resolves `typed` against the root.
    pub fn resolve(&self, typed: &str) -> PathBuf {
        let path =
            std::path::absolute(self.root.join(typed)).unwrap_or_else(|_| self.root.join(typed));
        fs::canonicalize(&path).unwrap_or(path)
    }

    /// Saves the active document to `path`. Fails if another document has that
    /// file.
    pub fn save_active_as(&mut self, path: PathBuf) -> io::Result<()> {
        let Some(active) = self.active_doc() else {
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

    /// Closes a focused group tab; the document closes with its last tab,
    /// discarding changes. The most recent tab becomes active; an empty group
    /// closes unless it's the only one.
    pub fn close(&mut self, tab: usize) {
        let focused = self.focused;
        if tab >= self.groups[focused].tabs.len() {
            return;
        }
        self.leave();
        // A file's tab (not a diff or preview of it) is kept to reopen.
        let removed = &self.groups[focused].tabs[tab];
        if let Content::Doc { doc, diff: None } = removed.content
            && let Some(path) = self.docs[doc].buffer.path()
        {
            let view = removed.view.unwrap_or_else(|| ViewState::at(0, 0, 0, 0));
            self.closed.retain(|(p, _)| p != path);
            self.closed.push((path.to_path_buf(), view));
            if self.closed.len() > CLOSED_KEPT {
                self.closed.remove(0);
            }
        }
        let g = &mut self.groups[focused];
        let closed = g.tabs.remove(tab).shown_doc();
        g.active = match g.active {
            Some(active) if active == tab => (0..g.tabs.len()).max_by_key(|&i| g.tabs[i].activated),
            Some(active) if active > tab => Some(active - 1),
            other => other,
        };
        if g.tabs.is_empty() && self.groups.len() > 1 {
            self.groups.remove(focused);
            self.focused = focused.saturating_sub(1).min(self.groups.len() - 1);
        }
        if let Some(doc) = closed {
            self.close_doc_if_unshown(doc);
        }
        self.enter();
    }

    /// Ctrl+Shift+T: reopens the last closed file tab still on disk, at its
    /// cursor and scroll. Returns its path.
    pub fn reopen_closed(&mut self) -> Option<PathBuf> {
        while let Some((path, view)) = self.closed.pop() {
            if !path.is_file() || self.open(&path).is_err() {
                continue;
            }
            if let Some(ed) = self.active_mut() {
                ed.restore_view(view);
            }
            return Some(path);
        }
        None
    }

    /// Files moved or were deleted: closed tabs follow them, or go (`moved`
    /// returns a file's new path, `None` if gone).
    pub fn follow_closed(&mut self, moved: impl Fn(&Path) -> Option<PathBuf>) {
        self.closed = std::mem::take(&mut self.closed)
            .into_iter()
            .filter_map(|(path, view)| Some((moved(&path)?, view)))
            .collect();
    }

    /// Closes `doc` if no tab shows it.
    fn close_doc_if_unshown(&mut self, doc: usize) {
        let shown = self
            .groups
            .iter()
            .flat_map(|g| &g.tabs)
            .any(|t| t.shown_doc() == Some(doc));
        if shown {
            return;
        }
        self.docs.remove(doc);
        for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
            if let Content::Doc { doc: other, .. } | Content::Markdown(other) = &mut t.content
                && *other > doc
            {
                *other -= 1;
            }
        }
    }

    fn active_doc(&self) -> Option<usize> {
        let g = &self.groups[self.focused];
        g.tabs[g.active?].doc()
    }

    pub fn active(&self) -> Option<&Editor> {
        self.active_doc().map(|i| &self.docs[i])
    }

    pub fn active_mut(&mut self) -> Option<&mut Editor> {
        self.active_doc().map(|i| &mut self.docs[i])
    }

    /// Activates the next or previous tab, wrapping.
    pub fn cycle(&mut self, delta: isize) {
        if let Some(i) = self.active_index() {
            let len = self.tab_count() as isize;
            self.activate((i as isize + delta).rem_euclid(len) as usize);
        }
    }

    pub fn any_dirty(&self) -> bool {
        self.docs.iter().any(|doc| doc.buffer.is_dirty())
    }
}

/// Whether two paths are the same file, comparing paths if either doesn't
/// exist.
fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
