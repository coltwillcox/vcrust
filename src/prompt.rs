//! A one-line path prompt, as VS Code's quick input: Save As asks for a
//! path there. Tab completes the name being typed from the folder it is in.

use std::{
    fs,
    path::{MAIN_SEPARATOR, Path},
};

use crate::field::Field;

/// Completions shown under the input.
pub const SHOWN: usize = 8;

pub struct Prompt {
    pub title: String,
    /// Whether there is text to type; without it, a choice among `matches`.
    pub input: bool,
    pub field: Field,
    /// The names Tab can complete to, after an ambiguous Tab.
    pub matches: Vec<String>,
    /// The match Tab put in last; Tab again puts in the next one.
    pub chosen: Option<usize>,
    /// The text before the name Tab is completing.
    stem: String,
}

impl Prompt {
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            input: true,
            field: Field::new(text),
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

    /// Typing ends the completion: the next Tab looks again.
    pub fn edited(&mut self) {
        self.matches.clear();
        self.chosen = None;
    }

    /// Tab: completes the last part of the path from the files in its
    /// folder (relative paths are in `root`). One match goes in whole, a
    /// folder with its separator; several go in as far as they agree, and
    /// are listed; Tab again goes through them.
    pub fn complete(&mut self, root: &Path) {
        if let Some(chosen) = self.chosen {
            let next = (chosen + 1) % self.matches.len();
            self.chosen = Some(next);
            self.field = Field::new(format!("{}{}", self.stem, self.matches[next]));
            return;
        }
        let text = self.field.text.clone();
        let split = text.rfind(is_separator).map_or(0, |i| i + 1);
        let (dir, name) = text.split_at(split);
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
                self.field = Field::new(format!("{dir}{only}"));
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
                    self.field = Field::new(format!("{dir}{common}"));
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
            prompt.field.text,
            format!("src{sep}"),
            "a folder, with its separator"
        );

        prompt.field.insert("m");
        prompt.edited();
        prompt.complete(&root);
        assert_eq!(
            prompt.field.text,
            format!("src{sep}m"),
            "main.rs and menu.rs agree on m"
        );
        assert_eq!(prompt.matches, ["main.rs", "menu.rs"]);
        prompt.complete(&root);
        assert_eq!(prompt.field.text, format!("src{sep}main.rs"));
        prompt.complete(&root);
        assert_eq!(
            prompt.field.text,
            format!("src{sep}menu.rs"),
            "Tab again: the next"
        );

        let mut prompt = Prompt::new("Save As", "src/a");
        prompt.complete(&root);
        assert_eq!(prompt.field.text, "src/app.rs");

        let mut prompt = Prompt::new("Save As", "");
        prompt.complete(&root);
        assert_eq!(
            prompt.field.text,
            format!("src{sep}"),
            "hidden files need a dot"
        );

        fs::remove_dir_all(&root).unwrap();
    }
}
