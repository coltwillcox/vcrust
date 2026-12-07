//! The open folder and the documents open in it, in tab order.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::{
    buffer::Buffer,
    diff::DiffKind,
    editor::{Editor, ViewState},
};

/// A group's tabs as a session keeps them: each file and its view, and the
/// active one.
pub type GroupLayout = (Vec<(PathBuf, ViewState)>, Option<usize>);

/// The most editor groups side by side (or stacked).
pub const MAX_GROUPS: usize = 4;

/// What a tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Content {
    /// A document, or with `diff` the document compared with git.
    Doc { doc: usize, diff: Option<DiffKind> },
    /// The Settings editor: one in the workspace.
    Settings,
    /// A file as a commit changed it, by its index in the commit diffs.
    Commit(usize),
}

/// A commit diff tab's file and commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitTab {
    pub path: PathBuf,
    pub commit: gix::ObjectId,
}

/// A tab: what it shows in a group, with the group's own view of a
/// document (kept while another tab or group has the focus).
#[derive(Clone, Debug)]
struct Tab {
    content: Content,
    view: Option<ViewState>,
    /// When it was last activated, by the workspace's clock: closing the
    /// active tab activates the most recently used one (VS Code's
    /// `workbench.editor.focusRecentEditorAfterClose`).
    activated: u64,
    /// A preview tab (`workbench.editor.enablePreview`): the next file
    /// opened as a preview takes its place, until it is kept.
    preview: bool,
}

impl Tab {
    fn new(content: Content) -> Self {
        Self {
            content,
            view: None,
            activated: 0,
            preview: false,
        }
    }

    /// Its document, as a document or a diff.
    fn doc(&self) -> Option<usize> {
        match self.content {
            Content::Doc { doc, .. } => Some(doc),
            Content::Settings | Content::Commit(_) => None,
        }
    }

    fn diff(&self) -> Option<DiffKind> {
        match self.content {
            Content::Doc { diff, .. } => diff,
            // A commit's: [`Workspace::tab_diff`].
            Content::Settings | Content::Commit(_) => None,
        }
    }

    /// Whether it shows `doc` as a document, not a diff.
    fn is_doc(&self, doc: usize) -> bool {
        self.content == Content::Doc { doc, diff: None }
    }
}

/// An editor group: its tabs and the active one, as VS Code's.
#[derive(Clone, Debug, Default)]
struct Group {
    tabs: Vec<Tab>,
    active: Option<usize>,
}

pub struct Workspace {
    root: PathBuf,
    /// Every open document, once each: a file open in two groups is one
    /// document, so edits in one show in the other.
    docs: Vec<Editor>,
    groups: Vec<Group>,
    focused: usize,
    /// Groups stacked top to bottom rather than side by side.
    stacked: bool,
    clock: u64,
    /// The commit diff tabs' files and commits, each once.
    commit_tabs: Vec<CommitTab>,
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

    /// Every open document, in no particular order.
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

    /// The documents of a group's tabs, in tab order; `None` for the
    /// Settings editor's.
    pub fn group_tabs(&self, group: usize) -> Vec<Option<usize>> {
        self.groups
            .get(group)
            .map_or_else(Vec::new, |g| g.tabs.iter().map(Tab::doc).collect())
    }

    /// The active tab of a group.
    pub fn group_active(&self, group: usize) -> Option<usize> {
        self.groups.get(group)?.active
    }

    pub fn group_editor(&self, group: usize) -> Option<&Editor> {
        let g = self.groups.get(group)?;
        Some(&self.docs[g.tabs[g.active?].doc()?])
    }

    /// Whether a group's active tab is the Settings editor.
    pub fn group_shows_settings(&self, group: usize) -> bool {
        self.groups
            .get(group)
            .and_then(|g| g.tabs.get(g.active?))
            .is_some_and(|tab| tab.content == Content::Settings)
    }

    /// Whether the focused group's active tab is the Settings editor.
    pub fn settings_active(&self) -> bool {
        self.group_shows_settings(self.focused)
    }

    /// Shows the Settings editor: its tab wherever it is (focusing its
    /// group), or a new one in the focused group.
    pub fn open_settings(&mut self) {
        for group in 0..self.groups.len() {
            let found = self.groups[group]
                .tabs
                .iter()
                .position(|t| t.content == Content::Settings);
            if let Some(tab) = found {
                self.focus_group(group);
                return self.activate(tab);
            }
        }
        self.add_tab(Content::Settings);
    }

    /// The focused group's active tab keeps its view in its document; the
    /// others in their tabs. Called around every change of either.
    fn leave(&mut self) {
        let g = &mut self.groups[self.focused];
        if let Some(active) = g.active {
            let tab = &mut g.tabs[active];
            if let Some(doc) = tab.doc() {
                tab.view = Some(self.docs[doc].view_state());
            }
        }
    }

    fn enter(&mut self) {
        let g = &mut self.groups[self.focused];
        if let Some(active) = g.active {
            self.clock += 1;
            let tab = &mut g.tabs[active];
            tab.activated = self.clock;
            if let (Some(view), Some(doc)) = (tab.view, tab.doc()) {
                self.docs[doc].restore_view(view);
            }
        }
    }

    pub fn focus_group(&mut self, group: usize) {
        if group < self.groups.len() && group != self.focused {
            self.leave();
            self.focused = group;
            self.enter();
        }
    }

    /// Ctrl+\ (`stacked`: Ctrl+K Ctrl+\): a new group after the focused
    /// one, showing its file as it is, and the focus there. Every group
    /// then lies the way of the last split. The Settings editor, one in
    /// the workspace, is not split.
    pub fn split(&mut self, stacked: bool) -> bool {
        if self.groups.len() >= MAX_GROUPS {
            return false;
        }
        let Some(active) = self.groups[self.focused].active else {
            return false;
        };
        if self.settings_active() {
            return false;
        }
        self.leave();
        let tab = self.groups[self.focused].tabs[active].clone();
        let group = Group {
            tabs: vec![tab],
            active: Some(0),
        };
        self.groups.insert(self.focused + 1, group);
        self.focused += 1;
        self.stacked = stacked;
        self.enter();
        true
    }

    /// Runs `f` on a group's active document as that group shows it: the
    /// focused group's directly, another's with its own cursor and scroll
    /// put in for the while.
    pub fn with_group<R>(&mut self, group: usize, f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
        if group == self.focused {
            return self.active_mut().map(f);
        }
        let g = self.groups.get_mut(group)?;
        let tab = &mut g.tabs[g.active?];
        let ed = &mut self.docs[tab.doc()?];
        let (live, flags) = (ed.view_state(), ed.follow_flags());
        if let Some(view) = tab.view {
            ed.restore_view(view);
        }
        let result = f(ed);
        tab.view = Some(ed.view_state());
        ed.restore_view(live);
        ed.set_follow_flags(flags);
        Some(result)
    }

    /// The groups' tabs (files only: untitled tabs are not kept) and their
    /// views, for the session.
    pub fn layout(&mut self) -> Vec<GroupLayout> {
        self.leave();
        let layout = self
            .groups
            .iter()
            .map(|g| {
                let mut active = None;
                let mut tabs = Vec::new();
                // Diff tabs and the Settings editor are not kept.
                for (i, tab) in g.tabs.iter().enumerate() {
                    let Content::Doc { doc, diff: None } = tab.content else {
                        continue;
                    };
                    let ed = &self.docs[doc];
                    let Some(path) = ed.buffer.path() else {
                        continue;
                    };
                    if g.active == Some(i) {
                        active = Some(tabs.len());
                    }
                    tabs.push((
                        path.to_path_buf(),
                        tab.view.unwrap_or_else(|| ed.view_state()),
                    ));
                }
                let active = active.or((!tabs.is_empty()).then_some(0));
                (tabs, active)
            })
            .collect();
        self.enter();
        layout
    }

    /// Opens a session's groups and tabs, in place of the ones open; files
    /// gone since are left out, and groups left empty.
    pub fn restore_layout(&mut self, layout: Vec<GroupLayout>, focused: usize, stacked: bool) {
        let mut groups = Vec::new();
        let mut focus = 0;
        for (n, (tabs, active)) in layout.into_iter().enumerate() {
            let mut group = Group::default();
            for (i, (path, view)) in tabs.into_iter().enumerate() {
                let found = self
                    .docs
                    .iter()
                    .position(|doc| doc.buffer.path().is_some_and(|p| same_file(p, &path)));
                let doc = match found {
                    Some(doc) => doc,
                    None => match Buffer::open(&path) {
                        Ok(buffer) if path.is_file() => {
                            self.docs.push(Editor::new(buffer));
                            self.docs.len() - 1
                        }
                        _ => continue,
                    },
                };
                if active == Some(i) || group.active.is_none() {
                    group.active = Some(group.tabs.len());
                }
                group.tabs.push(Tab {
                    view: Some(view),
                    ..Tab::new(Content::Doc { doc, diff: None })
                });
            }
            if !group.tabs.is_empty() {
                if n == focused {
                    focus = groups.len();
                }
                groups.push(group);
            }
        }
        if groups.is_empty() {
            return;
        }
        self.groups = groups;
        self.focused = focus.min(self.groups.len() - 1);
        self.stacked = stacked;
        self.enter();
    }

    // ── The focused group's tabs ────────────────────────────────────────

    /// The active tab of the focused group.
    pub fn active_index(&self) -> Option<usize> {
        self.groups[self.focused].active
    }

    pub fn tab_count(&self) -> usize {
        self.groups[self.focused].tabs.len()
    }

    /// The document of a tab of the focused group.
    pub fn tab_doc(&self, tab: usize) -> Option<&Editor> {
        let tab = self.groups[self.focused].tabs.get(tab)?;
        Some(&self.docs[tab.doc()?])
    }

    /// Whether the document of a tab of the focused group has another tab,
    /// here or in another group: closing this one keeps it open.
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

    /// Shows a document: its tab in the focused group, or else in another
    /// group (focusing it), or else a new tab in the focused group.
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

    /// The diff a tab of `group` shows, if it is a diff tab.
    pub fn tab_diff(&self, group: usize, tab: usize) -> Option<DiffKind> {
        let tab = self.groups.get(group)?.tabs.get(tab)?;
        match tab.content {
            Content::Commit(i) => Some(DiffKind::Commit(self.commit_tabs[i].commit)),
            _ => tab.diff(),
        }
    }

    /// The file and commit of a commit diff tab.
    pub fn tab_commit(&self, group: usize, tab: usize) -> Option<&CommitTab> {
        match self.groups.get(group)?.tabs.get(tab)?.content {
            Content::Commit(i) => self.commit_tabs.get(i),
            _ => None,
        }
    }

    /// The file a diff tab active in `group` compares.
    pub fn group_diff_path(&self, group: usize) -> Option<PathBuf> {
        let g = self.groups.get(group)?;
        let active = g.active?;
        if let Some(tab) = self.tab_commit(group, active) {
            return Some(tab.path.clone());
        }
        g.tabs[active].diff()?;
        Some(
            self.docs[g.tabs[active].doc()?]
                .buffer
                .path()?
                .to_path_buf(),
        )
    }

    /// Shows what `commit` changed in `path`: its tab in the focused group,
    /// or a new one.
    pub fn open_commit_diff(&mut self, path: &Path, commit: gix::ObjectId) {
        let tab = CommitTab {
            path: path.to_path_buf(),
            commit,
        };
        let index = match self.commit_tabs.iter().position(|t| *t == tab) {
            Some(i) => i,
            None => {
                self.commit_tabs.push(tab);
                self.commit_tabs.len() - 1
            }
        };
        let content = Content::Commit(index);
        match self.groups[self.focused]
            .tabs
            .iter()
            .position(|t| t.content == content)
        {
            Some(tab) => self.activate(tab),
            None => self.add_tab(content),
        }
    }

    /// The diff the active tab of `group` shows.
    pub fn group_diff(&self, group: usize) -> Option<DiffKind> {
        self.tab_diff(group, self.groups.get(group)?.active?)
    }

    /// The diff the active tab of the focused group shows.
    pub fn active_diff(&self) -> Option<DiffKind> {
        self.group_diff(self.focused)
    }

    /// Opens a diff of `path` in the focused group, or switches to it.
    pub fn open_diff(&mut self, path: &Path, kind: DiffKind) -> io::Result<()> {
        let doc = self.doc_for(path)?;
        let content = Content::Doc {
            doc,
            diff: Some(kind),
        };
        match self.groups[self.focused]
            .tabs
            .iter()
            .position(|t| t.content == content)
        {
            Some(tab) => self.activate(tab),
            None => self.add_tab(content),
        }
        Ok(())
    }

    /// The document of `path`, opened if it is not.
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

    /// A new tab in the focused group, at the end (VS Code's
    /// `openPositioning: last`), activated.
    fn add_tab(&mut self, content: Content) {
        self.leave();
        let g = &mut self.groups[self.focused];
        g.tabs.push(Tab::new(content));
        g.active = Some(g.tabs.len() - 1);
        self.enter();
    }

    /// Opens `path` in the focused group, or switches to its tab there
    /// (kept, if it was a preview). A file open in another group gets a tab
    /// here too, the same document. Paths are stored absolute, so the
    /// explorer can find them in its tree.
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

    /// Opens `path` to the side, as VS Code's explorer does: in the group
    /// after the focused one, a new one when the focused is the last and
    /// shows a file (and there is room for one). The focus goes along.
    pub fn open_beside(&mut self, path: &Path) -> io::Result<()> {
        // Read first: a file that cannot be leaves no empty group.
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

    /// Opens `path` as a preview, as VS Code's explorer does: in the place
    /// of the focused group's preview tab (its document closing if no
    /// other tab shows it), else in a new preview tab. A tab it has
    /// already is only switched to.
    pub fn open_preview(&mut self, path: &Path) -> io::Result<()> {
        // Edits keep a preview: its document is never closed under them.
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

    /// Whether a tab of `group` is a preview.
    pub fn tab_preview(&self, group: usize, tab: usize) -> bool {
        self.groups
            .get(group)
            .and_then(|g| g.tabs.get(tab))
            .is_some_and(|t| t.preview)
    }

    /// Keeps a tab of the focused group: no longer a preview.
    pub fn keep(&mut self, tab: usize) {
        if let Some(t) = self.groups[self.focused].tabs.get_mut(tab) {
            t.preview = false;
        }
    }

    /// Keeps the preview tabs whose documents were edited, as VS Code
    /// does.
    pub fn keep_edited(&mut self) {
        let docs = &self.docs;
        for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
            if t.preview && t.doc().is_some_and(|doc| docs[doc].buffer.is_dirty()) {
                t.preview = false;
            }
        }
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
        self.add_tab(Content::Doc {
            doc: self.docs.len() - 1,
            diff: None,
        });
    }

    /// Where `typed` points: relative paths are in the root.
    pub fn resolve(&self, typed: &str) -> PathBuf {
        let path =
            std::path::absolute(self.root.join(typed)).unwrap_or_else(|_| self.root.join(typed));
        fs::canonicalize(&path).unwrap_or(path)
    }

    /// Saves the active document to `path`. Fails when another document
    /// is that file.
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

    /// Closes a tab of the focused group. Its document closes with its
    /// last tab, unsaved changes discarded. Closing the active one
    /// activates the most recently used of the rest; an emptied group
    /// closes, unless it is the only one (`workbench.editor.closeEmptyGroups`).
    pub fn close(&mut self, tab: usize) {
        let focused = self.focused;
        if tab >= self.groups[focused].tabs.len() {
            return;
        }
        self.leave();
        let g = &mut self.groups[focused];
        let closed = g.tabs.remove(tab).doc();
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

    /// Closes document `doc` when no tab shows it any more.
    fn close_doc_if_unshown(&mut self, doc: usize) {
        let shown = self
            .groups
            .iter()
            .flat_map(|g| &g.tabs)
            .any(|t| t.doc() == Some(doc));
        if shown {
            return;
        }
        self.docs.remove(doc);
        for t in self.groups.iter_mut().flat_map(|g| &mut g.tabs) {
            if let Content::Doc { doc: other, .. } = &mut t.content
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

    /// Activates the next (`delta > 0`) or previous tab, wrapping.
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

    #[test]
    fn a_layout_comes_back_without_the_files_gone() {
        let dir = temp_dir("layout");
        fs::write(dir.join("a"), "1\n2\n3\n").unwrap();
        fs::write(dir.join("b"), "b").unwrap();
        let mut ws = Workspace::new(dir.clone());
        ws.open(&dir.join("a")).unwrap();
        ws.active_mut().unwrap().go_to(2, 1);
        ws.split(true);
        ws.open(&dir.join("b")).unwrap();
        ws.new_untitled();
        let mut layout = ws.layout();
        assert_eq!(layout[1].0.len(), 2, "not the untitled tab");
        layout[1]
            .0
            .push((dir.join("gone"), ViewState::at(0, 0, 0, 0)));

        let mut back = Workspace::new(dir.clone());
        back.restore_layout(layout, 1, true);
        assert_eq!(
            (back.group_count(), back.focused_group(), back.stacked()),
            (2, 1, true)
        );
        assert_eq!(back.tab_count(), 2, "the missing file left out");
        assert_eq!(back.docs().len(), 2);
        back.focus_group(0);
        assert_eq!(back.active().unwrap().cursor().line, 2);

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_settings_editor_is_one_tab_of_its_own() {
        let dir = temp_dir("settings-tab");
        fs::write(dir.join("a"), "a").unwrap();
        fs::write(dir.join("b"), "b").unwrap();
        let mut ws = Workspace::new(dir.clone());
        ws.open(&dir.join("a")).unwrap();
        ws.open_settings();
        assert!(ws.settings_active());
        assert!(ws.active().is_none(), "no document to edit");
        assert_eq!(ws.group_tabs(0), [Some(0), None]);
        assert!(!ws.split(false), "not split");
        assert!(ws.tab_doc(1).is_none() && !ws.tab_shared(1));

        // Opened again from another group: the one tab, focused.
        ws.activate(0);
        assert!(ws.split(false));
        ws.open(&dir.join("b")).unwrap();
        ws.open_settings();
        assert_eq!((ws.focused_group(), ws.active_index()), (0, Some(1)));
        assert!(ws.group_shows_settings(0) && !ws.group_shows_settings(1));

        // Documents and their views go on around it.
        ws.activate(0);
        ws.active_mut().unwrap().go_to(0, 1);
        ws.activate(1);
        ws.activate(0);
        assert_eq!(ws.active().unwrap().cursor().col, 1);

        // Not kept in the session; closing it closes no document.
        let layout = ws.layout();
        assert_eq!(layout[0].0.len(), 1, "a only");
        ws.close(1);
        assert!(!ws.settings_active());
        assert_eq!(ws.docs().len(), 2);
        assert_eq!(ws.group_tabs(0), [Some(0)]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn split_groups_share_the_document_and_keep_their_views() {
        let dir = temp_dir("split");
        fs::write(dir.join("a"), "1\n2\n3\n4\n").unwrap();
        fs::write(dir.join("b"), "b").unwrap();
        let mut ws = Workspace::new(dir.clone());
        ws.open(&dir.join("a")).unwrap();
        ws.active_mut().unwrap().go_to(3, 0);
        assert!(ws.split(false));
        assert_eq!((ws.group_count(), ws.focused_group()), (2, 1));
        assert_eq!(ws.docs().len(), 1, "one document, two tabs");
        ws.active_mut().unwrap().go_to(0, 0);
        ws.active_mut().unwrap().insert_char('x');
        ws.focus_group(0);
        let ed = ws.active().unwrap();
        assert_eq!(ed.cursor().line, 3, "the first group's own cursor");
        assert_eq!(
            ed.buffer.line_chars(0).collect::<String>(),
            "x1",
            "the edit shows"
        );
        let other = ws.with_group(1, |ed| ed.cursor().col).unwrap();
        assert_eq!(other, 1, "the second group's cursor, after the x");

        ws.open(&dir.join("b")).unwrap();
        assert_eq!(ws.group_tabs(0).len(), 2);
        assert_eq!(ws.group_tabs(1), vec![Some(0)]);
        ws.focus_group(1);
        assert!(ws.tab_shared(0));
        ws.close(0);
        assert_eq!(ws.group_count(), 1, "the emptied group closes");
        assert_eq!(ws.docs().len(), 2, "a is still open in the first group");
        assert_eq!(ws.tab_count(), 2);
        ws.activate(0);
        ws.close(0);
        assert_eq!(ws.docs().len(), 1, "its last tab closes the document");
        assert_eq!(ws.active().unwrap().buffer.name(), "b");

        fs::remove_dir_all(&dir).unwrap();
    }
}
