//! Graph lanes. Each lane waits for a commit. A commit takes the first lane
//! waiting for it (others end, `╯`); its first parent continues there, others
//! join a waiting lane or a new one (`╮`). Lane `i` is column `2i`; the next
//! column holds joins.

use gix::ObjectId;

use crate::git::Commit;

/// A character and its lane color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    /// Lane color index, cycled.
    pub color: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub cells: Vec<Cell>,
    /// The node's lane.
    pub lane: usize,
    /// The node's lane continues down.
    pub continues: bool,
}

impl Row {
    /// Lanes continuing under an expanded commit's files.
    pub fn below(&self) -> Vec<Cell> {
        let mut cells: Vec<Cell> = self
            .cells
            .iter()
            .enumerate()
            .map(|(i, cell)| {
                let down = match cell.ch {
                    '●' | '○' => i == self.lane * 2 && self.continues,
                    '│' | '┼' | '┤' | '├' | '╮' | '╭' | '┬' => i % 2 == 0,
                    _ => false,
                };
                if down {
                    Cell { ch: '│', ..*cell }
                } else {
                    BLANK
                }
            })
            .collect();
        while cells.len() > 1 && cells.last() == Some(&BLANK) {
            cells.pop();
        }
        cells
    }
}

const BLANK: Cell = Cell { ch: ' ', color: 0 };

type Lanes = Vec<Option<(ObjectId, usize)>>;

/// Lanes waiting for `id`, left to right.
fn waiting(lanes: &Lanes, id: ObjectId) -> impl Iterator<Item = usize> + '_ {
    lanes
        .iter()
        .enumerate()
        .filter(move |(_, lane)| lane.is_some_and(|(at, _)| at == id))
        .map(|(i, _)| i)
}

/// Rows for `commits`, newest first.
pub fn layout(commits: &[Commit]) -> Vec<Row> {
    // Each lane's awaited commit and color.
    let mut lanes: Lanes = Vec::new();
    let mut next_color = 0;
    let mut color = || {
        next_color += 1;
        next_color - 1
    };
    let mut rows = Vec::with_capacity(commits.len());

    for commit in commits {
        let ending: Vec<usize> = waiting(&lanes, commit.id).collect();
        // A branch tip: first free lane.
        let (lane, own_color) = match ending.first() {
            Some(&first) => (first, lanes[first].unwrap().1),
            None => {
                let free = lanes
                    .iter()
                    .position(Option::is_none)
                    .unwrap_or(lanes.len());
                (free, color())
            }
        };
        if lane == lanes.len() {
            lanes.push(None);
        }
        let ended: Vec<(usize, usize)> = ending[ending.len().min(1)..]
            .iter()
            .map(|&i| (i, lanes[i].unwrap().1))
            .collect();
        // Lanes passing this row, before changes.
        let through: Vec<Option<usize>> = lanes
            .iter()
            .enumerate()
            .map(|(i, l)| {
                l.filter(|_| i != lane && !ending.contains(&i))
                    .map(|(_, c)| c)
            })
            .collect();

        // First parent continues; others join a waiting lane or start one (not
        // one ending here).
        lanes[lane] = commit.parents.first().map(|&p| (p, own_color));
        for &(i, _) in &ended {
            lanes[i] = None;
        }
        let mut joined = Vec::new();
        for &parent in commit.parents.iter().skip(1) {
            if let Some(i) = waiting(&lanes, parent).next() {
                joined.push((i, lanes[i].unwrap().1, false));
                continue;
            }
            let free = (0..lanes.len())
                .find(|&i| lanes[i].is_none() && i != lane && !ended.iter().any(|&(e, _)| e == i));
            let i = free.unwrap_or_else(|| {
                lanes.push(None);
                lanes.len() - 1
            });
            let c = color();
            lanes[i] = Some((parent, c));
            joined.push((i, c, true));
        }

        // Pass-through lanes, then joins on top.
        let width = lanes.len().max(through.len()).max(lane + 1);
        let mut cells = vec![BLANK; width * 2 - 1];
        for (i, c) in through.iter().enumerate() {
            if let Some(c) = c {
                cells[i * 2] = Cell {
                    ch: '│', color: *c
                };
            }
        }
        let mut join = |to: usize, color: usize, corner_right: char, corner_left: char| {
            let (from, until) = (lane.min(to) * 2 + 1, lane.max(to) * 2);
            for cell in &mut cells[from..until] {
                *cell = Cell {
                    ch: match cell.ch {
                        '│' | '┼' | '┤' | '├' => '┼',
                        // Crossing another join's corner.
                        '╮' | '╭' | '┬' => '┬',
                        '╯' | '╰' | '┴' => '┴',
                        _ => '─',
                    },
                    color,
                };
            }
            let corner = &mut cells[to * 2];
            corner.ch = match (corner.ch, to > lane) {
                // Joining a lane from the side.
                ('│', true) => '┤',
                ('│', false) => '├',
                (_, true) => corner_right,
                (_, false) => corner_left,
            };
            corner.color = color;
        };
        for &(i, c) in &ended {
            join(i, c, '╯', '╰');
        }
        for &(i, c, new) in &joined {
            if new {
                join(i, c, '╮', '╭');
            } else {
                join(i, c, '┤', '├');
            }
        }
        cells[lane * 2] = Cell {
            ch: if commit.incoming { '○' } else { '●' },
            color: own_color,
        };
        // Trim trailing blanks.
        while cells.len() > 1 && cells.last() == Some(&BLANK) {
            cells.pop();
        }
        while lanes.last() == Some(&None) {
            lanes.pop();
        }
        rows.push(Row {
            cells,
            lane,
            continues: !commit.parents.is_empty(),
        });
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> ObjectId {
        ObjectId::from_bytes_or_panic(&[n; 20])
    }

    /// Commits from `(id, parents)`, newest first.
    fn commits(list: &[(u8, &[u8])]) -> Vec<Commit> {
        list.iter()
            .map(|&(n, parents)| Commit {
                id: id(n),
                parents: parents.iter().map(|&p| id(p)).collect(),
                author: String::new(),
                email: String::new(),
                seconds: 0,
                summary: String::new(),
                message: String::new(),
                refs: Vec::new(),
                incoming: n >= 100,
            })
            .collect()
    }

    fn drawn(list: &[(u8, &[u8])]) -> Vec<String> {
        layout(&commits(list))
            .iter()
            .map(|row| row.cells.iter().map(|c| c.ch).collect())
            .collect()
    }

    #[test]
    fn a_line_of_commits() {
        assert_eq!(drawn(&[(3, &[2]), (2, &[1]), (1, &[])]), ["●", "●", "●"]);
    }

    #[test]
    fn a_merge_and_the_branch_it_merged() {
        // 4 merges 3 and 2, both from 1.
        let rows = drawn(&[(4, &[3, 2]), (2, &[1]), (3, &[1]), (1, &[])]);
        assert_eq!(rows, ["●─╮", "│ ●", "● │", "●─╯"]);
        let laid = layout(&commits(&[(4, &[3, 2]), (2, &[1]), (3, &[1]), (1, &[])]));
        assert_eq!(laid[1].lane, 1);
        assert_ne!(laid[0].cells[0].color, laid[0].cells[2].color);
        assert_eq!(
            laid[0].cells[1].color, laid[0].cells[2].color,
            "the join in its lane's color"
        );
    }

    #[test]
    fn a_branch_not_merged_and_incoming_commits() {
        // 101 (incoming) and 3 (ours) both from 2.
        let rows = drawn(&[(101, &[2]), (3, &[2]), (2, &[1]), (1, &[])]);
        assert_eq!(rows, ["○", "│ ●", "●─╯", "●"]);
    }

    #[test]
    fn lanes_cross_and_join_one_waiting() {
        // 5 merges 2 while 4's lane waits for 2: joined from the side, crossing
        // a lane.
        let rows = drawn(&[
            (6, &[5]),
            (4, &[2]),
            (5, &[3, 2]),
            (3, &[1]),
            (2, &[1]),
            (1, &[]),
        ]);
        assert_eq!(rows, ["●", "│ ●", "●─┤", "● │", "│ ●", "●─╯"]);
        let crossed = drawn(&[
            (7, &[1]),
            (6, &[1]),
            (5, &[3, 4]),
            (4, &[1]),
            (3, &[1]),
            (1, &[]),
        ]);
        assert_eq!(crossed[2], "│ │ ●─╮");
        let over = drawn(&[(8, &[3, 2]), (7, &[1]), (2, &[1]), (3, &[1]), (1, &[])]);
        assert_eq!(over[0], "●─╮");
        assert_eq!(over[1], "│ │ ●");
    }

    #[test]
    fn the_lanes_going_on_under_a_row() {
        let laid = layout(&commits(&[(4, &[3, 2]), (2, &[1]), (3, &[1]), (1, &[])]));
        let below = |row: &Row| -> String { row.below().iter().map(|c| c.ch).collect() };
        assert_eq!(below(&laid[0]), "│ │", "the merge's two parents");
        assert_eq!(below(&laid[1]), "│ │");
        assert_eq!(below(&laid[3]), " ", "the first commit: nothing");
        let crossed = layout(&commits(&[
            (7, &[1]),
            (6, &[1]),
            (5, &[3, 4]),
            (4, &[1]),
            (3, &[1]),
            (1, &[]),
        ]));
        assert_eq!(below(&crossed[2]), "│ │ │ │");
    }

    #[test]
    fn an_octopus_merge() {
        let rows = drawn(&[(5, &[4, 3, 2]), (4, &[1]), (3, &[1]), (2, &[1]), (1, &[])]);
        assert_eq!(rows[0], "●─┬─╮");
        assert_eq!(rows.last().unwrap(), "●─┴─╯");
    }
}
