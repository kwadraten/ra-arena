//! Where a building belongs.
//!
//! One plan per decision joins the three things that make a site good: what
//! the building is for, what the ground around the yard allows, and the side
//! from which the rival comes. Depth is walking distance from the rival's side
//! of the surveyed ground, so a cliff counts for what it is worth. How strongly depth matters follows the belief about the rival's
//! seat: with a scattered belief the base simply stays compact.
use super::*;
use crate::ballistics::middle;
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BTreeSet, BinaryHeap},
};
mod freight;

/// Half the side of the surveyed square around the yard.
const HALF: i32 = 44;
const SIDE: i32 = HALF * 2 + 1;
/// Walking costs are tenths of a cell.
const FAR: u32 = u32::MAX;
/// The gate lies this many steps up the road, wherever it is narrowest.
const GATE: std::ops::RangeInclusive<usize> = 9..=17;
/// Ground wider than this on both sides together is no gate at all.
const OPEN: i32 = 14;
const STEPS: [(i32, i32); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Duty {
    /// Loses the game quietly when it falls: power, radar, laboratory.
    Rear,
    Power,
    Barracks,
    Factory,
    Repair,
    Refinery,
    Gun,
    Sky,
}

fn duty(turn: &Turn, code: &str) -> Option<Duty> {
    let s = turn.book.get(code, "building", 0, None);
    if s.naval {
        return None;
    }
    if s.can_occupy || s.bunker || crate::outpost::fortify::ground_gun(turn, code) {
        return Some(Duty::Gun);
    }
    Some(match turn.book.kind(code) {
        Kind::Power => Duty::Power,
        Kind::Barracks => Duty::Barracks,
        Kind::Factory => Duty::Factory,
        Kind::Repair => Duty::Repair,
        Kind::Refinery => Duty::Refinery,
        Kind::Defense => Duty::Sky,
        Kind::Radar | Kind::Lab | Kind::Superweapon | Kind::Economy | Kind::Oil => Duty::Rear,
        _ => return None,
    })
}

/// Vehicles leave a factory through its eastern side, on the middle row
/// (`ExitCoord=512,256`: two cells east and one south of its centre).
pub(crate) fn door(at: Cell, size: (i32, i32)) -> Cell {
    Cell(at.0 + size.0, at.1 + size.1 / 2)
}

/// Recruits step out on the southern side of a barracks.
fn steps(at: Cell, size: (i32, i32)) -> impl Iterator<Item = Cell> {
    (0..size.0.max(1)).map(move |x| Cell(at.0 + x, at.1 + size.1.max(1)))
}

/// The mean direction of the belief, and how far its hypotheses agree on it
/// in percent. Opposite guesses cancel out.
fn bearing(core: Cell, leads: &[(Cell, u64)]) -> Option<(Cell, i32)> {
    let (mut x, mut y, mut all) = (0.0, 0.0, 0.0);
    for &(p, mass) in leads {
        let d = f64::from(p.d(core)).sqrt();
        if d < 1.0 {
            continue;
        }
        let m = mass as f64;
        x += m * f64::from(p.0 - core.0) / d;
        y += m * f64::from(p.1 - core.1) / d;
        all += m;
    }
    let len = x.hypot(y);
    if all <= 0.0 || len / all < 0.2 {
        return None;
    }
    let reach = |v: f64| (v / len * 100.0).round() as i32;
    Some((
        Cell(core.0 + reach(x), core.1 + reach(y)),
        (len / all * 100.0).round() as i32,
    ))
}

/// Walking costs from one cell over the surveyed square.
struct Survey {
    core: Cell,
    steps: Vec<u32>,
}

/// A diagonal needs both flanking cells, even if its destination is clear.
fn step(p: Cell, q: Cell, toll: impl Fn(Cell, Cell) -> Option<u32>) -> Option<u32> {
    let weight = toll(p, q)?;
    if p.0 == q.0 || p.1 == q.1 {
        return Some(weight);
    }
    toll(p, Cell(q.0, p.1))?;
    toll(p, Cell(p.0, q.1))?;
    Some(weight * 14 / 10)
}

impl Survey {
    fn slot(core: Cell, p: Cell) -> Option<usize> {
        let (x, y) = (p.0 - core.0 + HALF, p.1 - core.1 + HALF);
        ((0..SIDE).contains(&x) && (0..SIDE).contains(&y)).then_some((y * SIDE + x) as usize)
    }
    fn run(core: Cell, starts: &[Cell], toll: &dyn Fn(Cell) -> Option<u32>) -> Self {
        Self::weighted(core, starts.iter().map(|&p| (p, 0)), |p, q| {
            step(p, q, |_, cell| toll(cell))
        })
    }
    fn weighted(
        core: Cell,
        starts: impl Iterator<Item = (Cell, u32)>,
        edge: impl Fn(Cell, Cell) -> Option<u32>,
    ) -> Self {
        let mut steps = vec![FAR; (SIDE * SIDE) as usize];
        let mut open = BinaryHeap::new();
        for (start, cost) in starts {
            if let Some(i) = Self::slot(core, start)
                && cost < steps[i]
            {
                steps[i] = cost;
                open.push(Reverse((cost, start)));
            }
        }
        while let Some(Reverse((d, p))) = open.pop() {
            if Self::slot(core, p).is_none_or(|i| steps[i] != d) {
                continue;
            }
            for &(x, y) in &STEPS {
                let q = Cell(p.0 + x, p.1 + y);
                let Some(i) = Self::slot(core, q) else {
                    continue;
                };
                let Some(w) = edge(p, q) else {
                    continue;
                };
                let next = d + w;
                if next < steps[i] {
                    steps[i] = next;
                    open.push(Reverse((next, q)));
                }
            }
        }
        Self { core, steps }
    }
    fn at(&self, p: Cell) -> Option<u32> {
        Self::slot(self.core, p)
            .and_then(|i| self.steps.get(i).copied())
            .filter(|&d| d != FAR)
    }
    /// The way back to the start of this survey, beginning at `p`.
    fn home(&self, mut p: Cell, limit: usize) -> Vec<Cell> {
        let mut out = vec![];
        let Some(mut here) = self.at(p) else {
            return out;
        };
        out.push(p);
        while here > 0 && out.len() < limit {
            let Some((d, q)) = STEPS
                .iter()
                .map(|&(x, y)| Cell(p.0 + x, p.1 + y))
                .filter_map(|q| Some((self.at(q)?, q)))
                .min()
            else {
                break;
            };
            if d >= here {
                break;
            }
            (here, p) = (d, q);
            out.push(p);
        }
        out
    }
}

pub(crate) struct Plan {
    core: Cell,
    extend: bool,
    /// Percent of trust in the direction of the rival.
    trust: i32,
    /// From the yard outward, toward the rival.
    road: Vec<Cell>,
    gate: Option<Cell>,
    /// How far before the yard the guns stand to cover that gate.
    stand: i32,
    inward: Option<Survey>,
    /// Walking distance to the nearest ore nobody hauls yet.
    haul: Survey,
    freight: freight::Freight,
    /// Cells which traffic needs, with the price of covering one.
    traffic: BTreeMap<Cell, i32>,
    taken: BTreeSet<Cell>,
    guns: Vec<Cell>,
    /// Position and protected radius in cells of each anti-air battery.
    sky: Vec<(Cell, i32)>,
    /// Structures still awaiting air cover, by price.
    wealth: Vec<(Cell, i32)>,
    /// Where recruits step out of a barracks.
    doors: Vec<Cell>,
}

/// Allow two cells for the first interception before the attacker arrives.
fn shield(s: crate::rules::Stats) -> i32 {
    (crate::valuation::range_cells(s, true) - 2).clamp(0, 10)
}

fn cells(at: Cell, size: (i32, i32)) -> impl Iterator<Item = Cell> {
    (0..size.1.max(1)).flat_map(move |y| (0..size.0.max(1)).map(move |x| Cell(at.0 + x, at.1 + y)))
}

/// A fixed gun can keep firing through every rebuild. Check the actual
/// weapon against this foundation, including its non-arcing range bonus.
fn under_fire(turn: &Turn, s: &crate::rules::Stats, at: Cell) -> bool {
    turn.intel.targets.iter().any(|e| {
        if !e.enemy || !e.stats.building || e.object.hp == Some(0) {
            return false;
        }
        let hit = e.stats.hit(s);
        if hit.damage <= 0 {
            return false;
        }
        let from = middle(e.center(), e.stats.footprint);
        let arcing = e.stats.selected(s).is_some_and(|gun| gun.arcing);
        let (d, gap) =
            crate::ballistics::structure_distance(from, at, s.footprint, arcing, hit.range);
        d >= hit.min && gap == 0
    })
}

/// The cells around a rectangle, clockwise.
fn ring(at: Cell, (w, h): (i32, i32)) -> Vec<Cell> {
    let (w, h) = (w.max(1), h.max(1));
    let mut out = vec![];
    out.extend((-1..=w).map(|x| Cell(at.0 + x, at.1 - 1)));
    out.extend((0..=h).map(|y| Cell(at.0 + w, at.1 + y)));
    out.extend((-1..w).rev().map(|x| Cell(at.0 + x, at.1 + h)));
    out.extend((0..h).rev().map(|y| Cell(at.0 - 1, at.1 + y)));
    out
}

impl Plan {
    pub(crate) fn draw(turn: &Turn, market: &Investment) -> Self {
        let (w, map) = (turn.w, turn.map);
        let size = |code: &str| {
            let (x, y) = turn.book.get(code, "building", 0, None).footprint;
            (x.max(1), y.max(1))
        };
        let core = w
            .bases
            .iter()
            .filter(|b| turn.book.kind(b.code) == Kind::ConYard)
            .min_by_key(|b| b.pos.d(w.home))
            .map_or(w.home, |b| middle(b.pos, size(b.code)));
        let mut plan = Self {
            core,
            extend: map.recent_coverage(core, w.frame) >= 12,
            trust: 0,
            road: vec![],
            gate: None,
            stand: 7,
            inward: None,
            haul: Survey {
                core,
                steps: vec![],
            },
            freight: Default::default(),
            traffic: BTreeMap::new(),
            taken: BTreeSet::new(),
            guns: vec![],
            sky: vec![],
            wealth: vec![],
            doors: vec![],
        };
        for b in &w.bases {
            let extent = size(b.code);
            plan.taken.extend(cells(b.pos, extent));
            let at = middle(b.pos, extent);
            let profile = turn.book.profile(*b);
            let radius = shield(profile);
            if b.hp != Some(0) && radius > 0 {
                plan.sky.push((at, radius));
            }
            match duty(turn, b.code) {
                Some(Duty::Gun) => plan.guns.push(at),
                Some(Duty::Sky) => (),
                _ => plan.wealth.push((at, profile.price.clamp(0, 5000))),
            }
        }
        // Existing guns keep their own radius, regardless of which model
        // is offered next. Charge overlapping protection only once.
        plan.wealth
            .retain(|(p, _)| !plan.sky.iter().any(|(q, r)| q.d(*p) <= r * r));
        // Ground without a structure. A structure can fall, a cliff stays.
        let inspect = |p: Cell| {
            if !map.atlas.inside(p) {
                None
            } else if plan.taken.contains(&p) {
                Some(10)
            } else if map.has_observed_terrain(p) || map.has_terrain() {
                (map.walk(p) && !map.obstruction(p)).then_some(10)
            } else {
                Some(13)
            }
        };
        // One observation, reused by both road surveys and the coarse
        // extension estimate. A narrowing can lie just outside the square.
        let mut surface = Vec::with_capacity((SIDE * SIDE) as usize);
        for y in -HALF..=HALF {
            for x in -HALF..=HALF {
                surface.push(inspect(Cell(core.0 + x, core.1 + y)));
            }
        }
        let ground = |p| Survey::slot(core, p).map_or_else(|| inspect(p), |i| surface[i]);
        let rival = turn.intel.knowledge.primary().and_then(|p| p.capital);
        let sure = rival.or(map.atlas.opposite.filter(|_| !map.atlas.unsettled));
        let aim = sure
            .filter(|p| p.d(core) > 0)
            .map(|p| (p, 100))
            .or_else(|| bearing(core, &map.atlas.leads));
        let mut road = vec![];
        let mut gate = None;
        let mut inward = None;
        if let Some((foe, trust)) = aim {
            plan.trust = trust;
            let out = Survey::run(core, &[core], &ground);
            // Leave the square where the remaining way is shortest.
            let rim = (-HALF..=HALF)
                .flat_map(|x| (-HALF..=HALF).map(move |y| Cell(core.0 + x, core.1 + y)))
                .filter(|p| p.d(core) >= 28 * 28 || p.d(foe) <= 36)
                .filter_map(|p| Some((out.at(p)? + (p.d(foe) * 100).isqrt() as u32, p)))
                .min();
            if let Some((_, rim)) = rim {
                road = out.home(rim, 200);
                road.reverse();
                let step = narrows(&road, &ground);
                gate = step.map(|i| road[i]);
                plan.stand = step.map_or(7, |i| (i as i32 - 5).clamp(4, 8));
                inward = Some(Survey::run(core, &[rim], &ground));
            }
        }
        // Ore beyond a cliff may be a long drive. A field that another
        // refinery already drains counts only when there is no other.
        let docks = turn.policy.knobs.on("dock-lane");
        let listed = map
            .atlas
            .deposits
            .iter()
            .copied()
            .filter(|&p| !docks || market.remaining(p).is_none_or(|(left, _, _)| left > 0))
            .collect::<Vec<_>>();
        let ores: Vec<Cell> = w
            .ores
            .iter()
            .map(|o| o.0)
            .chain(listed.iter().copied())
            .collect();
        let pads: Vec<Cell> = w
            .bases
            .iter()
            .filter(|b| turn.book.kind(b.code) == Kind::Refinery)
            .map(|b| crate::knowledge::unloading_pad(turn.book, b.code, b.pos))
            .collect();
        let fresh: Vec<Cell> = ores
            .iter()
            .copied()
            .filter(|p| pads.iter().all(|q| q.d(*p) > 100))
            .collect();
        for &p in &ores {
            if let Some(i) = Survey::slot(core, p) {
                surface[i].get_or_insert(10);
            }
        }
        let field = |p: Cell| surface[Survey::slot(core, p)?];
        let haul = Survey::run(core, if fresh.is_empty() { &ores } else { &fresh }, &field);
        (plan.road, plan.gate, plan.inward) = (road, gate, inward);
        plan.haul = haul;
        if docks {
            plan.freight = freight::Freight::draw(turn, market, &plan.taken, &listed);
        }
        plan.lanes(turn, &size, &listed);
        plan
    }

    /// Keep free what vehicles need: the space before a factory door with its
    /// way to the gate, and the way between a refinery and its ore.
    fn lanes(&mut self, turn: &Turn, size: &dyn Fn(&str) -> (i32, i32), listed: &[Cell]) {
        let w = turn.w;
        let mut busy = |p: Cell, price: i32| {
            let old = self.traffic.entry(p).or_default();
            *old = (*old).max(price);
        };
        for p in self.road.iter().take(24) {
            busy(*p, 90);
        }
        if turn.policy.knobs.on("open-doors") {
            self.doors = w
                .bases
                .iter()
                .filter(|b| turn.book.kind(b.code) == Kind::Barracks)
                .flat_map(|b| steps(b.pos, size(b.code)))
                .collect();
            for p in &self.doors {
                busy(*p, 420);
            }
        }
        for b in &w.bases {
            match turn.book.kind(b.code) {
                Kind::Factory => {
                    let out = door(b.pos, size(b.code));
                    for p in cells(Cell(out.0, out.1 - 1), (3, 3)) {
                        busy(p, 420);
                    }
                    if let Some(field) = &self.inward {
                        for p in field.home(Cell(out.0 + 2, out.1), 14) {
                            busy(p, 160);
                        }
                    }
                }
                Kind::Refinery => {
                    if let Some(lane) = self.freight.lanes.get(&b.pos) {
                        for &p in lane {
                            busy(p, 220);
                        }
                        continue;
                    }
                    let pad = crate::knowledge::unloading_pad(turn.book, b.code, b.pos);
                    let ore = listed
                        .iter()
                        .copied()
                        .chain(w.ores.iter().map(|o| o.0))
                        .min_by_key(|p| p.d(pad));
                    if let Some(ore) = ore.filter(|p| p.d(pad) <= 24 * 24) {
                        let n = pad.d(ore).isqrt().max(1);
                        for k in 1..=n.min(10) {
                            busy(
                                Cell(
                                    pad.0 + (ore.0 - pad.0) * k / n,
                                    pad.1 + (ore.1 - pad.1) * k / n,
                                ),
                                220,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn open(&self, turn: &Turn, p: Cell) -> bool {
        let map = turn.map;
        map.atlas.inside(p)
            && !self.taken.contains(&p)
            && !map.obstruction(p)
            && (map.walk(p) || !map.has_observed_terrain(p) && !map.has_terrain())
    }

    /// How much deeper than the yard a place is, in cells. Ground which the
    /// rival cannot walk to is deep.
    fn depth(&self, p: Cell) -> i32 {
        let Some(field) = &self.inward else { return 0 };
        let yard = field.at(self.core).unwrap_or(0) as i32;
        field
            .at(p)
            .map_or(12, |d| (d as i32 - yard) / 10)
            .clamp(-20, 12)
    }

    /// A structure must not split the ground around it. What it cuts off is
    /// harmless only when it is too small to hold anyone.
    fn seal(&self, turn: &Turn, at: Cell, size: (i32, i32)) -> i32 {
        let ring = ring(at, size);
        let free: Vec<bool> = ring.iter().map(|p| self.open(turn, *p)).collect();
        let n = ring.len();
        let mut mouths: Vec<Option<Cell>> = (0..n)
            .filter(|&i| free[i] && !free[(i + n - 1) % n])
            .map(|i| Some(ring[i]))
            .collect();
        if mouths.len() < 2 {
            return 0;
        }
        let (mut price, mut rooms) = (0, 0);
        for i in 0..mouths.len() {
            let Some(mouth) = mouths[i] else {
                price += 60;
                continue;
            };
            // Only later mouths can ask whether this room reached them.
            // With none left, eight cells already settle the entire price.
            let room = self.room(turn, mouth, at, size, 7, &mut mouths[i + 1..]);
            // A nook of any size is a prison when recruits step out into it.
            let used = room.len() >= 8 || self.doors.iter().any(|p| room.contains(p));
            rooms += i32::from(used);
        }
        price + (rooms - 1).max(0) * 2400
    }

    /// Flood in the original four-way order. The last expansion can add
    /// four cells, and a later mouth can lie in that last group.
    fn room(
        &self,
        turn: &Turn,
        from: Cell,
        at: Cell,
        size: (i32, i32),
        limit: usize,
        later: &mut [Option<Cell>],
    ) -> Vec<Cell> {
        const R: i32 = 18;
        let mut tested = [0u64; (2 * R + 1) as usize];
        tested[R as usize] = 1 << R;
        let mut pending = later.iter().flatten().count();
        let mut ceiling = if pending == 0 { limit } else { 500 };
        let mut room = Vec::with_capacity(ceiling + 4);
        room.push(from);
        let mut head = 0;
        while head < room.len() && room.len() <= ceiling {
            let p = room[head];
            head += 1;
            for &(x, y) in &STEPS[..4] {
                let q = Cell(p.0 + x, p.1 + y);
                if q.d(from) > R * R {
                    continue;
                }
                // Both terrain and the footprint are fixed for this flood.
                // Mark a blocked cell too so another route need not test it.
                let row = &mut tested[(q.1 - from.1 + R) as usize];
                let bit = 1u64 << (q.0 - from.0 + R);
                if *row & bit != 0 {
                    continue;
                }
                *row |= bit;
                let occupied = (0..size.0.max(1)).contains(&(q.0 - at.0))
                    && (0..size.1.max(1)).contains(&(q.1 - at.1));
                if occupied || !self.open(turn, q) {
                    continue;
                }
                room.push(q);
                if pending == 0 {
                    continue;
                }
                if let Some(mouth) = later.iter_mut().find(|p| **p == Some(q)) {
                    *mouth = None;
                    pending -= 1;
                    if pending == 0 {
                        ceiling = limit;
                    }
                }
            }
        }
        room
    }

    /// Whether nobody could leave a barracks that stands here.
    fn walled(&self, turn: &Turn, at: Cell, size: (i32, i32)) -> bool {
        !steps(at, size)
            .filter(|p| self.open(turn, *p))
            .any(|p| self.room(turn, p, at, size, 30, &mut []).len() > 30)
    }

    /// Single-file gaps jam. Build flush, or leave room for two.
    fn gaps(&self, turn: &Turn, at: Cell, size: (i32, i32)) -> i32 {
        let end = Cell(at.0 + size.0 - 1, at.1 + size.1 - 1);
        ring(at, size)
            .into_iter()
            .filter(|p| {
                let away = |v: i32, lo: i32, hi: i32| i32::from(v > hi) - i32::from(v < lo);
                let (x, y) = (away(p.0, at.0, end.0), away(p.1, at.1, end.1));
                x * y == 0 && self.open(turn, *p) && !self.open(turn, Cell(p.0 + x, p.1 + y))
            })
            .count() as i32
            * 25
    }

    /// A refinery next to the present base would already reach the ore, so
    /// nothing needs to be built only as a stepping stone.
    pub(crate) fn supplied(&self) -> bool {
        self.taken
            .iter()
            .filter_map(|p| self.haul.at(*p))
            .min()
            .is_some_and(|d| d <= 90)
    }

    /// The part of the price that holds for every building.
    pub(crate) fn traffic(&self, turn: &Turn, code: &str, at: Cell) -> i32 {
        let (x, y) = turn.book.get(code, "building", 0, None).footprint;
        let size = (x.max(1), y.max(1));
        let covered: i32 = cells(at, size)
            .filter_map(|p| self.traffic.get(&p))
            .sum::<i32>()
            .min(3000);
        covered + self.seal(turn, at, size) + self.gaps(turn, at, size)
    }

    /// The price of a site for one building, lower is better. `None` leaves
    /// kinds without a role on land to the older rules.
    pub(crate) fn cost(&self, turn: &Turn, code: &str, at: Cell) -> Option<i32> {
        let role = duty(turn, code)?;
        let s = turn.book.get(code, "building", 0, None);
        let size = (s.footprint.0.max(1), s.footprint.1.max(1));
        let here = middle(at, size);
        let depth = self.depth(here);
        let away = here.d(self.core).isqrt();
        let lean = |want: i32, price: i32| (depth - want).abs() * price * self.trust / 100;
        let shallow = |want: i32, price: i32| (want - depth).max(0) * price * self.trust / 100;
        let near = |list: &[Cell]| list.iter().map(|p| p.d(here).isqrt()).min();
        let mut cost = self.traffic(turn, code, at);
        // Cheap anchors can extend a cramped build ring. Do not pay for
        // hypothetical space in the dark or sacrifice a factory exit.
        if self.extend && s.base_normal && matches!(role, Duty::Power | Duty::Barracks | Duty::Rear)
        {
            cost -= turn.map.growth_slots(at, size, |q| self.taken.contains(&q)) * 55;
        }
        if matches!(role, Duty::Factory | Duty::Refinery) && under_fire(turn, &s, at) {
            // As costly as a blocked exit. A flat charge preserves the
            // original ranking when every legal site is under fire.
            cost += 3000;
        }
        cost += match role {
            // Deep, but inside the ring of guns. Corners are free ground.
            Duty::Power => {
                let nook = ring(at, size)
                    .into_iter()
                    .filter(|p| !self.taken.contains(p) && !self.open(turn, *p))
                    .count() as i32;
                shallow(6, 35) + away * 28 - nook.min(8) * 12
            }
            Duty::Rear => shallow(6, 55) + away * 32,
            // Recruits should meet a raid between the yard and the guns.
            Duty::Barracks => {
                let shut = turn.policy.knobs.on("open-doors") && self.walled(turn, at, size);
                lean(-4, 30) + away * 18 + i32::from(shut) * 3000
            }
            Duty::Repair => lean(-1, 25) + away * 24,
            Duty::Factory => {
                let out = door(at, size);
                let shut = cells(Cell(out.0, out.1 - 1), (3, 3))
                    .filter(|p| !self.open(turn, *p))
                    .count() as i32;
                let blind = (-1..=1).all(|y| !self.open(turn, Cell(out.0, out.1 + y)));
                // Behind the yard's front, with the door on the near side.
                shut * 260
                    + i32::from(blind) * 3000
                    + shallow(0, 45)
                    + away * 30
                    + (self.depth(out) - depth).max(0) * 12
            }
            // Every load pays for the way to the ore. A field on the rival's
            // side costs more than its twin at the back.
            Duty::Refinery => {
                let pad = crate::knowledge::unloading_pad(turn.book, code, at);
                let way = self
                    .freight
                    .cost(code, at)
                    .unwrap_or_else(|| self.haul.at(pad).map_or(60, |d| d as i32 / 10) * 90);
                way + shallow(-2, 45) + away * 6
            }
            // Against a crowd every gun must reach the same spot.
            // Bunkers form the front rank, since soldiers inside outrange
            // those who come for them. Open guns stand two steps behind.
            Duty::Gun if crate::outpost::fortify::battery(turn) && self.road.len() > 6 => {
                let bunkers = turn.policy.knobs.on("rush-bunkers");
                let step = match (bunkers, s.can_occupy) {
                    (true, true) => 9,
                    (true, false) => 7,
                    _ => 6,
                };
                let post = self.road[step.min(self.road.len() - 1)];
                crate::outpost::fortify::seat(here, post)
            }
            Duty::Gun => {
                let lane = near(&self.road[..self.road.len().min(26)]).unwrap_or(away);
                // Between the yard and the gate, beside the road, close
                // enough to its neighbours for their fire to overlap.
                let line = if self.road.is_empty() {
                    (away - 7).abs() * 60
                } else {
                    (depth + self.stand).abs() * 60 * self.trust.max(40) / 100
                        + (lane - 2).max(0) * 45
                };
                let crowd = match near(&self.guns) {
                    Some(d) if d < 2 => 160,
                    Some(d) if d > 6 => (d - 6).min(12) * 40,
                    _ => 0,
                };
                line + crowd
            }
            Duty::Sky => {
                // What it shields, less where a neighbour already does.
                let reach = shield(s);
                let bare: i32 = self
                    .wealth
                    .iter()
                    .filter(|(p, _)| reach > 0 && p.d(here) <= reach * reach)
                    .map(|(_, v)| v / 10)
                    .sum();
                let gap = self.sky.iter().map(|(p, _)| p.d(here).isqrt()).min();
                away * 20 - bare + gap.map_or(0, |d| (5 - d).max(0) * 80)
            }
        };
        Some(cost)
    }

    pub(crate) fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({"trust":self.trust,"gate":self.gate.map(|p|[p.0,p.1]),
            "road":self.road.iter().step_by(4).take(12).map(|p|[p.0,p.1]).collect::<Vec<_>>()})
    }
}

/// The narrowest place on the first part of the road, or its middle on open
/// ground.
fn narrows(road: &[Cell], ground: &dyn Fn(Cell) -> Option<u32>) -> Option<usize> {
    let width = |i: usize| {
        let (a, b) = (road[i.saturating_sub(2)], road[(i + 2).min(road.len() - 1)]);
        let (dx, dy) = ((b.0 - a.0).signum(), (b.1 - a.1).signum());
        [(-dy, dx), (dy, -dx)]
            .into_iter()
            .map(|(x, y)| {
                (1..=OPEN)
                    .take_while(|k| ground(Cell(road[i].0 + x * k, road[i].1 + y * k)).is_some())
                    .count() as i32
            })
            .sum::<i32>()
    };
    let last = road.len().checked_sub(1)?;
    let middle = 13.min(last);
    let best = GATE
        .filter(|&i| i < last)
        .map(|i| (width(i), i.abs_diff(middle), i))
        .min();
    Some(match best {
        Some((w, _, i)) if w < OPEN => i,
        _ => middle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        geography::Geography, options::Policy, strategic::Intel, tracking::Registry, world::World,
    };
    use serde_json::json;

    const RULES: &str = "
[NACNST]
Name=Yard
ConstructionYard=yes
Strength=1000
Cost=3000
[NAPOWR]
Name=Plant
Power=150
Strength=750
Cost=600
[NAREFN]
Name=Refinery
DockUnload=yes
NumberOfDocks=1
Strength=1000
Cost=2000
[NAWEAP]
Name=Works
Factory=UnitType
Strength=1000
Cost=2000
[NALASR]
Name=Sentry
Strength=400
Cost=500
Primary=SentryGun
[SentryGun]
Damage=50
ROF=26
Range=5.5
Warhead=SentryWH
Projectile=SentryShot
[SentryWH]
Verses=100%,100%,100%,50%,25%,25%,75%,50%,25%,100%,100%
[SentryShot]
AG=yes
[AIRGUARD]
Strength=400
Cost=900
Primary=Missile
[Missile]
Damage=70
ROF=45
Range=8
Warhead=SentryWH
Projectile=SkyOnly
[SkyOnly]
AG=no
AA=yes
[BuildingTypes]
901=NACNST
902=NAPOWR
903=NAREFN
904=NAWEAP
905=NALASR
906=AIRGUARD
[WeaponTypes]
901=SentryGun
902=Missile
[Warheads]
901=SentryWH
";
    const ART: &str = "
[NACNST]
Foundation=4x4
[NAPOWR]
Foundation=3x2
[NAREFN]
Foundation=4x3
[NAWEAP]
Foundation=5x3
[NALASR]
Foundation=1x1
[AIRGUARD]
Foundation=1x1
";

    /// A yard on a plain of 80 by 80 cells with cliffs where `rock` says so.
    fn drawn<T>(
        rock: &dyn Fn(Cell) -> bool,
        foe: Option<Cell>,
        ore: Option<Cell>,
        check: impl FnOnce(&Turn, &Plan) -> T,
    ) -> T {
        layout(rock, foe, ore, None, check)
    }

    fn layout<T>(
        rock: &dyn Fn(Cell) -> bool,
        foe: Option<Cell>,
        ore: Option<Cell>,
        guard: Option<Cell>,
        check: impl FnOnce(&Turn, &Plan) -> T,
    ) -> T {
        let book = crate::rules::tests::compile_art(RULES, ART);
        let rows: Vec<_> = (0..80)
            .map(|y| {
                let row: String = (0..80)
                    .map(|x| if rock(Cell(x, y)) { 'j' } else { 'g' })
                    .collect();
                json!({"x":0,"y":y,"cells":row})
            })
            .collect();
        let mut v = json!({"tick":64,"frame":1024,"rally":[40,40],"units":[],
            "buildings":[{"id":"y","type":"NACNST","category":"building","x":38,"y":38}],
            "enemies":[],"terrain":[],"exploredTerrain":rows,"production":[],
            "neutralBuildings":[],"actions":[],
            "economy":{"credits":2600,"powerOutput":400,"powerDrain":100}});
        if let Some(Cell(x, y)) = guard {
            v["buildings"].as_array_mut().unwrap().push(json!({
                "id":"anti","type":"AIRGUARD","category":"building","x":x,"y":y,"health":100
            }));
        }
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        map.atlas.opposite = foe;
        map.atlas.deposits = ore.into_iter().collect();
        let ids = Registry::default().advance(&w, &book);
        let policy = Policy::default();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        check(&t, &Plan::draw(&t, &Investment::default()))
    }

    #[test]
    fn coverage_uses_cell_range_and_excludes_assets_already_shielded() {
        for (guard, covered) in [
            (None, false),
            (Some(Cell(34, 40)), true),
            (Some(Cell(33, 40)), false),
        ] {
            layout(&|_| false, None, None, guard, |t, p| {
                let at = Cell(46, 40);
                let cost = p.cost(t, "AIRGUARD", at).unwrap() - p.traffic(t, "AIRGUARD", at);
                assert_eq!(cost, 6 * 20 - if covered { 0 } else { 300 }, "{guard:?}");
                let outside = Cell(47, 40);
                let cost =
                    p.cost(t, "AIRGUARD", outside).unwrap() - p.traffic(t, "AIRGUARD", outside);
                assert_eq!(cost, 7 * 20);
                assert_eq!(shield(t.book.get("NALASR", "building", 0, None)), 0);
            });
        }
    }

    #[test]
    fn power_stands_behind_the_yard_and_guns_before_it() {
        drawn(&|_| false, Some(Cell(75, 40)), None, |t, plan| {
            assert_eq!(plan.trust, 100);
            assert!(plan.gate.unwrap().0 > 48, "{:?}", plan.gate);
            let cost = |code: &str, at| plan.cost(t, code, at).unwrap();
            assert!(cost("NAPOWR", Cell(33, 39)) < cost("NAPOWR", Cell(44, 39)));
            assert!(cost("NALASR", Cell(47, 42)) < cost("NALASR", Cell(32, 42)));
            // Even a gun on the right side is wasted far from its fellows.
            assert!(cost("NALASR", Cell(47, 42)) < cost("NALASR", Cell(47, 60)));
        });
    }

    #[test]
    fn an_unknown_rival_gives_no_front() {
        drawn(&|_| false, None, None, |t, plan| {
            assert!(plan.gate.is_none() && plan.trust == 0);
            let cost = |code: &str, at| plan.cost(t, code, at).unwrap();
            let mirrored = (cost("NALASR", Cell(47, 40)), cost("NALASR", Cell(33, 40)));
            assert_eq!(mirrored.0, mirrored.1);
            assert!(cost("NAPOWR", Cell(43, 39)) < cost("NAPOWR", Cell(50, 39)));
        });
        // Two equally likely opposite seats say nothing about a direction.
        let core = Cell(40, 40);
        let both = [(Cell(70, 40), 40), (Cell(10, 40), 40)];
        assert_eq!(bearing(core, &both), None);
        assert_eq!(bearing(core, &[]), None);
        let (foe, trust) = bearing(core, &[(Cell(70, 40), 60), (Cell(40, 70), 20)]).unwrap();
        assert!(foe.0 > 120 && foe.1 > 60, "{foe:?}");
        assert!((70..90).contains(&trust), "{trust}");
    }

    #[test]
    fn a_cliff_counts_for_the_way_around_it() {
        // A wall north of the yard, open only far to the west.
        let wall = |p: Cell| p.1 == 33 && p.0 > 20;
        drawn(&wall, Some(Cell(40, 5)), Some(Cell(44, 28)), |t, plan| {
            // North of the wall is the rival's side although it is close.
            assert!(plan.depth(Cell(44, 30)) + 10 < plan.depth(Cell(44, 45)));
            // Ore just beyond the wall is a long haul from the south side.
            let pad = |at| crate::knowledge::unloading_pad(t.book, "NAREFN", at);
            let south = plan.haul.at(pad(Cell(40, 35))).unwrap();
            let north = plan.haul.at(pad(Cell(40, 28))).unwrap();
            assert!(south > north + 300, "{south} {north}");
        });
    }

    #[test]
    fn room_keeps_every_neighbor_in_the_final_expansion() {
        drawn(&|_| false, None, None, |t, plan| {
            let from = Cell(20, 20);
            let at = Cell(45, 45);
            let first = [from, Cell(21, 20), Cell(19, 20), Cell(20, 21), Cell(20, 19)];
            assert_eq!(plan.room(t, from, at, (1, 1), 1, &mut []), first);
            // At equality the eastern cell still expands, in queue order.
            let more = plan.room(t, from, at, (1, 1), 5, &mut []);
            assert_eq!(&more[..5], &first);
            assert_eq!(&more[5..], &[Cell(22, 20), Cell(21, 21), Cell(21, 19)]);
            let mut later = [None, Some(Cell(26, 30)), Some(Cell(26, 10))];
            let large = plan.room(t, from, at, (1, 1), 7, &mut later);
            assert_eq!(large.len(), 501);
            assert_eq!(later, [None, None, Some(Cell(26, 10))]);
            let quick = plan.room(t, from, at, (1, 1), 7, &mut [Some(Cell(22, 20))]);
            assert_eq!(quick, more);
        });
    }

    #[test]
    fn room_checks_radius_and_reopens_after_a_different_foundation() {
        drawn(&|p| p.1 != 20, None, None, |t, plan| {
            let from = Cell(20, 20);
            for (at, size, end) in [
                (Cell(22, 19), (2, 2), 21),
                (Cell(21, 20), (0, 0), 20),
                (Cell(22, 19), (2, 1), 38),
            ] {
                let room = plan.room(t, from, at, size, 500, &mut []);
                assert_eq!(room.len(), (end - 1) as usize, "{at:?} {size:?}");
                assert!((2..=end).all(|x| room.contains(&Cell(x, 20))));
            }
        });
    }

    #[test]
    fn connected_mouths_charge_only_for_the_extra_opening() {
        let posts = |p: Cell| p == Cell(20, 19) || p == Cell(20, 21);
        drawn(&posts, None, None, |t, plan| {
            assert_eq!(plan.seal(t, Cell(20, 20), (1, 1)), 60);
        });
        let wall = |p: Cell| p.0 == 20 && p.1 != 20;
        drawn(&wall, None, None, |t, plan| {
            assert_eq!(plan.seal(t, Cell(20, 20), (1, 1)), 2400);
        });
    }

    #[test]
    fn a_passage_stays_open_and_a_nook_may_be_filled() {
        // A pass three cells wide between two cliffs.
        let pass = |p: Cell| p.0 == 50 && !(39..=41).contains(&p.1);
        drawn(&pass, Some(Cell(75, 40)), None, |t, plan| {
            assert!(plan.seal(t, Cell(50, 39), (1, 3)) >= 2400);
            assert!(plan.seal(t, Cell(44, 39), (3, 2)) == 0);
            // The road narrows there, which makes it the gate.
            assert_eq!(plan.gate.map(|p| p.0), Some(50));
        });
        // A pocket of four cells holds nobody, closing it is free.
        let pocket = |p: Cell| {
            (49..=54).contains(&p.0)
                && (38..=41).contains(&p.1)
                && !((50..=53).contains(&p.0) && p.1 == 40)
                && p != Cell(49, 40)
        };
        drawn(&pocket, Some(Cell(75, 60)), None, |t, plan| {
            assert!(plan.seal(t, Cell(49, 40), (1, 1)) < 200);
        });
    }

    #[test]
    fn recruits_are_never_walled_in() {
        // The same pocket of four cells, but a barracks opens into it.
        let pocket = |p: Cell| {
            (49..=54).contains(&p.0)
                && (38..=41).contains(&p.1)
                && !((50..=53).contains(&p.0) && p.1 == 40)
                && p != Cell(49, 40)
        };
        drawn(&pocket, Some(Cell(75, 60)), None, |t, _| {
            let mut plan = Plan {
                doors: vec![Cell(51, 40)],
                ..Plan::draw(t, &Investment::default())
            };
            assert!(plan.seal(t, Cell(49, 40), (1, 1)) >= 2400);
            // Elsewhere the door asks for nothing.
            assert!(plan.seal(t, Cell(44, 39), (3, 2)) == 0);
            plan.doors.clear();
            assert!(plan.seal(t, Cell(49, 40), (1, 1)) < 200);
        });
        // A barracks whose southern side meets a cliff lets nobody out.
        let cliff = |p: Cell| p.1 == 50;
        drawn(&cliff, None, None, |t, plan| {
            assert!(plan.walled(t, Cell(44, 48), (2, 2)));
            assert!(!plan.walled(t, Cell(44, 46), (2, 2)));
        });
    }

    #[test]
    fn industry_avoids_a_gun_that_can_hit_the_edge_of_the_foundation() {
        drawn(&|_| false, None, None, |t, plan| {
            let mut v = t.w.view.clone();
            v["enemies"] = json!([{"id":"s","type":"NALASR","category":"defense","x":44,"y":51}]);
            let w = World::read(&v).unwrap();
            let mut intel = Intel::read(&w, t.book, t.policy);
            let diff = |intel: &Intel, code, at| {
                let armed = Turn { w: &w, intel, ..*t };
                plan.cost(&armed, code, at).unwrap() - plan.cost(t, code, at).unwrap()
            };
            // Both centres are beyond 5.5 cells. The 5x3 works add two
            // cells of direct-fire reach: sqrt(52) is in, sqrt(61) is out.
            let edge = Cell(38, 44);
            let safe = Cell(37, 44);
            let penalty = diff(&intel, "NAWEAP", edge);
            assert!(penalty > 0);
            assert!(
                plan.cost(t, "NAWEAP", edge).unwrap() + penalty
                    > plan.cost(t, "NAWEAP", safe).unwrap()
            );
            assert_eq!(diff(&intel, "NAWEAP", safe), 0);
            assert_eq!(diff(&intel, "NAWEAP", Cell(39, 44)), penalty);
            assert!(diff(&intel, "NAREFN", Cell(39, 44)) > 0);
            assert_eq!(diff(&intel, "NALASR", Cell(44, 47)), 0);
            intel.targets[0].stats.building = false;
            assert_eq!(diff(&intel, "NAWEAP", edge), 0);
            intel.targets[0].stats.building = true;
            intel.targets[0].stats.primary.ground = false;
            assert_eq!(diff(&intel, "NAWEAP", edge), 0);
        });
    }

    #[test]
    fn a_factory_keeps_its_eastern_door_free() {
        assert_eq!(door(Cell(31, 80), (5, 3)), Cell(36, 81));
        let cliff = |p: Cell| p.0 == 50;
        drawn(&cliff, None, None, |t, plan| {
            let cost = |at| plan.cost(t, "NAWEAP", at).unwrap();
            // Flush against a cliff on its eastern side nothing gets out.
            assert!(cost(Cell(45, 44)) > cost(Cell(43, 44)) + 500);
            // The same cliff at its back does no harm.
            assert!(cost(Cell(51, 44)) < cost(Cell(45, 44)));
        });
    }
}
