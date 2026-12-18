//! Mouse: clicks, drags (text selection, minimap slider, scrollbar thumb,
//! sidebar resize, explorer moves) and the wheel.

use std::time::Instant;

use ratatui::{
    crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind},
    layout::Position,
};

use super::{App, DOUBLE_CLICK, DiffButton, Focus, PeekButton, PeekHit, TabHit};
use crate::workspace::TabDrop;
use crate::{diff::DiffKind, icons::Activity, minimap, scrollbar::Axis, search::Row, ui};

/// Columns per sideways wheel step.
const WHEEL_COLUMNS: isize = 6;

impl App {
    /// Returns whether to redraw.
    pub(super) fn on_mouse(&mut self, mouse: MouseEvent) -> bool {
        let at = Position::new(mouse.column, mouse.row);
        // The activity bar's tint follows the mouse, menus open or not.
        let mut tint_moved = false;
        if mouse.kind == MouseEventKind::Moved {
            let bar = self.view.areas.activity_bar;
            let open = self.open_view();
            let over = bar
                .contains(at)
                .then(|| ui::activity_at(bar, at, open))
                .flatten();
            tint_moved = std::mem::replace(&mut self.activity_hover, over) != over;
        }
        // So does the sidebar row's highlight; not while dragging.
        if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Drag(_)) {
            let row = match mouse.kind {
                MouseEventKind::Moved => self
                    .view
                    .hover_lists
                    .iter()
                    .find(|list| list.contains(at))
                    .map(|list| ratatui::layout::Rect::new(list.x, at.y, list.width, 1)),
                _ => None,
            };
            tint_moved |= std::mem::replace(&mut self.sidebar_hover, row) != row;
        }
        // A link under the mouse with Ctrl held, as one to Ctrl+click. Resting
        // on one, Ctrl alone is reported, to show it without moving.
        if mouse.kind == MouseEventKind::Moved {
            self.mouse_at = Some(at);
            // A diff's block buttons show over the change under the mouse.
            let block = self.block_under(at);
            tint_moved |= std::mem::replace(&mut self.diff_block_hover, block) != block;
            // A faint breakpoint shows where a click would set one.
            let cell = self.breakpoint_cell_line(at);
            tint_moved |= std::mem::replace(&mut self.breakpoint_hover, cell) != cell;
            let over = self
                .link_rect_at(at)
                .filter(|_| crate::settings::current().link_underline);
            crate::terminal::report_all_keys(over.is_some());
            let ctrl = mouse.modifiers.contains(KeyModifiers::CONTROL);
            let link = over.filter(|_| ctrl);
            tint_moved |= std::mem::replace(&mut self.link_hover, link) != link;
        }
        if self.menu.is_some() {
            return self.on_menu_mouse(mouse, at) | tint_moved;
        }
        if self.about.is_some() {
            return self.on_about_mouse(mouse, at) | tint_moved;
        }
        if mouse.kind == MouseEventKind::Moved {
            return self.hover_at(at) | tint_moved;
        }
        // Any other mouse action closes a hover; a press closes popups too.
        self.hover = None;
        if matches!(mouse.kind, MouseEventKind::Down(_)) {
            self.completion = None;
            self.signature = None;
        }
        if self.quick.is_some() {
            return self.on_quick_mouse(mouse, at);
        }
        // A click elsewhere closes the prompt.
        if self.prompt.is_some() {
            if !matches!(mouse.kind, MouseEventKind::Down(_)) {
                return false;
            }
            if self.view.prompt.contains(at) {
                self.press_prompt(at);
                return true;
            }
            self.prompt = None;
        }
        // A click on a toast dismisses it.
        if matches!(mouse.kind, MouseEventKind::Down(_))
            && let Some(i) = self.view.toasts.iter().position(|r| r.contains(at))
        {
            let toasts = &mut self.notifications.toasts;
            // Those drawn are the newest.
            let index = toasts.len() - self.view.toasts.len() + i;
            toasts.remove(index);
            self.view.toasts.remove(i);
            return true;
        }
        if let Some(redraw) = self.on_panel_mouse(mouse, at) {
            return redraw;
        }
        match mouse.kind {
            MouseEventKind::Down(button) => {
                let close_armed = self.close_armed.take();
                match button {
                    MouseButton::Left => self.press(at, mouse.modifiers, close_armed),
                    MouseButton::Middle => {
                        self.middle_press(at, close_armed) || self.column_press(at, true, true)
                    }
                    MouseButton::Right => self.right_press(at),
                }
            }
            MouseEventKind::Drag(MouseButton::Left | MouseButton::Middle)
                if self.selecting_columns =>
            {
                self.column_press(at, false, false)
            }
            MouseEventKind::Drag(MouseButton::Left) => self.drag(at),
            MouseEventKind::Up(MouseButton::Middle) => std::mem::take(&mut self.selecting_columns),
            MouseEventKind::Up(MouseButton::Left) => self.release(),
            // Shift+wheel scrolls sideways, as terminals send no horizontal
            // wheel.
            MouseEventKind::ScrollLeft => self.scroll_sideways(at, -1),
            MouseEventKind::ScrollRight => self.scroll_sideways(at, 1),
            MouseEventKind::ScrollUp if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_sideways(at, -1)
            }
            MouseEventKind::ScrollDown if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
                self.scroll_sideways(at, 1)
            }
            MouseEventKind::ScrollUp => self.scroll_wheel(at, -1),
            MouseEventKind::ScrollDown => self.scroll_wheel(at, 1),
            // Never redraw for plain moves.
            _ => false,
        }
    }

    /// Menu open: hovering selects, clicking runs; a click outside only closes.
    fn on_menu_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let rect = self.view.menu;
        let Some(menu) = &mut self.menu else {
            return false;
        };
        // The entry on that row, inside the border.
        let entry = (rect.contains(at) && at.y > rect.y && at.y + 1 < rect.bottom())
            .then(|| (at.y - rect.y - 1) as usize);
        match mouse.kind {
            MouseEventKind::Moved | MouseEventKind::Drag(_) => {
                let before = menu.selected;
                match entry {
                    Some(i) => menu.select(i),
                    None => menu.selected = None,
                }
                menu.selected != before
            }
            MouseEventKind::Down(MouseButton::Left) if entry.is_some() => {
                if let Some(action) = entry.and_then(|i| menu.action(i)) {
                    self.menu = None;
                    self.run_code_action(action);
                } else if let Some(action) = entry.and_then(|i| menu.tape_action(i)) {
                    self.menu = None;
                    self.tape_action(action);
                } else if let Some(command) = entry.and_then(|i| menu.command(i)) {
                    self.menu = None;
                    self.run_command(command);
                }
                true
            }
            MouseEventKind::Down(_) => {
                self.menu = None;
                true
            }
            _ => false,
        }
    }

    /// About open: hovering selects a button, clicking presses; a click outside
    /// only closes.
    fn on_about_mouse(&mut self, mouse: MouseEvent, at: Position) -> bool {
        let button = self
            .view
            .about_buttons
            .iter()
            .find(|(rect, _)| rect.contains(at))
            .map(|&(_, i)| i);
        let inside = self.view.about.contains(at);
        let Some(about) = &mut self.about else {
            return false;
        };
        match mouse.kind {
            MouseEventKind::Moved => match button {
                Some(i) if about.button != i => {
                    about.button = i;
                    true
                }
                _ => false,
            },
            MouseEventKind::Down(MouseButton::Left) if button.is_some() => {
                self.press_about(button.unwrap_or_default());
                true
            }
            MouseEventKind::Down(_) if !inside => {
                self.about = None;
                true
            }
            _ => false,
        }
    }

    /// Wheel over a tab bar scrolls a tab per step, without changing the active
    /// tab.
    fn scroll_tabs(&mut self, at: Position, delta: isize) -> bool {
        let Some(bar) = self
            .view
            .tab_bars
            .iter()
            .find(|b| b.area.contains(at))
            .copied()
        else {
            return false;
        };
        let active = self.workspace.group_active(bar.group);
        // Continue from the last step: several can come before a draw.
        let from = match self.tab_scroll.get(bar.group).copied().flatten() {
            Some((first, at)) if at == active => first,
            _ => bar.first,
        };
        let first = from.saturating_add_signed(delta).min(bar.max_first);
        if let Some(scroll) = self.tab_scroll.get_mut(bar.group) {
            *scroll = Some((first, active));
        }
        true
    }

    /// `‹` / `›` scroll the tab bar.
    fn press_tab_arrow(&mut self, at: Position) -> bool {
        let hit = self.view.tab_bars.iter().find_map(|bar| {
            let (left, right) = bar.arrows?;
            let delta = if left.contains(at) {
                -1
            } else if right.contains(at) {
                1
            } else {
                return None;
            };
            Some((Position::new(bar.area.x, bar.area.y), delta))
        });
        match hit {
            Some((on, delta)) => self.scroll_tabs(on, delta),
            None => false,
        }
    }

    /// Whether this press completes a double click.
    fn double_press(&mut self, at: Position) -> bool {
        let now = Instant::now();
        let double = self
            .last_press
            .is_some_and(|(time, place)| place == at && now - time < DOUBLE_CLICK);
        self.last_press = (!double).then_some((now, at));
        double
    }

    fn tab_at(&self, at: Position) -> Option<TabHit> {
        self.view
            .tabs
            .iter()
            .find(|tab| tab.area.contains(at))
            .copied()
    }

    /// Left press. Returns whether to redraw.
    fn press(&mut self, at: Position, modifiers: KeyModifiers, close_armed: Option<usize>) -> bool {
        // A link: Ctrl+click anywhere, a click in a preview.
        if let Some(target) = self.link_at(at, modifiers.contains(KeyModifiers::CONTROL)) {
            self.follow_link(target);
            return true;
        }
        if self.press_tab_arrow(at) || self.press_button(at, close_armed) || self.press_tape(at) {
            return true;
        }
        let areas = self.view.areas;
        if areas.sidebar_border().is_some_and(|r| r.contains(at)) {
            self.resizing_sidebar = true;
            false
        } else if self.view.graph_sash.contains(at) {
            self.resizing_graph = true;
            true
        } else if areas.activity_bar.contains(at) {
            match ui::activity_at(areas.activity_bar, at, self.open_view()) {
                Some(hit) => {
                    self.click_activity(hit);
                    true
                }
                None => false,
            }
        } else if areas.sidebar.is_some_and(|r| r.contains(at)) {
            self.press_sidebar(at);
            true
        } else if areas.editor.contains(at)
            && ((modifiers == KeyModifiers::ALT && self.alt_click_editor(at))
                || (modifiers == KeyModifiers::SHIFT | KeyModifiers::ALT
                    && self.column_press(at, true, false)))
        {
            true
        } else if areas.editor.contains(at) {
            let ctrl = modifiers.contains(KeyModifiers::CONTROL);
            let pressed = self.press_editor_area(at, modifiers.contains(KeyModifiers::SHIFT));
            // Ctrl+click: go to definition.
            if ctrl && self.text_at(at).is_some() {
                self.selecting_text = false;
                self.go_to_definition();
            }
            pressed
        } else {
            false
        }
    }

    /// Left press on a split button, tab, view or widget button, status item or
    /// breadcrumb. Returns whether it hit one.
    fn press_button(&mut self, at: Position, close_armed: Option<usize>) -> bool {
        let view = &self.view;
        let on = |rect: &ratatui::layout::Rect| rect.contains(at);
        if let Some(&(_, group)) = view.split_buttons.iter().find(|(r, _)| on(r)) {
            self.focus_group(group);
            self.split(false);
        } else if let Some(tab) = self.tab_at(at) {
            if tab.group != self.workspace.focused_group() {
                self.focus_group(tab.group);
            }
            if tab.close.contains(at) {
                self.close_tab(tab.index, close_armed);
            } else {
                self.workspace.activate(tab.index);
                // Double click pins a preview.
                if self.double_press(at) {
                    self.workspace.keep(tab.index);
                }
                self.focus = Focus::Editor;
                self.reveal_active();
                self.tab_drag = Some((tab.group, tab.index, at));
            }
        } else if let Some(&(_, action)) = view.search_actions.iter().find(|(r, _)| on(r)) {
            self.focus = Focus::Sidebar;
            self.run_command(match action {
                crate::search::Action::Refresh => crate::commands::Command::SearchRefresh,
                crate::search::Action::Clear => crate::commands::Command::SearchClear,
                crate::search::Action::CollapseAll => crate::commands::Command::SearchCollapseAll,
            });
        } else if let Some(&(_, scope)) = view.search_replace.iter().find(|(r, _)| on(r)) {
            self.click_replace(scope);
        } else if let Some(&(_, button)) = view.search_hits.iter().find(|(r, _)| on(r)) {
            self.click_search(button);
        } else if let Some(&(_, button)) = view.scm_hits.iter().find(|(r, _)| on(r)) {
            self.click_scm(button);
        } else if let Some(&(_, action)) = view.explorer_hits.iter().find(|(r, _)| on(r)) {
            self.focus = Focus::Sidebar;
            self.explorer_action(action);
        } else if let Some(&(_, button)) = view.debug_hits.iter().find(|(r, _)| on(r)) {
            self.run_command(button.command());
        } else if let Some(&(_, follow)) = view.outline_hits.iter().find(|(r, _)| on(r)) {
            if follow {
                self.toggle_outline_follow();
            } else {
                self.sort_outline(self.outline.sort.next());
            }
        } else if let Some(&(_, button)) = view.find_hits.iter().find(|(r, _)| on(r)) {
            self.click_find(button);
        } else if let Some(&(_, item)) = view.status_items.iter().find(|(r, _)| on(r)) {
            self.click_status_item(item);
        } else if let Some(&(_, group, symbol)) = view.symbol_crumbs.iter().find(|(r, ..)| on(r)) {
            self.click_symbol_crumb(group, symbol);
        } else if let Some((_, path)) = view.breadcrumbs.iter().find(|(r, _)| on(r)) {
            // Revealing in the explorer instead of a picker.
            let path = path.clone();
            self.explorer.reveal(&path);
            self.show_explorer();
        } else {
            return false;
        }
        true
    }

    /// Middle press closes the tab.
    fn middle_press(&mut self, at: Position, close_armed: Option<usize>) -> bool {
        let Some(tab) = self.tab_at(at) else {
            return false;
        };
        if tab.group != self.workspace.focused_group() {
            self.focus_group(tab.group);
        }
        self.close_tab(tab.index, close_armed);
        true
    }

    /// Right click: a graph commit's menu.
    fn right_press(&mut self, at: Position) -> bool {
        let menu_at = (at.x, at.y + 1);
        if let Some((_, root)) = self.view.tapes.iter().find(|(r, _)| r.contains(at)) {
            self.menu_tape = Some(root.clone());
            self.menu = Some(crate::menu::Menu::tape(menu_at));
            return true;
        }
        if let Some(&(_, index)) = self.view.problem_rows.iter().find(|(r, _)| r.contains(at)) {
            self.right_click_problem(index, menu_at);
            return true;
        }
        if let Some(tab) = self.tab_at(at) {
            if tab.group != self.workspace.focused_group() {
                self.focus_group(tab.group);
            }
            self.workspace.activate(tab.index);
            self.focus = Focus::Editor;
            self.reveal_active();
            let menu = self.tab_menu();
            self.menu = Some(crate::menu::Menu::tab(menu_at, menu));
            return true;
        }
        if self.view.groups.iter().any(|g| g.body.contains(at)) && self.right_press_breakpoint(at) {
            return true;
        }
        if self.view.groups.iter().any(|g| g.text.contains(at)) {
            return self.right_press_text(at, menu_at);
        }
        let list = self.view.sidebar_list;
        if self.sidebar_view == Activity::Explorer && list.contains(at) {
            self.focus = Focus::Sidebar;
            if self.explorer.select_row((at.y - list.y) as usize) {
                self.open_explorer_menu(menu_at);
            }
            return true;
        }
        if self.sidebar_view == Activity::Run && list.contains(at) {
            self.focus = Focus::Sidebar;
            self.right_press_run((at.y - list.y) as usize, menu_at);
            return true;
        }
        if self.sidebar_view == Activity::Bookmarks && list.contains(at) {
            self.focus = Focus::Sidebar;
            let row = self.bookmark_list.scroll + (at.y - list.y) as usize;
            if row < self.bookmark_rows().len() {
                self.bookmark_list.selected = row;
                self.open_bookmark_menu(menu_at);
            }
            return true;
        }
        if self.sidebar_view == Activity::SourceControl && list.contains(at) {
            self.focus = Focus::Sidebar;
            self.scm.in_input = false;
            self.graph.active = false;
            // Not for a heading: its buttons are on it.
            if self.scm.click((at.y - list.y) as usize)
                && !matches!(
                    self.scm.selected_row(),
                    Some(crate::scm::ScmRow::Header { .. })
                )
            {
                self.open_change_menu(menu_at);
            }
            return true;
        }
        let graph = self.view.graph_list;
        if self.sidebar_view != Activity::SourceControl || !graph.contains(at) {
            return false;
        }
        self.focus = Focus::Sidebar;
        self.scm.in_input = false;
        if let Some(crate::scm_graph::Item::Commit(_)) = self.graph.click((at.y - graph.y) as usize)
        {
            self.open_commit_menu((at.x, at.y + 1));
        }
        true
    }

    /// The selected explorer entry's menu at `at`.
    pub(super) fn open_explorer_menu(&mut self, at: (u16, u16)) {
        if let Some(entry) = self.explorer.selected_entry() {
            self.menu = Some(crate::menu::Menu::explorer(at, entry.is_dir));
        }
    }

    /// Right click in text: moves the cursor (keeping a selection) and opens
    /// the editor menu.
    fn right_press_text(&mut self, at: Position, menu_at: (u16, u16)) -> bool {
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        let selected = self
            .workspace
            .active()
            .is_some_and(|ed| ed.selected_chars() > 0);
        if !selected {
            self.click_editor(at, false);
            self.selecting_text = false;
        }
        self.menu = Some(crate::menu::Menu::editor(menu_at));
        true
    }

    /// Focuses the sidebar; a single click on a row opens it, keeping focus.
    fn press_sidebar(&mut self, at: Position) {
        self.focus = Focus::Sidebar;
        let graph = self.view.graph_list;
        if self.sidebar_view == Activity::SourceControl && graph.contains(at) {
            self.scm.in_input = false;
            // Single click opens: a commit's files, a file's diff.
            if let Some(item) = self.graph.click((at.y - graph.y) as usize) {
                self.open_graph_item(item, false);
            }
            return;
        }
        let list = self.view.sidebar_list;
        if !list.contains(at) {
            return;
        }
        let row = (at.y - list.y) as usize;
        match self.sidebar_view {
            Activity::Search => match self.search.click(row) {
                Some(Row::File(file)) => self.search.toggle(file),
                Some(row) => self.open_search_row(row, false),
                None => {}
            },
            Activity::SourceControl => {
                self.graph.active = false;
                if self.scm.click(row) {
                    self.open_selected_change(false);
                }
            }
            Activity::Outline => self.click_outline(row),
            Activity::Bookmarks => self.click_bookmark(row),
            Activity::Run => self.click_run(row, at),
            Activity::Explorer => {
                let opened = self.explorer.click(row);
                self.explorer_drag = self
                    .explorer
                    .selected_entry()
                    .map(|entry| entry.path.clone());
                // Click previews, double click pins.
                match opened {
                    Some(path) if self.double_press(at) => self.open_file(path, false),
                    Some(path) => self.open_file_preview(path, false),
                    None => {}
                }
            }
        }
    }

    /// Click in the prompt: takes a choice like Enter, or inserts a completion
    /// like Tab.
    fn press_prompt(&mut self, at: Position) {
        let Some(&(_, index)) = self
            .view
            .prompt_rows
            .iter()
            .find(|(row, _)| row.contains(at))
        else {
            return;
        };
        let Some(prompt) = &mut self.prompt else {
            return;
        };
        let choice = !prompt.input;
        if choice {
            prompt.chosen = Some(index);
            self.on_prompt_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        } else {
            // Tab inserts the one after the chosen.
            let len = prompt.matches.len();
            prompt.chosen = Some((index + len - 1) % len);
            self.on_prompt_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        }
    }

    fn press_editor_area(&mut self, at: Position, shift: bool) -> bool {
        if self.press_settings(at) {
            return true;
        }
        // The definition or references peek: its parts, else a click
        // elsewhere closes it.
        if let Some(&(_, hit)) = self
            .view
            .location_peek_hits
            .iter()
            .find(|(r, _)| r.contains(at))
        {
            let double = self.double_press(at);
            self.press_location_peek(hit, double);
            return true;
        }
        if self.view.location_peek.contains(at) {
            return true;
        }
        self.location_peek = None;
        if let Some(&(_, button)) = self.view.peek_buttons.iter().find(|(r, _)| r.contains(at)) {
            let hunk = self.peek.as_ref().map(|peek| peek.hunk);
            match button {
                PeekButton::Stage => self.stage_hunks(hunk),
                PeekButton::Revert => self.revert_hunks(hunk),
                PeekButton::Close => self.peek = None,
                PeekButton::Previous => self.go_to_change(false),
                PeekButton::Next => self.go_to_change(true),
            }
            return true;
        }
        if self.view.peek.contains(at) {
            return false;
        }
        if let Some(&(_, group, button)) =
            self.view.diff_buttons.iter().find(|(r, ..)| r.contains(at))
        {
            self.focus_group(group);
            match button {
                DiffButton::OpenFile => self.open_file_of_diff(),
                DiffButton::ToggleInline => self.diff_inline = !self.diff_inline,
                DiffButton::History => self.view_file_history(),
                DiffButton::NextChange => self.go_to_change(true),
                DiffButton::PreviousChange => self.go_to_change(false),
                DiffButton::Preview => self.open_markdown_preview(true),
                DiffButton::PreviewSource => self.close_markdown_preview(),
            }
            return true;
        }
        self.focus_group_at(at);
        self.focus = Focus::Editor;
        if self.press_scrollbar(at) {
            return true;
        }
        if self.press_lightbulb(at)
            || self.press_block_button(at)
            || self.press_line_stage(at)
            || self.press_code_lens(at)
            || self.press_sticky(at)
            || self.press_breakpoint(at)
            || self.press_blame(at)
            || self.press_conflict_action(at)
            || self.press_marker(at)
            || self.press_chevron(at)
        {
            return true;
        }
        if self.view.minimap.contains(at) {
            self.press_minimap(at);
            return true;
        }
        self.press_editor(at, shift);
        true
    }

    /// Left drag: slider, sidebar edge, selection or explorer entry. Returns
    /// whether to redraw.
    fn drag(&mut self, at: Position) -> bool {
        if let Some((group, axis, grab)) = self.scrollbar_grab {
            self.workspace.with_group(group, |ed| ed.snap_scroll());
            self.drag_scrollbar(at, group, axis, grab);
            true
        } else if let Some(grab) = self.minimap_grab {
            if let Some(ed) = self.workspace.active_mut() {
                ed.snap_scroll();
            }
            self.drag_minimap(at, grab);
            true
        } else if self.resizing_sidebar {
            if let Some(sidebar) = self.view.areas.sidebar {
                let width = at.x.saturating_sub(sidebar.x) + 1;
                self.layout.set_sidebar_width(width);
            }
            true
        } else if self.resizing_panel {
            let most = self
                .view
                .areas
                .editor
                .height
                .saturating_sub(crate::layout::MIN_PANEL_HEIGHT);
            let height = self.view.panel.bottom().saturating_sub(at.y);
            self.panel.height = height.min(most).max(crate::layout::MIN_PANEL_HEIGHT);
            self.panel.maximized = false;
            true
        } else if self.resizing_graph {
            self.drag_graph_sash(at);
            true
        } else if self.selecting_text {
            self.click_editor(at, true);
            true
        } else if self.tab_drag.is_some() {
            self.drag_tab(at)
        } else {
            self.drag_entry(at)
        }
    }

    /// The line above the graph follows the mouse: the graph keeps a commit
    /// row and the changes one; unfolds a folded graph.
    fn drag_graph_sash(&mut self, at: Position) {
        let area = self.view.graph_split;
        // Changes, the line, the heading and a commit.
        if area.height < 4 {
            return;
        }
        let most = area.height - 2;
        let below = area.bottom().saturating_sub(at.y + 1);
        self.graph.size = below.clamp(2, most);
        self.graph.collapsed = false;
    }

    /// Dragging a tab: where it would land, if that moves it. Returns whether
    /// that changed.
    fn drag_tab(&mut self, at: Position) -> bool {
        let Some((group, tab, from)) = self.tab_drag else {
            return false;
        };
        let drop = (at != from)
            .then(|| self.tab_drop_at(at))
            .flatten()
            .filter(|&drop| self.workspace.tab_drop_moves(group, tab, drop));
        let changed = drop != self.tab_drop;
        self.tab_drop = drop;
        changed
    }

    /// A tab dropped at `at`: in a tab bar, before the tab whose left half it
    /// is on; on a group's edge (a quarter of it), a split there; elsewhere on
    /// a group, after its tabs. Splitting across the groups' direction needs
    /// a single group.
    fn tab_drop_at(&self, at: Position) -> Option<TabDrop> {
        let view = &self.view;
        if let Some(bar) = view.tab_bars.iter().find(|b| b.area.contains(at)) {
            let tabs: Vec<&TabHit> = view.tabs.iter().filter(|t| t.group == bar.group).collect();
            let index = tabs
                .iter()
                .find(|t| at.x < t.area.x + t.area.width / 2)
                .map(|t| t.index)
                .unwrap_or_else(|| tabs.last().map_or(0, |t| t.index + 1));
            return Some(TabDrop::Tabs {
                group: bar.group,
                index,
            });
        }
        let (group, area) = view
            .groups
            .iter()
            .enumerate()
            .map(|(group, hit)| (group, hit.area))
            .find(|(_, area)| area.contains(at))?;
        let (x, y) = (at.x - area.x, at.y - area.y);
        let (w, h) = (area.width, area.height);
        let single = self.workspace.group_count() == 1;
        let stacked = self.workspace.stacked();
        let split = |after, along_stack| TabDrop::Split {
            group,
            after,
            stacked: along_stack,
        };
        let drop = if (single || !stacked) && x < w / 4 {
            split(false, false)
        } else if (single || !stacked) && x >= w - w / 4 {
            split(true, false)
        } else if (single || stacked) && y < h / 4 {
            split(false, true)
        } else if (single || stacked) && y >= h - h / 4 {
            split(true, true)
        } else {
            TabDrop::Tabs {
                group,
                index: self.workspace.group_tabs(group).len(),
            }
        };
        Some(drop)
    }

    /// Dragging an entry highlights the target folder (never itself or a
    /// descendant). Returns whether that changed.
    fn drag_entry(&mut self, at: Position) -> bool {
        let Some(source) = &self.explorer_drag else {
            return false;
        };
        let list = self.view.sidebar_list;
        let target = list
            .contains(at)
            .then(|| self.explorer.row_at((at.y - list.y) as usize))
            .flatten()
            .map(|row| match row.entry.is_dir {
                true => row.entry.path.clone(),
                false => row.entry.path.parent().unwrap_or(&row.entry.path).into(),
            })
            .filter(|dir| !dir.starts_with(source) && source.parent() != Some(dir.as_path()));
        let changed = target != self.drop_target;
        self.drop_target = target;
        changed
    }

    /// Release: drops a dragged entry and ends drags. Returns whether to
    /// redraw.
    fn release(&mut self) -> bool {
        if let (Some((group, tab, _)), Some(drop)) = (self.tab_drag.take(), self.tab_drop.take())
            && self.workspace.move_tab(group, tab, drop)
        {
            // Groups may have come or gone.
            self.tab_scroll.clear();
            self.focus = Focus::Editor;
            self.reveal_active();
            return true;
        }
        let dropped = match (self.explorer_drag.take(), self.drop_target.take()) {
            (Some(source), Some(dir)) => {
                self.drop_entry(source, dir);
                true
            }
            _ => false,
        };
        self.resizing_sidebar = false;
        self.resizing_panel = false;
        // The line above the graph goes back to its color.
        let graph_line = std::mem::take(&mut self.resizing_graph);
        self.minimap_grab = None;
        self.scrollbar_grab = None;
        self.selecting_text = false;
        self.selecting_columns = false;
        dropped || graph_line
    }

    /// Wheel over the sidebar list or an editor group. Returns whether to
    /// redraw.
    fn scroll_wheel(&mut self, at: Position, delta: isize) -> bool {
        if self.scroll_tabs(at, delta) {
            return true;
        }
        // Over the peek: the previous or next target.
        if self.view.location_peek.contains(at) {
            let hit = if delta < 0 {
                PeekHit::Previous
            } else {
                PeekHit::Next
            };
            self.press_location_peek(hit, false);
            return true;
        }
        let areas = self.view.areas;
        if areas.sidebar.is_some_and(|r| r.contains(at)) {
            match self.sidebar_view {
                Activity::SourceControl if self.view.graph_list.contains(at) => {
                    self.graph.scroll_wheel(delta);
                }
                Activity::SourceControl => self.scm.scroll_wheel(delta),
                Activity::Search => self.search.scroll_wheel(delta),
                Activity::Explorer => self.explorer.scroll_wheel(delta),
                Activity::Outline => {
                    let last = self.outline_rows().len().saturating_sub(1);
                    self.outline.scroll =
                        self.outline.scroll.saturating_add_signed(delta).min(last);
                }
                Activity::Run => self.scroll_run(delta),
                Activity::Bookmarks => {
                    let last = self.bookmark_rows().len().saturating_sub(1);
                    self.bookmark_list.scroll = self
                        .bookmark_list
                        .scroll
                        .saturating_add_signed(delta)
                        .min(last);
                }
            }
            return true;
        }
        if !areas.editor.contains(at) {
            return false;
        }
        if self.scroll_settings(at, delta) {
            return true;
        }
        let group = self.view.groups.iter().position(|g| g.area.contains(at));
        let group = group.unwrap_or(self.workspace.focused_group());
        if let Some(key) = self.diff_key(group) {
            if let Some(doc) = self.diffs.get_mut(&key) {
                doc.scroll_by(delta * 3);
            }
            return true;
        }
        if let Some((_, scroll)) = self.workspace.group_markdown(group) {
            // Clamped when drawn.
            let scroll = scroll.saturating_add_signed(delta * 3);
            self.workspace.set_markdown_scroll(group, scroll);
            return true;
        }
        self.workspace
            .with_group(group, |ed| ed.scroll_wheel(delta))
            .is_some()
    }

    /// Sideways wheel over an editor or diff; `delta` positive is right.
    fn scroll_sideways(&mut self, at: Position, delta: isize) -> bool {
        if self.scroll_tabs(at, delta) {
            return true;
        }
        if !self.view.areas.editor.contains(at) {
            return false;
        }
        let columns = delta * WHEEL_COLUMNS;
        let group = self.view.groups.iter().position(|g| g.area.contains(at));
        let group = group.unwrap_or(self.workspace.focused_group());
        if let Some(key) = self.diff_key(group) {
            let Some(doc) = self.diffs.get_mut(&key) else {
                return false;
            };
            // Only the working tree diff scrolls with the editor.
            if key.1 != DiffKind::WorkingTree {
                let empty = crate::buffer::Buffer::from_str("");
                doc.scroll_sideways(columns, &empty);
                return true;
            }
            return self
                .workspace
                .with_group(group, |ed| {
                    let widest = doc.widest_in_view(&ed.buffer);
                    ed.scroll_sideways(columns, Some(widest));
                })
                .is_some();
        }
        self.workspace
            .with_group(group, |ed| ed.scroll_sideways(columns, None))
            .is_some()
    }

    /// Grabs the slider, or centers it on the press and grabs it.
    fn press_minimap(&mut self, at: Position) {
        let top = self.view.minimap_top as isize;
        let Some(ed) = self.workspace.active() else {
            return;
        };
        let line = 2 * (at.y - self.view.minimap.y) as isize;
        let slider_top = ed.scroll_line() as isize - top;
        let height = ed.viewport_height() as isize;
        let grab = if (slider_top..slider_top + height).contains(&line) {
            line - slider_top
        } else {
            height / 2
        };
        self.minimap_grab = Some(grab);
        self.drag_minimap(at, grab);
    }

    fn drag_minimap(&mut self, at: Position, grab: isize) {
        let area = self.view.minimap;
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        let line = 2 * (at.y as isize - area.y as isize);
        let capacity = area.height as usize * 2;
        let total = ed.buffer.len_lines();
        ed.scroll_to(minimap::scroll_for_slider(line - grab, total, capacity));
    }

    /// Grabs a scrollbar's thumb, or jumps the thumb's middle to the press
    /// and grabs it there, as VS Code does.
    fn press_scrollbar(&mut self, at: Position) -> bool {
        let Some(hit) = self
            .view
            .scrollbars
            .iter()
            .find(|h| h.area.contains(at))
            .copied()
        else {
            return false;
        };
        if hit.bar.overflows() {
            let (offset, track) = along(hit, at);
            let grab = hit.bar.grab(offset.max(0) as usize, track);
            self.scrollbar_grab = Some((hit.group, hit.axis, grab));
            self.drag_scrollbar(at, hit.group, hit.axis, grab);
        }
        true
    }

    /// Scrolls `group` so its thumb's start sits `grab` cells before the
    /// mouse.
    fn drag_scrollbar(&mut self, at: Position, group: usize, axis: Axis, grab: usize) {
        let Some(hit) = self
            .view
            .scrollbars
            .iter()
            .find(|h| h.group == group && h.axis == axis)
            .copied()
        else {
            return;
        };
        let (offset, track) = along(hit, at);
        let position = hit.bar.position_for(offset - grab as isize, track);
        if axis == Axis::Horizontal {
            self.workspace.with_group(group, |ed| {
                let columns = position as isize - ed.scroll_vcol() as isize;
                ed.scroll_sideways(columns, None);
            });
        } else if let Some(key) = self.diff_key(group) {
            if let Some(doc) = self.diffs.get_mut(&key) {
                doc.scroll = position;
            }
        } else if self.workspace.group_markdown(group).is_some() {
            self.workspace.set_markdown_scroll(group, position);
        } else {
            self.workspace
                .with_group(group, |ed| ed.scroll_to(position));
        }
    }

    /// Shows code actions.
    fn press_lightbulb(&mut self, at: Position) -> bool {
        if !self.view.lightbulb.is_some_and(|r| r.contains(at)) {
            return false;
        }
        self.quick_fix();
        true
    }

    /// Runs the code lens clicked.
    fn press_code_lens(&mut self, at: Position) -> bool {
        let Some(&(_, group, index)) = self.view.code_lenses.iter().find(|(r, ..)| r.contains(at))
        else {
            return false;
        };
        let Some(path) = self
            .workspace
            .group_editor(group)
            .and_then(|ed| ed.buffer.path())
            .map(std::path::Path::to_path_buf)
        else {
            return false;
        };
        self.run_code_lens(&path, index);
        true
    }

    /// Opens the blamed commit's change.
    fn press_blame(&mut self, at: Position) -> bool {
        if !self.view.blame.is_some_and(|r| r.contains(at)) {
            return false;
        }
        self.open_blame();
        true
    }

    /// Goes to a sticky line: cursor at its first non-blank, line at the top.
    fn press_sticky(&mut self, at: Position) -> bool {
        let group = self.workspace.focused_group();
        let Some(&(_, _, line)) = self
            .view
            .sticky
            .iter()
            .find(|(row, g, _)| *g == group && row.contains(at))
        else {
            return false;
        };
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        let col = ed
            .buffer
            .line_chars(line)
            .take_while(|c| c.is_whitespace() && *c != '\n')
            .count();
        ed.go_to(line, col);
        ed.scroll_to(line);
        true
    }

    /// Press in text: click places (Shift extends), double selects a word,
    /// triple the line. Line numbers go to the first visible column.
    fn press_editor(&mut self, at: Position, shift: bool) {
        let in_diff = self.view.diff_hits.iter().any(|hit| hit.area.contains(at));
        if !self.view.editor_body.contains(at) && !in_diff {
            return;
        }
        let now = Instant::now();
        let count = match self.last_click {
            Some((time, place, count)) if place == at && now - time < DOUBLE_CLICK => count % 3 + 1,
            _ => 1,
        };
        self.last_click = Some((now, at, count));
        self.selecting_text = true;
        self.find.focused = false;
        self.click_editor(at, shift && count == 1);
        let Some(ed) = self.workspace.active_mut() else {
            return;
        };
        match count {
            2 => ed.select_word(),
            3 => ed.select_line(),
            _ => {}
        }
    }

    /// Alt+click in text: a caret there, or none if one was. Not in diffs.
    fn alt_click_editor(&mut self, at: Position) -> bool {
        let text = self.view.editor_text;
        let group = self.workspace.focused_group();
        if !self.view.editor_body.contains(at)
            || text.is_empty()
            || self.view.diff_hits.iter().any(|h| h.group == group)
        {
            return false;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x).min(text.width - 1);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        ed.toggle_caret_at(row as usize, cell as usize);
        self.find.focused = false;
        self.focus = super::Focus::Editor;
        true
    }

    /// Shift+Alt or the middle button in text: a column selection to `at`
    /// (`start`: a new one, from the cursor or, `here`, from `at`), grown
    /// while dragged. Not in diffs.
    fn column_press(&mut self, at: Position, start: bool, here: bool) -> bool {
        if start && here {
            self.focus_group_at(at);
        }
        let text = self.view.editor_text;
        let group = self.workspace.focused_group();
        if start
            && (!self.view.editor_body.contains(at)
                || self.view.diff_hits.iter().any(|h| h.group == group))
        {
            return false;
        }
        if text.is_empty() {
            return false;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x);
        let Some(ed) = self.workspace.active_mut() else {
            return false;
        };
        ed.column_select_at(row as usize, cell as usize, start, here);
        self.selecting_columns = true;
        self.find.focused = false;
        self.focus = super::Focus::Editor;
        true
    }

    /// Places the cursor at the nearest text cell (left of the text: first
    /// column).
    fn click_editor(&mut self, at: Position, extend: bool) {
        let group = self.workspace.focused_group();
        if let Some(hit) = self
            .view
            .diff_hits
            .iter()
            .find(|h| h.group == group)
            .cloned()
        {
            let text = hit.text;
            if text.is_empty() || !hit.area.contains(at) && !extend {
                return;
            }
            let row = (at.y.clamp(text.y, text.bottom() - 1) - text.y) as usize;
            if self.click_read_only_diff(row, extend) {
                return;
            }
            let cell = at.x.saturating_sub(text.x).min(text.width - 1) as usize;
            let line = hit.lines.get(row).copied().flatten();
            if let (Some(line), Some(ed)) = (line, self.workspace.active_mut()) {
                ed.click_line(line, cell, extend);
            }
            return;
        }
        let text = self.view.editor_text;
        if text.is_empty() {
            return;
        }
        let at = self.view.unshift(at);
        let row = at.y.clamp(text.y, text.bottom() - 1) - text.y;
        let cell = at.x.saturating_sub(text.x).min(text.width - 1);
        if let Some(ed) = self.workspace.active_mut() {
            ed.click(row as usize, cell as usize, extend);
        }
    }
}

/// How far along a scrollbar's track `at` is (maybe before it), and the
/// track's length.
fn along(hit: super::ScrollbarHit, at: Position) -> (isize, usize) {
    match hit.axis {
        Axis::Vertical => (
            at.y as isize - hit.area.y as isize,
            hit.area.height as usize,
        ),
        Axis::Horizontal => (at.x as isize - hit.area.x as isize, hit.area.width as usize),
    }
}
