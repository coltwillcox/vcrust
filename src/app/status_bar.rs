//! Status bar items and the pickers they open: language, indentation,
//! tab size and encoding.

use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent};

use crate::{
    buffer::{Encoding, LineEnding},
    commands::Command,
    git::Op,
    prompt::Prompt,
    quick::{self, QuickOpen},
};

use super::{App, Focus, PromptAction, StatusItem, read_only_message};

/// Commands the idle status bar may name, with a word or two for each; three
/// show, a different draw each run. Ctrl+Shift keys kitty keeps are left out.
pub(crate) const KEY_HINTS: &[(Command, &str)] = &[
    (Command::Save, "save"),
    (Command::ToggleSidebar, "sidebar"),
    (Command::Quit, "quit"),
    (Command::QuickOpen, "go to file"),
    (Command::OpenFile, "open file"),
    (Command::OpenFolder, "open folder"),
    (Command::GoToLine, "go to line"),
    (Command::ToggleTerminal, "terminal"),
    (Command::SplitEditor, "split"),
    (Command::Find, "find"),
    (Command::Replace, "replace"),
    (Command::ToggleComment, "comment"),
    (Command::ToggleWordWrap, "word wrap"),
    (Command::OpenSettings, "settings"),
    (Command::SelectTheme, "themes"),
    (Command::NewFile, "new file"),
    (Command::OpenRecent, "recent folders"),
    (Command::SaveAll, "save all"),
    (Command::CloseEditor, "close tab"),
    (Command::GoBack, "go back"),
    (Command::MarkdownPreview, "preview"),
    (Command::ToggleMinimap, "minimap"),
    (Command::ToggleBlame, "blame"),
    (Command::GitViewFileHistory, "file history"),
    (Command::GitStash, "stash"),
    (Command::GoToDefinition, "definition"),
    (Command::FormatDocument, "format"),
    (Command::QuickFix, "quick fix"),
    (Command::NextProblem, "next problem"),
    (Command::KeyboardShortcuts, "shortcuts"),
    (Command::AddSelectionToNextFindMatch, "next match"),
    (Command::MoveLineUp, "move line"),
    (Command::ExpandSelection, "expand selection"),
    (Command::ChangeLanguageMode, "language"),
    (Command::ToggleMaximizeEditorGroup, "zoom group"),
];

/// `KEY_HINTS` in a random order (Fisher-Yates, seeded by std's random
/// hasher keys).
pub(crate) fn shuffled_key_hints() -> Vec<(Command, &'static str)> {
    use std::hash::{BuildHasher, Hasher};
    let mut seed = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
        | 1;
    let mut hints = KEY_HINTS.to_vec();
    for i in (1..hints.len()).rev() {
        // xorshift64
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        hints.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    hints
}

/// How long the badge shows a rewind or fast-forward.
const TAPE_FLASH: Duration = Duration::from_millis(800);

/// What the status bar's badge flashes for undo, redo and Ctrl+Home / End.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TapeFlash {
    Rewind,
    FastForward,
}

impl TapeFlash {
    pub fn badge(self) -> &'static str {
        match self {
            TapeFlash::Rewind => " ◀◀ REW ",
            TapeFlash::FastForward => " ▶▶ FF ",
        }
    }

    /// The flash from now, if `vcrust.tapeFlash` is on.
    pub fn start(self) -> Option<(TapeFlash, Instant)> {
        crate::settings::current()
            .tape_flash
            .then(|| (self, Instant::now()))
    }
}

impl App {
    pub(super) fn click_status_item(&mut self, item: StatusItem) {
        if item == StatusItem::Branch {
            return self.pick_branch(false);
        }
        if item == StatusItem::Sync {
            return self.confirm_sync();
        }
        if item == StatusItem::Publish {
            return self.run_git(Op::Publish);
        }
        if item == StatusItem::Problems {
            return self.toggle_problems();
        }
        if item == StatusItem::Conflicts {
            self.focus = Focus::Editor;
            return self.go_to_conflict(true);
        }
        if item == StatusItem::Bookmarks {
            return self.run_command(Command::ShowBookmarks);
        }
        if item == StatusItem::Blame {
            return self.open_blame();
        }
        if item == StatusItem::Position {
            return self.run_command(Command::GoToLine);
        }
        if item == StatusItem::Indentation {
            return self.pick_indentation();
        }
        if item == StatusItem::Language {
            return self.run_command(Command::ChangeLanguageMode);
        }
        if item == StatusItem::Notifications {
            return self.show_notifications();
        }
        if let StatusItem::Run(command) = item {
            return self.run_command(command);
        }
        if item == StatusItem::LineEnding && self.refuse_read_only() {
            return;
        }
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match item {
            StatusItem::Branch
            | StatusItem::Sync
            | StatusItem::Publish
            | StatusItem::Problems
            | StatusItem::Conflicts
            | StatusItem::Bookmarks
            | StatusItem::Blame
            | StatusItem::Position
            | StatusItem::Indentation
            | StatusItem::Language
            | StatusItem::Run(_)
            | StatusItem::Badge
            | StatusItem::Notifications
            | StatusItem::Progress => {}
            StatusItem::Encoding => {
                self.prompt = Some(Prompt::choice(
                    "Select Action",
                    &["Reopen with Encoding", "Save with Encoding"],
                ));
                self.prompt_action = PromptAction::EncodingAction;
            }
            StatusItem::LineEnding => {
                let ending = match ed.buffer.line_ending() {
                    LineEnding::Lf => LineEnding::Crlf,
                    LineEnding::Crlf => LineEnding::Lf,
                };
                ed.set_line_ending(ending);
                self.message = Some(format!("Line endings changed to {}", ending.label()));
            }
        }
    }

    /// Language picker, the active one first.
    pub(super) fn pick_language(&mut self) {
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let current = ed.language();
        let detected = ed
            .buffer
            .path()
            .map_or("Plain Text", crate::language::language_name);
        let mut languages: Vec<&'static str> = crate::language::LANGUAGES
            .iter()
            .map(|&(name, _)| name)
            .collect();
        languages.sort_by_key(|&name| name != current);
        let items = languages
            .into_iter()
            .map(|name| quick::Item {
                label: name.into(),
                label_hits: Vec::new(),
                description: match name {
                    _ if name == current => "(current)".into(),
                    _ if name == detected => "(its file's)".into(),
                    _ => String::new(),
                },
                description_hits: Vec::new(),
                key: String::new(),
                target: quick::Target::Language(name),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, "Select Language Mode", items));
    }

    /// Indentation actions.
    fn pick_indentation(&mut self) {
        let commands = [
            Command::IndentUsingSpaces,
            Command::IndentUsingTabs,
            Command::ChangeTabSize,
            Command::ConvertIndentationToSpaces,
            Command::ConvertIndentationToTabs,
        ];
        let items = commands
            .into_iter()
            .map(|command| quick::Item {
                label: command.title().into(),
                label_hits: Vec::new(),
                description: String::new(),
                description_hits: Vec::new(),
                key: command.key_label(),
                target: quick::Target::Command(command),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        self.quick = Some(QuickOpen::list(&root, "Select Action", items));
    }

    /// Tab size 1 to 8, or to the current one if larger (global).
    pub(super) fn pick_tab_size(&mut self) {
        let current = crate::text::tab_size();
        let items = (1..=current.max(8))
            .map(|size| quick::Item {
                label: size.to_string(),
                label_hits: Vec::new(),
                description: if size == current {
                    "(current) editor.tabSize".into()
                } else {
                    "editor.tabSize".into()
                },
                description_hits: Vec::new(),
                key: String::new(),
                target: quick::Target::TabSize(size),
            })
            .collect();
        let root = self.workspace.root().to_path_buf();
        let mut pick = QuickOpen::list(&root, "Select Tab Size", items);
        pick.selected = current - 1;
        self.quick = Some(pick);
    }

    /// Encoding pickers: reopen or save, then the encoding.
    pub(super) fn on_encoding_key(&mut self, key: KeyEvent) {
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        match key.code {
            KeyCode::Up => return prompt.choose(-1),
            KeyCode::Down => return prompt.choose(1),
            KeyCode::Enter => {}
            KeyCode::Esc => {
                self.prompt = None;
                self.prompt_action = PromptAction::SaveAs;
                return;
            }
            _ => return,
        }
        let chosen = prompt.chosen.unwrap_or(0);
        self.prompt = None;
        let action = std::mem::replace(&mut self.prompt_action, PromptAction::SaveAs);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match action {
            PromptAction::EncodingAction => {
                let save = chosen == 1;
                if !save && ed.buffer.path().is_none() {
                    self.message = Some("Save the file first: it has nothing to reopen".into());
                    return;
                }
                let names: Vec<&str> = Encoding::ALL.iter().map(|e| e.name()).collect();
                let title = if save {
                    "Select File Encoding to Save with"
                } else {
                    "Select File Encoding to Reopen File"
                };
                let mut prompt = Prompt::choice(title, &names);
                prompt.chosen = Encoding::ALL
                    .iter()
                    .position(|&e| e == ed.buffer.encoding());
                self.prompt = Some(prompt);
                self.prompt_action = PromptAction::Encoding { save };
            }
            PromptAction::Encoding { save } => {
                if save && ed.buffer.is_large() {
                    self.message = Some(read_only_message(ed));
                    return;
                }
                let encoding = Encoding::ALL[chosen.min(Encoding::ALL.len() - 1)];
                let name = ed.buffer.name();
                self.message = Some(if save {
                    match ed.save_with(encoding) {
                        Ok(()) => format!("Recorded {name} in {}", encoding.label()),
                        Err(err) => format!("Cannot save in {}: {err}", encoding.label()),
                    }
                } else {
                    match ed.reopen_with(encoding) {
                        Ok(()) => {
                            format!("Reopened {name} in {} (Ctrl+Z goes back)", encoding.label())
                        }
                        Err(err) => format!("Cannot reopen {name}: {err}"),
                    }
                });
                self.refresh_git();
            }
            _ => {}
        }
    }

    /// The badge's flash, while it lasts.
    /// `vcrust.pauseBadge`: the terminal has lost focus.
    pub fn paused(&self) -> bool {
        !self.window_focused && crate::settings::current().pause_badge
    }

    pub fn tape_flash(&self) -> Option<TapeFlash> {
        let (flash, at) = self.tape_flash?;
        (at.elapsed() < TAPE_FLASH).then_some(flash)
    }

    /// Time till the badge's flash ends, to redraw it.
    pub(super) fn tape_flash_wait(&self) -> Option<Duration> {
        let (_, at) = self.tape_flash?;
        self.tape_flash()
            .map(|_| TAPE_FLASH.saturating_sub(at.elapsed()))
    }
}
