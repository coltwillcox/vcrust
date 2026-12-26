//! Saving and restoring the session, and recent folders.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use crate::{
    editor::ViewState,
    icons::Activity,
    session::{GroupState, Session, TabState},
    workspace::SavedTab,
};

use super::{App, OutlineSort};

/// How often the session is saved while running, if changed: a crash, a
/// kill or a closed terminal loses at most this much (quitting saves it).
const SESSION_SAVE_PERIOD: Duration = Duration::from_secs(30);

impl App {
    /// Time until the session is next saved, if there is somewhere to.
    pub(super) fn session_save_wait(&self) -> Option<Duration> {
        self.state_dir.as_ref()?;
        Some(SESSION_SAVE_PERIOD.saturating_sub(self.session_checked.elapsed()))
    }

    /// Saves the session if it changed since last saved here.
    pub(super) fn save_session_now(&mut self) {
        self.session_checked = Instant::now();
        let session = self.session();
        if self.session_saved.as_ref() == Some(&session) {
            return;
        }
        if let Some(dir) = &self.state_dir
            && session.save_to(dir).is_ok()
        {
            self.session_saved = Some(session);
        }
    }

    /// The current state, for the session.
    pub fn session(&mut self) -> Session {
        self.sync_bookmarks();
        self.sync_breakpoints();
        let root = self.workspace.root().to_path_buf();
        let groups = self
            .workspace
            .layout()
            .into_iter()
            .map(|(tabs, active)| GroupState {
                tabs: tabs
                    .into_iter()
                    .map(|tab| match tab {
                        SavedTab::File(path, view) => {
                            let (line, col) = view.cursor();
                            let (scroll_line, scroll_col) = view.scroll();
                            TabState {
                                path,
                                line,
                                col,
                                scroll_line,
                                scroll_col,
                                settings: false,
                            }
                        }
                        SavedTab::Settings => TabState {
                            settings: true,
                            ..TabState::default()
                        },
                    })
                    .collect(),
                active,
            })
            .collect();
        let sidebar_view = match self.sidebar_view {
            Activity::Explorer => "explorer",
            Activity::Search => "search",
            Activity::SourceControl => "scm",
            Activity::Run => "run",
            Activity::Outline => "outline",
            Activity::Bookmarks => "bookmarks",
        };
        Session {
            root: root.clone(),
            groups,
            focused: self.workspace.focused_group(),
            stacked: self.workspace.stacked(),
            sidebar_visible: self.layout.sidebar_visible,
            sidebar_width: self.layout.sidebar_width(),
            panel_visible: self.panel.visible,
            panel_problems: self.panel.problems,
            panel_height: self.panel.height,
            terminals: self
                .panel
                .shells
                .iter()
                .map(|shell| shell.cwd().unwrap_or_else(|| root.clone()))
                .collect(),
            terminal_active: self.panel.active,
            sidebar_view: sidebar_view.into(),
            expanded: self.explorer.expanded(),
            recent: self.recent.clone(),
            bookmarks: self.bookmarks.clone(),
            breakpoints: self.breakpoints.clone(),
            watches: self.run_view.watches.clone(),
            exceptions: self.run_view.exceptions.clone(),
            recent_commands: self
                .recent_commands
                .iter()
                .map(|c| c.id().to_string())
                .collect(),
            outline_follow_cursor: Some(self.outline.follow_cursor),
            outline_sort: self.outline.sort.name().into(),
            graph_collapsed: self.graph.collapsed,
            graph_height: self.graph.size,
            scm_folded: self.scm.folded_sections(),
            problem_severities: Some(self.panel.problem_severities),
            diff_inline: self.diff_inline,
            find_options: self.find.options,
            search_options: self.search.options,
        }
    }

    /// Fresh shells in the saved folders (the workspace's where one is gone),
    /// and the panel shown as it was, the editor keeping focus.
    fn restore_panel(&mut self, dirs: Vec<PathBuf>, active: usize, visible: bool, problems: bool) {
        if !self.panel.shells.is_empty() {
            return;
        }
        let root = self.workspace.root().to_path_buf();
        for dir in dirs {
            let dir = if dir.is_dir() { dir } else { root.clone() };
            if !self.start_shell(&dir) {
                break;
            }
        }
        if !self.panel.shells.is_empty() {
            self.panel.active = active.min(self.panel.shells.len() - 1);
        }
        self.panel.problems = problems;
        // The terminal with no shell to show stays hidden.
        self.panel.visible = visible && (problems || !self.panel.shells.is_empty());
    }

    /// `workbench.startupEditor`, when no file was given or restored.
    pub fn open_startup_editor(&mut self) {
        if self.workspace.active_index().is_some() {
            return;
        }
        match crate::settings::current().startup_editor.as_str() {
            "none" => self.welcome_hidden = true,
            "newUntitledFile" => self.workspace.new_untitled(),
            "readme" => {
                let readme = std::fs::read_dir(self.workspace.root())
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|entry| entry.path())
                    .filter(|path| path.is_file())
                    .filter(|path| {
                        path.file_stem()
                            .is_some_and(|stem| stem.eq_ignore_ascii_case("readme"))
                    })
                    .min();
                if let Some(readme) = readme {
                    self.open_file(readme, true);
                }
            }
            "terminal" => self.new_terminal(),
            _ => {}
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
                        if tab.settings {
                            return SavedTab::Settings;
                        }
                        let view =
                            ViewState::at(tab.line, tab.col, tab.scroll_line, tab.scroll_col);
                        SavedTab::File(tab.path, view)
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
        self.panel.height = session.panel_height;
        self.restore_panel(
            session.terminals,
            session.terminal_active,
            session.panel_visible,
            session.panel_problems,
        );
        self.sidebar_view = match session.sidebar_view.as_str() {
            "search" => Activity::Search,
            "scm" => Activity::SourceControl,
            "run" => Activity::Run,
            "outline" => Activity::Outline,
            "bookmarks" => Activity::Bookmarks,
            _ => Activity::Explorer,
        };
        self.explorer.restore_expanded(session.expanded);
        self.outline.follow_cursor = session.outline_follow_cursor.unwrap_or(true);
        self.outline.sort = OutlineSort::from_name(&session.outline_sort);
        self.graph.collapsed = session.graph_collapsed;
        self.graph.size = session.graph_height;
        self.scm.restore_folded(&session.scm_folded);
        self.panel.problem_severities = session.problem_severities.unwrap_or([true; 3]);
        self.diff_inline = session.diff_inline;
        self.find.options = session.find_options;
        self.search.options = session.search_options;
        // The session's bookmarks, open files' too.
        self.bookmarks = session.bookmarks;
        for ed in self.workspace.docs_mut() {
            if let Some(path) = ed.buffer.path() {
                let saved = self.bookmarks.get(path).cloned().unwrap_or_default();
                ed.set_bookmarks(saved);
            }
        }
        // Breakpoints, the same.
        self.breakpoints = session.breakpoints;
        self.run_view.watches = session.watches;
        self.run_view.exceptions = session.exceptions;
        self.dap.set_exceptions(&self.run_view.exceptions);
        for ed in self.workspace.docs_mut() {
            if let Some(path) = ed.buffer.path() {
                let saved = self.breakpoints.get(path).cloned().unwrap_or_default();
                ed.set_breakpoints(saved);
            }
        }
        self.recent = session.recent.into_iter().filter(|p| p.is_file()).collect();
        // Commands this build no longer has drop out.
        self.recent_commands = session
            .recent_commands
            .iter()
            .filter_map(|id| crate::commands::Command::from_id(id))
            .collect();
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
