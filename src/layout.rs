//! Splits the screen into VS Code's workbench parts.
//!
//! ```text
//! title bar
//! activity bar │ sidebar │ editor
//! ─────────────┴─────────┴────────  (status bar border)
//! status bar
//! ```
//!
//! With the outer frame (`vcrust.outerFrame`, as fm84's) a line runs around
//! the whole screen: the title bar is written on its top edge, and the rest
//! sits a cell in from the sides and the bottom.

use ratatui::layout::{Constraint, Layout, Rect};

/// Icon column plus its right border.
pub const ACTIVITY_BAR_WIDTH: u16 = 4;
pub const MIN_SIDEBAR_WIDTH: u16 = 15;
pub const MAX_SIDEBAR_WIDTH: u16 = 120;
pub const MIN_EDITOR_WIDTH: u16 = 20;
const DEFAULT_SIDEBAR_WIDTH: u16 = 30;

/// User-controlled layout settings.
pub struct LayoutState {
    pub sidebar_visible: bool,
    /// Includes the sidebar's right border.
    sidebar_width: u16,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            sidebar_visible: true,
            sidebar_width: DEFAULT_SIDEBAR_WIDTH,
        }
    }
}

impl LayoutState {
    pub fn sidebar_width(&self) -> u16 {
        self.sidebar_width
    }

    pub fn set_sidebar_width(&mut self, width: u16) {
        self.sidebar_width = width.clamp(MIN_SIDEBAR_WIDTH, MAX_SIDEBAR_WIDTH);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Areas {
    /// The whole screen, when the outer frame is drawn around it.
    pub frame: Option<Rect>,
    pub title: Rect,
    pub activity_bar: Rect,
    /// `None` when hidden, or when the terminal is too narrow for it.
    pub sidebar: Option<Rect>,
    pub editor: Rect,
    /// The full-width line above the status bar (`statusBar.border`).
    pub status_border: Rect,
    pub status: Rect,
}

impl Areas {
    /// The parts of `area`; with `framed`, inside the outer frame (unless
    /// the screen is too small to spare it).
    pub fn compute(area: Rect, state: &LayoutState, framed: bool) -> Self {
        let framed = framed && area.width >= 3 && area.height >= 5;
        let [title, body] =
            Layout::vertical([Constraint::Length(1), Constraint::Fill(1)]).areas(area);
        let body = if framed {
            Rect::new(
                body.x + 1,
                body.y,
                body.width - 2,
                body.height.saturating_sub(1),
            )
        } else {
            body
        };
        let [middle, status_border, status] = Layout::vertical([
            Constraint::Fill(1),
            Constraint::Length(1),
            Constraint::Length(1),
        ])
        .areas(body);
        let [activity_bar, rest] =
            Layout::horizontal([Constraint::Length(ACTIVITY_BAR_WIDTH), Constraint::Fill(1)])
                .areas(middle);

        let room = rest.width.saturating_sub(MIN_EDITOR_WIDTH);
        let sidebar_width = state.sidebar_width.min(room);
        let (sidebar, editor) = if state.sidebar_visible && sidebar_width >= MIN_SIDEBAR_WIDTH {
            let [sidebar, editor] =
                Layout::horizontal([Constraint::Length(sidebar_width), Constraint::Fill(1)])
                    .areas(rest);
            (Some(sidebar), editor)
        } else {
            (None, rest)
        };

        Self {
            frame: framed.then_some(area),
            title,
            activity_bar,
            sidebar,
            editor,
            status_border,
            status,
        }
    }

    /// The sidebar's right border column: drag it to resize.
    pub fn sidebar_border(&self) -> Option<Rect> {
        self.sidebar
            .map(|s| Rect::new(s.right().saturating_sub(1), s.y, 1, s.height))
    }
}

/// The terminal panel's share of the editor part: the bottom third (at
/// least a header and five lines), when the editors keep room too.
pub fn split_panel(editor: Rect) -> (Rect, Option<Rect>) {
    let height = (editor.height / 3).max(6);
    if editor.height < height + 6 {
        return (editor, None);
    }
    let [editor, panel] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(height)]).areas(editor);
    (editor, Some(panel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_takes_the_bottom_third() {
        let (editor, panel) = split_panel(Rect::new(0, 1, 80, 30));
        assert_eq!(
            (editor, panel),
            (Rect::new(0, 1, 80, 20), Some(Rect::new(0, 21, 80, 10)))
        );
        assert_eq!(
            split_panel(Rect::new(0, 1, 80, 10)).1,
            None,
            "too low for both"
        );
    }

    #[test]
    fn default_layout() {
        let areas = Areas::compute(Rect::new(0, 0, 100, 30), &LayoutState::default(), false);
        assert_eq!(areas.title, Rect::new(0, 0, 100, 1));
        assert_eq!(areas.status, Rect::new(0, 29, 100, 1));
        assert_eq!(areas.status_border, Rect::new(0, 28, 100, 1));
        assert_eq!(areas.activity_bar, Rect::new(0, 1, 4, 27));
        assert_eq!(areas.sidebar, Some(Rect::new(4, 1, 30, 27)));
        assert_eq!(areas.editor, Rect::new(34, 1, 66, 27));
        assert_eq!(areas.sidebar_border(), Some(Rect::new(33, 1, 1, 27)));
    }

    #[test]
    fn the_outer_frame_takes_a_cell_on_each_side_but_the_title() {
        let area = Rect::new(0, 0, 100, 30);
        let areas = Areas::compute(area, &LayoutState::default(), true);
        assert_eq!(areas.frame, Some(area));
        assert_eq!(areas.title, Rect::new(0, 0, 100, 1), "on the top edge");
        assert_eq!(areas.status, Rect::new(1, 28, 98, 1));
        assert_eq!(areas.status_border, Rect::new(1, 27, 98, 1));
        assert_eq!(areas.activity_bar, Rect::new(1, 1, 4, 26));
        assert_eq!(areas.sidebar, Some(Rect::new(5, 1, 30, 26)));
        assert_eq!(areas.editor, Rect::new(35, 1, 64, 26));

        let tiny = Areas::compute(Rect::new(0, 0, 2, 4), &LayoutState::default(), true);
        assert_eq!(tiny.frame, None, "no room for it");
    }

    #[test]
    fn hidden_sidebar_gives_editor_the_room() {
        let state = LayoutState {
            sidebar_visible: false,
            ..LayoutState::default()
        };
        let areas = Areas::compute(Rect::new(0, 0, 100, 30), &state, false);
        assert_eq!(areas.sidebar, None);
        assert_eq!(areas.editor, Rect::new(4, 1, 96, 27));
    }

    #[test]
    fn sidebar_shrinks_then_hides_on_narrow_terminals() {
        let state = LayoutState::default();
        let areas = Areas::compute(Rect::new(0, 0, 44, 10), &state, false);
        assert_eq!(areas.sidebar.map(|s| s.width), Some(20));
        assert_eq!(areas.editor.width, MIN_EDITOR_WIDTH);

        let areas = Areas::compute(Rect::new(0, 0, 30, 10), &state, false);
        assert_eq!(areas.sidebar, None);
    }

    #[test]
    fn sidebar_width_is_clamped() {
        let mut state = LayoutState::default();
        state.set_sidebar_width(3);
        assert_eq!(state.sidebar_width, MIN_SIDEBAR_WIDTH);
        state.set_sidebar_width(500);
        assert_eq!(state.sidebar_width, MAX_SIDEBAR_WIDTH);
    }
}
