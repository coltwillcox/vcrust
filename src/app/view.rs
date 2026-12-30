//! What the last frame drew where, for mouse hit tests: tabs, groups,
//! buttons, links and the status bar's items.

use std::path::PathBuf;

use ratatui::layout::{Position, Rect};

use super::{PeekHit, ScmButton, settings_tab};
use crate::{commands::Command, explorer, find::Button, layout::Areas};

/// The change peek below a gutter marker, by change index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub path: PathBuf,
    pub hunk: usize,
}

/// Peek buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeekButton {
    /// Stage the change.
    Stage,
    /// Revert the change.
    Revert,
    Previous,
    Next,
    Close,
}

/// Active tab buttons: diff controls or file history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffButton {
    OpenFile,
    ToggleInline,
    History,
    /// Alt+F5 / Shift+Alt+F5.
    NextChange,
    PreviousChange,
    /// A Markdown file's preview, beside it.
    Preview,
    /// From a preview to its file.
    PreviewSource,
}

/// A drawn diff: new side text area and the new line per row (`None`: filler or
/// removal).
#[derive(Clone, Debug, Default)]
pub struct DiffHit {
    pub group: usize,
    pub area: Rect,
    pub text: Rect,
    pub lines: Vec<Option<usize>>,
}

/// A changed block's button in a diff, shown while the mouse is on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockButton {
    pub group: usize,
    /// The block (change) index.
    pub block: usize,
    pub action: BlockAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockAction {
    Stage,
    Revert,
    Unstage,
}

impl BlockAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Stage => "Stage Block",
            Self::Revert => "Revert Block",
            Self::Unstage => "Unstage Block",
        }
    }
}

/// A diff row's stage (working tree) or unstage (staged) button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineStage {
    pub group: usize,
    /// The diff row.
    pub row: usize,
    pub unstage: bool,
}

/// The panel's views, by their header labels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelView {
    Problems,
    Console,
    Terminal,
}

/// A panel header button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelButton {
    New,
    Kill,
    /// Maximize the panel, or restore it.
    Maximize,
    Restore,
    Close,
    /// Problems filter box.
    Filter,
    /// Problems severity toggle: errors, warnings, infos.
    Severity(usize),
}

impl View {
    /// `at` without inlay hints to its left; on a hint, the char it precedes.
    pub fn unshift(&self, at: Position) -> Position {
        let row = self.inlays.iter().filter(|r| r.y == at.y);
        let before: u16 = row
            .clone()
            .filter(|r| r.right() <= at.x)
            .map(|r| r.width)
            .sum();
        let x = match row.clone().find(|r| r.contains(at)) {
            Some(hint) => hint.x - before,
            None => at.x - before,
        };
        Position { x, y: at.y }
    }
}

/// Where a link on screen goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// For the system to open.
    Url(String),
    /// A file a Markdown preview links to, for VCRust to open.
    File(PathBuf),
    /// A preview's `#heading` link: the group's preview scrolls to its line,
    /// `None` if no heading has that name.
    Heading {
        group: usize,
        anchor: String,
        line: Option<usize>,
    },
}

/// Last render geometry, for hit testing.
#[derive(Default)]
pub struct View {
    pub areas: Areas,
    /// Back and forward arrows: their group, whether forward.
    pub nav_arrows: Vec<(Rect, usize, bool)>,
    /// Line numbers plus text.
    pub editor_body: Rect,
    /// Text cells.
    pub editor_text: Rect,
    /// Sidebar view rows, below headers.
    pub sidebar_list: Rect,
    pub tabs: Vec<TabHit>,
    /// Per-group tab bars.
    pub tab_bars: Vec<TabBar>,
    /// Breadcrumbs and their paths.
    pub breadcrumbs: Vec<(Rect, PathBuf)>,
    /// Symbol breadcrumbs: group and name position.
    pub symbol_crumbs: Vec<(Rect, usize, (usize, usize))>,
    /// Clickable status items.
    pub status_items: Vec<(Rect, StatusItem)>,
    /// Visible lines aren't all highlighted: keep drawing while idle.
    pub highlight_pending: bool,
    /// Quick Open rows.
    pub quick_list: Rect,
    /// Gear menu, with border.
    pub menu: Rect,
    /// About dialog with border, and its buttons.
    pub about: Rect,
    pub about_buttons: Vec<(Rect, usize)>,
    /// Prompt with border, and each choice's row.
    pub prompt: Rect,
    pub prompt_rows: Vec<(Rect, usize)>,
    /// Settings editor parts.
    pub settings: settings_tab::SettingsHits,
    /// Find widget buttons and inputs.
    pub find_hits: Vec<(Rect, Button)>,
    /// Explorer header buttons.
    pub explorer_hits: Vec<(Rect, explorer::Action)>,
    /// The Run and Debug view's toolbar.
    pub debug_hits: Vec<(Rect, super::DebugButton)>,
    /// Outline header buttons: Follow Cursor (`true`), Sort By.
    pub outline_hits: Vec<(Rect, bool)>,
    /// Search input and toggles.
    pub search_hits: Vec<(Rect, Button)>,
    /// Search title buttons.
    pub search_actions: Vec<(Rect, crate::search::Action)>,
    /// Replace buttons on the selected search row.
    pub search_replace: Vec<(Rect, crate::search::Scope)>,
    /// Source Control input and buttons.
    pub scm_hits: Vec<(Rect, ScmButton)>,
    /// Graph commits.
    pub graph_list: Rect,
    /// Sidebar lists whose row under the mouse is highlighted, and rows in
    /// them that aren't (section headings).
    pub hover_lists: Vec<Rect>,
    pub no_hover: Vec<Rect>,
    /// Links on screen; `true`: in a Markdown preview, where a plain click
    /// follows one (elsewhere Ctrl+click).
    pub links: Vec<(Rect, LinkTarget, bool)>,
    /// The line between the changes and the graph, and what it splits.
    pub graph_sash: Rect,
    pub graph_split: Rect,
    /// Active cursor cell, for popups.
    pub cursor_cell: Option<Position>,
    /// PROBLEMS and TERMINAL titles (`true`: Problems).
    pub panel_views: Vec<(Rect, PanelView)>,
    /// Problems rows.
    pub problem_rows: Vec<(Rect, usize)>,
    /// Editor groups, in order.
    pub groups: Vec<GroupHit>,
    /// Markdown previews drawn: group, rows shown and lines in all.
    pub markdown_pages: Vec<(usize, usize, usize)>,
    /// Split buttons per group.
    pub split_buttons: Vec<(Rect, usize)>,
    /// Drawn diffs, their buttons, and the peek.
    pub diff_hits: Vec<DiffHit>,
    pub diff_buttons: Vec<(Rect, usize, DiffButton)>,
    pub peek: Rect,
    pub peek_buttons: Vec<(Rect, PeekButton)>,
    /// The definition or references peek, and its parts.
    pub location_peek: Rect,
    pub location_peek_hits: Vec<(Rect, PeekHit)>,
    /// A call row's spinner turns in the peek: redraw for its next frame.
    pub location_peek_spinning: bool,
    /// Sticky lines: row, group, line.
    pub sticky: Vec<(Rect, usize, usize)>,
    /// Focused editor's blame; click opens the commit.
    pub blame: Option<Rect>,
    /// Lightbulb; click shows code actions.
    pub lightbulb: Option<Rect>,
    /// Inlay hint areas.
    pub inlays: Vec<Rect>,
    /// Code lens titles: where, the group, and the lens.
    pub code_lenses: Vec<(Rect, usize, usize)>,
    /// A diff's `+` / `−` by each changed row: stage or unstage its lines.
    pub line_stage_buttons: Vec<(Rect, LineStage)>,
    /// Stage / Revert / Unstage Block over the changed block under the mouse.
    pub block_buttons: Vec<(Rect, BlockButton)>,
    /// The cassette is animating: redraw for its next frame.
    pub welcome_animating: bool,
    /// An editor glides to a new scroll: redraw for its next frame.
    pub gliding: bool,
    /// Zen mode's grid is on screen, scrolling.
    pub zen_grid: bool,
    /// The status bar shows a spinner: redraw for its next frame.
    pub spinning: bool,
    /// Toasts drawn, newest last; a click dismisses one.
    pub toasts: Vec<Rect>,
    /// Welcome tapes and their folders.
    pub tapes: Vec<(Rect, PathBuf)>,
    /// Conflict actions: area, group, conflict start line, action.
    pub conflict_actions: Vec<(Rect, usize, usize, crate::editor::ConflictAction)>,
    /// Terminal panel, tabs, buttons and screen.
    pub panel: Rect,
    pub panel_tabs: Vec<(Rect, usize)>,
    pub panel_buttons: Vec<(Rect, PanelButton)>,
    pub panel_screen: Rect,
    /// Minimap and its first line.
    pub minimap: Rect,
    pub minimap_top: usize,
    /// `vcrust.tabBorder`'s lines under the tab bars.
    pub tab_borders: Vec<Rect>,
    /// Scrollbars drawn in editor groups.
    pub scrollbars: Vec<ScrollbarHit>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusItem {
    /// Opens the branch picker.
    Branch,
    /// Pull/push counts; click syncs.
    Sync,
    /// No upstream; click publishes.
    Publish,
    /// Opens Problems.
    Problems,
    /// Goes to the next conflict.
    Conflicts,
    /// `◆ 2/5`, this file's bookmarks of all; opens the Bookmarks view.
    Bookmarks,
    /// The cursor line's blame (`vcrust.blamePosition`); opens its commit.
    Blame,
    /// `LF` / `CRLF`; click converts.
    LineEnding,
    /// `UTF-8`; reopen or save with an encoding.
    Encoding,
    /// `Ln 3, Col 7`; Go to Line.
    Position,
    /// `Spaces: 4`; indentation actions.
    Indentation,
    /// `Rust`; Change Language Mode.
    Language,
    /// An idle hint command.
    Run(Command),
    /// PLAY/REC badge and server progress; tooltip only.
    Badge,
    /// The bell; lists notifications.
    Notifications,
    Progress,
}

/// A scrollbar drawn in an editor group: its column and what it showed.
#[derive(Clone, Copy, Debug)]
pub struct ScrollbarHit {
    pub group: usize,
    pub area: Rect,
    pub bar: crate::scrollbar::Bar,
    pub axis: crate::scrollbar::Axis,
}

/// An editor group's drawn area.
#[derive(Clone, Copy, Debug, Default)]
pub struct GroupHit {
    /// Tabs, breadcrumbs and editor.
    pub area: Rect,
    pub body: Rect,
    pub text: Rect,
    pub minimap: Rect,
    pub minimap_top: usize,
}

/// A drawn tab bar: first shown tab, and the furthest first tab that keeps the
/// last whole.
#[derive(Clone, Copy, Debug)]
pub struct TabBar {
    pub group: usize,
    pub area: Rect,
    pub first: usize,
    pub max_first: usize,
    /// Overflow arrows `‹` and `›`.
    pub arrows: Option<(Rect, Rect)>,
}

/// A drawn tab.
#[derive(Clone, Copy, Debug)]
pub struct TabHit {
    pub group: usize,
    pub index: usize,
    pub area: Rect,
    /// Close button (or unsaved dot).
    pub close: Rect,
}
