//! Application loop, key bindings and mouse handling.

use std::{path::PathBuf, sync::mpsc::Receiver};

use ratatui::{
    DefaultTerminal,
    crossterm::event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    layout::{Position, Rect},
};

use crate::{
    buffer::LineEnding,
    events::AppEvent,
    explorer::Explorer,
    icons::{Activity, IconSet},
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
    /// The explorer's rows, below its headers.
    pub sidebar_tree: Rect,
    pub tabs: Vec<TabHit>,
    /// Each breadcrumb and the file or folder it stands for.
    pub breadcrumbs: Vec<(Rect, PathBuf)>,
    /// The status bar items that react to clicks.
    pub status_items: Vec<(Rect, StatusItem)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    /// `LF` / `CRLF`: converts the document to the other one.
    LineEnding,
}

/// Where a tab was drawn.
pub struct TabHit {
    pub index: usize,
    pub area: Rect,
    /// The close button (or the unsaved-changes dot, which takes its place).
    pub close: Rect,
}

pub struct App {
    pub workspace: Workspace,
    pub explorer: Explorer,
    pub icons: IconSet,
    pub layout: LayoutState,
    pub focus: Focus,
    pub view: View,
    /// One-shot message shown in the status bar until the next key press.
    pub message: Option<String>,
    /// Set while the sidebar border is being dragged.
    resizing_sidebar: bool,
    /// Set after Ctrl+Q with unsaved changes; a second Ctrl+Q quits.
    quit_armed: bool,
    /// Set after trying to close a tab with unsaved changes; closing the
    /// same tab again right away discards them.
    close_armed: Option<usize>,
    should_quit: bool,
}

impl App {
    pub fn new(workspace: Workspace, explorer: Explorer, icons: IconSet) -> Self {
        let mut app = Self {
            workspace,
            explorer,
            icons,
            layout: LayoutState::default(),
            focus: Focus::Editor,
            view: View::default(),
            message: None,
            resizing_sidebar: false,
            quit_armed: false,
            close_armed: None,
            should_quit: false,
        };
        app.reveal_active();
        app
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
        let redraw = match event {
            // Windows also reports key releases: act on presses and repeats.
            AppEvent::Input(Event::Key(key)) if key.kind != KeyEventKind::Release => {
                self.on_key(key);
                true
            }
            AppEvent::Input(Event::Mouse(mouse)) => self.on_mouse(mouse),
            AppEvent::Input(Event::Resize(..)) => true,
            AppEvent::Input(_) => false,
            AppEvent::InputFailed(err) => return Err(err.into()),
            AppEvent::FilesChanged(paths) => self.explorer.files_changed(&paths),
        };
        if let Some(error) = self.explorer.take_error() {
            self.message = Some(error);
            return Ok(true);
        }
        Ok(redraw)
    }

    fn on_key(&mut self, key: KeyEvent) {
        self.message = None;
        let quit_armed = std::mem::take(&mut self.quit_armed);
        let close_armed = self.close_armed.take();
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
            // Ctrl+Shift+E is VS Code's "show explorer".
            KeyCode::Char('0') if ctrl => return self.show_explorer(),
            KeyCode::Char('e' | 'E') if ctrl && key.modifiers.contains(KeyModifiers::SHIFT) => {
                return self.show_explorer();
            }
            KeyCode::Char('1') if ctrl => {
                self.focus = Focus::Editor;
                return;
            }
            KeyCode::Char('w') if ctrl => {
                if let Some(index) = self.workspace.active_index() {
                    self.close_tab(index, close_armed);
                }
                return;
            }
            // Ctrl+Tab and Ctrl+Shift+Tab need the kitty keyboard protocol;
            // Ctrl+PgUp/PgDn work everywhere.
            KeyCode::PageUp | KeyCode::BackTab if ctrl => {
                self.workspace.cycle(-1);
                return self.reveal_active();
            }
            KeyCode::PageDown | KeyCode::Tab if ctrl => {
                self.workspace.cycle(1);
                return self.reveal_active();
            }
            // Alt+1..8 go to that tab, Alt+9 to the last one.
            KeyCode::Char(c @ '1'..='9') if alt => {
                let count = self.workspace.docs().len();
                let index = match c {
                    '9' => count.saturating_sub(1),
                    _ => c as usize - '1' as usize,
                };
                self.workspace.activate(index);
                return self.reveal_active();
            }
            _ => {}
        }

        match self.focus {
            Focus::Sidebar => {
                let ex = &mut self.explorer;
                match key.code {
                    KeyCode::Esc => self.focus = Focus::Editor,
                    KeyCode::Up => ex.move_selection(-1),
                    KeyCode::Down => ex.move_selection(1),
                    KeyCode::PageUp => ex.page(-1),
                    KeyCode::PageDown => ex.page(1),
                    KeyCode::Home => ex.select_first(),
                    KeyCode::End => ex.select_last(),
                    KeyCode::Right => ex.expand_or_enter(),
                    KeyCode::Left => ex.collapse_or_leave(),
                    // Enter opens and moves to the editor; Space opens and
                    // stays in the tree.
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(path) = ex.activate() {
                            self.open_file(path, key.code == KeyCode::Enter);
                        }
                    }
                    _ => {}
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

        let close_armed = match mouse.kind {
            MouseEventKind::Down(_) => self.close_armed.take(),
            _ => None,
        };
        let tab_at = self.view.tabs.iter().find(|tab| tab.area.contains(at));

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) if let Some(tab) = tab_at => {
                let index = tab.index;
                if tab.close.contains(at) {
                    self.close_tab(index, close_armed);
                } else {
                    self.workspace.activate(index);
                    self.focus = Focus::Editor;
                    self.reveal_active();
                }
                true
            }
            MouseEventKind::Down(MouseButton::Middle) if let Some(tab) = tab_at => {
                self.close_tab(tab.index, close_armed);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some(&(_, item)) =
                    self.view.status_items.iter().find(|(r, _)| r.contains(at)) =>
            {
                self.click_status_item(item);
                true
            }
            MouseEventKind::Down(MouseButton::Left)
                if let Some((_, path)) =
                    self.view.breadcrumbs.iter().find(|(r, _)| r.contains(at)) =>
            {
                // VS Code opens a picker; showing the place in the explorer
                // serves the same purpose here.
                let path = path.clone();
                self.explorer.reveal(&path);
                self.show_explorer();
                true
            }
            MouseEventKind::Down(MouseButton::Left) => {
                if hits(areas.sidebar_border()) {
                    self.resizing_sidebar = true;
                    false
                } else if areas.activity_bar.contains(at) {
                    match ui::activity_at(areas.activity_bar, at) {
                        Some(activity) => {
                            self.click_activity(activity);
                            true
                        }
                        None => false,
                    }
                } else if hits(areas.sidebar) {
                    self.focus = Focus::Sidebar;
                    let tree = self.view.sidebar_tree;
                    if tree.contains(at)
                        && let Some(path) = self.explorer.click((at.y - tree.y) as usize)
                    {
                        // A single click opens a file, as in VS Code, and
                        // keeps the focus in the tree.
                        self.open_file(path, false);
                    }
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
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                let delta = if mouse.kind == MouseEventKind::ScrollUp {
                    -1
                } else {
                    1
                };
                if hits(areas.sidebar) {
                    self.explorer.scroll_wheel(delta);
                    true
                } else if areas.editor.contains(at) {
                    self.workspace
                        .active_mut()
                        .map(|ed| ed.scroll_wheel(delta))
                        .is_some()
                } else {
                    false
                }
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

    fn click_status_item(&mut self, item: StatusItem) {
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match item {
            StatusItem::LineEnding => {
                let ending = match ed.buffer.line_ending() {
                    LineEnding::Lf => LineEnding::Crlf,
                    LineEnding::Crlf => LineEnding::Lf,
                };
                ed.buffer.set_line_ending(ending);
                self.message = Some(format!("Line endings changed to {}", ending.label()));
            }
        }
    }

    fn show_explorer(&mut self) {
        self.layout.sidebar_visible = true;
        self.focus = Focus::Sidebar;
    }

    /// Clicking the shown view's icon hides the sidebar, as in VS Code.
    fn click_activity(&mut self, activity: Activity) {
        match activity {
            Activity::Explorer if self.layout.sidebar_visible => {
                self.layout.sidebar_visible = false;
                self.focus = Focus::Editor;
            }
            Activity::Explorer => self.show_explorer(),
            other => {
                self.message = Some(format!("{} is coming in a later version", other.title()));
            }
        }
    }

    /// Closes a tab. One with unsaved changes needs a second close, right
    /// after the first (`armed` is the tab the previous action armed).
    fn close_tab(&mut self, index: usize, armed: Option<usize>) {
        let Some(doc) = self.workspace.docs().get(index) else {
            return;
        };
        if doc.buffer.is_dirty() && armed != Some(index) {
            self.close_armed = Some(index);
            self.message = Some(format!(
                "{} has unsaved changes! Close it again to discard them",
                doc.buffer.name()
            ));
            return;
        }
        self.workspace.close(index);
        self.reveal_active();
    }

    fn open_file(&mut self, path: PathBuf, focus_editor: bool) {
        match self.workspace.open(&path) {
            Ok(()) => {
                self.reveal_active();
                if focus_editor {
                    self.focus = Focus::Editor;
                }
            }
            Err(err) => self.message = Some(format!("Cannot open {}: {err}", path.display())),
        }
    }

    /// Selects the active document in the explorer (`explorer.autoReveal`).
    fn reveal_active(&mut self) {
        if let Some(path) = self.workspace.active().and_then(|ed| ed.buffer.path()) {
            self.explorer.reveal(path);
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
