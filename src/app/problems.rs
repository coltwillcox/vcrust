//! The Problems view, in the panel beside the terminal, as VS Code's: every
//! file's diagnostics under the file, errors first.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{App, Focus};
use crate::lsp::Diagnostic;

/// A row of the Problems view.
pub enum ProblemRow<'a> {
    File {
        path: &'a Path,
        count: usize,
    },
    /// A diagnostic, and its index among them all (what is selected).
    Problem {
        diagnostic: &'a Diagnostic,
        index: usize,
    },
}

impl App {
    /// Every problem, file by file, each file's errors first.
    fn problems(&self) -> Vec<(&Path, &Diagnostic)> {
        let mut list = Vec::new();
        for (path, diagnostics) in self.lsp.all_diagnostics() {
            let mut sorted: Vec<&Diagnostic> = diagnostics.iter().collect();
            sorted.sort_by_key(|d| (d.severity, d.start));
            list.extend(sorted.into_iter().map(|d| (path.as_path(), d)));
        }
        list
    }

    /// The Problems view's rows: each file, then its problems.
    pub fn problem_rows(&self) -> Vec<ProblemRow<'_>> {
        let mut rows = Vec::new();
        let mut last: Option<&Path> = None;
        for (index, (path, diagnostic)) in self.problems().into_iter().enumerate() {
            if last != Some(path) {
                let count = self.lsp.diagnostics(path).len();
                rows.push(ProblemRow::File { path, count });
                last = Some(path);
            }
            rows.push(ProblemRow::Problem { diagnostic, index });
        }
        rows
    }

    /// The problem at `index`, with its file.
    fn problem(&self, index: usize) -> Option<(PathBuf, Diagnostic)> {
        let (path, diagnostic) = self.problems().get(index).copied()?;
        Some((path.to_path_buf(), diagnostic.clone()))
    }

    /// View: Toggle Problems (Ctrl+Shift+M): shown and focused; again,
    /// hidden (the terminal, if any, comes back).
    pub(super) fn toggle_problems(&mut self) {
        if self.panel.visible && self.panel.problems && self.focus == Focus::Terminal {
            self.panel.problems = false;
            self.panel.visible = false;
            self.focus = Focus::Editor;
            return;
        }
        self.panel.problems = true;
        self.panel.visible = true;
        self.focus = Focus::Terminal;
        let last = self.problems().len().saturating_sub(1);
        self.panel.problem_selected = self.panel.problem_selected.min(last);
    }

    /// The Problems view's keys: Up / Down choose, Enter opens the problem
    /// (Space: and stays), Esc goes back to the editor.
    pub(super) fn on_problems_key(&mut self, key: KeyEvent) {
        let last = self.problems().len().saturating_sub(1);
        let selected = &mut self.panel.problem_selected;
        match key.code {
            KeyCode::Up => *selected = selected.saturating_sub(1),
            KeyCode::Down => *selected = (*selected + 1).min(last),
            KeyCode::PageUp => *selected = selected.saturating_sub(10),
            KeyCode::PageDown => *selected = (*selected + 10).min(last),
            KeyCode::Home => *selected = 0,
            KeyCode::End => *selected = last,
            KeyCode::Enter | KeyCode::Char(' ') => {
                let index = *selected;
                if let Some((path, diagnostic)) = self.problem(index) {
                    self.open_problem(&path, &diagnostic);
                    if key.code == KeyCode::Char(' ') {
                        self.focus = Focus::Terminal;
                    }
                }
            }
            KeyCode::Esc => self.focus = Focus::Editor,
            _ => {}
        }
    }

    /// A click on a problem's row: selected and opened.
    pub(super) fn click_problem(&mut self, index: usize) {
        self.panel.problem_selected = index;
        if let Some((path, diagnostic)) = self.problem(index) {
            self.open_problem(&path, &diagnostic);
        }
    }
}
