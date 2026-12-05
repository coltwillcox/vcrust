//! Back and forward (Alt+Left / Alt+Right): where the cursor has been,
//! across files, as VS Code's navigation history keeps it. A move of more
//! than a few lines, or to another file, leaves the place it left behind;
//! smaller moves only update the current place.

use std::path::PathBuf;

use crate::editor::Position;

/// A move of more lines than this is a jump worth going back from.
const JUMP_LINES: usize = 10;
/// Places kept each way, as VS Code keeps 50.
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
    /// After every event: where the cursor is now. `None` (no tab, or an
    /// untitled one) keeps the last place.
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

    /// Where Alt+Left goes; the current place goes on the forward list.
    pub fn back(&mut self) -> Option<Location> {
        let target = self.back.pop()?;
        if let Some(current) = self.current.take() {
            push(&mut self.forward, current);
        }
        self.current = Some(target.clone());
        Some(target)
    }

    /// Where Alt+Right goes; the current place goes on the back list.
    pub fn forward(&mut self) -> Option<Location> {
        let target = self.forward.pop()?;
        if let Some(current) = self.current.take() {
            push(&mut self.back, current);
        }
        self.current = Some(target.clone());
        Some(target)
    }

    /// Where the cursor ended up after going back or forward (a line may
    /// be gone, or the file), without counting it as a jump.
    pub fn arrived(&mut self, here: Option<Location>) {
        self.current = here;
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
