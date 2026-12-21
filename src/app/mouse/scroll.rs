//! The wheel, the minimap and the scrollbars.

use super::*;

/// Columns per sideways wheel step.
const WHEEL_COLUMNS: isize = 6;

impl App {
    /// Wheel over the sidebar list or an editor group. Returns whether to
    /// redraw.
    pub(super) fn scroll_wheel(&mut self, at: Position, delta: isize) -> bool {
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
    pub(super) fn scroll_sideways(&mut self, at: Position, delta: isize) -> bool {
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
    pub(super) fn press_minimap(&mut self, at: Position) {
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

    pub(super) fn drag_minimap(&mut self, at: Position, grab: isize) {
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
    pub(super) fn press_scrollbar(&mut self, at: Position) -> bool {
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
    pub(super) fn drag_scrollbar(&mut self, at: Position, group: usize, axis: Axis, grab: usize) {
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
}

/// How far along a scrollbar's track `at` is (maybe before it), and the
/// track's length.
fn along(hit: crate::app::ScrollbarHit, at: Position) -> (isize, usize) {
    match hit.axis {
        Axis::Vertical => (
            at.y as isize - hit.area.y as isize,
            hit.area.height as usize,
        ),
        Axis::Horizontal => (at.x as isize - hit.area.x as isize, hit.area.width as usize),
    }
}
