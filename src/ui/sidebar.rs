//! The activity bar and the sidebar's Explorer, Search and Bookmarks views.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Position, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Borders,
};
use unicode_width::UnicodeWidthStr;

use super::{
    gradient_spans, label_style, purple_border, render_list_row, sidebar_title_style, underline_row,
};
use super::{lsp, popups::render_field, scm_view::render_source_control};
use crate::{
    app::{App, Focus},
    find::Button,
    git::ChangeKind,
    icons::Activity,
    search::Row,
    theme,
};

use crate::layout::ActivityBarSize;

mod activity;
mod bookmarks;
mod explorer;
mod search;

pub use activity::*;
use bookmarks::*;
use explorer::*;
use search::*;

pub(super) fn render_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let block = purple_border(Borders::RIGHT);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    match app.sidebar_view {
        Activity::SourceControl => render_source_control(frame, app, inner),
        Activity::Search => render_search(frame, app, inner),
        Activity::Outline => lsp::render_outline(frame, app, inner),
        Activity::Bookmarks => render_bookmarks(frame, app, inner),
        Activity::Run => super::run_view::render_run(frame, app, inner),
        Activity::Explorer => render_explorer(frame, app, inner),
    }
}
