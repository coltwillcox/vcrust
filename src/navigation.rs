//! Back and forward (Alt+Left / Alt+Right) through cursor history. A jump of
//! many lines or to another file records a place; small moves update the
//! current one.

use std::path::{Path, PathBuf};

use crate::editor::Position;

/// Moves longer than this count as jumps.
const JUMP_LINES: usize = 10;
/// Places kept each way.
const KEEP: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Location {
    pub path: PathBuf,
    pub position: Position,
}

impl Location {
    fn is_jump_from(&self, other: &Location) -> bool {
        self.path != other.path || self.position.line.abs_diff(other.position.line) > JUMP_LINES
    }
}

#[derive(Default)]
pub struct Navigation {
    back: Vec<Location>,
    forward: Vec<Location>,
    current: Option<Location>,
}

impl Navigation {
    /// Called after every event. `None` keeps the last place.
    pub fn track(&mut self, here: Option<Location>) {
        let Some(here) = here else {
            return;
        };
        if let Some(current) = self.current.take()
            && here.is_jump_from(&current)
        {
            push(&mut self.back, current);
            self.forward.clear();
        }
        self.current = Some(here);
    }

    /// Alt+Left; pushes the current place forward.
    pub fn back(&mut self) -> Option<Location> {
        let target = self.back.pop()?;
        if let Some(current) = self.current.take() {
            push(&mut self.forward, current);
        }
        self.current = Some(target.clone());
        Some(target)
    }

    /// Alt+Right; pushes the current place back.
    pub fn forward(&mut self) -> Option<Location> {
        let target = self.forward.pop()?;
        if let Some(current) = self.current.take() {
            push(&mut self.back, current);
        }
        self.current = Some(target.clone());
        Some(target)
    }

    pub fn can_go(&self, forward: bool) -> bool {
        !(if forward { &self.forward } else { &self.back }).is_empty()
    }

    /// Records where back or forward landed, without counting a jump.
    pub fn arrived(&mut self, here: Option<Location>) {
        self.current = here;
    }

    /// Files moved or were deleted: places follow them, or go (`moved`
    /// returns a place's new path, `None` if gone).
    pub fn follow(&mut self, moved: impl Fn(&Path) -> Option<PathBuf>) {
        let follow = |location: Location| {
            Some(Location {
                path: moved(&location.path)?,
                ..location
            })
        };
        for list in [&mut self.back, &mut self.forward] {
            *list = std::mem::take(list)
                .into_iter()
                .filter_map(follow)
                .collect();
            list.dedup();
        }
        self.current = self.current.take().and_then(follow);
    }
}

fn push(list: &mut Vec<Location>, location: Location) {
    if list.last() == Some(&location) {
        return;
    }
    if list.len() >= KEEP {
        list.remove(0);
    }
    list.push(location);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: usize) -> Option<Location> {
        Some(Location {
            path: PathBuf::from(path),
            position: Position { line, col: 0 },
        })
    }

    #[test]
    fn jumps_are_kept_and_small_moves_update_the_place() {
        let mut nav = Navigation::default();
        nav.track(at("a", 0));
        nav.track(at("a", 5));
        nav.track(at("a", 100));
        nav.track(at("b", 3));
        nav.track(None);
        assert_eq!(nav.back(), at("a", 100));
        assert_eq!(nav.back(), at("a", 5), "the small move updated the place");
        assert_eq!(nav.back(), None);
        assert_eq!(nav.forward(), at("a", 100));
        assert_eq!(nav.forward(), at("b", 3));
        assert_eq!(nav.forward(), None);
    }

    #[test]
    fn places_follow_moved_files_and_drop_deleted_ones() {
        let mut nav = Navigation::default();
        nav.track(at("d/a", 0));
        nav.track(at("b", 0));
        nav.track(at("c", 0));
        nav.follow(|path| match path.strip_prefix("d") {
            Ok(rest) => Some(Path::new("e").join(rest)),
            Err(_) => (path != Path::new("b")).then(|| path.to_path_buf()),
        });
        assert_eq!(nav.back(), at("e/a", 0));
        assert_eq!(nav.back(), None);
        assert_eq!(nav.forward(), at("c", 0));
    }

    #[test]
    fn a_new_jump_drops_the_forward_places() {
        let mut nav = Navigation::default();
        nav.track(at("a", 0));
        nav.track(at("b", 0));
        assert_eq!(nav.back(), at("a", 0));
        nav.track(at("a", 50));
        assert_eq!(nav.forward(), None);
        assert_eq!(nav.back(), at("a", 0));
    }
}
