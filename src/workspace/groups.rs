//! Editor groups: focus, splits, moving tabs between them, and the layout
//! saved in the session.

use super::*;

impl Workspace {
    /// Saves views: the focused active tab's into its document, others into
    /// their tabs. Called around every focus or tab change.
    pub(super) fn leave(&mut self) {
        let g = &mut self.groups[self.focused];
        if let Some(active) = g.active {
            let tab = &mut g.tabs[active];
            if let Some(doc) = tab.doc() {
                tab.view = Some(self.docs[doc].view_state());
            }
        }
    }

    pub(super) fn enter(&mut self) {
        self.follow_view_edits();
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
        self.follow_view_edits();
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
        self.follow_view_edits();
        let layout = self
            .groups
            .iter()
            .map(|g| {
                let mut active = None;
                let mut tabs = Vec::new();
                // Files and the Settings editor; not diffs, previews or
                // untitled files.
                for (i, tab) in g.tabs.iter().enumerate() {
                    let saved = match tab.content {
                        Content::Doc { doc, diff: None } => {
                            let ed = &self.docs[doc];
                            let Some(path) = ed.buffer.path() else {
                                continue;
                            };
                            let view = tab.view.unwrap_or_else(|| ed.view_state());
                            SavedTab::File(path.to_path_buf(), view)
                        }
                        Content::Settings => SavedTab::Settings,
                        _ => continue,
                    };
                    if g.active == Some(i) {
                        active = Some(tabs.len());
                    }
                    tabs.push(saved);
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
            for (i, saved) in tabs.into_iter().enumerate() {
                let (path, view) = match saved {
                    SavedTab::File(path, view) => (path, view),
                    // One only, in its first group.
                    SavedTab::Settings => {
                        let shown = groups
                            .iter()
                            .chain([&group])
                            .any(|g: &Group| g.tabs.iter().any(|t| t.content == Content::Settings));
                        if !shown {
                            if active == Some(i) || group.active.is_none() {
                                group.active = Some(group.tabs.len());
                            }
                            group.tabs.push(Tab::new(Content::Settings));
                        }
                        continue;
                    }
                };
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
}
