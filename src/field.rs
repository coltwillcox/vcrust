//! A one-line text input: the Save As path, the find and replace boxes,
//! Quick Open. The cursor counts chars.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    /// In chars.
    pub cursor: usize,
    /// The whole text is selected, as a box opened with text in it shows
    /// it: typing replaces it, a move drops the selection.
    pub all_selected: bool,
}

impl Field {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            cursor: text.chars().count(),
            text,
            all_selected: false,
        }
    }

    /// Replaces the text, the cursor at its end, all of it selected.
    pub fn set_selected(&mut self, text: impl Into<String>) {
        *self = Self::new(text);
        self.all_selected = !self.text.is_empty();
    }

    fn byte(&self, chars: usize) -> usize {
        self.text
            .char_indices()
            .nth(chars)
            .map_or(self.text.len(), |(i, _)| i)
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    /// Typing over the selection replaces it: returns whether it was there.
    fn take_selection(&mut self) -> bool {
        if std::mem::take(&mut self.all_selected) {
            self.text.clear();
            self.cursor = 0;
            return true;
        }
        false
    }

    /// Inserts at the cursor; line breaks and other control chars are left
    /// out.
    pub fn insert(&mut self, text: &str) {
        self.take_selection();
        let text: String = text.chars().filter(|c| !c.is_control()).collect();
        let at = self.byte(self.cursor);
        self.text.insert_str(at, &text);
        self.cursor += text.chars().count();
    }

    /// Returns whether anything was deleted.
    pub fn backspace(&mut self) -> bool {
        if self.take_selection() {
            return true;
        }
        if self.cursor == 0 {
            return false;
        }
        self.cursor -= 1;
        let at = self.byte(self.cursor);
        self.text.remove(at);
        true
    }

    /// Returns whether anything was deleted.
    pub fn delete(&mut self) -> bool {
        if self.take_selection() {
            return true;
        }
        if self.cursor >= self.len() {
            return false;
        }
        let at = self.byte(self.cursor);
        self.text.remove(at);
        true
    }

    /// Ctrl+Backspace: back to the start of the word before the cursor.
    /// Returns whether anything was deleted.
    pub fn delete_word(&mut self) -> bool {
        if self.take_selection() {
            return true;
        }
        let chars: Vec<char> = self.text.chars().collect();
        let mut start = self.cursor;
        while start > 0 && chars[start - 1].is_whitespace() {
            start -= 1;
        }
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let kind = start.checked_sub(1).map(|i| word(chars[i]));
        while start > 0 && Some(word(chars[start - 1])) == kind && !chars[start - 1].is_whitespace()
        {
            start -= 1;
        }
        if start == self.cursor {
            return false;
        }
        let (from, to) = (self.byte(start), self.byte(self.cursor));
        self.text.replace_range(from..to, "");
        self.cursor = start;
        true
    }

    pub fn left(&mut self) {
        if std::mem::take(&mut self.all_selected) {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    pub fn right(&mut self) {
        self.all_selected = false;
        self.cursor = (self.cursor + 1).min(self.len());
    }

    pub fn home(&mut self) {
        self.all_selected = false;
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.all_selected = false;
        self.cursor = self.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_at_the_cursor() {
        let mut field = Field::new("ab");
        field.left();
        field.insert("é\n");
        assert_eq!((field.text.as_str(), field.cursor), ("aéb", 2));
        field.backspace();
        field.home();
        field.delete();
        assert_eq!(field.text, "b");
    }

    #[test]
    fn typing_replaces_a_selected_text() {
        let mut field = Field::default();
        field.set_selected("needle");
        field.insert("x");
        assert_eq!(field.text, "x");
        field.set_selected("needle");
        field.end();
        field.insert("s");
        assert_eq!(field.text, "needles", "a move drops the selection");
        field.set_selected("needle");
        assert!(field.backspace());
        assert_eq!(field.text, "");
    }

    #[test]
    fn deletes_a_word() {
        let mut field = Field::new("fn main(  ");
        field.delete_word();
        assert_eq!(field.text, "fn main");
        field.delete_word();
        assert_eq!(field.text, "fn ");
        field.delete_word();
        assert_eq!(field.text, "");
        assert!(!field.delete_word());
    }
}
