//! One reverse distance field for a neighbourhood. Adding a foundation
//! can only lengthen those distances. They remain admissible lower bounds
//! when repairing a path that would have driven through the new building.
use super::*;
use crate::{geography::Geography, navigation::track_toll};

#[derive(Clone, Copy, Default)]
struct Tile {
    blocked: bool,
    queue: u32,
}

pub(super) struct Tracks<'a> {
    core: Cell,
    map: &'a Geography,
    ground: Vec<Tile>,
    seeds: BTreeMap<Cell, u32>,
    lower: Survey,
}

pub(super) struct Trip {
    pub ore: Cell,
    pub road: u32,
    pub charge: u32,
    pub lane: Vec<Cell>,
}

pub(super) enum Route {
    Arrived(Trip),
    Shut,
    Unknown,
}

impl<'a> Tracks<'a> {
    pub(super) fn draw(
        t: &'a Turn,
        core: Cell,
        taken: &BTreeSet<Cell>,
        mut seeds: BTreeMap<Cell, u32>,
    ) -> Self {
        let mut ground = vec![Tile::default(); (SIDE * SIDE) as usize];
        let mut block = |p| {
            if let Some(i) = Survey::slot(core, p) {
                ground[i].blocked = true;
            }
        };
        for &p in taken {
            block(p);
        }
        for &b in
            t.w.targets
                .values()
                .filter(|o| crate::strategic::building(**o))
        {
            let s = t.book.profile(b);
            if !s.gate || t.w.enemy(b.id) {
                cells(b.pos, s.footprint).for_each(&mut block);
            }
        }
        for y in -HALF..=HALF {
            for x in -HALF..=HALF {
                let p = Cell(core.0 + x, core.1 + y);
                if !t.map.atlas.inside(p) || t.map.obstruction(p) || t.map.wall(p) {
                    block(p);
                }
            }
        }
        for &miner in &t.w.units {
            if let Some(i) = Survey::slot(core, miner.pos)
                && t.book.has_role(miner.code, Role::Miner)
            {
                ground[i].queue = if num(miner.raw, "cargo").is_some_and(|n| n > 0) {
                    14
                } else {
                    6
                };
            }
        }
        let mut result = Self {
            core,
            map: t.map,
            ground,
            seeds: BTreeMap::new(),
            lower: Survey {
                core,
                steps: vec![],
            },
        };
        seeds.retain(|&p, _| result.edge(p, p, None).is_some());
        // In reverse, entering p from q costs the terrain at p, not q.
        result.lower = Survey::weighted(core, seeds.iter().map(|(&p, &n)| (p, n)), |p, q| {
            result.edge(q, p, None)
        });
        result.seeds = seeds;
        result
    }

    fn tile(&self, p: Cell) -> Option<Tile> {
        Some(self.ground[Survey::slot(self.core, p)?])
    }

    fn edge(&self, p: Cell, q: Cell, depot: Option<Dock>) -> Option<u32> {
        let length = step(p, q, |from, to| {
            if self.tile(to)?.blocked || depot.is_some_and(|d| d.covers(to)) {
                return None;
            }
            track_toll(self.map, from, to)
        })?;
        Some(length + self.tile(q)?.queue)
    }

    pub(super) fn shoulders(&self, d: Dock) -> i32 {
        [-1, 1]
            .into_iter()
            .filter(|&dy| {
                self.edge(d.exit, Cell(d.exit.0, d.exit.1 + dy), Some(d))
                    .is_some()
            })
            .count() as i32
    }

    pub(super) fn route(&self, d: Dock, limit: usize) -> Route {
        let start = d.exit;
        let Some(first) = self.edge(d.pad, start, Some(d)) else {
            return if self.tile(start).is_some_and(|v| v.blocked)
                || self.map.has_observed_terrain(start) && !self.map.walk(start)
            {
                Route::Shut
            } else {
                Route::Unknown
            };
        };
        let Some(lower) = self.lower.at(start) else {
            if STEPS[..4].iter().all(|&(x, y)| {
                let p = Cell(start.0 + x, start.1 + y);
                d.covers(p)
                    || self.tile(p).is_some_and(|v| v.blocked)
                    || self.map.has_observed_terrain(p) && !self.map.walk(p)
            }) {
                return Route::Shut;
            }
            return Route::Unknown;
        };
        let mut open = BinaryHeap::from([Reverse((first + lower, lower, start))]);
        let mut best = None;
        let mut frontier = false;
        let mut seen = BTreeMap::from([(start, (first, start))]);
        for _ in 0..limit {
            let Some(Reverse((bound, remaining, p))) = open.pop() else {
                break;
            };
            if best.is_some_and(|(score, _)| score <= bound) {
                break;
            }
            let cost = bound - remaining;
            if seen[&p].0 != cost {
                continue;
            }
            if let Some(&price) = self.seeds.get(&p) {
                let offer = (cost + price, p);
                if best.is_none_or(|old| offer < old) {
                    best = Some(offer);
                }
                if price == remaining {
                    break;
                }
            }
            for (dx, dy) in STEPS {
                let q = Cell(p.0 + dx, p.1 + dy);
                if self.map.atlas.inside(q)
                    && (Survey::slot(self.core, q).is_none()
                        || !self.map.has_terrain() && !self.map.has_observed_terrain(q))
                {
                    frontier = true;
                }
                let Some(h) = self.lower.at(q) else { continue };
                let Some(w) = self.edge(p, q, Some(d)) else {
                    continue;
                };
                let next = cost + w;
                if seen.get(&q).is_none_or(|&(old, _)| next < old) {
                    seen.insert(q, (next, p));
                    open.push(Reverse((next + h, h, q)));
                }
            }
        }
        let Some((_, ore)) = best else {
            // An incomplete search cannot prove a dead end.
            return if open.is_empty() && !frontier {
                Route::Shut
            } else {
                Route::Unknown
            };
        };
        let mut lane = vec![ore];
        let mut here = ore;
        while here != start {
            here = seen[&here].1;
            lane.push(here);
        }
        lane.reverse();
        lane.truncate(10);
        Route::Arrived(Trip {
            ore,
            road: seen[&ore].0,
            charge: self.seeds[&ore],
            lane,
        })
    }
}
