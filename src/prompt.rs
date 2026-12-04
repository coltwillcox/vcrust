//! A one-line path prompt, as VS Code's quick input: Save As asks for a
//! path there. Tab completes the name being typed from the folder it is in.

use std::{
    fs,
    path::{MAIN_SEPARATOR, Path},
};

/// Completions shown under the input.
pub const SHOWN: usize = 8;

pub struct Prompt {
    pub title: String,
    /// Whether there is text to type; without it, a choice among `matches`.
    pub input: bool,
    pub text: String,
    /// In chars.
    pub cursor: usize,
    /// The names Tab can complete to, after an ambiguous Tab.
    pub matches: Vec<String>,
    /// The match Tab put in last; Tab again puts in the next one.
    pub chosen: Option<usize>,
    /// The text before the name Tab is completing.
    stem: String,
}

impl Prompt {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            title: title.into(),
            input: true,
            cursor: text.chars().count(),
            text,
            matches: Vec::new(),
            chosen: None,
            stem: String::new(),
        }
    }

    /// A choice among `options`, the first one chosen.
    pub fn choice(title: impl Into<String>, options: &[&str]) -> Self {
        let mut prompt = Self::new(title, "");
        prompt.input = false;
        prompt.matches = options.iter().map(|o| o.to_string()).collect();
        prompt.chosen = Some(0);
        prompt
    }

    /// Up / Down in a choice.
    pub fn choose(&mut self, delta: isize) {
        if let Some(chosen) = self.chosen {
            let last = self.matches.len().saturating_sub(1);
            self.chosen = Some(chosen.saturating_add_signed(delta).min(last));
        }
    }

    fn byte(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(i, _)| i)
    }

    /// Typing ends the completion: the next Tab looks again.
    fn edited(&mut self) {
        self.matches.clear();
        self.chosen = None;
    }

    pub fn insert(&mut self, text: &str) {
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let at = self.byte(self.cursor);
        self.text.insert_str(at, &text);
        self.cursor += text.chars().count();
        self.edited();
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let at = self.byte(self.cursor);
            self.text.remove(at);
            self.edited();
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.text.chars().count() {
            let at = self.byte(self.cursor);
            self.text.remove(at);
            self.edited();
        }
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.text.chars().count());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.chars().count();
    }

    /// Tab: completes the last part of the path from the files in its
    /// folder (relative paths are in `root`). One match goes in whole, a
    /// folder with its separator; several go in as far as they agree, and
    /// are listed; Tab again goes through them.
    pub fn complete(&mut self, root: &Path) {
        if let Some(chosen) = self.chosen {
            let next = (chosen + 1) % self.matches.len();
            self.chosen = Some(next);
            self.text = format!("{}{}", self.stem, self.matches[next]);
            return self.end();
        }
        let split = self.text.rfind(is_separator).map_or(0, |i| i + 1);
        let (dir, name) = self.text.split_at(split);
        let folder = root.join(if dir.is_empty() { "." } else { dir });
        let Ok(entries) = fs::read_dir(&folder) else {
            return;
        };
        let mut matches: Vec<String> = entries
            .flatten()
            .filter_map(|entry| {
                let file = entry.file_name().to_string_lossy().into_owned();
                // Hidden files only when asked for with a leading dot.
                if !file.starts_with(name) || (file.starts_with('.') && !name.starts_with('.')) {
                    return None;
                }
                let is_dir = entry.path().is_dir();
                Some(if is_dir {
                    format!("{file}{MAIN_SEPARATOR}")
                } else {
                    file
                })
            })
            .collect();
        matches.sort();
        self.stem = dir.to_string();
        match matches.as_slice() {
            [] => {}
            [only] => {
                self.text = format!("{dir}{only}");
                self.end();
            }
            [first, rest @ ..] => {
                let common = rest.iter().fold(first.as_str(), |common, m| {
                    let len = common
                        .char_indices()
                        .zip(m.chars())
                        .take_while(|((_, a), b)| a == b)
                        .last()
                        .map_or(0, |((i, a), _)| i + a.len_utf8());
                    &common[..len]
                });
                if common.len() > name.len() {
                    self.text = format!("{dir}{common}");
                    self.end();
                } else {
                    // Nothing more in common: Tab again puts in the first.
                    self.chosen = Some(matches.len() - 1);
                }
                self.matches = matches;
            }
        }
    }
}

fn is_separator(c: char) -> bool {
    c == '/' || c == MAIN_SEPARATOR
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_at_the_cursor() {
        let mut prompt = Prompt::new("Save As", "ab");
        prompt.left();
        prompt.insert("é\n");
        assert_eq!((prompt.text.as_str(), prompt.cursor), ("aéb", 2));
        prompt.backspace();
        prompt.home();
        prompt.delete();
        assert_eq!(prompt.text, "b");
    }

    #[test]
    fn tab_completes_names_from_the_folder() {
        let root = std::env::temp_dir().join(format!("vcrust-prompt-{}", std::process::id()));
        fs::create_dir_all(root.join("src")).unwrap();
        for file in ["src/main.rs", "src/menu.rs", "src/app.rs", ".hidden"] {
            fs::write(root.join(file), "").unwrap();
        }
        let sep = MAIN_SEPARATOR;

        let mut prompt = Prompt::new("Save As", "s");
        prompt.complete(&root);
        assert_eq!(
            prompt.text,
            format!("src{sep}"),
            "a folder, with its separator"
        );

        prompt.insert("m");
        prompt.complete(&root);
        assert_eq!(
            prompt.text,
            format!("src{sep}m"),
            "main.rs and menu.rs agree on m"
        );
        assert_eq!(prompt.matches, ["main.rs", "menu.rs"]);
        prompt.complete(&root);
        assert_eq!(prompt.text, format!("src{sep}main.rs"));
        prompt.complete(&root);
        assert_eq!(
            prompt.text,
            format!("src{sep}menu.rs"),
            "Tab again: the next"
        );

        let mut prompt = Prompt::new("Save As", "src/a");
        prompt.complete(&root);
        assert_eq!(prompt.text, "src/app.rs");

        let mut prompt = Prompt::new("Save As", "");
        prompt.complete(&root);
        assert_eq!(prompt.text, format!("src{sep}"), "hidden files need a dot");

        fs::remove_dir_all(&root).unwrap();
    }
}
