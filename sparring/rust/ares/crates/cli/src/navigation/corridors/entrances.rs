//! Split the border of a known base into connected, through-going passages.
//! Distinct passages may share most of the approach. A long road is still
//! useful to a scout or raider even if it cannot join the first wave.
use super::*;
use std::collections::BTreeSet;

#[derive(Default, PartialEq, Eq)]
pub struct Perimeter {
    pub(super) radius: i32,
    guns: Vec<(Cell, i32)>,
}
impl Perimeter {
    pub fn observe(t: &Turn, goal: Cell) -> Self {
        let mut p = Self::default();
        let mut extent = 0;
        for c in t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed && c.quality >= 60 && c.cell.d(goal) <= 32 * 32)
            .take(64)
        {
            let s = t.book.get(&c.code, &c.category, 0, None);
            let reach = [s.primary, s.secondary]
                .iter()
                .filter(|x| x.ground && x.base > 0)
                .map(|x| x.range / SCALE)
                .max()
                .unwrap_or(0)
                .clamp(0, 20);
            if reach > 0 {
                p.guns.push((c.cell, reach));
            }
            extent = extent.max(c.cell.d(goal).isqrt() + reach);
        }
        // Quantize to avoid remapping the columns for every new wall tile.
        p.radius = ((extent + 9) / 4 * 4).clamp(16, 36);
        p.guns.sort_unstable();
        p
    }
}

impl Solver<'_> {
    fn neighbors(&self, p: Cell) -> impl Iterator<Item = (Cell, usize, u32)> + '_ {
        let here = self.open(p);
        let mut side = [false; 4];
        DIRS.iter().enumerate().filter_map(move |(i, &(dx, dy))| {
            let (f, h, _) = here?;
            let q = shift(p, (dx, dy));
            let (flags, z, factor) = self.open(q)?;
            if (f | flags) & 8 == 0 && h.abs_diff(z) > 1 {
                return None;
            }
            if i < 4 {
                side[i] = true
            } else if !side[usize::from(dx < 0) * 2] || !side[1 + usize::from(dy < 0) * 2] {
                return None;
            }
            Some((q, i, factor * if i < 4 { 10 } else { 14 } / 10))
        })
    }
    pub(super) fn steps(&self, p: Cell) -> [Option<(Cell, usize, u32)>; 8] {
        let mut next = [None; 8];
        for (q, i, cost) in self.neighbors(p) {
            next[i] = Some((q, i, cost));
        }
        next
    }
    fn flood(&mut self, start: Cell, goal: Cell, r: i32, inward: bool) -> bool {
        self.costs.fill(u32::MAX);
        self.costs[index(start).unwrap()] = 0;
        let mut queue = BinaryHeap::from([Reverse((0u32, start))]);
        while let Some(Reverse((d, p))) = queue.pop() {
            let k = index(p).unwrap();
            if self.costs[k] != d {
                continue;
            }
            if self.expanded >= LIMIT {
                return false;
            }
            self.expanded += 1;
            let reverse = if inward {
                self.open(p).map(|v| v.2)
            } else {
                None
            };
            for (q, i, mut cost) in self.steps(p).into_iter().flatten() {
                let dist = q.d(goal);
                if inward && dist >= (r + 3).pow(2) || !inward && dist < r * r {
                    continue;
                }
                let j = index(q).unwrap();
                if let Some(factor) = reverse {
                    cost = factor * if i < 4 { 10 } else { 14 } / 10;
                }
                let value = d + cost + u32::from(self.bias[if inward { k } else { j }]);
                if self.costs[j] > value {
                    self.costs[j] = value;
                    self.via[j] = i as u8;
                    queue.push(Reverse((value, q)));
                }
            }
        }
        true
    }

    pub(super) fn entrances(&mut self, src: Cell, goal: Cell, p: &Perimeter) -> Vec<Lane> {
        let r = p.radius.clamp(12, src.d(goal).isqrt() - 5);
        for &(center, reach) in &p.guns {
            for dx in -reach..=reach {
                for dy in -reach..=reach {
                    if dx * dx + dy * dy <= reach * reach
                        && let Some(i) = index(shift(center, (dx, dy)))
                    {
                        self.bias[i] = self.bias[i].saturating_add(20)
                    }
                }
            }
        }
        if !self.flood(goal, goal, r, true) {
            return vec![];
        }
        let inner = self.costs.clone();
        let via = self.via.clone();
        if !self.flood(src, goal, r, false) {
            return vec![];
        }
        let mut rim = BTreeSet::new();
        for x in -r - 3..=r + 3 {
            for y in -r - 3..=r + 3 {
                let q = shift(goal, (x, y));
                if let Some(i) = index(q)
                    && inner[i] != u32::MAX
                    && self.costs[i] != u32::MAX
                {
                    rim.insert(q);
                }
            }
        }
        let key = |q: Cell| {
            let i = index(q).unwrap();
            (self.costs[i] + inner[i], q)
        };
        let mut groups = Vec::new();
        while let Some(first) = rim.pop_first() {
            let mut winner = key(first);
            let mut stack = vec![first];
            while let Some(cell) = stack.pop() {
                for (q, _, _) in self.neighbors(cell) {
                    if rim.remove(&q) {
                        stack.push(q);
                        winner = winner.min(key(q));
                    }
                }
            }
            groups.push(winner);
        }
        groups.sort_unstable();
        let mut lanes = Vec::new();
        for (_, entry) in groups {
            let Some(mut lane) = self.trace(src, entry) else {
                continue;
            };
            let mut q = entry;
            while q != goal && lane.cells.len() < MAX_PATH {
                let i = via[index(q).unwrap()] as usize;
                let (dx, dy) = DIRS[i];
                q = shift(q, (-dx, -dy));
                let Some((flags, _, cost)) = self.open(q) else {
                    break;
                };
                lane.cells.push(q);
                lane.length += cost * if i < 4 { 10 } else { 14 } / 10;
                lane.bridges += usize::from(flags & 8 != 0);
            }
            if q == goal {
                lane.entry = Some(entry);
                lanes.push(lane);
            }
        }
        self.spread_approaches(src, goal, r, &mut lanes);
        lanes
    }

    /// Keep each gate, but avoid sending two columns down the same road
    /// until the last bend. If the outer road is too long or does not exist,
    /// keep the shortest common approach. Never spend the fallback budget.
    fn spread_approaches(&mut self, src: Cell, goal: Cell, radius: i32, lanes: &mut [Lane]) {
        let spread = (src.d(goal).isqrt() / 8).clamp(6, 13);
        let fire = self.bias.clone();
        let risk = |path: &Lane| {
            path.cells
                .iter()
                .map(|&p| u32::from(fire[index(p).unwrap()]))
                .sum::<u32>()
        };
        for i in 1..lanes.len() {
            if self.expanded >= LIMIT {
                break;
            }
            let (before, rest) = lanes.split_at_mut(i);
            let lane = &mut rest[0];
            // Include every earlier trunk in the cost map, so a southern
            // detour cannot simply move the congestion to a northern trunk.
            self.penalize(before.last().unwrap(), spread);
            if before.iter().all(|other| {
                separate(other, lane, spread)
                    && other
                        .cells
                        .iter()
                        .zip(&lane.cells)
                        .take_while(|(a, b)| a == b)
                        .count()
                        * 2
                        < lane.cells.len()
            }) {
                continue;
            }
            let Some(entry) = lane.entry else { continue };
            let Some(mut alt) =
                self.search_outside(src, entry, LIMIT, Some((goal, radius * radius)))
            else {
                continue;
            };
            let mut end = entry;
            for &q in &lane.cells[lane.nearest(entry) + 1..] {
                let (flags, _, factor) = self.open(q).unwrap();
                alt.length += factor * if q.d(end) == 1 { 10 } else { 14 } / 10;
                alt.bridges += usize::from(flags & 8 != 0);
                alt.cells.push(q);
                end = q;
            }
            if alt.cells.len() <= MAX_PATH
                && alt.length * 10 <= lane.length * 16
                && risk(&alt) <= risk(lane)
                && before.iter().all(|other| separate(other, &alt, spread))
                && alt.cells.iter().collect::<BTreeSet<_>>().len() == alt.cells.len()
            {
                alt.entry = Some(entry);
                *lane = alt;
            }
        }
        lanes.sort_by_key(|l| l.length + risk(l));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fork(count: i32) -> Geography {
        let mut g = Geography::default();
        g.atlas.map_hash = "a".repeat(64);
        g.atlas.rules_hash = "b".repeat(64);
        let mut rows = vec![];
        for y in 8..=28 {
            if y % 4 == 0 && (y - 8) / 4 < count {
                rows.push([y, 8, 74, 65, 0]);
            } else {
                rows.extend([[y, 8, 1, 65, 0], [y, 81, 1, 65, 0]])
            }
        }
        g.import(&json!({"schema":1,"source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
        g
    }
    #[test]
    fn every_through_entrance_connects_and_dead_ends_do_not_count() {
        for count in [2, 4, 5, 6] {
            let mut n = Network::default();
            let g = fork(count);
            let (a, b) = (Cell(8, 16), Cell(81, 16));
            assert!(n.update(
                &g,
                a,
                b,
                0,
                Perimeter {
                    radius: 16,
                    ..Default::default()
                }
            ));
            assert_eq!(n.lanes.len(), count as usize);
            for l in &n.lanes {
                assert_eq!(l.cells.first(), Some(&a));
                assert_eq!(l.cells.last(), Some(&b));
                assert!(l.cells.contains(&l.entry.unwrap()));
                assert!(l.cells.windows(2).all(|q| q[0].d(q[1]) == 1));
                assert_eq!(l.length, 10 * (l.cells.len() as u32 - 1));
            }
        }
    }
    #[test]
    fn two_nearby_gates_keep_different_approaches_when_the_flank_is_open() {
        let mut g = Geography::default();
        g.atlas.map_hash = "a".repeat(64);
        g.atlas.rules_hash = "b".repeat(64);
        let mut rows = Vec::new();
        for y in 1..38 {
            if y == 16 || y == 20 {
                rows.push([y, 8, 74, 65, 0]);
            } else {
                rows.extend([[y, 8, 50, 65, 0], [y, 81, 1, 65, 0]]);
            }
        }
        g.import(&json!({"schema":1,"source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
        let mut n = Network::default();
        n.update(
            &g,
            Cell(8, 16),
            Cell(81, 16),
            0,
            Perimeter {
                radius: 16,
                ..Default::default()
            },
        );
        assert_eq!(n.lanes.len(), 2);
        assert!(separate(&n.lanes[0], &n.lanes[1], 9));
        assert_eq!(n.lanes[0].length, 730);
        assert_eq!(n.lanes[1].entry.unwrap().1, 20);
        assert!(n.expanded <= LIMIT);
    }
    #[test]
    fn remembered_gun_changes_priority_and_removal_restores_the_shortest() {
        let mut n = Network::default();
        let (a, b) = (Cell(8, 16), Cell(81, 16));
        let g = fork(5);
        let p = || Perimeter {
            radius: 16,
            guns: vec![(Cell(65, 16), 3)],
        };
        n.update(&g, a, b, 0, Default::default());
        assert_eq!(n.lanes[0].length, 730);
        assert!(!n.update(&g, a, b, 16, p()));
        assert!(n.update(&g, a, b, 400, p()));
        assert_ne!(n.lanes[0].entry.unwrap().1, 16);
        assert!(n.update(&g, a, b, 800, Default::default()));
        assert_eq!(n.lanes[0].length, 730);
    }
}
