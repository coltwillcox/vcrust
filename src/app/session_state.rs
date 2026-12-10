//! Saving and restoring the session, and recent folders.

use std::path::PathBuf;

use crate::{
    editor::ViewState,
    icons::Activity,
    session::{GroupState, Session, TabState},
};

use super::{App, OutlineSort};

impl App {
    /// The current state, for the session.
    pub fn session(&mut self) -> Session {
        let groups = self
            .workspace
            .layout()
            .into_iter()
            .map(|(tabs, active)| GroupState {
                tabs: tabs
                    .into_iter()
                    .map(|(path, view)| {
                        let (line, col) = view.cursor();
                        let (scroll_line, scroll_col) = view.scroll();
                        TabState {
                            path,
                            line,
                            col,
                            scroll_line,
                            scroll_col,
                        }
                    })
                    .collect(),
                active,
            })
            .collect();
        let sidebar_view = match self.sidebar_view {
            Activity::Explorer => "explorer",
            Activity::Search => "search",
            Activity::SourceControl => "scm",
            Activity::Outline => "outline",
        };
        Session {
            root: self.workspace.root().to_path_buf(),
            groups,
            focused: self.workspace.focused_group(),
            stacked: self.workspace.stacked(),
            sidebar_visible: self.layout.sidebar_visible,
            sidebar_width: self.layout.sidebar_width(),
            sidebar_view: sidebar_view.into(),
            expanded: self.explorer.expanded(),
            recent: self.recent.clone(),
            outline_follow_cursor: Some(self.outline.follow_cursor),
            outline_sort: self.outline.sort.name().into(),
            graph_collapsed: self.graph.collapsed,
            problem_severities: Some(self.panel.problem_severities),
            diff_inline: self.diff_inline,
            find_options: self.find.options,
            search_options: self.search.options,
        }
    }

    /// Restores tabs, cursors, sidebar and folded views.
    pub fn restore_session(&mut self) {
        if let Some(session) = Session::load(self.workspace.root()) {
            self.apply_session(session);
        }
    }

    pub(super) fn apply_session(&mut self, session: Session) {
        let layout = session
            .groups
            .into_iter()
            .map(|group| {
                let tabs = group
                    .tabs
                    .into_iter()
                    .map(|tab| {
                        let view =
                            ViewState::at(tab.line, tab.col, tab.scroll_line, tab.scroll_col);
                        (tab.path, view)
                    })
                    .collect();
                (tabs, group.active)
            })
            .collect();
        self.workspace
            .restore_layout(layout, session.focused, session.stacked);
        self.layout.sidebar_visible = session.sidebar_visible;
        if session.sidebar_width > 0 {
            self.layout.set_sidebar_width(session.sidebar_width);
        }
        self.sidebar_view = match session.sidebar_view.as_str() {
            "search" => Activity::Search,
            "scm" => Activity::SourceControl,
            "outline" => Activity::Outline,
            _ => Activity::Explorer,
        };
        self.explorer.restore_expanded(session.expanded);
        self.outline.follow_cursor = session.outline_follow_cursor.unwrap_or(true);
        self.outline.sort = OutlineSort::from_name(&session.outline_sort);
        self.graph.collapsed = session.graph_collapsed;
        self.panel.problem_severities = session.problem_severities.unwrap_or([true; 3]);
        self.diff_inline = session.diff_inline;
        self.find.options = session.find_options;
        self.search.options = session.search_options;
        self.recent = session.recent.into_iter().filter(|p| p.is_file()).collect();
        self.reveal_active();
        self.refresh_git();
    }

    /// Moves the active file to the front of the recent files.
    pub(super) fn track_recent(&mut self) {
        let Some(path) = self.workspace.active().and_then(|ed| ed.buffer.path()) else {
            return;
        };
        if self.recent.first().map(PathBuf::as_path) != Some(path) {
            let path = path.to_path_buf();
            self.recent.retain(|p| p != &path);
            self.recent.insert(0, path);
            self.recent.truncate(50);
        }
    }
}
