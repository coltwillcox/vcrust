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

/// A group's saved tabs (file and view each) and active index.
pub type GroupLayout = (Vec<(PathBuf, ViewState)>, Option<usize>);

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

    pub fn group_editor(&self, group: usize) -> Option<&Editor> {
        let g = self.groups.get(group)?;
        Some(&self.docs[g.tabs[g.active?].doc()?])
    }

    /// A group's active tab is Settings.
    pub fn group_shows_settings(&self, group: usize) -> bool {
        self.groups
            .get(group)
            .and_then(|g| g.tabs.get(g.active?))
            .is_some_and(|tab| tab.content == Content::Settings)
    }

    /// The focused group's active tab is Settings.
    pub fn settings_active(&self) -> bool {
        self.group_shows_settings(self.focused)
    }

    /// Shows the Settings tab wherever it is, or opens it in the focused group.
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

    /// The document a tab previews as Markdown.
    pub fn tab_markdown(&self, group: usize, tab: usize) -> Option<usize> {
        match self.groups.get(group)?.tabs.get(tab)?.content {
            Content::Markdown(doc) => Some(doc),
            _ => None,
        }
    }

    /// The document `group`'s active tab previews, and the preview's scroll.
    pub fn group_markdown(&self, group: usize) -> Option<(&Editor, usize)> {
        let g = self.groups.get(group)?;
        let tab = g.tabs.get(g.active?)?;
        match tab.content {
            Content::Markdown(doc) => Some((&self.docs[doc], tab.scroll)),
            _ => None,
        }
    }

    /// The focused group's active tab is a Markdown preview.
    pub fn markdown_active(&self) -> bool {
        self.group_markdown(self.focused).is_some()
    }

    /// Sets `group`'s active preview's scroll.
    pub fn set_markdown_scroll(&mut self, group: usize, scroll: usize) {
        if let Some(g) = self.groups.get_mut(group)
            && let Some(tab) = g.active.and_then(|active| g.tabs.get_mut(active))
            && matches!(tab.content, Content::Markdown(_))
        {
            tab.scroll = scroll;
        }
    }

    /// Previews the active document as Markdown, in a tab of the focused
    /// group (`beside`: of the next group), reusing one that shows it.
    /// Returns whether there was a document.
    pub fn open_markdown(&mut self, beside: bool) -> bool {
        let Some(doc) = self.active_doc() else {
            return false;
        };
        let content = Content::Markdown(doc);
        if beside {
            let next = self.focused + 1;
            if next < self.groups.len() {
                self.focus_group(next);
            } else if self.groups.len() < MAX_GROUPS {
                self.leave();
                self.groups.insert(next, Group::default());
                self.focused = next;
            }
        }
        match self.groups[self.focused]
            .tabs
            .iter()
            .position(|t| t.content == content)
        {
            Some(tab) => self.activate(tab),
            None => self.add_tab(content),
        }
        true
    }

    /// Saves views: the focused active tab's into its document, others into
    /// their tabs. Called around every focus or tab change.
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

    /// Ctrl+\ (Ctrl+K Ctrl+\ stacked): a new group after the focused one
    /// showing its file, and focuses it. All groups follow the last split's
    /// direction. Settings isn't split.
    #[cfg(test)]
    pub fn split(&mut self, stacked: bool) -> bool {
        self.split_to(stacked, true)
    }

    /// Like `split`, the new group `after` the focused one or before it
    /// (Split Left / Up).
    pub fn split_to(&mut self, stacked: bool, after: bool) -> bool {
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
        let at = self.focused + usize::from(after);
        self.groups.insert(at, group);
        self.focused = at;
        self.stacked = stacked;
        self.enter();
        true
    }

    /// Whether dropping `group`'s tab `tab` at `drop` changes anything (and
    /// room allows a new group).
    pub fn tab_drop_moves(&self, group: usize, tab: usize, drop: TabDrop) -> bool {
        let Some(tabs) = self.groups.get(group).map(|g| g.tabs.len()) else {
            return false;
        };
        if tab >= tabs {
            return false;
        }
        match drop {
            TabDrop::Tabs {
                group: target,
                index,
            } => {
                target < self.groups.len()
                    && (target != group || (index != tab && index != tab + 1))
            }
            TabDrop::Split { group: target, .. } => {
                let emptied = tabs == 1;
                let groups = self.groups.len() - usize::from(emptied) + 1;
                target < self.groups.len() && !(target == group && emptied) && groups <= MAX_GROUPS
            }
        }
    }

    /// Drags `group`'s tab `tab` to `drop`: it becomes active there and its
    /// group focused. A group left empty closes; a tab already in the target
    /// group is activated there instead. Returns whether it moved.
    pub fn move_tab(&mut self, group: usize, tab: usize, drop: TabDrop) -> bool {
        if !self.tab_drop_moves(group, tab, drop) {
            return false;
        }
        self.leave();
        let mut moved = self.groups[group].tabs.remove(tab);
        moved.preview = false;
        let source = &mut self.groups[group];
        source.active = match source.active {
            Some(active) if active == tab => {
                (0..source.tabs.len()).max_by_key(|&i| source.tabs[i].activated)
            }
            Some(active) if active > tab => Some(active - 1),
            other => other,
        };
        // Close the emptied group, and shift the target past it.
        let emptied = source.tabs.is_empty();
        let close_source = |target: &mut usize, groups: &mut Vec<Group>| {
            if emptied && *target != group {
                groups.remove(group);
                if *target > group {
                    *target -= 1;
                }
            }
        };
        let focused = match drop {
            TabDrop::Tabs {
                group: mut target,
                index,
            } => {
                let index = if target == group && index > tab {
                    index - 1
                } else {
                    index
                };
                close_source(&mut target, &mut self.groups);
                let g = &mut self.groups[target];
                let existing = (target != group)
                    .then(|| g.tabs.iter().position(|t| t.content == moved.content))
                    .flatten();
                let at = match existing {
                    Some(at) => at,
                    None => {
                        let at = index.min(g.tabs.len());
                        g.tabs.insert(at, moved);
                        at
                    }
                };
                g.active = Some(at);
                target
            }
            TabDrop::Split {
                group: mut target,
                after,
                stacked,
            } => {
                close_source(&mut target, &mut self.groups);
                let at = target + usize::from(after);
                self.groups.insert(
                    at,
                    Group {
                        tabs: vec![moved],
                        active: Some(0),
                    },
                );
                self.stacked = stacked;
                at
            }
        };
        self.focused = focused;
        self.enter();
        true
    }

    /// Runs `f` on a group's active document with that group's cursor and
    /// scroll.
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

    /// Saved file tabs (untitled ones skipped) and views, for the session.
    pub fn layout(&mut self) -> Vec<GroupLayout> {
        self.leave();
        let layout = self
            .groups
            .iter()
            .map(|g| {
                let mut active = None;
                let mut tabs = Vec::new();
                // Skip diff and Settings tabs.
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

    /// Replaces open groups with a session's, skipping missing files and empty
    /// groups.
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

    /// The diff a tab shows, if any.
    pub fn tab_diff(&self, group: usize, tab: usize) -> Option<DiffKind> {
        let tab = self.groups.get(group)?.tabs.get(tab)?;
        match tab.content {
            Content::Commit(i) => Some(DiffKind::Commit(self.commit_tabs[i].commit)),
            _ => tab.diff(),
        }
    }

    /// A commit diff tab's file and commit.
    pub fn tab_commit(&self, group: usize, tab: usize) -> Option<&CommitTab> {
        match self.groups.get(group)?.tabs.get(tab)?.content {
            Content::Commit(i) => self.commit_tabs.get(i),
            _ => None,
        }
    }

    /// The file `group`'s active diff compares.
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

    /// Shows `commit`'s change to `path`, reusing its tab.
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

    /// The diff `group`'s active tab shows.
    pub fn group_diff(&self, group: usize) -> Option<DiffKind> {
        self.tab_diff(group, self.groups.get(group)?.active?)
    }

    /// The diff the focused active tab shows.
    pub fn active_diff(&self) -> Option<DiffKind> {
        self.group_diff(self.focused)
    }

    /// Opens or switches to a diff of `path`.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vcrust-ws-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn past_the_limit_the_least_recent_tabs_close() {
        let dir = temp_dir("limit");
        for name in ["a", "b", "c", "d"] {
            fs::write(dir.join(name), name).unwrap();
        }
        crate::settings::apply(crate::settings::Settings {
            editor_limit: true,
            editor_limit_value: 2,
            ..Default::default()
        });
        let mut ws = Workspace::new(dir.clone());
        ws.open(&dir.join("a")).unwrap();
        ws.open(&dir.join("b")).unwrap();
        ws.activate(0);
        ws.active_mut().unwrap().insert_char('x');
        ws.activate(1);
        ws.open(&dir.join("c")).unwrap();
        let names = |ws: &Workspace| -> Vec<String> {
            (0..ws.tab_count())
                .map(|t| ws.tab_doc(t).unwrap().buffer.name())
                .collect()
        };
        assert_eq!(names(&ws), ["a", "c"], "b, as a has unsaved changes");
        ws.open(&dir.join("d")).unwrap();
        assert_eq!(names(&ws), ["a", "d"]);
        let reopened = ws.reopen_closed().expect("closed as by hand");
        assert!(same_file(&reopened, &dir.join("c")), "closed as by hand");
        crate::settings::apply(crate::settings::Settings::default());
        fs::remove_dir_all(&dir).unwrap();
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

        // Same file, different path: no new document.
        ws.open(&dir.join(".").join("a.txt")).unwrap();
        assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");
        assert_eq!(ws.docs.len(), 2);

        ws.cycle(-1);
        assert_eq!(ws.active().unwrap().buffer.name(), "b.txt");
        ws.cycle(1);
        assert_eq!(ws.active().unwrap().buffer.name(), "a.txt");

        fs::remove_dir_all(&dir).unwrap();
    }

    /// Each group's tab names, the active one starred, the focused group
    /// first-marked with `>`.
    fn tab_names(ws: &Workspace) -> Vec<String> {
        ws.groups
            .iter()
            .enumerate()
            .map(|(g, group)| {
                let names: Vec<String> = group
                    .tabs
                    .iter()
                    .enumerate()
                    .map(|(i, tab)| {
                        let name = ws.docs[tab.doc().unwrap()].buffer.name();
                        if group.active == Some(i) {
                            format!("{name}*")
                        } else {
                            name
                        }
                    })
                    .collect();
                let mark = if g == ws.focused { ">" } else { "" };
                format!("{mark}{}", names.join(" "))
            })
            .collect()
    }

    #[test]
    fn dragged_tabs_reorder_move_between_groups_and_split() {
        let dir = temp_dir("drag");
        for name in ["a", "b", "c"] {
            fs::write(dir.join(name), name).unwrap();
        }
        let mut ws = Workspace::new(dir.clone());
        for name in ["a", "b", "c"] {
            ws.open(&dir.join(name)).unwrap();
        }
        let tabs = |group, index| TabDrop::Tabs { group, index };
        let split = |group, after, stacked| TabDrop::Split {
            group,
            after,
            stacked,
        };

        // Onto its own place: nothing.
        assert!(!ws.move_tab(0, 0, tabs(0, 0)));
        assert!(!ws.move_tab(0, 0, tabs(0, 1)));
        // Reorder: a after c, then back before b.
        assert!(ws.move_tab(0, 0, tabs(0, 3)));
        assert_eq!(tab_names(&ws), [">b c a*"]);
        assert!(ws.move_tab(0, 2, tabs(0, 1)));
        assert_eq!(tab_names(&ws), [">b a* c"]);

        // To a new group on the right: the source keeps the rest.
        assert!(ws.move_tab(0, 2, split(0, true, false)));
        assert_eq!(tab_names(&ws), ["b a*", ">c*"]);
        assert!(!ws.stacked);
        // Its only tab can't split its own group.
        assert!(!ws.move_tab(1, 0, split(1, false, false)));
        // Into the other group, before b: the emptied group closes.
        assert!(ws.move_tab(1, 0, tabs(0, 0)));
        assert_eq!(tab_names(&ws), [">c* b a"]);

        // Already in the target group: activated there, the dragged tab gone.
        ws.split(false);
        ws.open(&dir.join("b")).unwrap();
        assert_eq!(tab_names(&ws), ["c* b a", ">c b*"]);
        assert!(ws.move_tab(1, 1, tabs(0, 3)));
        assert_eq!(tab_names(&ws), [">c b* a", "c*"]);
        assert_eq!(ws.docs.len(), 3, "no document closed");

        // A split above, stacked; at most MAX_GROUPS.
        assert!(ws.move_tab(0, 2, split(0, false, true)));
        assert_eq!(tab_names(&ws), [">a*", "c b*", "c*"]);
        assert!(ws.stacked);
        ws.focus_group(1);
        ws.split(true);
        assert_eq!(ws.group_count(), MAX_GROUPS);
        assert!(!ws.move_tab(1, 0, split(1, true, true)));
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

        // Reopened from another group: one tab, focused.
        ws.activate(0);
        assert!(ws.split(false));
        ws.open(&dir.join("b")).unwrap();
        ws.open_settings();
        assert_eq!((ws.focused_group(), ws.active_index()), (0, Some(1)));
        assert!(ws.group_shows_settings(0) && !ws.group_shows_settings(1));

        // Other documents and views are unaffected.
        ws.activate(0);
        ws.active_mut().unwrap().go_to(0, 1);
        ws.activate(1);
        ws.activate(0);
        assert_eq!(ws.active().unwrap().cursor().col, 1);

        // Not saved in the session; closing it closes no document.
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
