//! Mouse on the tab bars: scrolling them, their arrows, and dragging tabs
//! to reorder, move or split.

use super::*;

impl App {
    /// Wheel over a tab bar scrolls a tab per step, without changing the active
    /// tab.
    pub(super) fn scroll_tabs(&mut self, at: Position, delta: isize) -> bool {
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
    pub(super) fn press_tab_arrow(&mut self, at: Position) -> bool {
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

    pub(super) fn tab_at(&self, at: Position) -> Option<TabHit> {
        self.view
            .tabs
            .iter()
            .find(|tab| tab.area.contains(at))
            .copied()
    }

    /// Dragging a tab: where it would land, if that moves it. Returns whether
    /// that changed.
    pub(super) fn drag_tab(&mut self, at: Position) -> bool {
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
}
