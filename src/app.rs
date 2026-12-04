//! Application loop and key bindings.

use ratatui::{
    DefaultTerminal,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
};

use crate::{editor::Editor, ui};

pub struct App {
    pub editor: Editor,
    /// One-shot message shown in the status bar until the next key press.
    pub message: Option<String>,
    /// Set after Ctrl+Q on a dirty buffer; a second Ctrl+Q quits.
    quit_armed: bool,
    should_quit: bool,
}

impl App {
    pub fn new(editor: Editor) -> Self {
        Self {
            editor,
            message: None,
            quit_armed: false,
            should_quit: false,
        }
    }

    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> anyhow::Result<()> {
        while !self.should_quit {
            terminal.draw(|frame| ui::render(frame, self))?;
            // Resize and other events just fall through to a redraw.
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                self.on_key(key);
            }
        }
        Ok(())
    }

    fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        let quit_armed = std::mem::take(&mut self.quit_armed);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let ed = &mut self.editor;

        match key.code {
            KeyCode::Char('q') if ctrl => {
                if !ed.buffer.is_dirty() || quit_armed {
                    self.should_quit = true;
                } else {
                    self.quit_armed = true;
                    self.message = Some("Unsaved changes! Ctrl+Q again to eject anyway".into());
                }
            }
            KeyCode::Char('s') if ctrl => self.save(),
            KeyCode::Char(c) if !ctrl && !alt => ed.insert_char(c),
            KeyCode::Enter => ed.insert_newline(),
            KeyCode::Tab => ed.insert_tab(),
            KeyCode::Backspace => ed.backspace(),
            KeyCode::Delete => ed.delete(),
            KeyCode::Left => ed.move_left(),
            KeyCode::Right => ed.move_right(),
            KeyCode::Up => ed.move_up(),
            KeyCode::Down => ed.move_down(),
            KeyCode::Home => ed.move_home(),
            KeyCode::End => ed.move_end(),
            KeyCode::PageUp => ed.page_up(),
            KeyCode::PageDown => ed.page_down(),
            _ => {}
        }
    }

    fn save(&mut self) {
        if self.editor.buffer.path().is_none() {
            self.message = Some("No file name (Save As is not implemented yet)".into());
            return;
        }
        self.message = Some(match self.editor.buffer.save() {
            Ok(()) => format!("Recorded {}", self.editor.buffer.name()),
            Err(err) => format!("Save failed: {err}"),
        });
    }
}
