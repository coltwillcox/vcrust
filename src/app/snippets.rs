//! Snippets in the app: their variables, the user's snippet files (in the
//! suggestions, Insert Snippet and Configure Snippets), Tab between the
//! stops, and a stop's choices as a popup.

use std::path::Path;

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, lsp::Completion, lsp::CompletionItem};
use crate::{
    language,
    quick::{Item, QuickOpen, Target},
    snippet::{self, UserSnippet},
};

/// What a new snippet file holds, as VS Code writes it.
const TEMPLATE: &str = r#"{
	// Snippets for this language. Each has a name, the prefix that
	// suggests it, the body to insert and a description. In the body,
	// $1, $2... are tab stops, ${1:placeholder} a stop with its text,
	// ${1|one,two|} one with choices, $0 where the cursor ends, and
	// $TM_FILENAME, $CURRENT_YEAR... variables. For example:
	//
	// "Print to console": {
	// 	"prefix": "log",
	// 	"body": [
	// 		"console.log('$1');",
	// 		"$0"
	// 	],
	// 	"description": "Log output to console"
	// }
}
"#;

impl App {
    /// The variables of a snippet put in the active editor at its cursor.
    /// The clipboard is read only when `source` asks for it.
    pub(super) fn snippet_context(&mut self, source: &str) -> snippet::Context {
        let clipboard = if source.contains("CLIPBOARD") {
            self.clipboard
                .paste()
                .map(|clip| clip.text)
                .unwrap_or_default()
        } else {
            String::new()
        };
        let root = self.workspace.root().to_path_buf();
        let Some(ed) = self.workspace.active() else {
            return snippet::Context {
                root,
                clipboard,
                ..Default::default()
            };
        };
        let cursor = ed.cursor();
        let line: String = ed.buffer.line_chars(cursor.line).collect();
        let chars: Vec<char> = line.chars().collect();
        let word_char = |c: &char| c.is_alphanumeric() || *c == '_';
        let start = chars[..cursor.col.min(chars.len())]
            .iter()
            .rev()
            .take_while(|c| word_char(c))
            .count();
        let word: String = chars[cursor.col.min(chars.len()) - start..]
            .iter()
            .take_while(|c| word_char(c))
            .collect();
        snippet::Context {
            file: ed.buffer.path().map(Path::to_path_buf),
            root,
            line,
            line_index: cursor.line,
            word,
            selection: ed.selected_text().unwrap_or_default(),
            clipboard,
            comment: ed.comment_markers(),
        }
    }

    /// The language of `path`: the one picked for it when it is the
    /// active file, else its name's.
    fn language_for(&self, path: &Path) -> &'static str {
        self.workspace
            .active()
            .filter(|ed| ed.buffer.path() == Some(path))
            .map_or_else(|| language::language_name(path), |ed| ed.language())
    }

    /// The user's snippets for the language of `path`.
    fn user_snippets_for(&self, path: &Path) -> Vec<UserSnippet> {
        let id = language::language_id(self.language_for(path));
        snippet::user_snippets(&id)
    }

    /// The user's snippets as suggestions: one per prefix.
    pub(super) fn user_snippet_items(&self, path: &Path) -> Vec<CompletionItem> {
        self.user_snippets_for(path)
            .into_iter()
            .flat_map(|s| {
                let detail = if s.description.is_empty() {
                    s.name.clone()
                } else {
                    s.description.clone()
                };
                s.prefixes
                    .iter()
                    .map(|prefix| CompletionItem::own(prefix, &s.body, &detail, true))
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// Without a language server: the user's snippets whose prefix the
    /// word from `col` starts.
    pub(super) fn suggest_user_snippets(&mut self, path: &Path, line: usize, col: usize) {
        let items = self.user_snippet_items(path);
        if items.is_empty() {
            return;
        }
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let cursor = ed.cursor();
        if cursor.line != line || cursor.col < col {
            return;
        }
        let typed: String = ed
            .buffer
            .line_chars(line)
            .skip(col)
            .take(cursor.col - col)
            .collect();
        self.completion = Completion::own(path.to_path_buf(), line, col, items, &typed);
    }

    /// A stop with choices shows them to pick from, as VS Code does.
    pub(super) fn show_snippet_choices(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let Some((at, choices)) = ed.snippet_choices() else {
            return;
        };
        let path = ed.buffer.path().map(Path::to_path_buf).unwrap_or_default();
        // In their order, not the alphabet's.
        let items = choices
            .iter()
            .enumerate()
            .map(|(i, c)| CompletionItem::own(c, c, "", false).sorted_as(format!("{i:06}")))
            .collect();
        self.completion = Completion::own(path, at.line, at.col, items, "");
    }

    /// Tab and Shift+Tab go between a snippet's stops, Esc leaves it.
    /// Returns whether the key was one of those.
    pub(super) fn on_snippet_key(&mut self, key: KeyEvent) -> bool {
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        if !ed.in_snippet()
            || key
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return false;
        }
        match key.code {
            KeyCode::Tab if !key.modifiers.contains(KeyModifiers::SHIFT) => {
                ed.next_stop(true);
            }
            KeyCode::BackTab | KeyCode::Tab => {
                ed.next_stop(false);
            }
            KeyCode::Esc => {
                ed.end_snippet();
                return true;
            }
            _ => return false,
        }
        self.completion = None;
        self.show_snippet_choices();
        true
    }

    /// Insert Snippet: the language's snippets to pick from.
    pub(super) fn pick_snippet(&mut self) {
        let Some(path) = self
            .workspace
            .active()
            .and_then(|ed| ed.buffer.path())
            .map(Path::to_path_buf)
        else {
            self.message = Some("Insert Snippet: save the file first".into());
            return;
        };
        let items: Vec<Item> = self
            .user_snippets_for(&path)
            .into_iter()
            .map(|s| Item {
                label: s.name,
                label_hits: Vec::new(),
                description: s.prefixes.join(", "),
                description_hits: Vec::new(),
                key: String::new(),
                target: Target::Snippet(s.body),
            })
            .collect();
        if items.is_empty() {
            let language = self.language_for(&path);
            self.message = Some(format!(
                "No snippets for {language}: Snippets: Configure Snippets makes the file"
            ));
            return;
        }
        let title = "Select a snippet";
        self.quick = Some(QuickOpen::list(self.workspace.root(), title, items));
    }

    /// Puts `body` in place of the selection, or at the cursor; the
    /// selection is `$TM_SELECTED_TEXT`.
    pub(super) fn insert_snippet(&mut self, body: &str) {
        let context = self.snippet_context(body);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let parsed = snippet::parse_with(body, &|name| snippet::variable(name, &context));
        let range = match ed.selection() {
            Some((start, end)) => {
                ed.buffer.char_idx(start.line, start.col)..ed.buffer.char_idx(end.line, end.col)
            }
            None => ed.cursor_index()..ed.cursor_index(),
        };
        ed.insert_snippet(range, &parsed);
        self.show_snippet_choices();
    }

    /// Snippets: Configure Snippets: the active language's snippet file,
    /// made the first time with an example to follow.
    pub(super) fn configure_snippets(&mut self) {
        let Some(dir) = snippet::user_dir() else {
            self.message = Some("No folder for the configuration".into());
            return;
        };
        let language = self
            .workspace
            .active()
            .map_or("Plain Text", |ed| ed.language());
        let path = dir.join(format!("{}.json", language::language_id(language)));
        if !path.exists() {
            let made = std::fs::create_dir_all(&dir)
                .and_then(|()| crate::paths::write_atomically(&path, TEMPLATE.as_bytes()));
            if let Err(err) = made {
                self.message = Some(format!("Cannot make {}: {err}", path.display()));
                return;
            }
        }
        self.open_file(path, true);
    }
}
