//! One reverse distance field for a neighbourhood. Adding a foundation
//! can only lengthen those distances. They remain admissible lower bounds
//! when repairing a path that would have driven through the new building.
use super::*;
use crate::{geography::Geography, navigation::track_toll};

#[derive(Clone, Copy, Default)]
struct Tile {
    blocked: bool,
    queue: u32,
    /// A clear, sampled first-ring cell. None includes moving occupants.
    bare: Option<bool>,
    ore: bool,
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

    pub(super) fn inspect_launch(&mut self, t: &Turn) {
        for (p, sample) in t.w.samples() {
            if let Some(i) = Survey::slot(self.core, p) {
                self.ground[i].bare = sample.kind.map(|k| {
                    matches!(k, 0 | 1 | 7 | 9) && sample.overlay.is_empty() && sample.ore == Some(0)
                });
                self.ground[i].ore = sample.kind == Some(5) && sample.ore.is_some_and(|n| n > 0);
            }
        }
        for u in t.w.units.iter().chain(t.w.targets.values()) {
            if let Some(i) = Survey::slot(self.core, u.pos) {
                self.ground[i].bare = None;
            }
        }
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

    /// One unloading pad, three possible first steps into the open. VERA
    /// pathfinding/core.rs tests the destination of a compass step. Checking
    /// both flanks here would count the dock's own foundation against it.
    /// Keep the ordinary path's more conservative corner checks elsewhere.
    fn openings(&self, d: Dock) -> impl Iterator<Item = (Cell, u32)> {
        [-1, 0, 1].into_iter().filter_map(move |dy| {
            let p = Cell(d.exit.0, d.exit.1 + dy);
            let tile = self.tile(p)?;
            if tile.blocked {
                return None;
            }
            let step = track_toll(self.map, d.pad, p)?;
            let cost = if dy == 0 { step } else { step * 14 / 10 };
            Some((p, cost + tile.queue))
        })
    }

    pub(super) fn shoulders(&self, d: Dock) -> i32 {
        self.openings(d).count().saturating_sub(1) as i32
    }

    pub(super) fn route(&self, d: Dock, budget: &mut usize) -> Route {
        let wall = |p| {
            self.tile(p).is_some_and(|v| v.blocked)
                || self
                    .map
                    .surface(p)
                    .is_some_and(|(_, _, k)| matches!(k, Some(2..=4 | 6)))
                    && track_toll(self.map, d.pad, p).is_none()
        };
        if [-1, 0, 1]
            .into_iter()
            .all(|dy| wall(Cell(d.exit.0, d.exit.1 + dy)))
        {
            return Route::Shut;
        }
        self.search(d, self.openings(d), budget)
    }

    /// Stock 4x3 FreeUnit tries an occupied cell before searching around
    /// the NW corner (VERA production_refinery.rs). The completion frame
    /// and the future pool are unknown. Use the cheapest witnessed origin
    /// on the first ring, never a presumed fixed spawn or a wider search.
    pub(super) fn launch(&self, d: Dock, steady: &Trip, budget: &mut usize) -> Option<u32> {
        if *budget == 0 || !self.tile(steady.ore)?.ore {
            return None;
        }
        let mut origins = Vec::new();
        for (x, y) in STEPS {
            let p = Cell(d.at.0 + x, d.at.1 + y);
            let tile = self.tile(p)?;
            if d.covers(p) || tile.blocked {
                continue;
            }
            if tile.bare? && self.map.can_cross(d.at, p) {
                origins.push((p, 0));
            }
        }
        let Route::Arrived(first) = self.search(d, origins, budget) else {
            return None;
        };
        self.tile(first.ore)?
            .ore
            .then_some((first.road + first.charge).saturating_sub(steady.road + steady.charge))
    }

    fn search(
        &self,
        d: Dock,
        starts: impl IntoIterator<Item = (Cell, u32)>,
        budget: &mut usize,
    ) -> Route {
        let mut open = BinaryHeap::new();
        let mut seen = BTreeMap::new();
        for (start, first) in starts {
            if let Some(lower) = self.lower.at(start) {
                seen.insert(start, (first, start));
                open.push(Reverse((first + lower, lower, start)));
            }
        }
        if open.is_empty() {
            return Route::Unknown;
        }
        let mut best = None;
        let mut frontier = false;
        while *budget > 0 {
            let Some(Reverse((bound, remaining, p))) = open.pop() else {
                break;
            };
            *budget -= 1;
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
        let Some((score, ore)) = best else {
            // An incomplete search cannot prove a dead end.
            return if open.is_empty() && !frontier {
                Route::Shut
            } else {
                Route::Unknown
            };
        };
        if open
            .peek()
            .is_some_and(|Reverse((bound, _, _))| *bound < score)
        {
            return Route::Unknown;
        }
        let mut lane = vec![ore];
        let mut here = ore;
        while seen[&here].1 != here {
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
