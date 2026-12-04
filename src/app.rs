//! Application loop, key bindings and mouse handling.

use std::sync::mpsc::Receiver;

use ratatui::{
    DefaultTerminal,
    crossterm::event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    layout::{Position, Rect},
};

use crate::{
    events::AppEvent,
    layout::{Areas, LayoutState},
    ui,
    workspace::Workspace,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Editor,
}

/// Screen geometry from the last render, for mouse hit-testing.
#[derive(Default)]
pub struct View {
    pub areas: Areas,
    /// Line numbers plus text: clicks here place the cursor.
    pub editor_body: Rect,
    /// The text cells, right of the line numbers.
    pub editor_text: Rect,
}

pub struct App {
    pub workspace: Workspace,
    pub layout: LayoutState,
    pub focus: Focus,
    pub view: View,
    /// One-shot message shown in the status bar until the next key press.
    pub message: Option<String>,
    /// Set while the sidebar border is being dragged.
    resizing_sidebar: bool,
    /// Set after Ctrl+Q with unsaved changes; a second Ctrl+Q quits.
    quit_armed: bool,
    should_quit: bool,
}

impl App {
    pub fn new(workspace: Workspace) -> Self {
        Self {
            workspace,
            layout: LayoutState::default(),
            focus: Focus::Editor,
            view: View::default(),
            message: None,
            resizing_sidebar: false,
            quit_armed: false,
            should_quit: false,
        }
    }

    /// Draws, then sleeps until events arrive; redraws only when one of them
    /// changed something.
    pub fn run(
        &mut self,
        terminal: &mut DefaultTerminal,
        events: &Receiver<AppEvent>,
    ) -> anyhow::Result<()> {
        let mut redraw = true;
        while !self.should_quit {
            if redraw {
                terminal.draw(|frame| ui::render(frame, self))?;
            }
            // Block for one event, then drain the queue so a burst (fast
            // typing, mouse drags) costs a single redraw.
            redraw = self.handle(events.recv()?)?;
            while let Ok(event) = events.try_recv() {
                redraw |= self.handle(event)?;
            }
        }
        Ok(())
    }

    /// Returns whether the screen needs a redraw.
    fn handle(&mut self, event: AppEvent) -> anyhow::Result<bool> {
        Ok(match event {
            AppEvent::Input(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                self.on_key(key);
                true
            }
            AppEvent::Input(Event::Mouse(mouse)) => self.on_mouse(mouse),
            AppEvent::Input(Event::Resize(..)) => true,
            AppEvent::Input(_) => false,
            AppEvent::InputFailed(err) => return Err(err.into()),
        })
    }

    fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        let quit_armed = std::mem::take(&mut self.quit_armed);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);

        // Workbench keys work in every part.
        match key.code {
            KeyCode::Char('q') if ctrl => {
                if !self.workspace.any_dirty() || quit_armed {
                    self.should_quit = true;
                } else {
                    self.quit_armed = true;
                    self.message = Some("Unsaved changes! Ctrl+Q again to eject anyway".into());
                }
                return;
            }
            KeyCode::Char('s') if ctrl => return self.save(),
            KeyCode::Char('b') if ctrl => {
                self.layout.sidebar_visible = !self.layout.sidebar_visible;
                if !self.layout.sidebar_visible {
                    self.focus = Focus::Editor;
                }
                return;
            }
            KeyCode::Char('0') if ctrl => {
                self.layout.sidebar_visible = true;
                self.focus = Focus::Sidebar;
                return;
            }
            KeyCode::Char('1') if ctrl => {
                self.focus = Focus::Editor;
                return;
            }
            KeyCode::PageUp if ctrl => return self.workspace.cycle(-1),
            KeyCode::PageDown if ctrl => return self.workspace.cycle(1),
            _ => {}
        }

        match self.focus {
            Focus::Sidebar => {
                if key.code == KeyCode::Esc {
                    self.focus = Focus::Editor;
                }
            }
            Focus::Editor => {
                let Some(ed) = self.workspace.active_mut() else {
                    return;
                };
                match key.code {
                    KeyCode::Char(c) if !ctrl && !alt => ed.insert_char(c),
                    KeyCode::Enter => ed.insert_newline(),
                    KeyCode::Tab => ed.insert_char('\t'),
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
        }
    }

    /// Returns whether the screen needs a redraw.
    fn on_mouse(&mut self, mouse: MouseEvent) -> bool {
        let at = Position::new(mouse.column, mouse.row);
        let areas = self.view.areas;
        let hits = |rect: Option<Rect>| rect.is_some_and(|r| r.contains(at));

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if hits(areas.sidebar_border()) {
                    self.resizing_sidebar = true;
                    false
                } else if hits(areas.sidebar) {
                    self.focus = Focus::Sidebar;
                    true
                } else if areas.editor.contains(at) {
                    self.focus = Focus::Editor;
                    self.click_editor(at);
                    true
                } else {
                    false
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                if self.resizing_sidebar {
                    if let Some(sidebar) = areas.sidebar {
                        let width = at.x.saturating_sub(sidebar.x) + 1;
                        self.layout.set_sidebar_width(width);
                    }
                    true
                } else if self.focus == Focus::Editor && self.view.editor_body.contains(at) {
                    self.click_editor(at);
                    true
                } else {
                    false
                }
            }
            MouseEventKind::Up(MouseButton::Left) => {
                self.resizing_sidebar = false;
                false
            }
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if areas.editor.contains(at) => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                self.workspace
                    .active_mut()
                    .map(|ed| ed.scroll_wheel(delta))
                    .is_some()
            }
            // Plain mouse moves arrive constantly: never redraw for them.
            _ => false,
        }
    }

    /// Clicks left of the text (on line numbers) go to the first visible column.
    fn click_editor(&mut self, at: Position) {
        let (body, text) = (self.view.editor_body, self.view.editor_text);
        if !body.contains(at) {
            return;
        }
        if let Some(ed) = self.workspace.active_mut() {
            ed.click(
                (at.y - text.y) as usize,
                at.x.saturating_sub(text.x) as usize,
            );
        }
    }

    fn save(&mut self) {
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let buffer = &mut ed.buffer;
        self.message = Some(if buffer.path().is_none() {
            "No file name (Save As is not implemented yet)".into()
        } else {
            match buffer.save() {
                Ok(()) => format!("Recorded {}", buffer.name()),
                Err(err) => format!("Save failed: {err}"),
            }
        });
    }
}
