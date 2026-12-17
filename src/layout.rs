//! Splits the screen into workbench parts.
//!
//! ```text
//! title bar
//! activity bar │ sidebar │ editor
//! ─────────────┴─────────┴────────  (status bar border)
//! status bar
//! ```
//!
//! With `vcrust.outerFrame` a border surrounds everything and the title sits on
//! its top edge. Without `vcrust.windowTitle` there is none: the frame's top
//! edge is a plain line, or unframed, the title bar's row goes to the rest.

use ratatui::layout::{Constraint, Layout, Rect};

/// The activity bar's shape: its width (right border included), the rows
/// each view's slot takes, how far apart slots start (boxed slots overlap a
/// row, neighbors sharing their edge) and where in a slot its icon goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivityBarSize {
    pub width: u16,
    pub slot: u16,
    pub pitch: u16,
    pub icon_row: u16,
    pub icon_col: u16,
    /// A word under each icon.
    pub labels: bool,
}

impl ActivityBarSize {
    /// `vcrust.activityBarSize`.
    pub fn current() -> Self {
        match crate::settings::current().activity_bar_size.as_str() {
            // Marker, icon, a space, the border; two rows a view.
            "compact" => Self {
                width: 4,
                slot: 2,
                pitch: 2,
                icon_row: 0,
                icon_col: 1,
                labels: false,
            },
            // Room for "Outline" under the icon; four rows a view, three
            // apart.
            "wide" => Self {
                width: 10,
                slot: 4,
                pitch: 3,
                icon_row: 1,
                icon_col: 4,
                labels: true,
            },
            // Marker, a space, the icon, two spaces, the border; three rows,
            // two apart.
            _ => Self {
                width: 6,
                slot: 3,
                pitch: 2,
                icon_row: 1,
                icon_col: 2,
                labels: false,
            },
        }
    }
}
pub const MIN_SIDEBAR_WIDTH: u16 = 15;
pub const MAX_SIDEBAR_WIDTH: u16 = 120;
pub const MIN_EDITOR_WIDTH: u16 = 20;
const DEFAULT_SIDEBAR_WIDTH: u16 = 30;

/// User-controlled layout settings.
pub struct LayoutState {
    pub sidebar_visible: bool,
    /// Including its right border.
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

    /// The same layout with the sidebar hidden, as a zoomed group shows.
    pub fn without_sidebar(&self) -> Self {
        Self {
            sidebar_visible: false,
            sidebar_width: self.sidebar_width,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Areas {
    /// The whole screen, when framed.
    pub frame: Option<Rect>,
    pub title: Rect,
    pub activity_bar: Rect,
    /// `None` when hidden or too narrow.
    pub sidebar: Option<Rect>,
    pub editor: Rect,
    /// The line above the status bar.
    pub status_border: Rect,
    pub status: Rect,
}

impl Areas {
    /// Parts of `area`; `framed` insets them unless the screen is too small,
    /// and `titled` keeps a title bar (the frame's top edge, when framed).
    pub fn compute(area: Rect, state: &LayoutState, framed: bool, titled: bool) -> Self {
        let framed = framed && area.width >= 3 && area.height >= 5;
        // Framed, the top edge is a row either way.
        let title_rows = u16::from(framed || titled);
        let [title, body] =
            Layout::vertical([Constraint::Length(title_rows), Constraint::Fill(1)]).areas(area);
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
        let [activity_bar, rest] = Layout::horizontal([
            Constraint::Length(ActivityBarSize::current().width),
            Constraint::Fill(1),
        ])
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

    /// The draggable right border of the sidebar.
    pub fn sidebar_border(&self) -> Option<Rect> {
        self.sidebar
            .map(|s| Rect::new(s.right().saturating_sub(1), s.y, 1, s.height))
    }
}

/// Fewest rows of the panel (header plus five lines), and of the editor above
/// it.
pub const MIN_PANEL_HEIGHT: u16 = 6;
const MIN_EDITOR_HEIGHT: u16 = 6;

/// The terminal panel takes `height` rows at the bottom, or the bottom third
/// with 0, within what leaves both their least; when the editor still fits.
pub fn split_panel(editor: Rect, height: u16) -> (Rect, Option<Rect>) {
    if editor.height < MIN_PANEL_HEIGHT + MIN_EDITOR_HEIGHT {
        return (editor, None);
    }
    let height = if height == 0 {
        editor.height / 3
    } else {
        height
    };
    let height = height.clamp(MIN_PANEL_HEIGHT, editor.height - MIN_EDITOR_HEIGHT);
    let [editor, panel] =
        Layout::vertical([Constraint::Fill(1), Constraint::Length(height)]).areas(editor);
    (editor, Some(panel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_takes_the_bottom_third() {
        let (editor, panel) = split_panel(Rect::new(0, 1, 80, 30), 0);
        assert_eq!(
            (editor, panel),
            (Rect::new(0, 1, 80, 20), Some(Rect::new(0, 21, 80, 10)))
        );
        assert_eq!(
            split_panel(Rect::new(0, 1, 80, 10), 0).1,
            None,
            "too low for both"
        );
        // A dragged height, kept within both parts' least.
        let at = |height| {
            split_panel(Rect::new(0, 1, 80, 30), height)
                .1
                .unwrap()
                .height
        };
        assert_eq!((at(12), at(2), at(40)), (12, 6, 24));
    }

    #[test]
    fn default_layout() {
        let areas = Areas::compute(
            Rect::new(0, 0, 100, 30),
            &LayoutState::default(),
            false,
            true,
        );
        assert_eq!(areas.title, Rect::new(0, 0, 100, 1));
        assert_eq!(areas.status, Rect::new(0, 29, 100, 1));
        assert_eq!(areas.status_border, Rect::new(0, 28, 100, 1));
        assert_eq!(areas.activity_bar, Rect::new(0, 1, 6, 27));
        assert_eq!(areas.sidebar, Some(Rect::new(6, 1, 30, 27)));
        assert_eq!(areas.editor, Rect::new(36, 1, 64, 27));
        assert_eq!(areas.sidebar_border(), Some(Rect::new(35, 1, 1, 27)));
    }

    #[test]
    fn without_a_title_bar_the_rest_takes_its_row() {
        let state = LayoutState::default();
        let area = Rect::new(0, 0, 100, 30);
        let titled = Areas::compute(area, &state, false, true);
        let bare = Areas::compute(area, &state, false, false);
        assert_eq!(bare.title.height, 0);
        assert_eq!(bare.activity_bar.y, 0);
        assert_eq!(bare.editor.height, titled.editor.height + 1);
        // Framed: the top edge stays, plain.
        let framed = Areas::compute(area, &state, true, false);
        assert_eq!(framed, Areas::compute(area, &state, true, true));
    }

    #[test]
    fn the_outer_frame_takes_a_cell_on_each_side_but_the_title() {
        let area = Rect::new(0, 0, 100, 30);
        let areas = Areas::compute(area, &LayoutState::default(), true, true);
        assert_eq!(areas.frame, Some(area));
        assert_eq!(areas.title, Rect::new(0, 0, 100, 1), "on the top edge");
        assert_eq!(areas.status, Rect::new(1, 28, 98, 1));
        assert_eq!(areas.status_border, Rect::new(1, 27, 98, 1));
        assert_eq!(areas.activity_bar, Rect::new(1, 1, 6, 26));
        assert_eq!(areas.sidebar, Some(Rect::new(7, 1, 30, 26)));
        assert_eq!(areas.editor, Rect::new(37, 1, 62, 26));

        let tiny = Areas::compute(Rect::new(0, 0, 2, 4), &LayoutState::default(), true, true);
        assert_eq!(tiny.frame, None, "no room for it");
    }

    #[test]
    fn hidden_sidebar_gives_editor_the_room() {
        let state = LayoutState {
            sidebar_visible: false,
            ..LayoutState::default()
        };
        let areas = Areas::compute(Rect::new(0, 0, 100, 30), &state, false, true);
        assert_eq!(areas.sidebar, None);
        assert_eq!(areas.editor, Rect::new(6, 1, 94, 27));
    }

    #[test]
    fn sidebar_shrinks_then_hides_on_narrow_terminals() {
        let state = LayoutState::default();
        let areas = Areas::compute(Rect::new(0, 0, 46, 10), &state, false, true);
        assert_eq!(areas.sidebar.map(|s| s.width), Some(20));
        assert_eq!(areas.editor.width, MIN_EDITOR_WIDTH);

        let areas = Areas::compute(Rect::new(0, 0, 32, 10), &state, false, true);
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
