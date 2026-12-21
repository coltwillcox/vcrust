//! Tabs that are not a plain document: the Settings editor, Markdown
//! previews, and git and commit diffs.

use super::*;

impl Workspace {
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
}
