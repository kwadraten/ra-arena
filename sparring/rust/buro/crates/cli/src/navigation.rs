//! Seat-local hints only. A path never grants movement permission.
use crate::{
    combat::Turn,
    geography::Geography,
    world::{Cell, Object},
};
use buro_search::SCALE;
use std::rc::Rc;
use std::{
    cmp::Reverse,
    collections::{BinaryHeap, VecDeque},
};
pub mod access;
pub mod corridors;
mod ground;
mod itinerary;
mod safety;
use ground::*;
#[cfg(test)]
mod tests;

/// Uncertain cells give no positive evidence of either campaign connection.
pub(crate) fn campaign_surface(flags: u8, land: Option<u8>, static_map: bool) -> (bool, bool) {
    let ok = |m| matches!(pass(m, flags, land, static_map), Pass::Open(_));
    (ok(Mode::Track), ok(Mode::Water))
}

fn crossing(map: &Geography, p: Cell, q: Cell, mode: Mode) -> Pass {
    let (Some((from, old, _)), Some((flag, z, land))) = (map.surface(p), map.surface(q)) else {
        return Pass::Closed;
    };
    if map.has_terrain() && (from | flag) & 8 == 0 && old.abs_diff(z) > 1 {
        return Pass::Closed;
    }
    pass(mode, flag, land, map.has_terrain())
}

/// Ground component of a tracked vehicle's step, before diagonals, transient
/// traffic or proposed foundations. Unknown terrain cannot certify a route.
pub(crate) fn track_toll(map: &Geography, from: Cell, to: Cell) -> Option<u32> {
    match crossing(map, from, to, Mode::Track) {
        Pass::Open(cost) => Some(cost),
        Pass::Closed | Pass::Unknown => None,
    }
}

const SIDE: usize = 512;
const N: usize = SIDE * SIDE;
const CALLS: usize = 8;
const PER_CALL: usize = 1024;
const PER_FRAME: usize = 4096;
const DIRS: [(i32, i32); 8] = [
    (1, 0),
    (0, 1),
    (-1, 0),
    (0, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
    (1, -1),
];
fn index(Cell(x, y): Cell) -> Option<usize> {
    ((0..512).contains(&x) && (0..512).contains(&y)).then(|| y as usize * SIDE + x as usize)
}
fn shift(Cell(x, y): Cell, (a, b): (i32, i32)) -> Cell {
    Cell(x + a, y + b)
}
fn octile(a: Cell, b: Cell) -> u32 {
    let x = a.0.abs_diff(b.0);
    let y = a.1.abs_diff(b.1);
    x.max(y) * 10 + x.min(y) * 4
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteKind {
    Fast,
    Safe,
    Retreat,
    /// A vehicle failed to move towards an accepted waypoint. A clear
    /// first step matters more than the nominal length of this route.
    Recovery,
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum RouteStatus {
    Found,
    Partial,
    Blocked,
    #[default]
    Unknown,
    Exhausted,
    Arrived,
}
#[derive(Default, Debug, Clone, Copy)]
pub struct NavReport {
    pub calls: usize,
    pub expanded: usize,
    pub found: usize,
    pub partial: usize,
    pub blocked: usize,
    pub unknown: usize,
    pub exhausted: usize,
    pub bridges: usize,
    pub chokes: usize,
    pub high: usize,
    pub island: Option<bool>,
}
#[derive(Default, Clone, Copy)]
struct Cover {
    obstruction: bool,
    crowd: u8,
    ground: u8,
    sky: u8,
    detector: u8,
    fringe: u8,
    post: u8,
}
#[derive(Default)]
pub struct Navigation {
    pub report: NavReport,
    pub last: RouteStatus,
    // Weighted travel distance in tenths of a cell, excluding tactical penalties.
    /// Completed portion of the most recent route, in the same cost units as travel.
    pub(crate) last_leg: Option<(Cell, u32)>,
    initial: NavReport,
    observed_checked: Option<u32>,
    history: safety::History,
    potential: Vec<u16>,
    frame: Option<u32>,
    cells: Rc<Vec<Cover>>,
    changed: Vec<usize>,
    cost: Vec<u32>,
    via: Vec<u8>,
    bends: Vec<Cell>,
    touched: Vec<usize>,
    open: BinaryHeap<Reverse<(u32, u32, Cell, u32)>>,
}

/// A shared, read-only view of this frame's navigation tiles.
/// The normal tick drops Intel before the next update, so the grid is reused.
#[derive(Default)]
pub(crate) struct Influence(Rc<Vec<Cover>>);
impl Influence {
    pub(crate) fn ground(&self, p: Cell) -> Option<i32> {
        let i = index(p)?;
        let Some(c) = self.0.get(i) else {
            return Some(0);
        };
        if c.obstruction {
            return None;
        }
        Some(
            i32::from(c.ground) * 2
                + i32::from(c.fringe)
                + i32::from(c.post)
                + i32::from(c.crowd.min(6)) * 3,
        )
    }
}
impl Navigation {
    pub(crate) fn influence(&self) -> Influence {
        Influence(Rc::clone(&self.cells))
    }

    fn mark(&mut self, p: Cell) -> Option<&mut Cover> {
        let n = index(p)?;
        let c = &mut Rc::make_mut(&mut self.cells)[n];
        if !c.obstruction
            && c.crowd == 0
            && c.ground == 0
            && c.sky == 0
            && c.detector == 0
            && c.fringe == 0
            && c.post == 0
        {
            self.changed.push(n);
        }
        Some(c)
    }
    fn field(&mut self, center: Cell, r: i32, ground: bool, sky: bool, detector: bool) {
        for dy in -r..=r {
            for dx in -r..=r {
                let d = dx * dx + dy * dy;
                if d > r * r {
                    continue;
                }
                if let Some(tile) = self.mark(shift(center, (dx, dy))) {
                    let w = if d <= (r / 2) * (r / 2) { 12 } else { 6 };
                    if ground {
                        tile.ground = tile.ground.saturating_add(w);
                    }
                    if sky {
                        tile.sky = tile.sky.saturating_add(w);
                    }
                    if detector {
                        tile.detector = 32;
                    }
                }
            }
        }
    }
    pub fn update(&mut self, turn: &Turn) {
        let w = turn.w;
        if self.frame == Some(w.frame) {
            return;
        }
        let reset = self.frame.is_none_or(|t| t > w.frame);
        self.history.observe(turn, reset);
        if reset {
            Rc::make_mut(&mut self.cells).resize(N, Cover::default());
            self.cost.resize(N, u32::MAX);
            self.via.resize(N, 0);
            self.initial = topology(turn.map, w.home);
            self.observed_checked = None;
            self.potential = potential(turn.map);
        }
        if (turn.policy.maritime() || turn.policy.knobs.on("sea-land"))
            && !turn.map.has_terrain()
            && turn.policy.knobs.on("runtime-island")
            && self
                .observed_checked
                .is_none_or(|f| w.frame.saturating_sub(f) >= 64)
        {
            self.initial.island = observed_island(turn.map, w, turn.book, w.home);
            self.observed_checked = Some(w.frame);
        }
        self.frame = Some(w.frame);
        self.report = self.initial;
        self.last = RouteStatus::Unknown;
        let cells = Rc::make_mut(&mut self.cells);
        for i in self.changed.drain(..) {
            cells[i] = Cover::default();
        }
        for u in w.units.iter().take(1024) {
            if let Some(c) = self.mark(u.pos) {
                c.crowd = c.crowd.saturating_add(1);
            }
        }
        for row in w.terrain.iter().take(16384) {
            let overlay = row.overlay.as_str();
            if (!row.object.is_empty()
                || matches!(
                    overlay,
                    "GAWALL" | "NAWALL" | "GAFWLL" | "GASAND" | "YAWALL"
                ))
                && let Some(p) = Cell::sample(row)
                && let Some(c) = self.mark(p)
            {
                c.obstruction = true;
            }
        }
        for &o in w
            .bases
            .iter()
            .chain(
                w.targets
                    .values()
                    .filter(|o| crate::strategic::building(**o)),
            )
            .take(1024)
        {
            let building = turn.book.profile(o);
            if building.gate && !w.enemy(o.id) {
                continue;
            }
            let (x, y) = building.footprint;
            for i in 0..x.clamp(1, 12) {
                for j in 0..y.clamp(1, 12) {
                    if let Some(c) = self.mark(shift(o.pos, (i, j))) {
                        c.obstruction = true;
                    }
                }
            }
        }
        for t in turn.intel.targets.iter().filter(|t| t.enemy).take(128) {
            let s = t.stats;
            let p = t.center();
            for slot in [s.primary, s.secondary] {
                if slot.range > 0 && (slot.ground || slot.air) {
                    self.field(
                        p,
                        ((slot.range + SCALE - 1) / SCALE).clamp(1, 10),
                        slot.ground,
                        slot.air,
                        false,
                    );
                }
            }
            if safety::extended(turn)
                && let Some(reach) = [s.primary, s.secondary]
                    .iter()
                    .filter(|slot| slot.ground && slot.range > 0)
                    .map(|slot| slot.range)
                    .max()
            {
                // A moving pursuer may close during the next observation.
                // Leave room for cell rounding even beside a static defender.
                self.fringe(p, reach, s.speed);
            }
            if s.detector {
                self.field(p, s.detect_range.clamp(3, 10), false, false, true);
            }
        }
        if safety::extended(turn) && turn.policy.knobs.on("sentry-route") {
            self.ground_defenses(turn);
        }
        for h in turn.intel.knowledge.hidden_detectors.iter().take(16) {
            self.field(h.center, h.reach.clamp(1, 16), false, false, true);
        }
        for h in turn.intel.knowledge.hazards.iter().take(32) {
            self.field(h.center, h.reach.clamp(1, 10), true, false, false);
        }
    }

    fn end(&mut self, state: RouteStatus) -> Option<Cell> {
        self.last = state;
        match state {
            RouteStatus::Blocked => self.report.blocked += 1,
            RouteStatus::Unknown => self.report.unknown += 1,
            RouteStatus::Exhausted => self.report.exhausted += 1,
            RouteStatus::Found => self.report.found += 1,
            RouteStatus::Partial => self.report.partial += 1,
            RouteStatus::Arrived => {}
        }
        None
    }
    fn step(&self, map: &Geography, p: Cell, q: Cell, mode: Mode) -> Pass {
        let Some(i) = index(q) else {
            return Pass::Closed;
        };
        if !map.atlas.inside(q) {
            return Pass::Closed;
        }
        if mode == Mode::Air {
            return Pass::Open(10);
        }
        if self.cells[i].obstruction {
            return Pass::Closed;
        }
        crossing(map, p, q, mode)
    }

    fn waypoint(
        &mut self,
        from: Cell,
        mut pos: Cell,
        status: RouteStatus,
        map: &Geography,
        mode: Mode,
        breakaway: bool,
    ) -> Option<Cell> {
        if from == pos {
            return self.end(RouteStatus::Arrived);
        }
        let mut next = pos;
        self.bends.push(pos);
        let end = pos;
        let mut length = 0;
        // Collapse only a straight first leg. No shortcut through a blocked corner.
        for _ in 0..=PER_CALL {
            let (dx, dy) = DIRS[self.via[index(pos)?] as usize];
            let prev = shift(pos, (-dx, -dy));
            let Pass::Open(weight) = self.step(map, prev, pos, mode) else {
                return self.end(RouteStatus::Unknown);
            };
            length += weight * if dx != 0 && dy != 0 { 14 } else { 10 } / 10;
            if prev == from {
                self.bends.reverse();
                self.last_leg = Some((end, length));
                self.end(status);
                let count = from.0.abs_diff(next.0).max(from.1.abs_diff(next.1)).min(8) as i32;
                // A cheap first leg must end before the next defensive ring.
                // Replan on the following tick, even when the high-level
                // withdrawal task has not yet reached its next waypoint.
                let mut step = count;
                if breakaway {
                    for n in 1..=count {
                        if self.cells[index(shift(from, (dx * n, dy * n)))?].post > 0 {
                            step = (n - 1).clamp(1, 3);
                            break;
                        }
                    }
                }
                return Some(shift(from, (dx * step, dy * step)));
            }
            if self.via[index(prev)?] != self.via[index(pos)?] {
                self.bends.push(prev);
                next = prev;
            }
            pos = prev;
        }
        self.end(RouteStatus::Unknown)
    }

    /// Cost a hypothetical leg against the same obstacles as the issued route.
    /// Keep two searches and at least one expansion allowance for real commands.
    /// Partial prefixes pay an uncertainty margin on the unsearched remainder.
    pub fn travel(&mut self, turn: &Turn, u: Object, to: Cell, speed: i32) -> Option<(i32, bool)> {
        if speed <= 0 || !turn.map.atlas.inside(to) || !turn.map.atlas.inside(u.pos) {
            return None;
        }
        if u.pos == to {
            return Some((0, true));
        }
        let mut length = octile(u.pos, to);
        let mut certain = false;
        if self.frame == Some(turn.w.frame)
            && self.report.calls < CALLS - 2
            && self.report.expanded <= PER_FRAME - 2 * PER_CALL
        {
            self.route(turn, u, to, RouteKind::Safe);
            match self.last {
                RouteStatus::Blocked => return None,
                RouteStatus::Arrived => return Some((0, true)),
                RouteStatus::Found | RouteStatus::Partial => {
                    let (end, dist) = self.last_leg?;
                    length = dist + octile(end, to);
                    certain = self.last == RouteStatus::Found;
                }
                RouteStatus::Unknown | RouteStatus::Exhausted => {}
            }
        }
        let length = if certain {
            length
        } else {
            (length * 11).div_ceil(10)
        };
        Some((
            (length * SCALE as u32).div_ceil(speed as u32 * 10) as i32,
            certain,
        ))
    }

    pub fn route(&mut self, turn: &Turn, u: Object, to: Cell, style: RouteKind) -> Option<Cell> {
        self.bends.clear();
        self.last_leg = None;
        if self.frame != Some(turn.w.frame) {
            return self.end(RouteStatus::Unknown);
        }
        if self.report.calls >= CALLS || self.report.expanded >= PER_FRAME {
            return self.end(RouteStatus::Exhausted);
        }
        self.report.calls += 1;
        let src = u.pos;
        if !turn.map.atlas.inside(to) || index(src).is_none() {
            return self.end(RouteStatus::Blocked);
        }
        if src == to {
            return self.end(RouteStatus::Arrived);
        }
        let stats = turn.book.profile(u);
        let mode = Mode::of(u, stats);
        let high_weight = turn
            .policy
            .knobs
            .get(crate::params::P::NavigationHighGroundCost)
            .clamp(0, 32) as u32;
        let high = |p: Cell| -> u32 {
            if high_weight == 0
                || !turn.map.has_terrain()
                || matches!(mode, Mode::Air | Mode::Water)
            {
                return 0;
            }
            let z = i32::from(turn.map.elevation(p).unwrap_or(0));
            let top = i32::from(turn.map.max_elevation());
            ((top - z).max(0) as u32 / 4) * high_weight
        };
        let escape = style == RouteKind::Retreat && mode != Mode::Air && safety::extended(turn);
        let came_from = if escape {
            turn.ids
                .current(u)
                .and_then(|actor| turn.ids.previous.get(&actor).map(|s| s.0))
                .filter(|&p| p != src && p.d(src) <= 9 && turn.ids.elapsed == 16)
        } else {
            None
        };
        let near = mode != Mode::Air && self.cells[index(to)?].obstruction;
        if near && octile(src, to) <= 14 {
            return self.end(RouteStatus::Arrived);
        }
        // First leave the current firing line. An unengaged, more distant
        // defense cannot justify driving toward a pursuer. The ordinary
        // threat field is still charged on every cell, including towers.
        let origin = self.cells[index(src)?];
        let breakaway = escape && origin.ground > 0 && origin.post == 0;
        let safe = style != RouteKind::Fast;
        let risk = |c: Cover| {
            let weight = if mode == Mode::Air { c.sky } else { c.ground };
            let detector = if stats.spy
                || crate::knowledge::contains_code(crate::knowledge::CodeSet::Spy, u.code)
            {
                c.detector
            } else {
                0
            };
            let fringe = if escape {
                u32::from(c.fringe) + if breakaway { 0 } else { u32::from(c.post) }
            } else {
                0
            };
            let contact = if escape && weight > 0 {
                if u.hp.is_some_and(|v| v < 40) { 32 } else { 16 }
            } else {
                0
            };
            u32::from(weight) * if safe { 4 } else { 1 }
                + u32::from(detector) * 4
                + fringe
                + contact
        };
        let heat = |i| {
            if style == RouteKind::Retreat && mode != Mode::Air {
                self.history.cost(i, turn.w.frame)
            } else {
                0
            }
        };
        let threat = risk(self.cells[index(src)?]) + heat(index(src)?);
        for n in self.touched.drain(..) {
            self.cost[n] = u32::MAX;
        }
        self.open.clear();
        let terrain = &self.potential;
        let target_distance = terrain.get(index(to)?).copied().filter(|d| *d != u16::MAX);
        let estimate = |p| {
            let straight = octile(p, to);
            if matches!(mode, Mode::Track | Mode::Foot)
                && let Some(goal) = target_distance
                && let Some(&d) = index(p).and_then(|i| terrain.get(i))
                && d != u16::MAX
            {
                return straight.max(u32::from(d.abs_diff(goal)) * 9);
            }
            straight
        };
        let h = estimate(src);
        let start = index(src)?;
        self.cost[start] = 0;
        self.touched.push(start);
        self.open.push(Reverse((h, h, src, 0)));
        let limit = (self.report.expanded + PER_CALL).min(PER_FRAME);
        let mut unknown = false;
        let mut best = (h + threat + high(src), src);
        while self.report.expanded < limit {
            let Some(Reverse((_, h, p, g))) = self.open.pop() else {
                break;
            };
            self.report.expanded += 1;
            if self.cost[index(p)?] != g {
                continue;
            }
            if p == to || near && octile(p, to) <= 14 {
                return self.waypoint(src, p, RouteStatus::Found, turn.map, mode, breakaway);
            }
            let score = h + risk(self.cells[index(p)?]) + heat(index(p)?) + high(p);
            if score < best.0 {
                best = (score, p);
            }
            for (k, &(dx, dy)) in DIRS.iter().enumerate() {
                let q = shift(p, (dx, dy));
                let factor = match self.step(turn.map, p, q, mode) {
                    Pass::Closed => continue,
                    Pass::Unknown => {
                        unknown = true;
                        continue;
                    }
                    Pass::Open(w) => w,
                };
                if k >= 4
                    && mode != Mode::Air
                    && [(dx, 0), (0, dy)].into_iter().any(|delta| {
                        !matches!(self.step(turn.map, p, shift(p, delta), mode), Pass::Open(_))
                    })
                {
                    continue;
                }
                let i = index(q)?;
                let tile = self.cells[i];
                let exposed = risk(tile) + heat(i);
                let reversal = if p == src
                    && exposed >= threat
                    && came_from.is_some_and(|prev| (p.0 - prev.0) * dx + (p.1 - prev.1) * dy < 0)
                {
                    14
                } else {
                    0
                };
                let uncertain = if escape && turn.map.has_terrain() && !turn.map.visible(q) {
                    match turn.map.age(q, turn.w.frame) {
                        Some(0..=320) => 0,
                        Some(_) => 2,
                        None => 4,
                    }
                } else {
                    0
                };
                let stalled = if style == RouteKind::Retreat && exposed >= threat && threat > 0 {
                    20
                } else {
                    0
                };
                let crowd = if style == RouteKind::Recovery && q.d(src) <= 4 {
                    48
                } else {
                    6
                };
                let next = g
                    + factor * if k >= 4 { 14 } else { 10 } / 10
                    + exposed
                    + u32::from(tile.crowd.min(4)) * crowd
                    + stalled
                    + reversal
                    + uncertain
                    + high(q);
                if next >= self.cost[i] {
                    continue;
                }
                if self.cost[i] == u32::MAX {
                    self.touched.push(i);
                }
                self.cost[i] = next;
                self.via[i] = k as u8;
                let h = estimate(q);
                self.open.push(Reverse((next + h * 3 / 2, h, q, next)));
            }
        }
        if self.open.is_empty() && !unknown {
            return self.end(RouteStatus::Blocked);
        }
        if best.1 != src {
            return self.waypoint(src, best.1, RouteStatus::Partial, turn.map, mode, breakaway);
        }
        self.end(if self.open.is_empty() {
            RouteStatus::Unknown
        } else {
            RouteStatus::Exhausted
        })
    }
}
