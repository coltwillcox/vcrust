//! The Problems view, in the panel beside the terminal, as VS Code's: every
//! file's diagnostics under the file, errors first, narrowed by a filter
//! typed into it and by severity.

use std::path::{Path, PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Focus, edit_field};
use crate::lsp::{Diagnostic, Severity};

/// The severities' places in [`crate::shell::Panel::problem_severities`].
pub fn severity_index(severity: Severity) -> usize {
    match severity {
        Severity::Error => 0,
        Severity::Warning => 1,
        Severity::Information | Severity::Hint => 2,
    }
}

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
    /// Every problem the view shows, file by file, each file's errors
    /// first: of the severities shown, holding every word of the filter
    /// (in its message, source, code or file; `!word`: holding it not).
    fn problems(&self) -> Vec<(&Path, &Diagnostic)> {
        let filter = self.panel.problem_filter.text.to_lowercase();
        let words: Vec<&str> = filter.split_whitespace().collect();
        let shown = self.panel.problem_severities;
        let root = self.workspace.root();
        let mut list = Vec::new();
        for (path, diagnostics) in self.lsp.all_diagnostics() {
            let file = path
                .strip_prefix(root)
                .unwrap_or(path)
                .display()
                .to_string();
            let mut sorted: Vec<&Diagnostic> = diagnostics
                .iter()
                .filter(|d| shown[severity_index(d.severity)])
                .filter(|d| {
                    let text =
                        format!("{}\n{}\n{}\n{file}", d.message, d.source, d.code).to_lowercase();
                    words.iter().all(|word| match word.strip_prefix('!') {
                        Some(not) if !not.is_empty() => !text.contains(not),
                        _ => text.contains(word),
                    })
                })
                .collect();
            sorted.sort_by_key(|d| (d.severity, d.start));
            list.extend(sorted.into_iter().map(|d| (path.as_path(), d)));
        }
        list
    }

    /// Whether problems there are, but the filter or the severities hide
    /// them all.
    pub fn problems_filtered_out(&self) -> bool {
        self.problems().is_empty() && self.lsp.all_diagnostics().values().any(|d| !d.is_empty())
    }

    /// The Problems view's rows: each file, with the number of its
    /// problems shown, then those problems.
    pub fn problem_rows(&self) -> Vec<ProblemRow<'_>> {
        let problems = self.problems();
        let mut rows = Vec::new();
        let mut last: Option<&Path> = None;
        for (index, &(path, diagnostic)) in problems.iter().enumerate() {
            if last != Some(path) {
                let count = problems.iter().filter(|(p, _)| *p == path).count();
                rows.push(ProblemRow::File { path, count });
                last = Some(path);
            }
            rows.push(ProblemRow::Problem { diagnostic, index });
        }
        rows
    }

    /// Shows or hides a severity (0 errors, 1 warnings, 2 infos).
    pub(super) fn toggle_problem_severity(&mut self, severity: usize) {
        if let Some(shown) = self.panel.problem_severities.get_mut(severity) {
            *shown = !*shown;
        }
        self.panel.problem_selected = 0;
    }

    /// The problem at `index`, with its file.
    pub(super) fn problem(&self, index: usize) -> Option<(PathBuf, Diagnostic)> {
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
    /// (Space: and stays), Esc goes back to the editor. Typing filters
    /// (`Ctrl+F` too: into the filter box); `Alt+E`, `Alt+W` and `Alt+I`
    /// show or hide errors, warnings and infos.
    pub(super) fn on_problems_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let severity = match key.code {
            KeyCode::Char(c) if alt && !ctrl => match c.to_ascii_lowercase() {
                'e' => Some(0),
                'w' => Some(1),
                'i' => Some(2),
                _ => None,
            },
            _ => None,
        };
        if let Some(severity) = severity {
            return self.toggle_problem_severity(severity);
        }
        let panel = &mut self.panel;
        if panel.problem_filtering {
            match key.code {
                // Esc: the filter cleared; the list again.
                KeyCode::Esc => {
                    panel.problem_filter = crate::field::Field::new("");
                    panel.problem_filtering = false;
                }
                KeyCode::Enter | KeyCode::Down | KeyCode::Up | KeyCode::Tab => {
                    panel.problem_filtering = false;
                }
                _ => {
                    if edit_field(&mut panel.problem_filter, key) {
                        panel.problem_selected = 0;
                    }
                }
            }
            return;
        }
        match key.code {
            KeyCode::Char('f' | 'F') if ctrl => {
                panel.problem_filtering = true;
                return;
            }
            KeyCode::Char('c' | 'C') if ctrl => return self.copy_problem_message(),
            // Shift+F10 / the Menu key: the selected problem's menu.
            KeyCode::F(10) | KeyCode::Menu
                if key.modifiers.contains(KeyModifiers::SHIFT) || key.code == KeyCode::Menu =>
            {
                let selected = panel.problem_selected;
                let row = self.view.problem_rows.iter().find(|(_, i)| *i == selected);
                if let Some(&(rect, _)) = row {
                    self.open_problem_menu((rect.x + 4, rect.y + 1));
                }
                return;
            }
            // Typing starts the filter (Space opens, as before).
            KeyCode::Char(c) if !ctrl && !alt && c != ' ' => {
                panel.problem_filtering = true;
                panel.problem_filter.end();
                panel.problem_filter.insert(c.encode_utf8(&mut [0; 4]));
                panel.problem_selected = 0;
                return;
            }
            KeyCode::Backspace if !panel.problem_filter.text.is_empty() => {
                panel.problem_filter.end();
                panel.problem_filter.backspace();
                panel.problem_selected = 0;
                return;
            }
            _ => {}
        }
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

    /// Problems: Copy Message: the selected problem's, as VS Code copies
    /// it.
    pub(super) fn copy_problem_message(&mut self) {
        let Some((_, diagnostic)) = self.problem(self.panel.problem_selected) else {
            return;
        };
        self.clipboard.copy(crate::clipboard::Clip {
            text: diagnostic.message,
            linewise: false,
        });
        self.message = Some("Copied the problem's message".into());
    }

    /// The selected problem's menu, at `at`; none without problems.
    pub(super) fn open_problem_menu(&mut self, at: (u16, u16)) {
        if self.problem(self.panel.problem_selected).is_some() {
            self.menu = Some(crate::menu::Menu::problem(at));
        }
    }

    /// A right click on a problem's row: selected, its menu open.
    pub(super) fn right_click_problem(&mut self, index: usize, at: (u16, u16)) {
        self.focus = Focus::Terminal;
        self.panel.problem_filtering = false;
        self.panel.problem_selected = index;
        self.open_problem_menu(at);
    }

    /// A click on a problem's row: selected and opened.
    pub(super) fn click_problem(&mut self, index: usize) {
        self.panel.problem_selected = index;
        if let Some((path, diagnostic)) = self.problem(index) {
            self.open_problem(&path, &diagnostic);
        }
    }
}
