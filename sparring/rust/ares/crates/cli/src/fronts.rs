//! Assign objectives without carrying a turn-local command or alias across observations.
//! A current, legal shot always belongs to the combat controller.
use crate::navigation::corridors::Network;
use crate::{
    campaign::Phase,
    combat::{Activity, Turn, combatant},
    economy::*,
    execute::{Intent, Plan},
    knowledge::{self, CodeSet},
    rules::{Kind, Role as UnitRole, Stats},
    strategic::{Target, building, point},
    world::*,
};
use ares_tasks::Actor;
use serde_json::{Value, json};
mod alarm;
mod charge;
mod choke;
mod continuity;
mod custody;
pub(crate) mod eruption;
mod expedition;
mod firing;
mod flank;
mod formation;
pub(crate) use formation::firing_line;
mod glance;
pub(crate) mod hounds;
mod line;
mod mass;
mod massing;
mod origins;
mod pasture;
mod ranks;
pub(crate) use origins::reinforcement_origin;
mod rear;
mod reinforcements;
mod relief;
mod response;
mod scouting;
mod squads;
mod storm;
mod targeting;
#[cfg(test)]
mod tests;
pub(crate) mod trample;
mod trench;
mod wave;
mod wings;
mod withdraw;
use ares_search::SCALE;
use std::{cmp::Reverse, collections::BTreeMap};
pub(crate) use withdraw::site_response;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Role {
    Intercept,
    Cover,
    Patrol,
    Blockade,
    Raid,
    Advance,
    Rally,
    Scout,
    Sweep,
    Withdraw,
}

impl Activity {
    /// Eligibility when bidding and assigning. Combat also sets occupied
    /// later in the turn when a member fires on behalf of its own group.
    pub(crate) fn free_for_front(&self, id: Actor) -> bool {
        !self.occupied.contains(&id)
            && !self.psychic.contains_key(&id)
            && !self.breaking.contains(&id)
            && !self.assignments.contains_key(&id)
    }
}

/// Independent advances use the same movement controller, but are not
/// evidence that the main army is engaging its objective.
#[derive(Clone, Copy, Debug)]
enum Detachment {
    Wave,
    Flank,
}
impl Detachment {
    fn order(self, goal: Cell, i: usize) -> Assignment {
        Assignment {
            detachment: Some(self),
            ..Assignment::new(Role::Advance, goal, i, 0)
        }
    }

    fn advance(self, a: &mut Activity, body: &[Member], goal: Cell, heart: Cell, regroup: bool) {
        let far = heart.d(goal).isqrt();
        for (i, m) in body.iter().enumerate() {
            let mut order = self.order(goal, i);
            order.focus = Some(goal);
            // The front rank waits for the slower half, never the reverse.
            if regroup && far - m.u.pos.d(goal).isqrt() > 3 {
                order.station = Some(m.u.pos);
            }
            a.assignments.entry(m.id).or_insert(order);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Assignment {
    detachment: Option<Detachment>,
    pub(crate) group: Option<u32>,
    gather: bool,
    pub role: Role,
    pub goal: Cell,
    pub focus: Option<Cell>,
    pub hard_trade: bool,
    pub bypass: bool,
    column: usize,
    lane: usize,
    station: Option<Cell>,
}
impl Assignment {
    // Only give pursuit rights on the relevant front. Avoid moving a whole
    // army to an isolated visible target on the far side of the map.
    pub fn priority(self, target: Target, d: i32, range: i32) -> Option<i32> {
        let p = target.center();
        let focus = self.focus == Some(p);
        let nearby = d <= range + 2 * SCALE;
        let in_sector = p.d(self.goal) <= 81;
        let immediate = d <= range.max(3 * SCALE);
        let permitted = match self.role {
            Role::Withdraw => false,
            Role::Blockade => immediate || nearby && (target.danger > 0 || target.miner),
            Role::Patrol => nearby || in_sector && d <= range + 5 * SCALE,
            Role::Intercept => focus && !self.gather || immediate || nearby && target.danger > 0,
            Role::Cover | Role::Rally => immediate || nearby && in_sector,
            Role::Scout => {
                immediate
                    && target.object.category == "infantry"
                    && !knowledge::contains_code(CodeSet::ScoutExclude, target.object.code)
            }
            Role::Raid => focus || nearby || in_sector && d <= range + 7 * SCALE,
            Role::Sweep => nearby || in_sector,
            Role::Advance => {
                if self.focus.is_some_and(|q| q != p)
                    && (building(target.object) || target.stats.building)
                {
                    target.enemy && target.danger > 0 && immediate
                } else {
                    focus
                        || nearby
                        || in_sector
                        || building(target.object) && d <= range + 10 * SCALE
                        || target.danger > 0 && d <= range + 5 * SCALE
                }
            }
        };
        if !permitted {
            return None;
        }
        let siege = target.enemy
            && (target.stats.primary.range >= 10 * SCALE
                || target.stats.secondary.range >= 10 * SCALE
                || target.stats.primary.spawner
                || target.stats.secondary.spawner);
        Some(match self.role {
            Role::Intercept if focus && siege => 13000,
            Role::Intercept if focus => 5200,
            Role::Raid if focus => 4200,
            Role::Advance if focus => 5300,
            _ if siege && target.enemy && nearby => 3100,
            _ if focus => 600,
            _ => 0,
        })
    }
}

#[derive(Clone, Copy)]
struct Member<'a> {
    id: Actor,
    u: Object<'a>,
    s: Stats,
}
impl Member<'_> {
    fn core(&self) -> bool {
        crate::valuation::line(self.s, self.u.category)
            || self.s.control_slots > 0
            || self.s.primary.spawner
            || self.s.secondary.spawner
    }
    fn strength(&self) -> i32 {
        crate::valuation::strength(self.s, self.u.hp.unwrap_or(100)).min(10000)
    }
}

#[derive(Clone, Copy)]
struct Route {
    mission: Assignment,
    next: Option<Cell>,
    sent: u32,
    progress: u32,
    closest: i32,
}
#[derive(Default)]
pub struct Commander {
    continuity: continuity::Continuity,
    custody: custody::Custody,
    pasture: pasture::Pasture,
    retreat: withdraw::Retreat,
    roster: squads::Roster,
    routes: BTreeMap<Actor, Route>,
    last_contact: Option<u32>,
    retry: BTreeMap<Cell, u32>,
    /// Seats that a scout reached or could not reach without any news.
    vain: Vec<Cell>,
    surveys: Vec<Cell>,
    next_survey: u32,
    last_siege: Option<u32>,
    pub(crate) network: Network,
    origins: origins::Origins,
    peak: i32,
    waves: Vec<wings::Wave>,
    wave: wave::Wave,
    glance: glance::Glance,
    ranks: ranks::Ranks,
    trench: trench::Trench,
    neighbour: Option<Cell>,
    second: flank::Flank,
    storm: storm::Storm,
    /// Last frame in which the whole army was called home.
    rung: Option<u32>,
    /// How long the armor line has watched a pack that does not come.
    standoff: line::Standoff,
    /// Last frame at which a desolator was told to deploy or to rise.
    toggled: BTreeMap<Actor, u32>,
    /// Where the desolators hunt, and since when nobody has confirmed it.
    prey: Option<(Cell, u32)>,
    /// Soldiers with a target in range, which no route may interrupt.
    shooting: std::collections::BTreeSet<Actor>,
    /// Harvesters on a drive through a crowd: goal and first frame.
    passes: BTreeMap<Actor, (Cell, u32)>,
    /// Enemies nobody may chase, as the guns do not cover the way.
    leash: Vec<String>,
    /// Largest hostile strength remembered while the wave gathers.
    dread: i64,
    next: BTreeMap<Actor, Assignment>,
    stable: BTreeMap<Actor, (Role, usize, Cell, u32)>,
    pub stats: StatsReport,
    patrol: BTreeMap<usize, (Cell, u32)>,
    shortfall: Option<(Cell, u32)>,
    camp: Option<(Cell, Cell, u32)>,
    massing: massing::Massing,
    launched: BTreeMap<Actor, (Cell, u32)>,
    paced: BTreeMap<Actor, u32>,
    targeting: targeting::Targeting,
    chokes: choke::Chokes,
    hard_trade: std::collections::BTreeSet<Actor>,
    scout_lane: std::cell::Cell<usize>,
    first_launch: Option<(u32, i32, usize)>,
    first_contact: Option<(u32, i32, usize)>,
    first_launch_power: Option<(i32, i32, usize)>,
    first_contact_power: Option<(i32, i32)>,
}

fn lead(t: &Turn, enemy: Target) -> Cell {
    let p = enemy.center();
    if enemy.stats.building {
        return p;
    }
    let Some(track) = t.intel.knowledge.contacts.iter().find(|c| {
        c.cell == p
            && c.code == enemy.object.code
            && c.owner == text(enemy.object.raw, "owner")
            && c.seen == t.w.frame
            && !c.fixed
            && c.previous.is_some()
    }) else {
        return p;
    };
    let Cell(x, y) = track.heading();
    let horizon = (enemy.stats.speed * 32 / 256).clamp(1, 3);
    let dest = Cell(p.0 + x * horizon, p.1 + y * horizon);
    if t.map.atlas.inside(dest) && t.map.walk(dest) {
        dest
    } else {
        p
    }
}
fn elevation_score(t: &Turn, p: Cell, toward_height: i32) -> i32 {
    if !t.map.has_terrain() {
        return 0;
    }
    let weight = t
        .policy
        .knobs
        .get(crate::params::P::FormationHighGroundWeight)
        .clamp(0, 128);
    if weight == 0 {
        return 0;
    }
    let z = i32::from(t.map.elevation(p).unwrap_or(0));
    -(z - toward_height) * weight
}
fn high_ground_post(t: &Turn, ideal: Cell, toward: Cell, radius: i32) -> Cell {
    if !t.map.has_terrain()
        || t.policy
            .knobs
            .get(crate::params::P::FormationHighGroundWeight)
            <= 0
    {
        return ideal;
    }
    let toward_height = t.map.elevation(toward).map(i32::from).unwrap_or(0);
    let ideal_height = t.map.elevation(ideal).map(i32::from).unwrap_or(0);
    let occupied = |p: Cell| {
        t.w.bases.iter().any(|b| {
            let (w, h) = t.book.profile(*b).footprint;
            (0..w.clamp(1, 12)).contains(&(p.0 - b.pos.0))
                && (0..h.clamp(1, 12)).contains(&(p.1 - b.pos.1))
        })
    };
    let mut best = (elevation_score(t, ideal, toward_height), 0, ideal);
    for dy in -radius..=radius {
        for dx in -radius..=radius {
            if dx * dx + dy * dy > radius * radius {
                continue;
            }
            let p = Cell(ideal.0 + dx, ideal.1 + dy);
            if p == ideal
                || !t.map.atlas.inside(p)
                || !t.map.in_playfield(p)
                || !t.map.walk(p)
                || t.map.obstruction(p)
                || occupied(p)
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            {
                continue;
            }
            let height = t.map.elevation(p).map(i32::from).unwrap_or(ideal_height);
            if (height - ideal_height).abs() > dx.abs().max(dy.abs()) {
                continue;
            }
            let cost = ideal.d(p).isqrt() * 16 + elevation_score(t, p, toward_height);
            let key = (cost, ideal.d(p), p);
            if key < best {
                best = key;
            }
        }
    }
    best.2
}
pub(crate) fn defense_line(t: &Turn, enemy: Cell) -> Cell {
    let home = t.w.home;
    let factory =
        t.w.bases
            .iter()
            .filter(|u| t.book.kind(u.code) == Kind::Factory)
            .min_by_key(|u| u.pos.d(home))
            .map_or(home, |u| u.pos);
    let dock =
        t.w.bases
            .iter()
            .filter(|u| t.book.kind(u.code) == Kind::Refinery && u.pos.d(factory) <= 256)
            .min_by_key(|u| u.pos.d(factory))
            .map_or(home, |u| u.pos);
    let anchor = Cell((factory.0 + dock.0) / 2, (factory.1 + dock.1) / 2);
    let towards = Cell((enemy.0 - anchor.0).signum(), (enemy.1 - anchor.1).signum());
    for len in [5, 4, 6, 3, 2] {
        let p = Cell(anchor.0 + towards.0 * len, anchor.1 + towards.1 * len);
        if t.map.walk(p)
            && t.map.atlas.inside(p)
            && !t.w.bases.iter().any(|b| b.pos.d(p) < 6)
            && !t.intel.knowledge.avoid(anchor, p)
        {
            return high_ground_post(t, p, enemy, 6);
        }
    }
    high_ground_post(t, t.w.rally, enemy, 6)
}
fn assets(t: &Turn) -> Vec<Cell> {
    let mut sites = vec![t.w.home];
    sites.extend(
        t.w.bases
            .iter()
            .filter(|b| {
                matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Factory | Kind::Refinery | Kind::Power | Kind::Lab
                ) || TECH.contains(&b.code)
            })
            .take(48)
            .map(|b| b.pos),
    );
    sites.extend(
        t.w.units
            .iter()
            .filter(|u| t.book.has_role(u.code, UnitRole::Miner))
            .take(16)
            .map(|u| u.pos),
    );
    sites
}

enum Sortie {
    Intercept,
    Raid,
    Pursuit,
}

// Select by time to inflict useful damage, then preserve an assignment if
// the current front is still close. Never commit a unit unable to hit the target.
fn send(
    t: &Turn,
    members: &[Member],
    orders: &mut BTreeMap<Actor, Assignment>,
    sortie: Sortie,
    enemy: Target,
    count: usize,
    previous: &BTreeMap<Actor, Route>,
) {
    let goal = lead(t, enemy);
    let role = match sortie {
        Sortie::Intercept => Role::Intercept,
        Sortie::Raid | Sortie::Pursuit => Role::Raid,
    };
    let mut available = members
        .iter()
        .filter_map(|m| {
            if orders.contains_key(&m.id) || m.s.speed <= 0 {
                return None;
            }
            let hit = m.s.hit(&enemy.stats);
            if hit.damage <= 0 || hit.reload <= 0 || t.intel.knowledge.avoid(m.u.pos, goal) {
                return None;
            }
            let dist = point(m.u.pos).distance(point(goal));
            let eta = (dist - hit.range).max(0) / m.s.speed.max(1);
            match sortie {
                Sortie::Intercept if eta > 560 => return None,
                Sortie::Raid if !m.core() || eta > 360 => return None,
                // Once the seat is empty there is no departure deadline
                // or need to keep infantry attached to its assault column.
                _ => {}
            }
            let shots = i64::from(hit.burst.max(1));
            let cycle = i64::from(hit.reload.max(1)) + (shots - 1) * 4;
            let hp = i64::from(enemy.stats.hp(enemy.object).max(1));
            let volley = i64::from(hit.damage) * shots;
            let kill = (hp * cycle / volley.max(1)).clamp(0, 600);
            let bonus = ((600 - kill) * 120 / 600) as i32;
            let old = previous
                .get(&m.id)
                .is_some_and(|r| r.mission.role == role && r.mission.goal.d(goal) <= 36);
            let score =
                eta - bonus - i32::from(old) * 48 + i32::from(m.u.hp.is_some_and(|p| p < 45)) * 75;
            Some((score, m.id))
        })
        .collect::<Vec<_>>();
    available.sort_unstable();
    for (column, (_, id)) in available.into_iter().take(count).enumerate() {
        orders.insert(
            id,
            Assignment {
                focus: Some(enemy.center()),
                ..Assignment::new(role, goal, column, 0)
            },
        );
    }
}
// A second Allied factory can precede a visible lab. This is a soft
// warning, scoped to one owner. We never infer a unit from a prerequisite.
fn siege_risk(t: &Turn) -> bool {
    let mut works = BTreeMap::new();
    for c in &t.intel.knowledge.contacts {
        if !c.fixed || c.quality < 45 || c.owner.is_empty() {
            continue;
        }
        if t.book.get(&c.code, &c.category, 0, None).factory.is_empty() {
            continue;
        }
        let count = works.entry(&c.owner).or_insert(0);
        *count += 1;
        if *count >= 2 {
            return true;
        }
    }
    false
}

fn nearby_value(t: &Turn, at: Cell) -> (i32, usize) {
    let mut defense = 0;
    let mut escorts = 0;
    for e in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.danger > 0)
        .take(128)
    {
        let r = (e.stats.primary.range.max(e.stats.secondary.range) / SCALE + 2).clamp(6, 16);
        if at.d(e.center()) > r * r {
            continue;
        }
        let health = e.object.hp.unwrap_or(100).clamp(20, 100);
        let strength = crate::valuation::strength(e.stats, health).clamp(150, 6500);
        defense += strength + if e.stats.building { 500 } else { 0 };
        escorts += 1;
    }
    (defense, escorts)
}

fn swipe<'a>(t: &Turn<'_, 'a>, objective: Cell, cleanup: bool) -> Option<Target<'a>> {
    t.intel
        .targets
        .iter()
        .filter(|e| {
            e.enemy
                && (cleanup || e.center().d(objective) > 100 && e.center().d(t.w.home) > 144)
                && !e.stats.air
                && !e.stats.naval
                && (cleanup || e.stats.building || e.object.category == "vehicle" || e.miner)
        })
        .take(64)
        .filter_map(|&e| {
            let p = e.center();
            let (strength, count) = nearby_value(t, p);
            if count > 1 || strength > 2000 || t.intel.knowledge.avoid(t.w.home, p) {
                return None;
            }
            let payoff = if e.miner {
                4200
            } else if t.book.kind(e.object.code) == Kind::Oil
                || t.book.kind(e.object.code) == Kind::Refinery
            {
                3900
            } else if e.stats.building {
                1900
            } else {
                1200
            };
            // The force clearing a seat is already deployed. Its travel
            // estimate is relative to the objective, not the distant yard.
            let from = if cleanup { objective } else { t.w.home };
            let weight =
                payoff + e.priority().min(5200) / 2 - strength / 2 - p.d(from).isqrt() * 20;
            (cleanup || weight > 0).then_some((weight, e))
        })
        .max_by_key(|(v, e)| (*v, Reverse(e.center())))
        .map(|a| a.1)
}

fn slot(t: &Turn, o: Assignment) -> Cell {
    if let Some(p) = o.station {
        return p;
    }
    let p = o.goal;
    if !t.policy.knobs.on("formation")
        || o.column == 0
        || matches!(o.role, Role::Scout | Role::Sweep)
    {
        return p;
    }
    let home = t.w.home;
    let offset = ((o.column / 5) % 4) as i32;
    let dx = (p.0 - home.0).signum();
    let dy = (p.1 - home.1).signum();
    let row = Cell(p.0 - offset * dx, p.1 - offset * dy);
    let q = t.map.slot(home, row, o.column);
    if t.map.atlas.inside(q) && t.map.walk(q) && !t.w.bases.iter().any(|b| b.pos.d(q) < 4) {
        q
    } else {
        p
    }
}
fn priority_of_role(role: Role) -> u8 {
    match role {
        Role::Intercept => 166,
        Role::Withdraw => 160,
        Role::Scout => 127,
        Role::Raid => 124,
        Role::Advance => 115,
        Role::Sweep => 110,
        Role::Cover | Role::Rally => 103,
        Role::Patrol => 118,
        Role::Blockade => 121,
    }
}

impl Commander {
    pub fn groups(&self) -> Value {
        self.roster.report()
    }
    pub fn assigned(&self, id: Actor) -> bool {
        self.stable.contains_key(&id)
    }
    fn progress(&mut self, t: &Turn, a: &mut Activity) {
        let now = t.w.frame;
        self.retry.retain(|_, until| *until > now);
        self.routes.retain(|&id, r| {
            let Some(u) = t.ids.get(id) else {
                return false;
            };
            // The mission can survive an interchangeable group slot, but
            // the old individual's command may not suppress today's march.
            if a.occupied.contains(&id) || t.ids.slot_only(id) {
                return false;
            }
            let d = u.pos.d(r.mission.goal);
            if d < r.closest || u.pos.d(slot(t, r.mission)) <= 4 {
                r.progress = now;
                r.closest = d;
            }
            let exploration = matches!(r.mission.role, Role::Scout | Role::Sweep);
            if exploration && (d <= 4 || t.map.visible(r.mission.goal)) {
                // A goal at the edge of the sight says nothing about its far side.
                if r.mission.role == Role::Scout && d <= 16 {
                    self.vain.push(r.mission.goal);
                }
                a.events.push("front_survey_reached");
                self.retry.insert(r.mission.goal, now.saturating_add(384));
                return false;
            }
            if now.saturating_sub(r.progress) >= 192 {
                if exploration {
                    if r.mission.role == Role::Scout {
                        self.vain.push(r.mission.goal);
                    }
                    self.retry.insert(r.mission.goal, now.saturating_add(768));
                    self.next_survey = now;
                }
                a.events.push("front_stalled");
                return false;
            }
            true
        });
    }

    fn survey(&mut self, t: &Turn) {
        let g = t.map;
        let w = t.w;
        self.surveys.retain(|&p| {
            !self.retry.contains_key(&p)
                && !g.visible(p)
                && g.age(p, w.frame).is_none_or(|dt| dt > 448)
        });
        if self.next_survey > w.frame
            && (self.surveys.len() >= 3 || self.next_survey - w.frame > 160)
        {
            return;
        }
        self.next_survey = w.frame.saturating_add(224);
        let mut points = Vec::new();
        let mut offer = |p: Cell, base: i32| {
            if !g.surveyable(p)
                || g.visible(p)
                || self.retry.contains_key(&p)
                || !g.walk(p) && g.has_terrain()
                || p.d(w.home) < 64
                || t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
            {
                return;
            }
            let age = g.age(p, w.frame);
            if age.is_some_and(|x| x < 448) {
                return;
            }
            let priority =
                base + age.map_or(3900, |dt| dt.min(3000) as i32) - p.d(w.home).isqrt() * 10;
            points.push((Reverse(priority), p));
        };
        for p in g.atlas.starts.iter().chain(&g.atlas.objectives).take(96) {
            offer(*p, 2400);
        }
        if let Some(approach) = t.intel.knowledge.provenance.scout {
            offer(approach, 5400);
        }
        for (_, p) in g.atlas.sites.iter().take(128) {
            offer(*p, 1850);
        }
        for f in g.atlas.fields.iter().take(128) {
            offer(f.pos, 1400);
        }
        for c in t
            .intel
            .knowledge
            .contacts
            .iter()
            .filter(|c| c.fixed)
            .take(64)
        {
            offer(c.cell, 3300);
        }
        if let Some(dest) = t.intel.directive.objective {
            offer(dest, 1200)
        }
        // Explore past the visible frontier. A static snapshot may suggest
        // geometry but never whether a cell is occupied.
        for &p in g
            .front
            .iter()
            .step_by((g.front.len() / 128).max(1))
            .take(128)
        {
            // The unexplored side can face home after two scouts pass a gap.
            // Cast a short ray into it, stopping before the map's hidden rim.
            for (dx, dy) in [(0, 1), (0, -1), (1, 0), (-1, 0)] {
                let q = (1..=4)
                    .map(|n| Cell(p.0 + n * dx, p.1 + n * dy))
                    .take_while(|&q| {
                        !g.has_observed_terrain(q)
                            && g.surveyable(q)
                            && (!g.has_terrain() || g.walk(q))
                    })
                    .last();
                if let Some(q) = q {
                    offer(q, 900 + g.blank(q, 3) as i32 * 10);
                }
            }
        }
        if g.has_terrain() {
            let shift = ((w.frame / 640) % 5) as i32;
            for x in (3 + shift..512).step_by(10) {
                for y in (6 - shift..512).step_by(10) {
                    let p = Cell(x, y);
                    if g.walk(p) {
                        offer(p, 380);
                    }
                }
            }
        }
        points.sort_unstable();
        for (_, p) in points {
            if self.surveys.len() >= 8 {
                break;
            }
            if self.surveys.iter().all(|q| p.d(*q) >= 144) {
                self.surveys.push(p);
            }
        }
    }

    fn cleared(&self, t: &Turn, objective: Cell, alert: bool) -> bool {
        !alert
            && self
                .last_contact
                .is_some_and(|at| t.w.frame.saturating_sub(at) > 448)
            && t.intel.directive.operation.target_owner().is_none()
            && t.map.visible(objective)
    }

    fn mission(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        troops: &[Member],
        objective: Cell,
        hubs: &[response::Hub],
    ) {
        let w = t.w;
        let now = w.frame;
        let d = &t.intel.directive;
        let mut free = troops
            .iter()
            .copied()
            .filter(|m| !a.assignments.contains_key(&m.id))
            .collect::<Vec<_>>();
        let home = defense_line(t, objective);
        // Losing the yard can end construction without ending production.
        // A funded factory still has time to reinforce and rebuild the army.
        let last_force = d.phase == Phase::Finish
            && (w.count_codes(t.book.codes_of_kind(Kind::Factory)) == 0
                || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
                    && w.count_codes(t.book.codes_of_role(UnitRole::Miner)) == 0
                    && w.cash.is_some_and(|x| x < d.operation.unit_price()));
        // A fallback location still carries a muster requirement even after
        // the enemy base is gone. Let the existing columns search for survivors.
        let alert = a.rear_alarm.is_some() || self.stats.threats > 0;
        let cleared = self.cleared(t, objective, alert);
        if d.operation.required > 0 && !last_force && !d.trade.active() && !cleared {
            self.expedition(t, a, free, hubs, home);
            return;
        }
        let mut core = free.iter().filter(|m| m.core()).count();
        // Reserve only the uncovered response. Choose the closest local
        // responders, leaving a mobile patrol between separated clusters.
        let warning = self
            .last_siege
            .is_some_and(|f| now.saturating_sub(f) < 1200);
        let max_guards = if alert {
            (free.len() / 2).max(1)
        } else if d.phase == Phase::Finish {
            0
        } else {
            free.len() / 4
        };
        let mut committed = 0;
        for hub in hubs.iter().take(5).filter(|_| !t.policy.knobs.on("squads")) {
            let urgency = hub.value.saturating_sub(hub.support);
            let nearby = troops
                .iter()
                .filter(|m| {
                    m.u.pos.d(hub.pos) < 196
                        && a.assignments
                            .get(&m.id)
                            .is_some_and(|o| o.role == Role::Intercept)
                })
                .count();
            if committed >= max_guards || urgency < 1500 || nearby > 0 {
                continue;
            }
            let need = if urgency > 5000 && (warning || alert) {
                2
            } else {
                1
            };
            let post = if hub.pos.d(w.home) < 100 {
                home
            } else {
                hub.pos
            };
            for _ in 0..need {
                if committed >= max_guards {
                    break;
                }
                let Some(index) = free
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| m.s.primary.ground && m.s.primary.base > 0)
                    .min_by_key(|(_, m)| {
                        (
                            m.u.pos.d(post).isqrt() + if m.core() && core <= 4 { 15 } else { 0 }
                                - if self
                                    .stable
                                    .get(&m.id)
                                    .is_some_and(|r| r.0 == Role::Cover && r.2.d(post) < 36)
                                {
                                    9
                                } else {
                                    0
                                },
                            m.id,
                        )
                    })
                    .map(|(i, _)| i)
                else {
                    break;
                };
                let guard = free.remove(index);
                core = core.saturating_sub(usize::from(guard.core()));
                a.assignments
                    .insert(guard.id, Assignment::new(Role::Cover, post, committed, 0));
                committed += 1;
            }
        }
        self.deploy_columns(t, a, free, objective, hubs, home);
    }

    fn posts(
        &mut self,
        t: &Turn,
        a: &Activity,
        objective: Cell,
        home: Cell,
        hubs: &[response::Hub],
        fronts: usize,
    ) -> Vec<(Cell, Cell)> {
        let mut result = Vec::new();
        let now = t.w.frame;
        for i in 0..fronts {
            let lane = self.network.lanes.get(i);
            let local = lane.map_or(home, |l| l.home_edge(13));
            let root = self.origins.main.unwrap_or(home);
            let fallback = Cell(
                (objective.0 * 2 + root.0) / 3,
                (objective.1 * 2 + root.1) / 3,
            );
            let shift = (((now / 280 + i as u32) % 3) * 3) as i32;
            let mut post = lane.map_or(fallback, |l| l.outside(objective, 15 + shift));
            let development = &t.intel.directive.development;
            if i == 0
                && development.goal == Some(ares_strategy::outlook::Goal::Contain)
                && let Some(p) = development.post
                && p.d(objective) > 169
                && p.d(home) > 144
                && !t.intel.knowledge.avoid(post, p)
            {
                post = p;
            } else if let Some(p) = a.outlook.blockade
                && !t.map.visible(p)
                && p.d(post) <= 196
                && p.d(objective) > 169
                && !t.intel.knowledge.avoid(post, p)
            {
                post = p;
            }
            for r in [18, 21, 25] {
                if nearby_value(t, post).0 <= 1200
                    && !t.intel.knowledge.hazards.iter().any(|h| h.contains(post))
                {
                    break;
                }
                post = lane.map_or(local, |l| l.outside(objective, r));
            }
            let corridor = if hubs.len() > 1 {
                let second = hubs[1 + (i % (hubs.len() - 1))].pos;
                let from = hubs[0].pos;
                let gap = (from.d(second).isqrt() / 3).clamp(3, 14);
                Cell(
                    second.0 + (from.0 - second.0).signum() * gap,
                    second.1 + (from.1 - second.1).signum() * gap,
                )
            } else {
                a.expansion
                    .or(a.outlook.support)
                    .or(a.outlook.frontier)
                    .filter(|p| p.d(t.w.home) < 1024 && p.d(t.w.home) > 121)
                    .unwrap_or(local)
            };
            let old = self.patrol.entry(i).or_insert((local, now));
            let urgent = a
                .rear_alarm
                .or(a.bridgehead)
                .filter(|p| p.d(t.w.home) <= 3600);
            if let Some(at) = urgent {
                *old = (at, now)
            } else if now.saturating_sub(old.1) >= 400 {
                let end = if old.0.d(corridor) > 25 {
                    corridor
                } else {
                    local
                };
                *old = (
                    if t.map.atlas.inside(end) && (t.map.walk(end) || !t.map.has_terrain()) {
                        end
                    } else {
                        home
                    },
                    now,
                )
            }
            result.push((post, old.0));
        }
        result
    }
    /// Every task of a match takes its number and its claims from one desk.
    pub fn share(&mut self, desk: &std::rc::Rc<std::cell::RefCell<ares_tasks::Desk>>) {
        if !std::rc::Rc::ptr_eq(desk, &self.custody.desk) {
            self.custody.desk = std::rc::Rc::clone(desk);
        }
    }

    pub fn plan(&mut self, t: &Turn, a: &mut Activity) {
        self.leash.clear();
        let w = t.w;
        self.stats = StatsReport::default();
        self.next.clear();
        self.progress(t, a);
        let d = &t.intel.directive;
        let base = d.home.unwrap_or(w.home);
        let anchor = t
            .intel
            .knowledge
            .primary()
            .and_then(|p| p.capital)
            .or(t.map.atlas.opposite)
            .or(d.objective)
            .unwrap_or(w.rally);
        let goal = d.operation.goal.or(d.objective).unwrap_or(anchor);
        let objective = if goal.d(base) < 144 && anchor.d(base) > 256 {
            anchor
        } else {
            goal
        };
        self.stats.objective = Some(objective);
        if t.policy.knobs.on("lanes") {
            let origin = self.origins.refresh(t, anchor);
            let rim = crate::navigation::corridors::Perimeter::observe(t, anchor);
            self.stats.replanned = if t.policy.knobs.on("live-lanes") {
                self.network.refresh(t.map, origin, anchor, w.frame, rim)
            } else {
                self.network.update(t.map, origin, anchor, w.frame, rim)
            };
            if self.stats.replanned {
                self.waves.clear();
                self.patrol.clear();
                self.chokes.clear();
                self.stable.retain(|_, r| r.1 >= expedition::ESCORT);
            }
        }
        self.stats.lanes = self.network.lanes.len();
        let field = t
            .intel
            .knowledge
            .primary()
            .map_or(0, |p| p.field.clamp(0, 200000) as i32);
        self.peak = field.max(self.peak * 997 / 1000);
        if t.intel
            .targets
            .iter()
            .any(|e| e.enemy && building(e.object))
        {
            self.last_contact = Some(w.frame)
        }
        if siege_risk(t)
            || t.intel.targets.iter().any(|e| {
                e.enemy
                    && (e.stats.primary.range >= 10 * SCALE
                        || e.stats.secondary.range >= 10 * SCALE
                        || e.stats.primary.spawner
                        || e.stats.secondary.spawner)
            })
        {
            self.last_siege = Some(w.frame)
        }
        let members = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &u)| {
                if !a.free_for_front(id)
                    || !combatant(t.book, u.code)
                    || u.code == knowledge::DRONE_CODE && !t.policy.knobs.on("scouting")
                    || !u.can("march")
                    || text(u.raw, "mode") == "repair"
                    || !w.view["exploredTerrain"].is_array()
                    || t.book.yard_for(u.code).is_some()
                {
                    return None;
                }
                let s = a.unit_profile(t, id, u);
                if s.speed <= 0
                    || s.aircraft
                    || s.air
                    || s.naval
                    || s.spy
                    || s.engineer
                    || s.building
                {
                    return None;
                }
                Some(Member { id, u, s })
            })
            .take(384);
        let (drones, mut members): (Vec<_>, Vec<_>) =
            members.partition(|m| m.u.code == knowledge::DRONE_CODE);
        let air_scouts = t
            .ids
            .units
            .iter()
            .filter_map(|(&id, &u)| {
                let s = a.unit_profile(t, id, u);
                if !(s.air || s.aircraft)
                    || !a.free_for_front(id)
                    || !u.can("march")
                    || scouting::score(t, u.code, u.category).is_none()
                {
                    return None;
                }
                Some(Member { id, u, s })
            })
            .take(32)
            .collect::<Vec<_>>();
        self.hold(t, a, &mut members);
        self.guard_field(t, a, &mut members);
        let sheltered = self.shelter(t, a, &mut members);

        if let Some(def) = d.operation.rush_defense
            && t.policy.knobs.get(crate::params::P::FrontsRushDefense) != 0
        {
            self.second.cancel(a);
            let regular = members.len();
            members.extend(drones);
            members.extend(air_scouts);
            self.scout(t, &members, a);
            members.truncate(regular);
            self.defend_rush(t, a, &members, def);
            a.assignments.extend(sheltered);
            formation::place(self, t, &members, &mut a.assignments, def.toward);
            self.finish_plan(t, a);
            return;
        }
        self.stats.seat = t.map.atlas.opposite.map(|p| (p, t.map.atlas.leads.len()));
        self.alarm(t, a, &mut members);
        // Soldiers who would march into a radiation field guard the yard.
        let (parked, rest) = members
            .into_iter()
            .partition::<Vec<_>, _>(|m| eruption::deterred(t, m.u.code));
        members = rest;
        for (i, m) in parked.iter().enumerate() {
            a.assignments
                .entry(m.id)
                .or_insert_with(|| Assignment::new(Role::Cover, w.home, i, 0));
        }
        let mut returning = Vec::new();
        if d.operation.required > 0 {
            // Settle the previous disengagement before reserving patrols,
            // escorts, and responders. Overwriting their orders *after*
            // the strength gate would leave the attack underfunded.
            self.retreat.apply(t, &members, a, &self.hard_trade);
            members.retain(|m| {
                if self.retreat.reserved(m.id) {
                    returning.push(*m);
                    false
                } else {
                    true
                }
            });
        }
        // One pool. Safety and retreats preempt, then committed escorts,
        // before optional columns, scouts, patrols or the main expedition.
        self.glance(t, a, &mut members);
        self.reserve_field(t, a, &mut members);
        let closed = self.close_ranks(t, a, &mut members);
        self.flank(t, a, &mut members);
        self.wave(t, a, &mut members);
        self.survey(t);
        let hubs = response::districts(t, a);
        self.stats.hubs = hubs.iter().map(|h| (h.pos, h.value, h.support)).collect();
        if t.policy.knobs.on("squads") {
            self.roster.reserve(t, &members, a);
        }
        // A base trade only commits the force already near the selected
        // objective. Home defenders and urgent local tasks retain ownership.
        if d.trade.active()
            && let Some(p) = d.trade.goal
        {
            let mut next = 0;
            for m in &members {
                if !d.trade.force.contains(&m.id) || a.assignments.contains_key(&m.id) {
                    continue;
                }
                let mut attack = Assignment::new(Role::Advance, p, next, 0);
                attack.focus = Some(p);
                a.assignments.insert(m.id, attack);
                next += 1;
            }
            if next > 0 {
                a.events.push("base_trade_committed");
            }
        }
        let intercepts = t
            .policy
            .knobs
            .get(crate::params::P::FrontsAssaultIntercepts)
            != 0
            || !d.operation.assault
            || d.operation.recall
            || a.rear_alarm.is_some()
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && !e.stats.building && e.center().d(w.home) <= 15 * 15);
        self.stats.threats = if intercepts {
            response::needed(t, a, &members, &self.routes)
        } else {
            0
        };
        reinforcements::deploy(t, &members, a);
        let regular = members.len();
        members.extend(drones);
        members.extend(air_scouts);
        self.scout(t, &members, a);
        // Unleased drones and air scouts never count as line armor.
        members.truncate(regular);
        self.mission(t, a, &members, objective, &hubs);
        self.divide(t, a, &members, &hubs);
        if d.operation.engaged && self.first_contact.is_none() {
            self.first_contact = Some((w.frame, self.stats.spread, self.stats.in_reach));
            self.first_contact_power = Some((self.stats.strength, self.stats.resistance));
        }
        if t.policy.knobs.on("squads") {
            self.roster.plan(t, &members, a);
        } else {
            self.cohesion(t, &members, a);
        }
        if d.operation.required == 0 {
            self.retreat.apply(t, &members, a, &self.hard_trade);
        } else if !returning.is_empty() {
            members.extend(returning);
            members.sort_unstable_by_key(|m| m.id);
        }
        a.assignments.extend(sheltered);
        if d.operation.required > 0 {
            self.stats.advance = a.assignments.values().any(|o| o.role == Role::Advance);
        }
        members.extend(closed);
        members.sort_unstable_by_key(|m| m.id);
        let front = self.ranks.front().map(|f| f.0);
        line::assign(t, &members, a, &mut self.standoff, front);
        members.extend(parked);
        members.sort_unstable_by_key(|m| m.id);
        formation::place(self, t, &members, &mut a.assignments, anchor);
        self.finish_plan(t, a);
    }
    fn defend_rush(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        members: &[Member],
        def: crate::operations::RushDefense,
    ) {
        let mut mass = mass::plan(t, members, def);
        if let Some(mass) = &mut mass {
            self.leash = std::mem::take(&mut mass.beyond);
        }
        let mut column = 0;
        for m in members {
            if a.assignments
                .get(&m.id)
                .is_some_and(|o| o.role == Role::Scout)
            {
                continue;
            }
            let mut order = Assignment::new(Role::Intercept, def.anchor, column, 0);
            order.group = Some(1);
            order.focus = def.focus;
            if let Some(mass) = &mass
                && let Some(&p) = mass.stations.get(&m.id)
            {
                order.group = None;
                order.goal = p;
                order.station = Some(p);
                order.focus = mass.charge.or(def.focus);
            }
            a.assignments.insert(m.id, order);
            column += 1;
        }
        if mass.is_some_and(|m| m.charge.is_some()) {
            a.events.push("rush_charge");
        }
        self.stats.objective = Some(def.anchor);
        a.events.push("rush_defense");
    }
    fn finish_plan(&mut self, t: &Turn, a: &Activity) {
        self.enlist(t, a);
        let w = t.w;
        self.stable.retain(|id, _| t.ids.get(*id).is_some());
        self.paced
            .retain(|id, at| t.ids.get(*id).is_some() && w.frame.saturating_sub(*at) <= 256);
        self.hard_trade = a
            .assignments
            .iter()
            .filter(|(_, o)| o.hard_trade)
            .map(|(&id, _)| id)
            .collect();
        for (&id, &o) in &a.assignments {
            let since = self
                .stable
                .get(&id)
                .filter(|r| r.0 == o.role && r.1 == o.lane)
                .map_or(w.frame, |r| r.3);
            self.stable.insert(id, (o.role, o.lane, o.goal, since));
        }
    }
    fn cohesion(&self, t: &Turn, members: &[Member], a: &mut Activity) {
        if !t.policy.knobs.on("formation") {
            return;
        }
        let mut groups: BTreeMap<(Role, usize), Vec<Member>> = BTreeMap::new();
        for &m in members {
            if let Some(o) = a.assignments.get(&m.id)
                && matches!(o.role, Role::Advance | Role::Blockade)
            {
                groups.entry((o.role, o.lane)).or_default().push(m)
            }
        }
        for group in groups.values().filter(|g| g.len() >= 3) {
            let center = formation::center(group);
            let slow = group
                .iter()
                .filter(|m| m.core())
                .map(|m| m.s.speed)
                .min()
                .unwrap_or(10)
                .max(1);
            let limit = (slow * 72 / SCALE).clamp(3, 7);
            let to = a.assignments[&group[0].id].goal;
            let leader = point(center).distance(point(to));
            let (_, spread, soon) = formation::fit(group, to);
            if soon * 2 >= group.len() || leader < 7 * SCALE {
                continue;
            }
            let joint = spread > 8 && leader > 15 * SCALE;
            let dx = (to.0 - center.0).signum();
            let dy = (to.1 - center.1).signum();
            for m in group {
                let d = point(m.u.pos).distance(point(to));
                let ahead = d + limit * SCALE < leader;
                if (joint || ahead)
                    && self
                        .stable
                        .get(&m.id)
                        .is_none_or(|r| t.w.frame.saturating_sub(r.3) < 1024)
                {
                    let pos = Cell(center.0 + dx * 2, center.1 + dy * 2);
                    let goal = if t.map.walk(pos) { pos } else { center };
                    let o = a.assignments.get_mut(&m.id).unwrap();
                    o.station = Some(t.map.slot(t.w.home, goal, o.column));
                    a.events.push("front_cohesion");
                }
            }
        }
    }

    pub fn march<'a>(&mut self, t: &Turn<'_, 'a>, a: &Activity, out: &mut Plan<'a>) {
        let w = t.w;
        let pace_cells = t.policy.knobs.get(crate::params::P::FrontsPaceCells).max(0);
        let mut front: BTreeMap<(Cell, usize), (i32, i32)> = BTreeMap::new();
        if pace_cells > 0 {
            for (&id, &o) in &a.assignments {
                if o.role != Role::Advance || a.occupied.contains(&id) {
                    continue;
                }
                let Some(u) = t.ids.get(id) else { continue };
                let s = t.book.profile(u);
                if s.speed <= 0 {
                    continue;
                }
                let away = u.pos.d(o.goal).isqrt();
                let entry = front.entry((o.goal, o.lane)).or_insert((away, away));
                entry.0 = entry.0.min(away);
                if away <= entry.0 + pace_cells {
                    let reach = s.primary.range.max(s.secondary.range);
                    let eta =
                        (point(u.pos).distance(point(o.goal)) - reach).max(0) / s.speed.max(1);
                    let slow = front.entry((o.goal, o.lane)).or_insert((away, away));
                    if eta > slow.1 || slow.0 == away && slow.1 == away {
                        // track slowest eta in value.1; value.0 remains front distance
                        if slow.0 == away && slow.1 == away {
                            slow.1 = eta;
                        }
                    }
                }
            }
            // Recompute slowest eta properly within the front cluster.
            for key in front.keys().copied().collect::<Vec<_>>() {
                let lead = front[&key].0;
                let mut slow = (lead, 0);
                for (&id, &o) in &a.assignments {
                    if o.role != Role::Advance
                        || (o.goal, o.lane) != key
                        || a.occupied.contains(&id)
                    {
                        continue;
                    }
                    let Some(u) = t.ids.get(id) else { continue };
                    let s = t.book.profile(u);
                    if s.speed <= 0 || u.pos.d(o.goal).isqrt() > lead + pace_cells {
                        continue;
                    }
                    let reach = s.primary.range.max(s.secondary.range);
                    let eta =
                        (point(u.pos).distance(point(o.goal)) - reach).max(0) / s.speed.max(1);
                    if eta > slow.1 {
                        slow.1 = eta;
                        slow.0 = u.pos.d(o.goal).isqrt();
                    }
                }
                front.insert(key, slow);
            }
        }
        let mut todo = Vec::new();
        for (&id, &o) in &a.assignments {
            if a.occupied.contains(&id) {
                continue;
            }
            if self.shooting.contains(&id) {
                continue;
            }
            let Some(u) = t.ids.get(id) else { continue };
            if self.glance.duty(id) && o.role == Role::Scout {
                if self.glance.due(w.frame, u.pos) {
                    todo.push((
                        priority_of_role(o.role),
                        0,
                        id,
                        Intent::Route(u, o.goal, false),
                        o,
                    ));
                }
                continue;
            }
            let target = slot(t, o);
            let distance = u.pos.d(target);
            let hold = matches!(
                o.role,
                Role::Cover | Role::Rally | Role::Patrol | Role::Blockade
            );
            let prior = self.routes.get(&id);
            let changed = prior.is_none_or(|r| {
                r.mission.role != o.role
                    || r.mission.lane != o.lane
                    || r.mission.goal.d(o.goal) > 16
                    || r.mission
                        .station
                        .zip(o.station)
                        .is_some_and(|(x, y)| x.d(y) > 9)
            });
            if distance <= if o.station.is_some() { 1 } else { 4 } {
                if hold
                    && changed
                    && u.can("guard")
                    && prior.is_some_and(|r| r.mission.role != o.role)
                {
                    todo.push((95, 0, id, Intent::Stance(u, "guard"), o))
                }
                continue;
            }
            // The terrain router often replaces a long move with one or
            // two cells before a corner. Reissue after actually reaching it.
            let delay = if prior.is_some_and(|r| r.next.is_some_and(|p| p.d(u.pos) <= 1)) {
                16
            } else if o.role == Role::Intercept {
                48
            } else {
                96
            };
            if !changed && prior.is_some_and(|r| w.frame.saturating_sub(r.sent) < delay) {
                continue;
            }
            if pace_cells > 0
                && o.role == Role::Advance
                && let Some(&(slow_away, slow_eta)) = front.get(&(o.goal, o.lane))
                && prior.is_some_and(|r| r.mission.role == Role::Advance)
            {
                let away = u.pos.d(o.goal).isqrt();
                if slow_eta > 0
                    && away + 8 < slow_away
                    && away <= front.get(&(o.goal, o.lane)).map_or(away, |v| v.0) + pace_cells
                    && self
                        .paced
                        .get(&id)
                        .is_none_or(|at| w.frame.saturating_sub(*at) >= 32)
                    && u.can("stop")
                {
                    self.paced.insert(id, w.frame);
                    todo.push((150, 0, id, Intent::Stance(u, "stop"), o));
                    continue;
                }
            }
            if self.continuity.continues(id) {
                continue;
            }
            let mut at = if o.role == Role::Withdraw {
                target
            } else {
                t.intel.directive.operation.waypoint(o.lane, u.pos, target)
            };
            if let Some(lane) = self.origins.lane(&self.network, u.pos, o.lane)
                && !self.retreat.active(id)
                && (matches!(o.role, Role::Advance | Role::Blockade | Role::Scout)
                    || o.role == Role::Withdraw && t.intel.directive.operation.required == 0)
            {
                at = lane.leg(u.pos, target);
            }
            if !t.map.atlas.inside(at) {
                continue;
            }
            if !t.map.has_terrain()
                && !t.map.walk(at)
                && !matches!(o.role, Role::Scout | Role::Sweep)
                && let Some(p) = t.map.frontier(u.pos, at)
                && u.pos.d(p) > 4
            {
                at = p;
            }
            let assault = matches!(o.role, Role::Advance | Role::Intercept | Role::Raid)
                && u.can("attack_march");
            let priority = if a.braced.contains(&id) {
                158
            } else {
                priority_of_role(o.role)
            };
            let elapsed = prior.map_or(10000, |r| w.frame.saturating_sub(r.sent).min(10000));
            todo.push((priority, elapsed, id, Intent::Route(u, at, assault), o))
        }
        todo.sort_by_key(|(p, age, id, _, _)| (Reverse(*p), Reverse(*age), *id));
        for (priority, _, id, cmd, o) in todo.into_iter().take(w.limit.saturating_add(8)) {
            self.next.insert(id, o);
            out.push((priority, cmd));
        }
    }
    pub fn submitted(&mut self, t: &Turn, a: &Activity, orders: &[String]) {
        self.retreat.submitted(t, a, orders);
        for s in orders {
            let mut parts = s.split(':');
            if parts.next() != Some("r")
                || !matches!(
                    parts.nth(1),
                    Some("march" | "attack_march" | "march_path" | "attack_march_path" | "guard")
                )
            {
                continue;
            }
            let Some(name) = parts.next() else { continue };
            let Some(&u) = t.w.units.iter().find(|u| u.id == name) else {
                continue;
            };
            let id = t.ids.id(u);
            let Some(&o) = self.next.get(&id) else {
                continue;
            };
            let distance = u.pos.d(o.goal);
            let previous = self
                .routes
                .get(&id)
                .filter(|r| r.mission.goal.d(o.goal) <= 9 && r.mission.role == o.role);
            let progress = previous.map_or(t.w.frame, |r| r.progress);
            let closest = previous.map_or(distance, |r| r.closest.min(distance));
            self.routes.insert(
                id,
                Route {
                    mission: o,
                    next: parts
                        .next()
                        .and_then(|x| x.parse().ok())
                        .zip(parts.next().and_then(|y| y.parse().ok()))
                        .map(|(x, y)| Cell(x, y)),
                    sent: t.w.frame,
                    progress,
                    closest,
                },
            );
            self.stats.sent += 1;
        }
        // A short assembly can interrupt a valid march. Keep provenance
        // only for the actual accepted members of this operation. Rallying
        // alone must never start or extend the lease.
        let op = &t.intel.directive.operation;
        if t.policy.knobs.on("column-memory")
            && op.assault
            && !op.recall
            && let Some(goal) = op.goal
        {
            self.launched.retain(|id, (target, at)| {
                op.advancing
                    && t.w.frame > *at
                    && t.w.frame - *at <= 112
                    && target.d(goal) <= 324
                    && t.ids.get(*id).is_some()
                    && !a.breaking.contains(id)
                    && a.assignments
                        .get(id)
                        .is_some_and(|o| o.awaiting_main() || o.role == Role::Advance)
            });
            for (&id, route) in &self.routes {
                if route.sent == t.w.frame
                    && route.mission.role == Role::Advance
                    && route.mission.goal.d(goal) <= 324
                    && !a.breaking.contains(&id)
                    && a.assignments
                        .get(&id)
                        .is_some_and(|o| o.role == Role::Advance)
                {
                    self.launched.insert(id, (goal, t.w.frame));
                }
            }
        } else {
            self.launched.clear();
        }
        // A covering shot replaces the accepted march in the engine. Release
        // the 96-frame deduplication only for the shooters who actually got
        // one, otherwise the whole column may be interrupted by one volley.
        if a.events.contains(&"standoff_cover") {
            for &id in a.breaking_goals.keys() {
                if a.assignments
                    .get(&id)
                    .is_some_and(|o| o.role == Role::Withdraw)
                    && let Some(u) = t.ids.get(id)
                    && t.w.actions(u).any(|o| {
                        matches!(text(o, "kind"), "attack" | "force_attack")
                            && orders.iter().any(|s| s == text(o, "id"))
                    })
                {
                    self.routes.remove(&id);
                }
            }
        }
        for (&id, o) in &a.assignments {
            *self.stats.groups.entry((o.role, o.lane)).or_default() += 1;
            if t.policy.record_economy
                && let Some(u) = t.ids.get(id)
                && self.stats.sample.len() < 128
            {
                let active = self.routes.get(&id).is_some_and(|r| r.sent == t.w.frame);
                self.stats.sample.push(json!([
                    id.0,
                    u.code,
                    u.pos.0,
                    u.pos.1,
                    u.hp,
                    format!("{:?}", o.role),
                    o.lane,
                    o.goal.0,
                    o.goal.1,
                    o.station.map(|p| [p.0, p.1]),
                    active
                ]));
            }
        }
    }
    pub fn diagnostic(&self, show: bool) -> Value {
        let s = &self.stats;
        let mut v = json!({"groups":s.groups.iter().map(|((r,k),n)|(format!("{r:?}"),k,n)).collect::<Vec<_>>(),
            "wave":s.wave,
            "seat":s.seat.map(|(p, n)| (p.0, p.1, n)),
            "second":s.second,"ways":self.second.ways(),
            "hubs":s.hubs.iter().map(|(p,v,d)|(p.0,p.1,v,d)).collect::<Vec<_>>(),
            "threats":s.threats,"sent":s.sent,"kept":s.kept,"power":s.strength,"resistance":s.resistance,
            "gate":s.gate,"objective":s.objective.map(|p|[p.0,p.1]),"advance":s.advance,
            "concentrated":s.mustering,"fire48":s.in_reach,"spread":s.spread,"lanes":s.lanes});
        if s.replanned || show {
            v["origins"] = self.origins.report();
        }
        if s.replanned {
            v["network"] = self.network.diagnostic();
        }
        v["launchSpread"] = self.first_launch.map_or(Value::Null, |x| x.1.into());
        v["launchInReach"] = self.first_launch.map_or(Value::Null, |x| x.2.into());
        v["contactSpread"] = self.first_contact.map_or(Value::Null, |x| x.1.into());
        v["contactInReach"] = self.first_contact.map_or(Value::Null, |x| x.2.into());
        v["launchAt"] = self.first_launch.map_or(Value::Null, |x| x.0.into());
        v["contactAt"] = self.first_contact.map_or(Value::Null, |x| x.0.into());
        v["launchStrength"] = self.first_launch_power.map_or(Value::Null, |x| x.0.into());
        v["launchResistance"] = self.first_launch_power.map_or(Value::Null, |x| x.1.into());
        v["launchColumns"] = self.first_launch_power.map_or(Value::Null, |x| x.2.into());
        v["contactStrength"] = self.first_contact_power.map_or(Value::Null, |x| x.0.into());
        v["contactResistance"] = self.first_contact_power.map_or(Value::Null, |x| x.1.into());
        if show {
            v["units"] = Value::Array(s.sample.clone());
            v["targeting"] = self.targeting.diagnostic();
            v["columns"]=json!(s.wings.iter().map(|g|json!({"pos":g.center.map(|p|[p.0,p.1]),"value":g.value,"core":g.core,"fit":g.fit,"fire48":g.shots,"eta":g.eta,"joint":g.joint,"advance":g.attack,"ready":g.ready})).collect::<Vec<_>>());
        }
        v
    }
}
impl Assignment {
    pub(crate) fn new(role: Role, goal: Cell, column: usize, lane: usize) -> Self {
        Self {
            detachment: None,
            group: None,
            gather: false,
            role,
            goal,
            focus: None,
            hard_trade: false,
            bypass: false,
            column,
            lane,
            station: None,
        }
    }
    pub(crate) fn main_advance(&self) -> bool {
        self.role == Role::Advance && self.detachment.is_none()
    }
    pub(crate) fn escort(&self) -> bool {
        self.lane == expedition::ESCORT && self.role == Role::Patrol
    }
    pub(crate) fn advancing(self) -> bool {
        !self.gather
            && !self.hard_trade
            && !self.bypass
            && matches!(self.role, Role::Intercept | Role::Advance | Role::Sweep)
    }
    pub(crate) fn combat_post(&self) -> Option<Cell> {
        // A rally slot ceases to be the objective once an intercept is released.
        if self.intercept() && self.focus.is_some() && !self.gather {
            None
        } else {
            self.station
        }
    }
    pub fn intercept(&self) -> bool {
        matches!(self.role, Role::Intercept | Role::Raid)
    }
}
#[derive(Default)]
pub struct StatsReport {
    pub replanned: bool,
    pub threats: usize,
    pub lanes: usize,
    pub sent: usize,
    pub advance: bool,
    kept: [usize; 2],
    mustering: usize,
    in_reach: usize,
    spread: i32,
    strength: i32,
    resistance: i32,
    gate: i32,
    objective: Option<Cell>,
    hubs: Vec<(Cell, i32, i32)>,
    groups: BTreeMap<(Role, usize), usize>,
    sample: Vec<Value>,
    wings: Vec<wings::Force>,
    /// Soldiers in the body, own and hostile strength at the wave.
    wave: Option<(usize, i64, i64)>,
    /// Best guess of the rival's seat and the number of open hypotheses.
    seat: Option<(Cell, usize)>,
    /// Kept at home, ready to leave, odds and survivors of a second line.
    second: Option<(usize, usize, u32, i64)>,
}
pub(crate) use scouting::{hunting, request};
