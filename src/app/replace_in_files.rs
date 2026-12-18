//! Replace in Files: the Search view's replace input applied to one match, a
//! file or every file. Open files change in place, one undo step each; the
//! rest are written, as a rename's workspace edits are.

use std::{collections::HashMap, ops::Range, path::PathBuf};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use super::{App, Focus, PromptAction};
use crate::{
    buffer::Buffer,
    editor::Editor,
    find::Replacer,
    icons::Activity,
    prompt::Prompt,
    search::{Row, Scope},
};

/// A file to replace in, and the one match to replace (line and char range)
/// or all of them.
type Target = (PathBuf, Option<(usize, Range<usize>)>);

impl App {
    /// Searches again, open files as edited.
    pub(super) fn start_search(&mut self) {
        let unsaved: HashMap<PathBuf, String> = self
            .workspace
            .docs()
            .iter()
            .filter(|ed| ed.buffer.is_dirty())
            .filter_map(|ed| Some((ed.buffer.path()?.to_path_buf(), ed.buffer.contents())))
            .collect();
        self.search.start(self.workspace.root(), &self.tx, unsaved);
    }

    /// Ctrl+Shift+H: the Search view with its replace input, there when the
    /// query is already set.
    pub(super) fn open_replace_in_files(&mut self) {
        self.open_search();
        self.search.replacing = true;
        self.search.in_replace = !self.search.query.text.is_empty();
    }

    /// Replaces in `scope`; everything after asking. Without the replace input
    /// it shows it instead.
    pub(super) fn replace_in_files(&mut self, scope: Scope) {
        if !self.search.replacing {
            self.show_view(Activity::Search);
            self.focus = Focus::Sidebar;
            self.search.replacing = true;
            self.search.in_input = true;
            self.search.in_replace = true;
            return;
        }
        if self.search.replacer().is_none() {
            self.message = Some("Nothing to replace: type what to search for".into());
            return;
        }
        if scope != Scope::All {
            return self.apply_replace(scope);
        }
        let (matches, files) = self.search.counts();
        if matches == 0 {
            self.message = Some("Nothing to replace".into());
            return;
        }
        self.prompt = Some(Prompt::choice(
            format!(
                "Replace {} across {} with '{}'?",
                occurrences(matches),
                files_text(files),
                self.search.replacement.text
            ),
            &["Replace", "Cancel"],
        ));
        self.prompt_action = PromptAction::ReplaceInFiles;
    }

    /// Replace All's prompt: Enter on the first choice replaces.
    pub(super) fn on_replace_in_files_key(&mut self, key: KeyEvent) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let replace = match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => prompt.chosen == Some(0),
            KeyCode::Esc => false,
            _ => return,
        };
        self.prompt = None;
        self.prompt_action = PromptAction::SaveAs;
        if replace {
            self.apply_replace(Scope::All);
        }
    }

    /// Replaces in `scope`, says what it did, and searches again.
    fn apply_replace(&mut self, scope: Scope) {
        let Some(replacer) = self.search.replacer() else {
            return;
        };
        let results = self.search.results();
        // A row drawn before new results came (a click in the same burst)
        // may name none.
        let targets: Vec<Target> = match scope {
            Scope::Match(file, m) => results
                .get(file)
                .and_then(|file| Some((file, file.matches.get(m)?)))
                .map(|(file, found)| (file.path.clone(), Some((found.line, found.range.clone()))))
                .into_iter()
                .collect(),
            Scope::File(file) => results
                .get(file)
                .map(|file| (file.path.clone(), None))
                .into_iter()
                .collect(),
            Scope::All => results.iter().map(|f| (f.path.clone(), None)).collect(),
        };
        let (mut replaced, mut files, mut large) = (0, 0, 0);
        let mut errors = Vec::new();
        for (path, only) in targets {
            let count = match self.doc_index(&path) {
                Some(index) => {
                    let ed = &mut self.workspace.docs_mut()[index];
                    // Large files are read-only.
                    if ed.buffer.is_large() {
                        large += 1;
                        continue;
                    }
                    let edits = edits_in(ed, &replacer, only.as_ref());
                    let count = edits.len();
                    ed.replace_ranges(edits);
                    count
                }
                None => match replace_on_disk(&path, &replacer, only.as_ref()) {
                    Ok(Some(count)) => count,
                    Ok(None) => {
                        large += 1;
                        continue;
                    }
                    Err(err) => {
                        errors.push(format!("{}: {err}", path.display()));
                        continue;
                    }
                },
            };
            replaced += count;
            files += usize::from(count > 0);
        }
        let mut message = if replaced == 0 && matches!(scope, Scope::Match(..)) {
            "The match changed since the search: search again".to_string()
        } else if replaced == 0 {
            "Nothing to replace".to_string()
        } else {
            format!(
                "Replaced {} across {} with '{}'",
                occurrences(replaced),
                files_text(files),
                self.search.replacement.text
            )
        };
        if large > 0 {
            message += &format!("; {} left out (read-only)", files_text(large));
        }
        if !errors.is_empty() {
            message += &format!("; failed in {}", errors.join(", "));
        }
        self.message = Some(message);
        self.refresh_git();
        self.start_search();
    }

    /// Ctrl+Shift+1 or a row's button: the selected match, or file.
    pub(super) fn replace_selected(&mut self) {
        match self.search.selected_scope() {
            Some(scope) => self.replace_in_files(scope),
            None => self.replace_in_files(Scope::All),
        }
    }

    /// A row's replace button: selects the row, then replaces it.
    pub(super) fn click_replace(&mut self, scope: Scope) {
        let row = match scope {
            Scope::Match(file, m) => Some(Row::Match(file, m)),
            Scope::File(file) => Some(Row::File(file)),
            Scope::All => None,
        };
        if let Some(row) = row {
            self.search.select_row(row);
        }
        self.focus = Focus::Sidebar;
        self.replace_in_files(scope);
    }
}

/// Edits for the matches in `ed`: all of them, or the one at `only` if it is
/// still there.
fn edits_in(
    ed: &Editor,
    replacer: &Replacer,
    only: Option<&(usize, Range<usize>)>,
) -> Vec<(Range<usize>, String)> {
    let lines = match only {
        Some(&(line, _)) => line..(line + 1).min(ed.buffer.len_lines()),
        None => 0..ed.buffer.len_lines(),
    };
    let mut edits = Vec::new();
    for line in lines {
        let text: String = ed.buffer.line_chars(line).collect();
        for (range, with) in replacer.line(&text) {
            if only.is_some_and(|(_, wanted)| *wanted != range) {
                continue;
            }
            let start = ed.buffer.char_idx(line, range.start);
            let end = ed.buffer.char_idx(line, range.end);
            edits.push((start..end, with));
        }
    }
    edits
}

/// Replaces in a file that isn't open, keeping its encoding and line endings
/// and leaving the other lines as they are (no trimming on save). Returns the
/// count; `None` for a large, read-only file.
fn replace_on_disk(
    path: &std::path::Path,
    replacer: &Replacer,
    only: Option<&(usize, Range<usize>)>,
) -> std::io::Result<Option<usize>> {
    let mut ed = Editor::new(Buffer::open(path)?);
    if ed.buffer.is_large() {
        return Ok(None);
    }
    let edits = edits_in(&ed, replacer, only);
    let count = edits.len();
    if count > 0 {
        ed.replace_ranges(edits);
        ed.buffer.save()?;
    }
    Ok(Some(count))
}

fn occurrences(n: usize) -> String {
    match n {
        1 => "1 occurrence".into(),
        n => format!("{n} occurrences"),
    }
}

fn files_text(n: usize) -> String {
    match n {
        1 => "1 file".into(),
        n => format!("{n} files"),
    }
}
