//! Derricks on the islets between the seats. The ore of a home island ends at
//! thirty thousand frames, and from then on nobody can replace a loss. A boat
//! with engineers opens a second purse: every capture pays its engineer back
//! twice, and one derrick earns half of what a miner brings, without end.
use super::{TRANSPORT, busy, ferry, ground::Ground, landing::afar, water};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    rules::{Kind, Role},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::BTreeMap;

/// Engineers that one boat takes along.
const CREW: usize = 3;
/// Cells within which derricks belong to one trip.
const GROUP: i32 = 12;
/// Cells around a derrick in which the boat may land.
const DOOR: i32 = 5;
/// Cells from which a man is told to board. Before that he walks to the boat.
const HAND: i32 = 5;
/// Frames that the boat waits for the rest of its crew.
const PATIENCE: u32 = 900;
/// Cells around the enemy base in which no boat lands for oil.
const SEAT: i32 = 30;
/// Frames without a step after which a trip counts as stuck.
const STUCK: u32 = 480;
/// Frames after which the boat drives to a man who cannot reach it.
const HAIL: u32 = 320;
/// Frames after which nobody can board where the boat lies. A boat once lay
/// between three engineers for 40,000 frames, and all of them kept trying.
const DEAF: u32 = 768;
/// Frames in which everybody has left the boat.
const STEP: u32 = 128;
/// Guns this close to a derrick shoot the engineers.
const GUNS: i32 = 9;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Load,
    Sail,
    Land,
}

#[derive(Default)]
pub(super) struct Outing {
    phase: Phase,
    since: u32,
    /// Last cell of the boat and the frame in which it got there.
    step: Option<(Cell, u32)>,
    aboard: usize,
    /// Riders that were told to board, and when.
    boarding: BTreeMap<Actor, u32>,
    /// Since when somebody tries to board in vain.
    hail: Option<u32>,
    /// Cells of the boat in which nobody could step in.
    deaf: Vec<Cell>,
    goal: Option<Cell>,
    /// Everybody has left the boat at this islet.
    empty: bool,
    /// Places in which nobody could step out.
    bad: Vec<Cell>,
    /// Derricks that no boat could reach, and until when nobody tries again.
    lost: BTreeMap<Cell, u32>,
}

/// Frames after which a place is tried again where a boat went down.
const GRUDGE: u32 = 6_000;

/// Frames for which a soldier near a derrick counts.
const GUARD: u32 = 2_400;

/// Soldiers beside a derrick that two commandos still take on.
const SENTRIES: usize = 6;

/// Whether a derrick of the enemy can be taken from him: nobody who shoots has
/// been seen around it lately. That pays twice, because he loses what we win.
/// One rival held all six of them before the first boat of ours was ready.
fn loose(t: &Turn, p: Cell) -> bool {
    t.policy.knobs.on("oil-raid")
        && !t.intel.knowledge.contacts.iter().any(|c| {
            !c.fixed
                && t.w.frame.saturating_sub(c.seen) < GUARD
                && !afar(c.cell, p, GUNS)
                && t.book.get(&c.code, &c.category, 0, None).primary.base > 0
        })
}

/// Listed derricks on other islets that no gun covers, and that nobody holds or
/// nobody guards.
fn open(t: &Turn) -> Vec<Cell> {
    t.map
        .atlas
        .islets
        .iter()
        .copied()
        .filter(|&p| !t.w.bases.iter().any(|b| b.pos == p))
        // The boat does not go there, so nobody is hired for it.
        .filter(|p| !t.policy.knobs.on("trip-memory") || !t.map.atlas.barred.contains(p))
        // Not under the eyes of the enemy, wherever he lives or seems to live.
        .filter(|&p| t.map.atlas.opposite.is_none_or(|q| afar(p, q, SEAT)))
        .filter(|&p| !t.w.targets.values().any(|e| e.pos == p && t.w.enemy(e.id)) || loose(t, p))
        // A cell in sight without a derrick is a burnt one.
        .filter(|&p| {
            !t.policy.knobs.on("dead-wells")
                || !t.map.visible(p)
                || t.w.targets.values().any(|e| e.pos == p)
        })
        .filter(|&p| {
            !t.intel.knowledge.contacts.iter().any(|c| {
                c.fixed
                    && !afar(c.cell, p, GUNS)
                    && t.book.get(&c.code, &c.category, 0, None).primary.base > 0
            })
        })
        .collect()
}

/// The nearest derrick on another islet that only soldiers keep from us. Two
/// commandos swim there and shoot them, and then a boat can go. Without that
/// boat and engineers waited at home from the moment on in which conscripts
/// stood beside every derrick.
pub(crate) fn guarded(t: &Turn) -> Option<Cell> {
    if !t.policy.knobs.on("guard-hunt") || !open(t).is_empty() {
        return None;
    }
    (t.map.atlas.islets.iter().copied())
        .filter(|&p| !t.w.bases.iter().any(|b| b.pos == p))
        .filter(|&p| t.map.atlas.opposite.is_none_or(|q| afar(p, q, SEAT)))
        .filter(|&p| !t.map.visible(p) || t.w.targets.values().any(|e| e.pos == p))
        .filter(|&p| {
            let guns: Vec<bool> = (t.intel.knowledge.contacts.iter())
                .filter(|c| c.fixed || t.w.frame.saturating_sub(c.seen) < GUARD)
                .filter(|c| !afar(c.cell, p, GUNS))
                .filter(|c| t.book.get(&c.code, &c.category, 0, None).primary.base > 0)
                .map(|c| !c.fixed && c.category == "infantry")
                .collect();
            (1..=SENTRIES).contains(&guns.len()) && guns.iter().all(|&g| g)
        })
        .min_by_key(|&p| (p.d(t.w.home), p))
}

/// The derricks of the next trip. Three in one place are worth a longer way.
fn next(open: &[Cell], home: Cell, ore: impl Fn(Cell) -> i64) -> Vec<Cell> {
    let group = |s: Cell| {
        let mut g: Vec<Cell> = open
            .iter()
            .copied()
            .filter(|&q| !afar(q, s, GROUP))
            .collect();
        g.sort_unstable_by_key(|&q| (q.d(s), q));
        g.truncate(CREW);
        g
    };
    open.iter()
        .map(|&s| (s, group(s)))
        .min_by_key(|(s, g)| {
            // A field beside the derrick is worth forty cells of way.
            let ore = (ore(*s) / 500).min(40) as i32;
            (s.d(home).isqrt() - 14 * (g.len() as i32 - 1) - ore, *s)
        })
        .map_or(vec![], |x| x.1)
}

/// Where the next trip goes.
pub(crate) fn target(t: &Turn) -> Option<Cell> {
    next(&open(t), t.w.home, |_| 0).first().copied()
}

/// Engineers that the next trip needs. Zero when there is nothing to fetch. One
/// boat goes round from islet to islet, so it takes a man for each of them.
pub(crate) fn crew(t: &Turn) -> usize {
    if !t.policy.knobs.on("sea-oil") {
        return 0;
    }
    let sites = open(t);
    if crate::economy::harbour::early(t) {
        // One short trip to the next islet, and nobody for a second one.
        return next(&sites, t.w.home, |_| 0).len();
    }
    if crate::economy::harbour::poor(t) {
        // One man brings back the price of two.
        return sites.len().min(1);
    }
    sites.len().min(CREW)
}

/// Whether the boat may leave. It gives a man who is on his way more time.
fn full(aboard: usize, want: usize, waited: u32, coming: bool) -> bool {
    let patience = if coming { 2 * PATIENCE } else { PATIENCE };
    aboard > 0 && (aboard >= want || waited >= patience)
}

/// Whether the boat drives to the man. A wall of houses or a cliff can lie
/// between him and the beach, and the hovercraft is at home on both sides.
fn meets(hail: Option<u32>, now: u32) -> bool {
    hail.is_some_and(|at| now.saturating_sub(at) >= HAIL)
}

/// Whether the boat has to try another cell: a man stands beside it, and still
/// nobody got in.
fn refuses(hail: Option<u32>, now: u32, beside: bool) -> bool {
    beside && hail.is_some_and(|at| now.saturating_sub(at) >= DEAF)
}

impl Outing {
    /// Leaves a derrick alone for so many frames.
    fn shun(&mut self, t: &Turn, site: Cell, frames: u32) {
        let frames = if t.policy.knobs.on("trip-memory") {
            frames
        } else {
            u32::MAX
        };
        self.lost.insert(site, t.w.frame.saturating_add(frames));
    }

    /// Derricks for which nobody should be hired at the moment.
    pub(super) fn barred(&self, now: u32) -> Vec<Cell> {
        (self.lost.iter())
            .filter(|x| *x.1 > now)
            .map(|x| *x.0)
            .collect()
    }

    pub(super) fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !t.policy.knobs.on("sea-oil")
            || t.map.atlas.islets.is_empty()
            || !crate::economy::harbour::active(t)
        {
            return;
        }
        let now = t.w.frame;
        let sites = open(t);
        let home = t.w.home;
        // The first boat of all goes to the next islet. Farther ones may lie at
        // the feet of an enemy whom nobody has seen yet.
        let early = crate::economy::harbour::early(t);
        let men: Vec<(Actor, Object<'a>)> = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| {
                t.book.has_role(u.code, Role::Engineer) && !busy(**id, **u, tasks, out)
            })
            .map(|(&id, &u)| (id, u))
            .collect();
        let mut taken: Vec<Cell> = vec![];
        let mut waiting: Vec<(Actor, Object<'a>)> = vec![];
        let mut stranded: Vec<(Actor, Object<'a>)> = vec![];
        for (id, u) in men {
            let site = sites
                .iter()
                .copied()
                .filter(|p| !taken.contains(p) && !afar(*p, u.pos, GROUP + DOOR))
                .min_by_key(|&p| (p.d(u.pos), p));
            let Some(site) = site.filter(|_| !t.map.land_reachable(u.pos)) else {
                if t.map.land_reachable(u.pos) {
                    waiting.push((id, u));
                } else {
                    stranded.push((id, u));
                }
                continue;
            };
            taken.push(site);
            tasks.occupied.insert(id);
            let take = t.w.actions(u).find(|a| {
                a["kind"] == "capture"
                    && t.w
                        .targets
                        .get(text(a, "target"))
                        .is_some_and(|e| e.pos == site && t.book.kind(e.code) == Kind::Oil)
            });
            tasks.events.push("outing_take");
            out.push(match take {
                Some(a) => (238, Intent::Offered(a)),
                None => (220, Intent::Route(u, door(t, site, u.pos, &[]), false)),
            });
        }
        let boat = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| TRANSPORT.contains(&u.code) && !tasks.occupied.contains(*id))
            .map(|(&id, &u)| (id, u))
            .min_by_key(|x| x.0);
        let Some((id, boat)) = boat else {
            // Something on the way to this place sinks boats.
            if self.phase == Phase::Sail
                && let Some(goal) = self.goal
            {
                self.shun(t, goal, GRUDGE);
            }
            *self = Self {
                lost: std::mem::take(&mut self.lost),
                since: now,
                ..Self::default()
            };
            // The way to the beach takes them longer than the boat needs to be
            // built, and whoever comes first keeps the derricks.
            let ground = footing(t, &waiting);
            if early && let Some(shore) = pier(t, ground.as_ref(), |_| false) {
                for (id, r) in waiting {
                    tasks.occupied.insert(id);
                    if afar(r.pos, shore, 2) {
                        tasks.events.push("outing_ahead");
                        let to = stand(t, ground.as_ref(), shore, r.pos);
                        out.push((221, Intent::Route(r, to, false)));
                    }
                }
            }
            return;
        };
        tasks.occupied.insert(id);
        if self.step.is_none_or(|s| s.0 != boat.pos) {
            self.step = Some((boat.pos, now));
        }
        let still = self.step.map_or(0, |s| now.saturating_sub(s.1));
        let lode = |p: Cell| {
            if t.policy.knobs.on("ore-colony") && !early {
                crate::colony::ore_beside(t, p)
            } else {
                0
            }
        };
        let reach: Vec<Cell> = sites
            .into_iter()
            .filter(|p| self.lost.get(p).is_none_or(|&until| until <= now))
            .collect();
        // Whoever was told to board and is gone sits inside.
        let ids = &t.ids;
        let before = self.boarding.len();
        self.boarding.retain(|&r, _| ids.get(r).is_some());
        let gone = before - self.boarding.len();
        // An order that led nowhere says nothing about a man on board.
        self.boarding.retain(|_, at| now.saturating_sub(*at) < 256);
        if gone > 0 || waiting.is_empty() {
            self.hail = None;
        }
        if self.phase == Phase::Load && t.w.loaded(boat) {
            self.aboard = (self.aboard + gone).max(1);
        }
        match self.phase {
            Phase::Load => {
                let trip = next(&reach, home, lode);
                // It holds still for a man who is about to step in.
                let beside = waiting.iter().any(|(_, r)| !afar(r.pos, boat.pos, 2));
                if t.policy.knobs.on("fresh-berth") && refuses(self.hail, now, beside) {
                    if self.deaf.len() >= 6 {
                        self.deaf.clear();
                    }
                    self.deaf.push(boat.pos);
                    self.hail = Some(now.saturating_sub(HAIL));
                    // It may drive again, however long it has been lying there.
                    self.step = Some((boat.pos, now));
                    tasks.events.push("outing_shift");
                }
                // A boat on the water drives to the man who wants to board, and
                // he cannot step into the water. So it comes ashore first.
                let ground = footing(t, &waiting);
                let afloat = t.policy.knobs.on("fresh-berth") && water(t.map, boat.pos);
                let deaf = self.deaf.contains(&boat.pos);
                let near = beside && !deaf && !afloat;
                let meet = waiting
                    .first()
                    .filter(|_| meets(self.hail, now))
                    .map(|(_, r)| berth(t, r.pos, boat.pos, &self.deaf));
                let (shore, room) = match meet {
                    Some(c) => (c, i32::from(!deaf && !afloat)),
                    None if afloat => {
                        let others = t.w.units.iter().filter(|u| u.id != boat.id);
                        let taken =
                            |c: Cell| self.deaf.contains(&c) || others.clone().any(|u| u.pos == c);
                        let place = pier(t, ground.as_ref(), taken);
                        (place.unwrap_or(boat.pos), 0)
                    }
                    None => (
                        pier(t, ground.as_ref(), |_| false).unwrap_or(boat.pos),
                        if self.hail.is_some() { 6 } else { 3 },
                    ),
                };
                if afloat && still >= STUCK && shore != boat.pos {
                    // Something holds that cell. The next one may be free.
                    self.deaf.push(shore);
                    self.step = Some((boat.pos, now));
                    tasks.events.push("outing_shift");
                    return;
                }
                if afar(boat.pos, shore, room) && still < STUCK && !near {
                    if meet.is_some() {
                        tasks.events.push("outing_meet");
                    } else {
                        self.since = now;
                    }
                    out.push((219, Intent::Route(boat, shore, false)));
                    return;
                }
                if trip.is_empty() {
                    return;
                }
                let want = if early {
                    trip.len()
                } else if crate::economy::harbour::poor(t) {
                    1
                } else {
                    reach.len().min(CREW)
                };
                let coming = t.policy.knobs.on("first-ferry")
                    && waiting.iter().any(|(_, r)| !afar(r.pos, boat.pos, GROUP));
                if full(self.aboard, want, now.saturating_sub(self.since), coming)
                    && crate::economy::harbour::calm(t)
                {
                    self.phase = Phase::Sail;
                    self.goal = trip.first().copied();
                    self.since = now;
                    self.step = Some((boat.pos, now));
                    tasks.events.push("outing_sail");
                    return;
                }
                for (rid, r) in waiting.into_iter().take(want.saturating_sub(self.aboard)) {
                    tasks.occupied.insert(rid);
                    // The order to board sends the boat to a man far away, and
                    // it was called back every time. Three men stood beside
                    // their barracks for sixteen thousand frames like that.
                    if t.policy.knobs.on("walk-aboard") && afar(r.pos, boat.pos, HAND) {
                        tasks.events.push("outing_walk");
                        let to = stand(t, ground.as_ref(), boat.pos, r.pos);
                        out.push((221, Intent::Route(r, to, false)));
                        continue;
                    }
                    if self.boarding.get(&rid).is_some_and(|at| now - at < 64) {
                        continue;
                    }
                    let offer =
                        t.w.actions(r)
                            .find(|a| a["kind"] == "board" && a["target"] == boat.id);
                    if let Some(a) = offer {
                        self.boarding.insert(rid, now);
                        self.hail.get_or_insert(now);
                        tasks.events.push("outing_board");
                        out.push((234, Intent::Offered(a)));
                    } else if afar(r.pos, boat.pos, 1) {
                        out.push((221, Intent::Route(r, berth(t, boat.pos, r.pos, &[]), false)));
                    }
                }
            }
            Phase::Sail => {
                let Some(goal) = self.goal.filter(|g| reach.contains(g)).or_else(|| {
                    next(&reach, if early { home } else { boat.pos }, lode)
                        .first()
                        .copied()
                }) else {
                    // Whoever is still on board waits at home for a new place.
                    self.phase = Phase::Load;
                    self.since = now;
                    return;
                };
                self.goal = Some(goal);
                let drop = t.w.actions(boat).find(|a| a["kind"] == "unload");
                let ashore = !water(t.map, boat.pos);
                let near = (!afar(boat.pos, goal, DOOR) || still >= STUCK / 2)
                    && self.bad.iter().all(|&b| afar(boat.pos, b, 1));
                if ashore
                    && near
                    && !afar(boat.pos, goal, GROUP)
                    && let Some(a) = drop
                {
                    self.phase = Phase::Land;
                    self.empty = false;
                    self.since = now;
                    tasks.events.push("outing_land");
                    out.push((240, Intent::Offered(a)));
                } else if still >= STUCK {
                    tasks.events.push("outing_stuck");
                    self.shun(t, goal, GRUDGE);
                    self.goal = None;
                    self.step = Some((boat.pos, now));
                } else {
                    out.push((
                        226,
                        Intent::Route(boat, door(t, goal, boat.pos, &self.bad), false),
                    ));
                }
            }
            Phase::Land => {
                let waited = now.saturating_sub(self.since);
                let loaded = t.w.loaded(boat);
                if !self.empty && loaded && waited >= 256 {
                    // A cliff or a wall. Try the other side, then give up.
                    self.bad.push(boat.pos);
                    if let Some(g) = self.goal
                        && gives_up(&self.bad, g)
                    {
                        // Nobody can step ashore there, today or tomorrow.
                        self.shun(t, g, u32::MAX);
                    }
                    tasks.events.push("outing_blocked");
                }
                self.empty |= !loaded || waited >= 256;
                if !self.empty {
                    if let Some(a) = t.w.actions(boat).find(|a| a["kind"] == "unload")
                        && !water(t.map, boat.pos)
                    {
                        out.push((240, Intent::Offered(a)));
                    }
                } else if waited < STEP && !loaded {
                    // They leave one after the other.
                } else if !stranded.is_empty() && !reach.is_empty() && waited < PATIENCE {
                    // One man is enough for one derrick, the others go on.
                    for (rid, r) in stranded {
                        tasks.occupied.insert(rid);
                        let offer =
                            t.w.actions(r)
                                .find(|a| a["kind"] == "board" && a["target"] == boat.id);
                        if let Some(a) = offer {
                            tasks.events.push("outing_reboard");
                            out.push((234, Intent::Offered(a)));
                        } else {
                            out.push((221, Intent::Route(r, boat.pos, false)));
                        }
                    }
                } else if loaded && !reach.is_empty() {
                    self.phase = Phase::Sail;
                    self.goal = None;
                    self.since = now;
                    self.step = Some((boat.pos, now));
                    tasks.events.push("outing_onward");
                } else {
                    self.phase = Phase::Load;
                    self.aboard = 0;
                    self.goal = None;
                    self.since = now;
                    self.step = Some((boat.pos, now));
                }
            }
        }
    }
}

/// Whether a derrick has no landing place at all.
fn gives_up(bad: &[Cell], site: Cell) -> bool {
    bad.iter().filter(|&&b| !afar(b, site, GROUP)).count() >= 3
}

/// A free cell beside the derrick, or the derrick itself while it is unseen.
fn door(t: &Turn, site: Cell, from: Cell, bad: &[Cell]) -> Cell {
    (-2..=3)
        .flat_map(|x| (-2..=3).map(move |y| Cell(site.0 + x, site.1 + y)))
        .filter(|&c| t.map.in_playfield(c) && t.map.visible(c) && t.map.walk(c))
        .filter(|&c| bad.iter().all(|&b| afar(c, b, 2)))
        .min_by_key(|&c| (c.d(site) * 4 + c.d(from).isqrt(), c))
        .unwrap_or(site)
}

/// The ground of the first man who waits.
fn footing(t: &Turn, waiting: &[(Actor, Object)]) -> Option<Ground> {
    let first = waiting.first()?;
    (t.policy.knobs.on("walk-aboard")).then(|| Ground::of(t, first.1))
}

/// The beach where the boat waits: the nearest one that its men can walk to.
fn pier(t: &Turn, ground: Option<&Ground>, taken: impl Fn(Cell) -> bool) -> Option<Cell> {
    let home = t.w.home;
    let closed = |c: Cell| taken(c) || ground.is_some_and(|g| !g.beside(c));
    ferry::find_free_shore(t, home, closed)
        .or_else(|| ferry::find_free_shore(t, home, &taken))
        .or_else(|| ferry::find_home_shore(t, home))
}

/// The cell beside the boat that this man can walk to.
fn stand(t: &Turn, ground: Option<&Ground>, boat: Cell, from: Cell) -> Cell {
    ground
        .and_then(|g| {
            (-2..=2)
                .flat_map(|x| (-2..=2).map(move |y| Cell(boat.0 + x, boat.1 + y)))
                .filter(|&c| c != boat && g.has(c))
                .min_by_key(|&c| (c.d(boat) * 4 + c.d(from).isqrt(), c))
        })
        .unwrap_or_else(|| berth(t, boat, from, &[]))
}

/// Dry ground next to the boat where a man can wait.
fn berth(t: &Turn, boat: Cell, from: Cell, bad: &[Cell]) -> Cell {
    (-2..=2)
        .flat_map(|x| (-2..=2).map(move |y| Cell(boat.0 + x, boat.1 + y)))
        .filter(|&c| c != boat && !bad.contains(&c) && t.map.land_reachable(c))
        .min_by_key(|&c| (c.d(boat) * 4 + c.d(from).isqrt(), c))
        .unwrap_or(boat)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a boat at this place does while an engineer waits on the beach: how
    /// many men are told to board, and where it drives to.
    fn loads(boat: (i32, i32), switches: &[&str]) -> (usize, Option<Cell>) {
        let (boards, to, _) = calls(boat, (11, 5), switches);
        (boards, to)
    }

    /// Orders to board, where the boat goes, and where the man goes.
    fn calls(
        boat: (i32, i32),
        man: (i32, i32),
        switches: &[&str],
    ) -> (usize, Option<Cell>, Option<Cell>) {
        let (boards, to, way, _) = trip(boat, man, &[], switches);
        (boards, to, way)
    }

    /// The same while these derricks are left alone, and how many engineers the
    /// economy is asked for.
    fn trip(
        boat: (i32, i32),
        man: (i32, i32),
        barred: &[Cell],
        switches: &[&str],
    ) -> (usize, Option<Cell>, Option<Cell>, usize) {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=ENGINEER\n[VehicleTypes]\n1=LCRF\n[BuildingTypes]\n1=GACNST\n\
             [ENGINEER]\nStrength=75\nCost=500\nEngineer=yes\n\
             [LCRF]\nStrength=300\nCost=900\nPassengers=12\nNaval=yes\nSpeedType=Hover\n\
             MovementZone=AmphibiousDestroyer\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n",
        );
        let v = serde_json::json!({"tick":1,"frame":16_000,"rally":[5,5],
            "units":[
                {"id":"b","type":"LCRF","category":"vehicle","x":boat.0,"y":boat.1,"health":100,
                    "capabilities":["march"]},
                {"id":"m","type":"ENGINEER","category":"infantry","x":man.0,"y":man.1,"health":100,
                    "capabilities":["march"]}],
            "actions":[{"id":"in","kind":"board","unit":"m","target":"b"}],
            "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100}],
            "terrain":[],"neutralBuildings":[],"production":[],"enemies":[],
            "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,
                "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
                .collect::<Vec<_>>()});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.islets = vec![Cell(60, 5)];
        map.atlas.barred = barred.to_vec();
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.directive.opening = crate::campaign::Opening::Island;
        let mut policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
            .unwrap()
            .policy;
        policy.sealed = true;
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy,
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        Outing::default().plan(&t, &mut tasks, &mut out);
        let way = |who: &str| {
            out.iter().find_map(|(_, o)| match o {
                Intent::Route(u, to, _) if u.id == who => Some(*to),
                _ => None,
            })
        };
        let boards = tasks.events.iter().filter(|&&e| e == "outing_board");
        (boards.count(), way("b"), way("m"), crew(&t))
    }

    #[test]
    fn nobody_is_hired_for_a_derrick_that_no_boat_goes_to() {
        let at = |barred: &[Cell], switches: &[&str]| trip((11, 6), (11, 5), barred, switches);
        let site = Cell(60, 5);
        assert_eq!((at(&[], &[]).0, at(&[], &[]).3), (1, 1));
        assert_eq!((at(&[site], &[]).0, at(&[site], &[]).3), (0, 0));
        assert_eq!(at(&[Cell(70, 5)], &[]).3, 1, "that is another one");
        assert_eq!(at(&[site], &["--ablate", "trip-memory"]).3, 1);
    }

    #[test]
    fn a_place_where_a_boat_sank_is_tried_again_later() {
        let sunk = Outing {
            lost: BTreeMap::from([(Cell(60, 5), 9_000), (Cell(70, 5), u32::MAX)]),
            ..Outing::default()
        };
        assert_eq!(sunk.barred(8_999).len(), 2);
        assert_eq!(sunk.barred(9_000), vec![Cell(70, 5)], "a cliff stays one");
        assert!(Outing::default().barred(0).is_empty());
    }

    #[test]
    fn a_man_far_away_walks_to_the_boat_before_he_boards() {
        let (boards, boat, man) = calls((11, 6), (3, 5), &[]);
        assert_eq!((boards, boat), (0, None), "it must not go to meet him");
        assert!(man.is_some_and(|c| !afar(c, Cell(11, 6), 3)), "{man:?}");
        assert_eq!(calls((11, 6), (8, 5), &[]).0, 1, "a few steps are fine");
        let off = calls((11, 6), (3, 5), &["--ablate", "walk-aboard"]);
        assert_eq!(off.0, 1, "that sent the boat away from the beach");
    }

    #[test]
    fn the_boat_waits_where_its_men_can_walk_to() {
        let strip = |shut: bool, switches: &[&str]| {
            let book = crate::rules::tests::compile(
                "[InfantryTypes]\n1=ENGINEER\n[BuildingTypes]\n1=GACNST\n2=GAAIRC\n\
                 [ENGINEER]\nStrength=75\nEngineer=yes\n\
                 [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
                 [GAAIRC]\nStrength=600\n",
            );
            // Rock in row 7 has one gap at (6, 7). Behind it lie grass, a
            // beach and the sea. A second beach is farther away on the left.
            let row = |y: i32| match y {
                0..=6 => "2600000000000000".to_owned(),
                7 => "3333330333333333".to_owned(),
                8 => "0000000000000000".to_owned(),
                9 => "6666666666666666".to_owned(),
                _ => "2222222222222222".to_owned(),
            };
            let mut houses = vec![serde_json::json!({"id":"h","type":"GACNST",
                "category":"building","x":8,"y":3,"health":100})];
            if shut {
                houses.push(serde_json::json!({"id":"r","type":"GAAIRC",
                    "category":"building","x":6,"y":7,"health":100}));
            }
            let v = serde_json::json!({"tick":1,"frame":6_000,"rally":[8,3],
                "units":[{"id":"m","type":"ENGINEER","category":"infantry","x":9,"y":5,
                    "health":100,"capabilities":["march"]}],
                "actions":[],"buildings":houses,"terrain":[],"neutralBuildings":[],
                "production":[],"enemies":[],
                "exploredTerrain":(0..12).map(|y| serde_json::json!({"x":0,"y":y,"cells":row(y)}))
                    .collect::<Vec<_>>()});
            let w = crate::world::World::read(&v).unwrap();
            let mut map = crate::geography::Geography::default();
            map.update(&w);
            let ids = crate::tracking::Registry::default().advance(&w, &book);
            let intel = crate::strategic::Intel::read(&w, &book, Default::default());
            let policy = crate::options::Options::parse(switches.iter().map(|&x| x.into()))
                .unwrap()
                .policy;
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                map: &map,
                book: &book,
                policy,
            };
            let men: Vec<_> = t.ids.units.iter().map(|(&id, &u)| (id, u)).collect();
            let ground = footing(&t, &men);
            pier(&t, ground.as_ref(), |_| false).unwrap()
        };
        let open = strip(false, &[]);
        assert_eq!(open.1, 9, "the near beach: {open:?}");
        let shut = strip(true, &[]);
        assert_eq!(shut.0, 1, "the radar closed the gap: {shut:?}");
        assert_eq!(strip(true, &["--ablate", "walk-aboard"]).1, 9);
    }

    #[test]
    fn nobody_boards_a_boat_on_the_water() {
        let (boards, to) = loads((13, 5), &[]);
        assert_eq!(boards, 0);
        assert!(to.is_some_and(|c| c.0 <= 11 && c != Cell(11, 5)), "{to:?}");
        assert_eq!(loads((11, 6), &[]), (1, None), "ashore he gets in");
        // The boat used to wait there, one step from the beach, for good.
        let off = loads((13, 5), &["--ablate", "fresh-berth"]);
        assert_eq!(off, (1, None));
    }

    /// What stands on the listed cell.
    #[derive(PartialEq)]
    enum Well {
        Gone,
        Free,
        Held,
        Guarded,
    }

    /// Derricks worth a trip, with one listed at (60, 5).
    fn wells(lit: bool, well: Well, switches: &[&str]) -> usize {
        let book = crate::rules::tests::compile(
            "[InfantryTypes]\n1=E2\n[BuildingTypes]\n1=CAOILD\n\
             [CAOILD]\nStrength=1000\nCapturable=yes\n\
             [E2]\nStrength=125\nCost=100\nPrimary=Gun\n\
             [Gun]\nDamage=20\nROF=20\nRange=4\nWarhead=SA\nProjectile=Shell\n\
             [SA]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [Shell]\nAG=yes\n",
        );
        let far = if lit { "g" } else { "0" };
        let oil = serde_json::json!({"id":"w","type":"CAOILD","category":"building",
            "x":60,"y":5,"health":100});
        let man = serde_json::json!({"id":"g","type":"E2","category":"infantry",
            "x":62,"y":5,"health":100});
        let free = Vec::from_iter((well == Well::Free).then(|| oil.clone()));
        let held = [Well::Held, Well::Guarded].contains(&well);
        let mut foes = Vec::from_iter(held.then_some(oil));
        foes.extend((well == Well::Guarded).then_some(man));
        let v = serde_json::json!({"tick":1,"frame":16_000,"rally":[5,5],"units":[],
            "actions":[],"buildings":[],"terrain":[],"production":[],"enemies":foes,
            "neutralBuildings":free,
            "exploredTerrain":[{"x":0,"y":5,"cells":format!("{}{far}", "2".repeat(60))}]});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        map.atlas.islets = vec![Cell(60, 5)];
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        for e in w.targets.values().filter(|e| e.code == "E2") {
            intel.knowledge.contacts.push(crate::memory::Contact {
                trail: Default::default(),
                owner: "foe".into(),
                code: e.code.into(),
                cell: e.pos,
                previous: None,
                seen: 15_000,
                first: 15_000,
                fixed: false,
                quality: 100,
                health: 100,
                value: 100,
                category: e.category.into(),
            });
        }
        open(&Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: crate::options::Options::parse(switches.iter().map(|&x| x.into()))
                .unwrap()
                .policy,
        })
        .len()
    }

    #[test]
    fn a_burnt_derrick_is_not_worth_a_trip() {
        assert_eq!(wells(false, Well::Gone, &[]), 1, "nobody has looked");
        assert_eq!(wells(true, Well::Free, &[]), 1, "it stands");
        assert_eq!(wells(true, Well::Gone, &[]), 0, "it is gone");
        assert_eq!(wells(true, Well::Gone, &["--ablate", "dead-wells"]), 1);
    }

    #[test]
    fn a_derrick_that_nobody_guards_can_change_hands() {
        assert_eq!(wells(true, Well::Held, &[]), 1);
        assert_eq!(wells(true, Well::Guarded, &[]), 0, "a rifle is enough");
        assert_eq!(wells(true, Well::Held, &["--ablate", "oil-raid"]), 0);
    }

    #[test]
    fn a_boat_that_nobody_can_board_moves() {
        assert!(refuses(Some(100), 100 + DEAF, true));
        assert!(!refuses(Some(100), 100 + DEAF, false), "nobody is there");
        assert!(!refuses(Some(100), 99 + DEAF, true), "he may still get in");
        assert!(!refuses(None, 90_000, true), "nobody tried");
        // Afterwards the boat drives to the man, and this counts anew.
        let hail = Some(5_000 - HAIL);
        assert!(meets(hail, 5_000) && !refuses(hail, 5_000, true));
    }

    #[test]
    fn three_derricks_in_one_place_beat_a_closer_single_one() {
        let home = Cell(125, 81);
        let near = Cell(112, 60);
        let middle = [Cell(96, 95), Cell(90, 96), Cell(97, 90)];
        let mut all = vec![near];
        all.extend(middle);
        let trip = next(&all, home, |_| 0);
        assert_eq!(trip.len(), 3);
        assert!(!trip.contains(&near));
        // Ore beside the single one turns the boat around.
        let ore = |p: Cell| if p == near { 20_000 } else { 0 };
        assert_eq!(next(&all, home, ore), [near]);
        // Without them the single one is good enough.
        assert_eq!(next(&[near], home, |_| 0), [near]);
        assert!(next(&[], home, |_| 0).is_empty());
    }

    #[test]
    fn the_boat_meets_a_man_only_after_he_tried() {
        assert!(!meets(None, 50_000));
        assert!(!meets(Some(1_000), 1_000 + HAIL - 1));
        assert!(meets(Some(1_000), 1_000 + HAIL));
    }

    #[test]
    fn three_closed_doors_are_enough() {
        let site = Cell(111, 56);
        let mut bad = vec![Cell(108, 60), Cell(50, 50), Cell(113, 60)];
        assert!(
            !gives_up(&bad, site),
            "one of them belongs to another islet"
        );
        bad.push(Cell(109, 53));
        assert!(gives_up(&bad, site));
    }

    #[test]
    fn a_crowded_field_fills_one_boat_only() {
        let field: Vec<Cell> = (0..6).map(|i| Cell(50 + i, 50)).collect();
        assert_eq!(next(&field, Cell(20, 50), |_| 0).len(), CREW);
    }

    #[test]
    fn the_boat_leaves_full_or_after_a_while_but_never_empty() {
        assert!(full(3, 3, 0, false));
        assert!(!full(2, 3, PATIENCE - 1, false));
        assert!(full(2, 3, PATIENCE, false));
        assert!(!full(0, 1, 10 * PATIENCE, false));
        // Two men stood one step from the boat when it left with the third.
        assert!(!full(1, 3, PATIENCE, true));
        assert!(full(1, 3, 2 * PATIENCE, true), "but not for ever");
    }
}
