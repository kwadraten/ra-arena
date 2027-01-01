use crate::{
    combat::{Activity, Turn, combatant},
    economy::*,
    execute::{Intent::*, Plan},
    knowledge::{self, CodeSet, TargetValue},
    rules::{Kind, Role as UnitRole},
    world::*,
};
use buro_tasks::{Actor, Desk, Task};
use std::{cell::RefCell, collections::BTreeMap, rc::Rc};
#[cfg(test)]
mod intercept;
mod oil;
pub(crate) use oil::home_oil_opening;
pub(crate) mod survey;

#[derive(Default)]
pub struct Tactics {
    pub desk: Rc<RefCell<Desk>>,
    oil: oil::Claims,
    surveys: survey::Surveys,
    missions: BTreeMap<Actor, Mission>,
    pub last_base: Option<(u32, Cell)>,
    pub captures: u32,
    cooling: BTreeMap<(String, Cell), u32>,
}
struct Mission {
    role: String,
    owner: String,
    actor: Actor,
    task: Task,
    until: u32,
    destination: Cell,
    code: String,
    sent: Option<u32>,
    disguised: bool,
    intercept: bool,
    approach: Option<crate::relay::Course>,
}

/// A walking engineer may already hold an explicit action on a live
/// target when no map rules were supplied. Keep the check actor-specific
/// both on selection and on renewal. Known multi-engineer limits win.
fn may_enter(t: &Turn, u: Object, x: crate::strategic::Target, spy: bool) -> bool {
    if spy {
        return crate::infiltration::walk_in(t, u, x).is_some();
    }
    crate::raiders::enterable(t, x, false)
        || x.stats.capturable
            && t.book.entry_by_offer()
            && x.object.hp != Some(0)
            && t.w
                .actions(u)
                .any(|a| a["kind"] == "capture" && a["target"] == x.object.id)
}

impl Mission {
    fn actor<'a>(&self, t: &Turn<'_, 'a>) -> Option<Object<'a>> {
        t.ids
            .get(self.actor)
            .filter(|u| self.until > t.w.frame && u.code == self.role)
    }

    fn needs_contact(&self, t: &Turn) -> bool {
        self.intercept
            || self.approach.is_some()
            || self.role == knowledge::DRONE_CODE
                && t.policy.mode == crate::options::MatchMode::NavalWar
    }

    /// The target can move and its alias can change between observations.
    fn current<'a>(&self, t: &Turn<'_, 'a>, u: Object) -> Option<Object<'a>> {
        let drone = u.code == knowledge::DRONE_CODE;
        t.w.targets
            .values()
            .copied()
            .filter(|target| {
                target.code == self.code
                    && text(target.raw, "owner") == self.owner
                    && target.pos.d(self.destination) <= if drone { 100 } else { 0 }
                    && (!drone || t.drone_reaches(u, *target))
                    && (!self.intercept || field_target(t, *target))
            })
            .min_by_key(|target| target.pos.d(self.destination))
    }
}

fn field_target(t: &Turn, target: Object) -> bool {
    target.category == "infantry"
        && t.intel
            .by_id(target.id)
            .is_some_and(|e| crate::combat::screening::local_field(t, e))
}

fn explore(w: &World, lane: i32) -> Cell {
    let Cell(x, y) = w.home;
    let Cell(a, b) = w.rally;
    let dx = a - x;
    let dy = b - y;
    let (p, q) = match (w.frame / 640 + lane as u32) % 6 {
        0 => (dx - dy, dy + dx),
        1 => (dx + dy, dy - dx),
        2 => (2 * dx, 2 * dy),
        3 => (-dy, dx),
        4 => (dy, -dx),
        _ => (dx, dy),
    };
    Cell((x + p).clamp(0, 511), (y + q).clamp(0, 511))
}
impl Tactics {
    /// Read a drone's existing job before the specialist planner runs. A
    /// temporarily hidden miner still owns its raider on land.
    pub(crate) fn drone_free_for(&self, t: &Turn, u: Object, foe: Object) -> bool {
        let id = t.ids.id(u);
        let target = text(u.raw, "target");
        if u.code != knowledge::DRONE_CODE
            || !target.is_empty() && target != foe.id && u.pursues(target)
        {
            return false;
        }
        let owner = self.desk.borrow().owner(id);
        let Some(m) = self.missions.get(&id) else {
            return owner.is_none();
        };
        if owner.is_some_and(|task| task != m.task) {
            return false;
        }
        if m.actor(t).is_none() {
            return true;
        }
        owner == Some(m.task)
            && m.needs_contact(t)
            && m.current(t, u)
                .is_none_or(|c| m.intercept && c.id == foe.id)
    }

    pub fn plan_income<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        lift: Option<crate::airsea::outing::OilLift>,
    ) {
        let raid_at = t.policy.knobs.get(crate::params::P::EngineerRaidFrame);
        if raid_at > 0 && t.w.frame >= raid_at as u32 {
            return;
        }
        self.captures += self.oil.plan(t, a, &self.missions, out, lift);
    }
    // Only committed actions start the retry clock. Resolve aliases before dropping this view.
    pub fn submitted(
        &mut self,
        turn: &Turn,
        orders: &[String],
        dispatch: &crate::execute::Dispatch,
    ) {
        self.oil.submitted(turn, orders, dispatch);
        self.surveys.submitted(turn.w.frame, dispatch);
        let w = turn.w;
        for u in &w.units {
            let Some(m) = self.missions.get_mut(&turn.ids.id(*u)) else {
                continue;
            };
            if let Some(course) = &mut m.approach
                && let Some(
                    crate::execute::Issued::March(p, false) | crate::execute::Issued::Move(p),
                ) = dispatch.get(&m.actor)
            {
                course.sent(u.pos, *p, w.frame);
            }
            for a in w.actions(*u) {
                if orders.iter().any(|id| a["id"] == *id) {
                    if a["kind"] == "disguise" {
                        m.disguised = true;
                    } else if matches!(text(a, "kind"), "capture" | "infiltrate" | "attack") {
                        m.sent = Some(w.frame);
                    }
                }
            }
        }
    }
    // Reserve an actor and a destination. Neither action IDs nor aliases outlive this view.
    fn specialist<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        activity: &mut Activity,
        u: Object<'a>,
        out: &mut Plan<'a>,
        roads: &crate::navigation::corridors::Network,
    ) {
        let w = turn.w;
        let map = turn.map;
        let id = turn.ids.id(u);
        let role = u.code;
        let drone = role == knowledge::DRONE_CODE;
        let s = turn.book.profile(u);
        let spy = turn.book.has_role(role, UnitRole::Spy);
        let assault = turn.intel.directive.early_entry(w.frame);
        let raid_at = turn.policy.knobs.get(crate::params::P::EngineerRaidFrame);
        let raid = raid_at > 0 && w.frame >= raid_at as u32;
        let economic_opening = !spy && !drone && w.frame < 3800 && turn.policy.knobs.on("economy");
        let quota = if turn.policy.style == crate::options::Style::Economy
            || w.cash.is_some_and(|v| v < 1600)
        {
            2
        } else {
            1
        };
        let income_claims = w.count_codes(turn.book.codes_of_kind(Kind::Oil))
            + self
                .missions
                .values()
                .filter(|m| {
                    turn.book.kind(&m.code) == Kind::Oil
                        && turn.book.has_role(&m.role, UnitRole::Engineer)
                })
                .count();
        let candidate =
            w.targets
                .values()
                .copied()
                .filter_map(|t| {
                    let stats = turn.book.profile(t);
                    let enemy = w.enemy(t.id);
                    // The dedicated oil planner owns known neutral derricks;
                    // the generic engineer path only covers sites it cannot see.
                    if !spy
                        && !drone
                        && !enemy
                        && turn.book.kind(t.code) == Kind::Oil
                        && turn.policy.knobs.on("oil-race")
                        && turn.policy.knobs.on("economy")
                        && turn
                            .map
                            .atlas
                            .sites
                            .iter()
                            .any(|(k, p)| *p == t.pos && turn.book.kind(k) == Kind::Oil)
                    {
                        return None;
                    }
                    if !spy
                        && !drone
                        && (raid && !enemy
                            || self.oil.resting(t.pos)
                            || activity.assault_sites.contains(&t.pos)
                            || enemy && activity.forward.is_some() && u.pos.d(t.pos) > 256)
                    {
                        return None;
                    }
                    if self
                        .cooling
                        .keys()
                        .any(|(code, pos)| code == t.code && *pos == t.pos)
                    {
                        return None;
                    }
                    let distance = u.pos.d(t.pos).isqrt();
                    if self.missions.iter().any(|(other, m)| {
                        *other != id && m.code == t.code && m.destination == t.pos
                    }) {
                        return None;
                    }
                    if turn
                        .intel
                        .knowledge
                        .hazards
                        .iter()
                        .any(|h| h.contains(t.pos))
                    {
                        return None;
                    }
                    let offered = |kind| {
                        w.actions(u)
                            .any(|a| a["kind"] == kind && a["target"] == t.id)
                    };
                    let mut worth = knowledge::raid_value(turn.book.kind(t.code))
                        * knowledge::target_value(TargetValue::RaidScale);
                    let mut tier = 0;
                    if drone {
                        let cover = crate::combat::screening::intercepts(&s, &stats)
                            && field_target(turn, t);
                        if !enemy
                            || !s.can_parasite(&stats)
                            || !turn.drone_reaches(u, t)
                            || !(cover
                                || turn.book.has_role(t.code, UnitRole::Miner)
                                || TANK.contains(&t.code)
                                || t.category == "vehicle")
                        {
                            return None;
                        }
                        // An undefended carrier inside the base can outrank
                        // a distant miner. The escort debit below still applies.
                        if cover {
                            tier = 1;
                        }
                        worth = if turn.book.has_role(t.code, UnitRole::Miner) {
                            knowledge::target_value(TargetValue::DroneMiner)
                        } else {
                            stats.price.clamp(
                                knowledge::target_value(TargetValue::DronePriceMin),
                                knowledge::target_value(TargetValue::DronePriceMax),
                            ) * 2
                        };
                    } else if spy {
                        if activity.assault_sites.contains(&t.pos)
                            || activity.riders.contains_key(&id)
                        {
                            return None;
                        }
                        worth = crate::infiltration::walk_in(turn, u, turn.intel.by_id(t.id)?)?;
                    } else {
                        if enemy
                            && (!may_enter(turn, u, turn.intel.by_id(t.id)?, false)
                                || !crate::raiders::exposed(turn, t.pos, false))
                            || !stats.capturable && !offered("capture")
                        {
                            return None;
                        }
                        if turn.policy.maritime()
                            && turn.map.has_observed_terrain(w.home)
                            && turn.map.land_reachable(w.home)
                            && turn.map.land_reachable(u.pos)
                            && !survey::on_home(turn, t.pos)
                        {
                            return None;
                        }
                        let bridge_hut = knowledge::bridge_hut(t.code).is_some()
                            && turn.policy.knobs.on("bridge-repair");
                        if bridge_hut
                            && !turn.intel.directive.operation.cut_off()
                            && !offered("capture")
                        {
                            return None;
                        }
                        if !enemy
                            && !bridge_hut
                            && !TECH.contains(&t.code)
                            && stats.startup == 0
                            && (stats.income == 0 || stats.frequency == 0)
                        {
                            return None;
                        }
                        if bridge_hut {
                            let hut = knowledge::bridge_hut(t.code);
                            worth = if turn.intel.directive.operation.cut_off() {
                                hut.map_or(0, |row| row.cut_off)
                            } else {
                                hut.map_or(0, |row| row.normal)
                            };
                        } else if !enemy {
                            worth = knowledge::site_capture_worth(turn.book, t.code);
                        } else if let Some(v) =
                            knowledge::enemy_capture_worth(turn.book.kind(t.code), assault)
                        {
                            worth = v;
                        } else if !TECH.contains(&t.code) && !offered("capture") && distance > 35 {
                            return None;
                        }
                        if !offered("capture") && distance >= 50 {
                            return None;
                        }
                    }
                    let escorts = turn
                        .intel
                        .targets
                        .iter()
                        .filter(|q| {
                            q.enemy
                                && q.object.id != t.id
                                && q.center().d(t.pos) <= 49
                                && (q.stats.detector || !spy && q.stats.hit(&s).damage > 0)
                        })
                        .take(8)
                        .count() as i32;
                    if economic_opening {
                        // Only a neutral owner can pay the startup grant. Occupied
                        // derricks still deny recurring income to their former owner.
                        let cycles = 2200_i64
                            .checked_div(i64::from(stats.frequency))
                            .unwrap_or(0);
                        let recurring = cycles * i64::from(stats.income);
                        let reward = if enemy {
                            2 * recurring
                        } else {
                            i64::from(stats.startup) + recurring
                        };
                        if (reward > 0 || turn.book.kind(t.code) == Kind::Oil)
                            && turn.book.kind(t.code) != Kind::ConYard
                        {
                            worth = 1900 + reward.min(3000) as i32 * 2;
                            if !enemy
                                && income_claims < quota
                                && distance <= 27
                                && escorts == 0
                                && reward >= i64::from(s.price.max(1))
                                && !turn.intel.knowledge.avoid(u.pos, t.pos)
                            {
                                tier = 1;
                            }
                        }
                        if enemy
                            && matches!(turn.book.kind(t.code), Kind::ConYard | Kind::Factory)
                            && offered("capture")
                            && (distance <= 5
                                || (assault
                                    && escorts < 3
                                    && turn.policy.style == crate::options::Style::Pressure
                                    && w.units
                                        .iter()
                                        .filter(|f| {
                                            TANK.contains(&f.code)
                                                && f.hp.unwrap_or(100) >= 50
                                                && f.pos.d(t.pos) < u.pos.d(t.pos)
                                        })
                                        .take(2)
                                        .count()
                                        >= 2))
                        {
                            tier = 2;
                        }
                    }
                    let benefit = worth
                        - distance * if drone { 32 } else { 55 }
                        - escorts
                            * if spy {
                                1700
                            } else if assault {
                                800
                            } else {
                                1350
                            };
                    (benefit > 0).then_some(((tier, benefit), t))
                })
                .max_by_key(|(gain, t)| (*gain, std::cmp::Reverse(t.pos)))
                .map(|(_, t)| t);
        if !self.missions.contains_key(&id)
            && let Some(t) = candidate
        {
            let actor = id;
            activity.opportunities += 1;
            let task = self.desk.borrow_mut().open();
            let duration = (crate::strategic::point(u.pos)
                .distance(crate::strategic::point(t.pos))
                / s.speed.max(1)
                + 480)
                .clamp(960, 3200);
            let until = w.frame.saturating_add(duration as u32);
            let claim = self.desk.borrow_mut().claim(actor, task, until);
            if claim.is_ok() {
                activity.events.push(if drone {
                    "drone_claim"
                } else if spy {
                    "spy_claim"
                } else if knowledge::bridge_hut(t.code).is_some() {
                    "engineer_bridge_repair"
                } else {
                    "engineer_claim"
                });
                self.missions.insert(
                    id,
                    Mission {
                        role: role.to_owned(),
                        owner: text(t.raw, "owner").to_owned(),
                        actor,
                        task,
                        until,
                        destination: t.pos,
                        code: t.code.to_owned(),
                        sent: None,
                        disguised: false,
                        intercept: drone && t.category == "infantry",
                        approach: (!drone && w.enemy(t.id)).then(Default::default),
                    },
                );
            }
        }
        if self.missions.contains_key(&id) {
            self.surveys.release(id);
        }
        let Some(m) = self.missions.get_mut(&id) else {
            if !drone && !spy && !raid && turn.policy.knobs.on("engineer-survey") {
                self.surveys.walk(turn, activity, u, &self.oil, out);
                return;
            }
            // An uncommitted engineer may step onto a turning MCV's
            // footprint on the way to a distant objective. Keep rescue
            // and already allocated tasks independent of this short hold.
            if !drone
                && activity.forward.is_none()
                && !spy
                && w.frame % 64 < 16
                && u.can("march")
                && !activity.deploying.blocks(u.pos, 25)
            {
                let raid_target = raid
                    .then(|| {
                        turn.intel
                            .targets
                            .iter()
                            .filter(|t| {
                                t.enemy
                                    && t.stats.building
                                    && matches!(
                                        turn.book.kind(t.object.code),
                                        Kind::ConYard | Kind::Factory | Kind::Barracks
                                    )
                            })
                            .min_by_key(|t| {
                                (
                                    t.center().d(u.pos),
                                    turn.book.kind(t.object.code) != Kind::ConYard,
                                )
                            })
                            .map(|t| t.center())
                            .or(turn.intel.objective)
                            .or(map.atlas.opposite)
                    })
                    .flatten();
                let raid_ready = raid_target.is_some_and(|goal| {
                    let activate = turn
                        .policy
                        .knobs
                        .get(crate::params::P::EngineerRaidActivateCells)
                        .max(8);
                    turn.ids
                        .units
                        .values()
                        .filter(|&&v| {
                            let s = turn.book.profile(v);
                            crate::operations::is_ours(turn, v)
                                && !s.spy
                                && !s.engineer
                                && !turn.book.facts(v.code).is_crew_carrier
                                && (s.primary.base > 0 || crate::strategic::threat(s) > 0)
                                && v.pos.d(goal) <= activate * activate
                        })
                        .take(2)
                        .count()
                        >= 2
                });
                let raid_goal = raid_target.map(|goal| {
                    if raid_ready {
                        goal
                    } else {
                        let cells = turn
                            .policy
                            .knobs
                            .get(crate::params::P::EngineerRaidStageCells)
                            .max(4);
                        let home = w.home;
                        let dx = home.0 - goal.0;
                        let dy = home.1 - goal.1;
                        let span = dx.abs().max(dy.abs()).max(1);
                        let p = Cell(goal.0 + dx * cells / span, goal.1 + dy * cells / span);
                        if map.atlas.inside(p) && (!map.has_terrain() || map.walk(p)) {
                            p
                        } else {
                            goal
                        }
                    }
                });
                let goal = raid_goal
                    .or(if assault { map.atlas.opposite } else { None })
                    .or_else(|| {
                        map.atlas
                            .sites
                            .iter()
                            .filter(|(_, p)| {
                                !self.oil.resting(*p)
                                    && !map.visible(*p)
                                    && map.age(*p, w.frame).is_none()
                                    && !w.bases.iter().any(|b| b.pos == *p)
                            })
                            .min_by_key(|(_, p)| p.d(u.pos))
                            .map(|(_, p)| *p)
                    });
                if raid && !raid_ready && goal.is_some_and(|p| u.pos.d(p) <= 9) {
                    activity.occupied.insert(id);
                    activity.events.push("engineer_raid_wait");
                } else if let Some(p) = goal
                    && map.atlas.inside(p)
                {
                    activity.occupied.insert(id);
                    activity.events.push(if raid {
                        "engineer_raid_route"
                    } else {
                        "engineer_explore"
                    });
                    out.push((151, Route(u, p, false)));
                }
            }
            if drone
                && !(turn.policy.knobs.on("fronts")
                    && turn.policy.knobs.on("scouting")
                    && turn.policy.knobs.on("pickets"))
                && w.frame % 128 < 16
                && let Some(p) =
                    map.frontier(u.pos, map.atlas.opposite.unwrap_or_else(|| explore(w, 1)))
            {
                out.push((130, Route(u, p, false)));
            }
            return;
        };
        if self.desk.borrow().owner(m.actor) != Some(m.task) || m.actor != id {
            return;
        }
        activity.occupied.insert(id);
        let current = m.current(turn, u);
        if let Some(ref mut course) = m.approach {
            let Some(site) = current.and_then(|o| turn.intel.by_id(o.id)) else {
                return;
            };
            // Do not withhold the army's fire for a passenger still
            // travelling across the map.
            if u.pos.d(m.destination) <= 144 {
                activity.assault_sites.insert(m.destination);
            }
            if spy
                && !m.disguised
                && m.sent.is_none()
                && let Some((a, _)) = crate::infiltration::disguise(turn, u, &m.owner)
            {
                out.push((239, Offered(a)));
                return;
            }
            // A direct engineer control leaves the route to the
            // engine for a live capture offer. Keep the same target
            // safety checks and release conditions on every tick.
            let direct = !spy
                && turn.policy.entry == crate::options::Entry::Direct
                && w.actions(u)
                    .any(|a| a["kind"] == "capture" && a["target"] == site.object.id);
            // An offer-only client cannot send a flanking move. It can
            // still take its own current offer along a clear route.
            let minimal = turn.book.entry_by_offer()
                && !u.can("march")
                && !w.actions(u).any(|o| o["kind"] == "move")
                && !turn.intel.knowledge.avoid(u.pos, site.center())
                && (spy || crate::raiders::exposed(turn, u.pos, false))
                && may_enter(turn, u, site, spy);
            let step = if direct || minimal {
                crate::relay::Approach::Enter
            } else {
                course.on_foot(turn, u, site, roads)
            };
            match step {
                crate::relay::Approach::Wait => {
                    activity.events.push("entry_hold");
                    if u.raw["moving"] == true && u.can("stop") {
                        out.push((239, Stance(u, "stop")));
                    }
                    return;
                }
                crate::relay::Approach::Walk(p) => {
                    if (w.frame % 64 < 16 || course.redirect(p))
                        && !u.moving_to(p)
                        && u.can("march")
                    {
                        out.push((171, Route(u, p, false)));
                        activity.events.push("entry_flank");
                    }
                    return;
                }
                crate::relay::Approach::Enter => {}
            }
        }
        if m.sent
            .is_some_and(|t| w.frame - t < if drone { 64 } else { 192 })
        {
            return;
        }
        if let Some(t) = current {
            m.destination = t.pos;
            let kind = if drone {
                "attack"
            } else if spy {
                "infiltrate"
            } else {
                "capture"
            };
            if let Some(a) = w
                .actions(u)
                .find(|a| a["kind"] == kind && a["target"] == t.id)
            {
                out.push((238, Offered(a)));
                return;
            }
        }
        if m.approach.is_none() && w.frame % 96 < 16 {
            out.push((155, Route(u, m.destination, false)));
        }
    }
    #[cfg(test)]
    pub fn plan<'a>(&mut self, turn: &Turn<'_, 'a>, activity: &mut Activity, out: &mut Plan<'a>) {
        self.plan_with_roads(turn, activity, out, &Default::default());
    }
    pub fn plan_with_roads<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        activity: &mut Activity,
        out: &mut Plan<'a>,
        roads: &crate::navigation::corridors::Network,
    ) {
        let w = turn.w;
        self.desk.borrow_mut().advance(w.frame);
        self.surveys.advance(turn, activity);
        self.cooling.retain(|_, until| w.frame < *until);
        self.missions.retain(|_, m| {
            let acquired = w
                .bases
                .iter()
                .any(|b| b.code == m.code && b.pos == m.destination);
            let confirmed =
                acquired && m.sent.is_some() && turn.book.has_role(&m.role, UnitRole::Engineer);
            if confirmed {
                self.captures += 1;
                activity.verified += 1;
                activity.events.push("capture_observed");
            }
            let available =
                !activity.occupied.contains(&m.actor) && !activity.riders.contains_key(&m.actor);
            let keep = available
                && !acquired
                && m.actor(turn).is_some_and(|o| {
                    if m.approach.is_none() {
                        return !m.needs_contact(turn) || m.current(turn, o).is_some();
                    }
                    let spy = turn.book.has_role(&m.role, UnitRole::Spy);
                    !activity.assault_sites.contains(&m.destination)
                        && m.current(turn, o)
                            .and_then(|v| turn.intel.by_id(v.id))
                            .is_some_and(|x| {
                                x.enemy
                                    && may_enter(turn, o, x, spy)
                                    && (spy || crate::raiders::exposed(turn, x.center(), false))
                            })
                });
            if !keep
                && available
                && m.approach.is_some()
                && !acquired
                && let Some(u) = m.actor(turn)
                && u.can("stop")
                && u.raw["moving"] == true
            {
                out.push((162, Stance(u, "stop")));
            }
            if !keep {
                self.desk.borrow_mut().release(m.actor, m.task);
                if !confirmed {
                    activity.interrupted += 1;
                }
                if m.until <= w.frame {
                    self.cooling
                        .insert((m.code.clone(), m.destination), w.frame.saturating_add(160));
                }
            }
            keep
        });
        self.last_base = turn
            .intel
            .objective
            .or(turn.intel.knowledge.stale_goal)
            .map(|p| (w.frame, p));
        for &u in &w.units {
            let engineer = turn.book.has_role(u.code, UnitRole::Engineer);
            if activity.occupied.contains(&turn.ids.id(u))
                || activity.riders.contains_key(&turn.ids.id(u))
            {
                continue;
            }
            if turn.policy.knobs.on("specials")
                && (u.code == knowledge::DRONE_CODE
                    || turn.book.has_role(u.code, UnitRole::Spy)
                    || engineer)
            {
                self.specialist(turn, activity, u, out, roads);
            }
        }
    }
    fn goal(&self, turn: &Turn) -> Option<Cell> {
        self.last_base
            .filter(|(f, _)| turn.w.frame.saturating_sub(*f) < 2300)
            .map(|(_, p)| p)
    }
    pub fn march<'a>(&self, turn: &Turn<'_, 'a>, activity: &Activity, out: &mut Plan<'a>) {
        let w = turn.w;
        let map = turn.map;
        if w.frame % 96 >= 16 {
            return;
        }
        let base = self.goal(turn);
        let army = w.count(TANK) + w.count(knowledge::code_set(CodeSet::Army));
        let threshold = match turn.policy.style {
            crate::options::Style::Pressure => 3,
            crate::options::Style::Control => 5,
            crate::options::Style::Economy => 8,
            _ => 5,
        };
        let intercept = turn
            .intel
            .targets
            .iter()
            .filter(|t| t.enemy && t.center().d(w.home) <= 256 && t.danger > 0)
            .min_by_key(|t| t.center().d(w.home))
            .map(|t| t.center());
        let mut line = 0;
        for &u in &w.units {
            if activity.occupied.contains(&turn.ids.id(u))
                || activity.psychic.contains_key(&turn.ids.id(u))
                || !combatant(turn.book, u.code)
                || u.code == knowledge::DRONE_CODE
            {
                continue;
            }
            let scout = SCOUT.contains(&u.code);
            let goal = if scout {
                map.scout_goal(w).unwrap_or_else(|| explore(w, 0))
            } else if let Some(p) = intercept {
                p
            } else if army >= threshold
                || w.frame >= 12500
                || w.count_codes(turn.book.codes_of_kind(Kind::ConYard)) == 0
            {
                base.or(map.atlas.opposite)
                    .unwrap_or_else(|| explore(w, line % 3))
            } else {
                Cell(
                    (w.home.0 * 3 + w.rally.0) / 4,
                    (w.home.1 * 3 + w.rally.1) / 4,
                )
            };
            let p = if base == Some(goal)
                || map.atlas.opposite == Some(goal)
                || map.walk(goal)
                || map.atlas.objectives.contains(&goal)
                || map.atlas.deposits.contains(&goal)
            {
                Some(goal)
            } else {
                map.frontier(u.pos, goal)
            };
            if let Some(p) = p
                && u.pos.d(p) > 4
                && map.atlas.inside(p)
            {
                let target = if scout {
                    p
                } else {
                    map.slot(w.home, p, line as usize)
                };
                out.push((100, Route(u, target, !scout && u.can("attack_march"))));
            }
            line += 1;
        }
    }
}
