use super::*;

/// Inclusive rectangles are an approximation for custom/non-solid foundations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rect {
    pub at: Cell,
    pub size: (i32, i32),
}

impl Rect {
    pub(super) fn anchor(b: Object, s: crate::rules::Stats) -> Option<Self> {
        (s.base_normal && b.hp.is_none_or(|hp| hp > 0) && shape(s.footprint)).then_some(Self {
            at: b.pos,
            size: s.footprint,
        })
    }
    pub fn end(self) -> Cell {
        Cell(self.at.0 + self.size.0 - 1, self.at.1 + self.size.1 - 1)
    }
    pub fn gap(self, other: Self) -> i32 {
        let a = self.end();
        let b = other.end();
        0.max(self.at.0 - b.0)
            .max(other.at.0 - a.0)
            .max(self.at.1 - b.1)
            .max(other.at.1 - a.1)
    }
    pub fn ring(self, site: Self, adjacent: i32) -> bool {
        let gap = self.gap(site);
        adjacent >= 0 && gap > 0 && gap <= adjacent + 1
    }
    pub fn dist(self, to: Cell) -> i32 {
        let end = self.end();
        Cell(to.0.clamp(self.at.0, end.0), to.1.clamp(self.at.1, end.1)).d(to)
    }
    pub(super) fn cells(self) -> impl Iterator<Item = Cell> {
        (0..self.size.0)
            .flat_map(move |i| (0..self.size.1).map(move |j| Cell(self.at.0 + i, self.at.1 + j)))
    }
    fn exit(self, code: &str) -> Cell {
        if REFINERY.contains(&code) && code != "YAREFN" {
            crate::knowledge::unloading_pad_stock(code, self.at)
        } else {
            Cell(self.at.0 + self.size.0 / 2, self.at.1 + self.size.1)
        }
    }
    fn door(self, code: &str) -> impl Iterator<Item = Cell> {
        let p = self.exit(code);
        (-1..=1).map(move |dx| Cell(p.0 + dx, p.1))
    }
    /// Where units come out. Vehicles leave a factory through its eastern
    /// side, everything else below the footprint.
    pub(super) fn gateway(self, code: &str, east: bool) -> Vec<Cell> {
        if east && FACTORY.contains(&code) {
            let p = crate::economy::site::door(self.at, self.size);
            (-1..=1).map(|dy| Cell(p.0, p.1 + dy)).collect()
        } else {
            self.door(code).collect()
        }
    }
    pub fn location(self, code: &str, goal: Cell) -> i32 {
        if REFINERY.contains(&code) {
            self.exit(code).d(goal)
        } else {
            self.dist(goal)
        }
    }
}

#[derive(Default)]
pub(super) struct Layout {
    pub anchors: Vec<Rect>,
    pub occupied: BTreeSet<Cell>,
    pub ore: BTreeSet<Cell>,
    pub exits: BTreeSet<Cell>,
    pub hazards: Vec<Cell>,
}
pub(super) fn shape(size: (i32, i32)) -> bool {
    (1..=8).contains(&size.0) && (1..=8).contains(&size.1)
}
/// Approximate the opportunity cost of a detour to collect an ore tile.
pub(super) fn haul(squared: i32, obstructions: usize) -> i32 {
    squared + obstructions as i32 * 8
}
fn factory(code: &str) -> bool {
    FACTORY.contains(&code) || BARRACKS.contains(&code) || REFINERY.contains(&code)
}
impl Layout {
    pub fn read(t: &Turn, goal: Cell) -> Self {
        let mut l = Self::default();
        for &b in &t.w.bases {
            let s = t.book.profile(b);
            if !shape(s.footprint) {
                continue;
            }
            let r = Rect {
                at: b.pos,
                size: s.footprint,
            };
            l.occupied.extend(r.cells());
            if let Some(anchor) = Rect::anchor(b, s) {
                l.anchors.push(anchor);
            }
            if factory(b.code) {
                l.exits
                    .extend(r.gateway(b.code, t.policy.knobs.on("site-plan")));
            }
        }
        for e in &t.intel.targets {
            if e.stats.building && shape(e.stats.footprint) {
                l.occupied.extend(
                    Rect {
                        at: e.center(),
                        size: e.stats.footprint,
                    }
                    .cells(),
                );
            }
            if e.enemy && e.danger > 0 && e.center().d(goal) <= 40 * 40 {
                l.hazards.push(e.center());
            }
        }
        for &u in &t.w.units {
            if MINER.contains(&u.code) {
                l.exits.insert(u.pos);
            }
        }
        l.ore.extend(t.w.ores.iter().map(|v| v.0));
        l.anchors.sort_by_key(|r| (r.dist(goal), r.at));
        l.hazards.sort_by_key(|p| p.d(goal));
        l.hazards.truncate(32);
        l
    }
    fn ok(&self, t: &Turn, r: Rect, code: &str, path: &[(Build, Rect)], offered: bool) -> bool {
        self.available(t, r, code, path, offered, &[])
    }
    pub(super) fn available(
        &self,
        t: &Turn,
        r: Rect,
        code: &str,
        path: &[(Build, Rect)],
        offered: bool,
        cleared: &[Cell],
    ) -> bool {
        let east = t.policy.knobs.on("site-plan");
        if path.iter().any(|(b, prev)| {
            prev.gap(r) == 0
                || factory(b.code)
                    && prev
                        .gateway(b.code, east)
                        .into_iter()
                        .any(|p| r.dist(p) == 0)
        }) {
            return false;
        }
        if !r.cells().all(|p| {
            let harvesting = cleared.contains(&p);
            if self.exits.contains(&p)
                || self.occupied.contains(&p)
                || (!harvesting && self.ore.contains(&p))
            {
                return false;
            }
            if offered {
                return true;
            }
            t.map.atlas.inside(p)
                && !t.map.blocks_foundation(p, harvesting)
                && t.map.surface(p).is_some_and(|(mask, _, land)| {
                    t.map.level_foundation(r.at, p)
                        && (land != Some(5) || harvesting)
                        && (if mask == 0 {
                            t.map.visible(p)
                                && (land.is_some_and(|k| t.book.buildable_land(k)) || harvesting)
                        } else {
                            // Imported pregame terrain marks deposits as
                            // non-buildable even once the overlay is gone.
                            mask & 62 == 2
                                || mask & 63 == 1
                                    && t.map.visible(p)
                                    && (harvesting
                                        || land.is_some_and(|k| t.book.buildable_land(k)))
                        })
                })
        }) {
            return false;
        }
        if REFINERY.contains(&code) && code != "YAREFN" {
            let p = r.exit(code);
            if t.map.obstruction(p)
                || !t.map.walk(p)
                || self.occupied.contains(&p)
                || path.iter().any(|(_, a)| a.dist(p) == 0)
            {
                return false;
            }
        }
        if factory(code)
            && r.gateway(code, east)
                .into_iter()
                .filter(|p| {
                    t.map.walk(*p)
                        && !self.occupied.contains(p)
                        && !self.ore.contains(p)
                        && !path.iter().any(|(_, a)| a.dist(*p) == 0)
                })
                .count()
                < 2
        {
            return false;
        }
        !self.hazards.iter().any(|p| r.dist(*p) <= 64)
    }
    pub fn project(
        &self,
        t: &Turn,
        b: Build,
        from: Rect,
        path: &[(Build, Rect)],
        goal: Cell,
        x: &mut Extension,
    ) -> Vec<Rect> {
        // Sample the advancing edge and offset alternatives, including shorter hops.
        let (w, h) = b.size;
        let end = from.end();
        let dock = REFINERY.contains(&b.code);
        let aim = if dock {
            let shift = crate::knowledge::unloading_pad_stock(b.code, Cell(0, 0));
            Cell(goal.0 - shift.0, goal.1 - shift.1)
        } else {
            goal
        };
        let mut candidates = Vec::new();
        'edge: for shrink in 0..=b.adj.min(2) {
            let a = b.adj - shrink;
            let side = |at: i32, lo: i32, hi: i32, size: i32| at.clamp(lo - size - a, hi + a + 1);
            let u = side(aim.0, from.at.0, end.0, w);
            let v = side(aim.1, from.at.1, end.1, h);
            for (i, j) in [
                (0, 0),
                (0, -2),
                (0, 2),
                (-2, 0),
                (2, 0),
                (-1, 1),
                (1, -1),
                (-4, 0),
                (0, -4),
                (4, 0),
                (0, 4),
            ] {
                if x.trials >= 2048 {
                    break 'edge;
                }
                x.trials += 1;
                let r = Rect {
                    at: Cell(u + i, v + j),
                    size: b.size,
                };
                if !from.ring(r, b.adj) || r.dist(goal) >= from.dist(goal) {
                    x.blocked += 1;
                    continue;
                }
                let score = r.location(b.code, goal);
                let ore = if dock && score <= 64 && !x.harvest.is_empty() {
                    r.cells()
                        .filter(|p| self.ore.contains(p))
                        .take(3)
                        .collect::<Vec<_>>()
                } else {
                    Vec::new()
                };
                if ore.len() > 2
                    || !ore.iter().all(|p| x.harvest.contains(p))
                    || !ore.is_empty() && !r.cells().all(|p| t.map.visible(p))
                    || !self.available(t, r, b.code, path, false, &ore)
                {
                    x.blocked += 1;
                    continue;
                }
                if dock && x.proximity.is_none_or(|(d, _, _, _)| score < d) {
                    x.proximity = Some((score, r.at.0, r.at.1, path.len()));
                }
                candidates.push((haul(score, ore.len()), r));
            }
        }
        // A near miss at the next foundation must not kill the whole
        // itinerary. Keep a different offset at each intermediate link.
        candidates.sort_by_key(|&(distance, rect)| (distance, rect.at));
        candidates.dedup_by_key(|v| v.1.at);
        candidates.into_iter().map(|(_, r)| r).take(2).collect()
    }
    pub fn place(&self, t: &Turn, b: Build, at: Cell) -> bool {
        let r = Rect { at, size: b.size };
        self.anchors.iter().any(|from| from.ring(r, b.adj)) && self.ok(t, r, b.code, &[], true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, options::Policy, rules::Book, strategic::Intel, tracking::Registry,
    };

    #[test]
    fn projected_clearance_only_removes_the_observed_ore() {
        let book = Book::default();
        let policy = Policy::default();
        let r = Rect {
            at: Cell(8, 7),
            size: (2, 1),
        };
        let next = Cell(9, 7);
        for (kind, flags, possible) in [
            (0, None, true),
            (0, Some(256), true),
            (0, Some(0), false),
            (0, Some(257), false),
            (0, Some(260), false),
            (0, Some(256 | 1 << 10), false),
            (0, Some(256 | 1 << 11), false),
            (0, Some(256 | 1 << 17), false),
            (5, None, true),
            (5, Some(2048), true),
            (5, Some(264192), true),
            (5, Some(2048 | 1), false),
            (5, Some(2048 | 1 << 10), false),
            (5, Some(2048 | 1 << 16), false),
            (5, Some(2048 | 1 << 17), false),
            (5, Some(2048 | 1 << 21), false),
            (5, Some(256), false),
        ] {
            let v = json!({"tick":1,"frame":16,"rally":[8,7],"units":[],"buildings":[],"actions":[],
                "enemies":[],"neutralBuildings":[],"production":[],
                "terrain":[{"x":8,"y":7,"kind":0,"height":3,"siteFlags":flags.map(|_|256)},
                    {"x":9,"y":7,"kind":kind,"height":3,"siteFlags":flags}]});
            let w = World::read(&v).unwrap();
            let ids = Registry::default().advance(&w, &book);
            let intel = Intel::read(&w, &book, policy);
            for imported in [false, true] {
                let mut map = Geography::default();
                if imported {
                    map.atlas.map_hash = "prior".into();
                    map.atlas.rules_hash = "rules".into();
                    map.import(
                        &json!({"schema":1,"source":"prior","rules":"rules","theater":"test",
                        "rows":[[7,8,2,3,0]]}),
                    )
                    .unwrap();
                }
                map.update(&w);
                for enabled in [true, false] {
                    map.surveyed = enabled;
                    let t = Turn {
                        w: &w,
                        book: &book,
                        map: &map,
                        ids: &ids,
                        intel: &intel,
                        policy,
                    };
                    let layout = Layout::read(&t, next);
                    let allowed = |offered, cleared: &[Cell]| {
                        layout.available(&t, r, "NAPOWR", &[], offered, cleared)
                    };
                    let ore = (kind == 5).then_some(next);
                    assert_eq!(
                        allowed(false, ore.as_slice()),
                        possible || !enabled,
                        "kind={kind} flags={flags:?} static={imported} enabled={enabled}"
                    );
                    if ore.is_some() {
                        assert!(!allowed(false, &[]));
                    } else {
                        assert!(allowed(true, &[]), "current placement authority wins");
                    }
                }
            }
        }
    }
}
