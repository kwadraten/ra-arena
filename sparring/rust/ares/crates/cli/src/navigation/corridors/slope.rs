//! The way down to one place from everywhere, over the ground known so far.
//! A lane is drawn once and may lead through cells that nobody has seen. A
//! slope is drawn again while its users look around, so a cliff that shows up
//! turns all of them at once.
use super::*;

/// Extra cost of a cell where the engine refused to go on.
const SNAG: u8 = 200;
/// Extra cost of a cell close to an enemy.
const FOE: u8 = 60;

pub struct Slope {
    costs: Vec<u32>,
    via: Vec<u8>,
}

impl Slope {
    /// `busy` is a lane that others use. The slope keeps away from it, from
    /// the `foes` and from the `snags`, unless there is no other way.
    pub fn new(
        map: &Geography,
        goal: Cell,
        busy: Option<&Lane>,
        foes: &[Cell],
        snags: &[Cell],
    ) -> Option<Self> {
        let mut solver = Solver::new(map);
        let goal = solver.anchor(goal)?;
        if let Some(lane) = busy {
            solver.penalize(lane, 10);
        }
        solver.stain(foes, 7, FOE);
        solver.stain(snags, 2, SNAG);
        solver.costs[index(goal)?] = 0;
        let mut queue = BinaryHeap::from([Reverse((0u32, goal))]);
        while let Some(Reverse((d, p))) = queue.pop() {
            if solver.costs[index(p)?] != d {
                continue;
            }
            for (q, i, cost) in solver.steps(p).into_iter().flatten() {
                let j = index(q)?;
                let value = d + cost + u32::from(solver.bias[j]);
                if value < solver.costs[j] {
                    solver.costs[j] = value;
                    solver.via[j] = i as u8;
                    queue.push(Reverse((value, q)));
                }
            }
        }
        let (costs, via) = (solver.costs, solver.via);
        Some(Self { costs, via })
    }

    /// The cells still ahead, with a detour counted as more of them.
    pub fn left(&self, p: Cell) -> Option<i32> {
        let v = self.costs[index(p)?];
        (v != u32::MAX).then_some((v / 10) as i32)
    }

    /// The cell so many steps further down. Nothing at the bottom and nothing
    /// from a place without any way.
    pub fn ahead(&self, from: Cell, steps: usize) -> Option<Cell> {
        // A car that stands on a cell nobody can enter starts beside it.
        let start = (-2..=2)
            .flat_map(|x| (-2..=2).map(move |y| shift(from, (x, y))))
            .filter(|&p| self.left(p).is_some())
            .min_by_key(|&p| (p.d(from), p))?;
        let mut p = start;
        for _ in 0..steps {
            let i = index(p)?;
            if self.costs[i] == 0 {
                break;
            }
            let (dx, dy) = DIRS[self.via[i] as usize];
            p = shift(p, (-dx, -dy));
        }
        (p != from).then_some(p)
    }
}

impl Solver<'_> {
    fn stain(&mut self, spots: &[Cell], radius: i32, weight: u8) {
        for &p in spots {
            for (x, y) in (-radius..=radius).flat_map(|x| (-radius..=radius).map(move |y| (x, y))) {
                if x * x + y * y <= radius * radius
                    && let Some(i) = index(shift(p, (x, y)))
                {
                    self.bias[i] = self.bias[i].max(weight);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Open ground of forty by twenty-one cells with a cliff across it at
    /// x = 25, which has a gap at each of the `gaps`.
    fn board(gaps: &[i32]) -> Geography {
        let mut map = Geography::default();
        map.atlas.map_hash = "m".repeat(64);
        map.atlas.rules_hash = "b".repeat(64);
        let mut rows = vec![];
        for y in 10..31 {
            if gaps.contains(&y) {
                rows.push([y, 5, 40, 65, 0]);
            } else {
                rows.push([y, 5, 20, 65, 0]);
                rows.push([y, 26, 19, 65, 0]);
            }
        }
        let value = json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows});
        map.import(&value).unwrap();
        map
    }

    fn walk(slope: &Slope, from: Cell) -> Vec<Cell> {
        let mut way = vec![from];
        while let Some(p) = slope.ahead(way[way.len() - 1], 1) {
            way.push(p);
        }
        way
    }

    #[test]
    fn the_way_leads_through_the_gap_and_gets_shorter_with_every_step() {
        let (from, goal) = (Cell(20, 28), Cell(30, 28));
        let map = board(&[12]);
        let slope = Slope::new(&map, goal, None, &[], &[]).unwrap();
        let way = walk(&slope, from);
        assert_eq!(way.last(), Some(&goal));
        assert!(way.contains(&Cell(25, 12)), "{way:?}");
        assert!(slope.left(from).unwrap() > 2 * 10, "the cliff is close");
        assert_eq!(slope.left(goal), Some(0));
        assert_eq!(slope.ahead(goal, 5), None, "at the bottom");
        // Ten steps lead as far as one step ten times.
        assert_eq!(slope.ahead(from, 10), Some(way[10]));
    }

    #[test]
    fn enemies_and_closed_places_turn_the_way_to_the_other_gap() {
        let (from, goal) = (Cell(15, 14), Cell(35, 14));
        let map = board(&[12, 28]);
        let through = |foes: &[Cell], snags: &[Cell]| {
            let slope = Slope::new(&map, goal, None, foes, snags).unwrap();
            let way = walk(&slope, from);
            assert_eq!(way.last(), Some(&goal));
            way.iter().find(|p| p.0 == 25).map(|p| p.1)
        };
        assert_eq!(through(&[], &[]), Some(12));
        assert_eq!(through(&[Cell(25, 12)], &[]), Some(28));
        assert_eq!(through(&[], &[Cell(25, 12)]), Some(28));
        // Without another way it goes on all the same.
        let both = [Cell(25, 12), Cell(25, 28)];
        assert!(through(&[], &both).is_some());
    }

    #[test]
    fn behind_a_cliff_without_a_gap_there_is_no_way() {
        let map = board(&[]);
        let slope = Slope::new(&map, Cell(30, 20), None, &[], &[]).unwrap();
        assert_eq!(slope.left(Cell(10, 20)), None);
        assert_eq!(slope.ahead(Cell(10, 20), 5), None);
        assert!(slope.left(Cell(40, 20)).is_some());
    }
}
