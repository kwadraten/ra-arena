//! Persistent maneuver groups and temporary, geographically local responses.
//! Actor is a conservative correspondence from Registry. Ambiguous actors can
//! join the nearest coherent group as new members, never inherit a command.
use super::*;
use buro_strategy::response::{Alarm, Responder};
#[cfg(test)]
mod pacing;
mod partition;
#[cfg(test)]
mod shore;

#[derive(Default)]
pub(super) struct Roster {
    serial: u32,
    now: Option<u32>,
    seats: BTreeMap<Actor, Seat>,
    structures: BTreeMap<Cell, (String, i32)>,
    alarms: Vec<Incident>,
    local: BTreeMap<Actor, Incident>,
    pub(super) rows: Vec<Value>,
    formations: Vec<Value>,
    switches: usize,
}
#[derive(Clone, Copy)]
struct Seat {
    home: u32,
    job: Assignment,
    since: u32,
    seen: u32,
    temporary: Option<u32>,
    returning: Option<u32>,
}
#[derive(Clone, Copy)]
struct Incident {
    id: u32,
    anchor: Cell,
    threat: Option<Cell>,
    observed: u32,
    rally: Cell,
    weight: i32,
    count: usize,
    hurt: bool,
    // Screen a possible landing. Only the normal near alarm can authorize pursuit.
    screen: bool,
}
fn arm(m: Member) -> &'static str {
    if m.s.fortress() {
        return "armor";
    }
    if m.s.primary.effect == crate::rules::Effect::Control {
        return "control";
    }
    if m.u.category == "infantry" {
        if m.s.detector {
            "detector"
        } else if m.s.primary.air || m.s.secondary.air {
            "infantry_aa"
        } else {
            "infantry"
        }
    } else if m.s.primary.range >= 8 * SCALE || m.s.primary.spawner {
        "siege"
    } else if m.s.gunner {
        "ifv"
    } else if m.s.primary.air || (m.s.secondary.air && !m.core()) {
        "anti_air"
    } else if m.core() {
        "armor"
    } else {
        "screen"
    }
}
fn clusterable(a: Assignment, b: Assignment) -> bool {
    a.lane == b.lane
        && a.role == b.role
        && a.goal.d(b.goal) <= 36
        && (!matches!(a.role, Role::Scout | Role::Raid) || a.goal == b.goal)
}
fn strategic(r: Role) -> bool {
    matches!(
        r,
        Role::Rally | Role::Patrol | Role::Cover | Role::Blockade | Role::Advance
    )
}
fn fallback(p: Cell) -> Assignment {
    Assignment::new(Role::Rally, p, 0, 0)
}
fn fresh_id(serial: &mut u32) -> u32 {
    *serial = serial.saturating_add(1);
    *serial
}
fn nearby_site(t: &Turn, p: Cell) -> Option<Cell> {
    t.w.bases
        .iter()
        .filter(|b| b.pos.d(p) <= 225)
        .min_by_key(|b| (b.pos.d(p), b.pos))
        .map(|b| b.pos)
}

/// A forward camp can expose the refinery on one side of the yard while
/// the factory on the other side is fighting. Give the existing roster a
/// full response interval to cover the crossing. A committed attack,
/// emergency or trade keeps its normal mobilization rules.
fn camp_watch(t: &Turn) -> bool {
    let d = &t.intel.directive;
    d.opening == crate::campaign::Opening::ForwardIndustry
        && d.country.soviet()
        && !d.trade.active()
        && !d.operation.advancing
        && !d.operation.allocation.now.assault
        && !d.operation.halted()
        && t.policy.knobs.on("camp-guard")
        && crate::campaign::land_duel(t.w, t.policy)
}

fn responding_distance(speed: i32) -> i32 {
    (speed.saturating_mul(alarm::ARRIVAL) / SCALE).clamp(0, 40)
}

fn column(t: &Turn, head: Target) -> bool {
    if !t.book.has_role(head.object.code, UnitRole::Tank) {
        return false;
    }
    t.intel
        .targets
        .iter()
        .filter(|v| {
            v.enemy
                && v.center().d(head.center()) <= alarm::BODY * alarm::BODY
                && t.book.has_role(v.object.code, UnitRole::Tank)
                && t.w.enemy(v.object.id)
        })
        .take(3)
        .count()
        == 3
}

impl Roster {
    fn incidents(
        &mut self,
        t: &Turn,
        members: &[Member],
        rear: Option<Cell>,
        defense: Option<crate::operations::RushDefense>,
    ) {
        let now = t.w.frame;
        let mut damage = Vec::new();
        let mut structures = BTreeMap::new();
        for b in t.w.bases.iter().take(256) {
            let Some(hp) = b.hp else { continue };
            if self
                .structures
                .get(&b.pos)
                .is_some_and(|(code, last)| code == b.code && hp < *last)
            {
                damage.push(b.pos);
            }
            structures.insert(b.pos, (b.code.to_owned(), hp));
        }
        self.structures = structures;
        for m in members {
            if m.u
                .hp
                .zip(t.ids.previous.get(&m.id).and_then(|x| x.1))
                .is_some_and(|(hp, last)| hp < last)
            {
                damage.push(m.u.pos);
            }
        }
        self.alarms.retain(|g| now.saturating_sub(g.observed) <= 80);
        for g in &mut self.alarms {
            g.weight = 0;
            g.count = 0;
            g.hurt = false;
            g.threat = None;
        }
        if let Some(def) = defense {
            self.alarms.retain(|g| g.anchor.d(def.anchor) <= 100);
            self.alarms.truncate(1);
            if let Some(g) = self.merge(t, def.anchor, None, true) {
                g.anchor = def.anchor;
                g.rally = def.anchor;
                g.threat = def.focus;
                g.count = members.len();
            }
            return;
        }
        let important = assets(t);
        let forward = camp_watch(t);
        let mut hits = Vec::new();
        for &e in t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && !e.stats.building && !e.miner)
            .take(256)
        {
            let p = e.center();
            let special = response::vulnerable(e);
            if e.danger <= 0 && !special {
                continue;
            }
            let reach = (e.stats.primary.range.max(e.stats.secondary.range) / SCALE).clamp(2, 13);
            let harmed = damage
                .iter()
                .copied()
                .filter(|q| p.d(*q) <= (reach + 5).pow(2))
                .min_by_key(|q| p.d(*q));
            let future = lead(t, e);
            let site = important
                .iter()
                .copied()
                .min_by_key(|&q| (q.d(p), q))
                .filter(|&q| {
                    let approaching = future.d(q) < p.d(q);
                    let warning =
                        (reach + if approaching || special { 15 } else { 9 }).clamp(10, 32);
                    p.d(q) <= warning * warning
                        || forward
                            && approaching
                            && p.d(q) <= (reach + responding_distance(e.stats.speed)).pow(2)
                            && column(t, e)
                })
                .or_else(|| rear.filter(|&q| p.d(q) <= 400));
            let screen = site.is_none() && harmed.is_none();
            let Some(anchor) = site
                .or(harmed)
                .or_else(|| crate::campaign::island::approach(t, &e))
            else {
                continue;
            };
            let value =
                crate::valuation::strength(e.stats, e.object.hp.unwrap_or(100).clamp(20, 100))
                    .min(10000);
            hits.push((
                screen,
                Reverse((
                    i32::from(special),
                    i32::from(harmed.is_some()),
                    e.priority(),
                )),
                anchor,
                p,
                value,
                harmed.is_some(),
            ));
        }
        hits.sort_unstable();
        for (screen, _, anchor, p, value, hurt) in hits {
            if let Some(g) = self.merge(t, anchor, Some(p), hurt) {
                if g.count == 0 {
                    g.screen = screen;
                }
                // A possible landing cannot inflate a confirmed incident.
                if screen == g.screen {
                    g.weight += value;
                    g.count += 1;
                }
            }
        }
        // Unlike an observed raid this prediction has no pursuit interval.
        self.alarms.retain(|g| {
            !g.screen
                || g.observed == now
                    && t.map.land_reachable(g.rally)
                    && !inside_base(t, g.rally)
                    && !damage.iter().any(|p| p.d(g.anchor) <= 100)
        });
        // A health loss alone can justify a screen at our last known position.
        // It never supplies an enemy location or an attack order.
        for p in damage.into_iter().take(32) {
            if self
                .alarms
                .iter()
                .any(|g| g.anchor.d(p) <= 100 || g.threat.is_some_and(|q| p.d(q) < 144))
            {
                continue;
            }
            self.merge(t, p, None, true);
        }
        self.alarms
            .sort_by_key(|g| (g.screen, Reverse((g.observed, g.hurt, g.weight)), g.id));
    }

    fn merge(
        &mut self,
        t: &Turn,
        anchor: Cell,
        enemy: Option<Cell>,
        hurt: bool,
    ) -> Option<&mut Incident> {
        let now = t.w.frame;
        let found = self
            .alarms
            .iter()
            .enumerate()
            .filter(|(_, g)| g.anchor.d(anchor) <= 100)
            .min_by_key(|(_, g)| g.anchor.d(anchor))
            .map(|x| x.0);
        let idx = match found {
            Some(i) => i,
            None if self.alarms.len() < 12 => {
                self.alarms.push(Incident {
                    id: fresh_id(&mut self.serial),
                    anchor,
                    threat: None,
                    observed: now,
                    rally: anchor,
                    weight: 0,
                    count: 0,
                    hurt: false,
                    screen: false,
                });
                self.alarms.len() - 1
            }
            None => return None,
        };
        let g = &mut self.alarms[idx];
        g.hurt |= hurt;
        if hurt {
            g.screen = false;
        }
        g.observed = now;
        if g.threat.is_none()
            && let Some(p) = enemy
        {
            // Keep the screen on our side at a useful distance. Settle the
            // rally against one-cell jitter as the same attacker moves.
            let dx = p.0 - anchor.0;
            let dy = p.1 - anchor.1;
            let len = p.d(anchor).isqrt().max(1);
            let step = (len - 4).clamp(0, 5);
            let q = Cell(anchor.0 + dx * step / len, anchor.1 + dy * step / len);
            if g.rally.d(q) > 4 && t.map.walk(q) {
                g.rally = defensive_post(t, q, p, 2);
            }
            g.threat = Some(p);
        }
        Some(g)
    }

    /// Resolve legal targets and travel times while the observation is live.
    fn responder(
        &self,
        t: &Turn,
        m: &Member,
        g: &Incident,
        nearby: &[&Target],
        mobilize: bool,
    ) -> Option<Responder> {
        let p = m.u.pos;
        let seat = self.seats.get(&m.id);
        let retained = seat.and_then(|s| s.temporary) == Some(g.id);
        let distance = p.d(g.rally).isqrt();
        let offer = |eta, firepower| Responder {
            team: seat.filter(|s| s.temporary.is_none()).map(|s| s.home),
            // A late return can still screen a lost contact, but it has no
            // claim to be part of the previous observation's detail.
            retained: retained && seat.is_some_and(|s| t.w.frame.checked_sub(s.seen) == Some(16)),
            strength: m.strength(),
            distance,
            eta,
            firepower,
        };
        let op = &t.intel.directive.operation;
        if mobilize {
            let eta = point(p).distance(point(g.threat.unwrap_or(g.rally))) / m.s.speed.max(1);
            return (op.rush_defense.is_some()
                || eta <= alarm::ARRIVAL
                    && (nearby.is_empty() || nearby.iter().any(|e| m.s.hit(&e.stats).damage > 0)))
            .then(|| offer(eta, 0));
        }
        if op.advancing
            && crate::valuation::anti_air(m.s).0 > 0
            && !nearby.iter().any(|e| e.stats.air)
            && op
                .tank
                .is_some_and(|s| crate::operations::power(m.u, m.s, s) == 0)
        {
            return None;
        }
        let limit = if retained {
            28
        } else if g.hurt || g.count >= 3 {
            24
        } else {
            19
        };
        let limit = if g.count >= 3 && g.observed == t.w.frame && camp_watch(t) {
            limit.max(responding_distance(m.s.speed))
        } else {
            limit
        };
        if distance > limit
            || g.screen && !t.map.land_reachable(p)
            || distance > 3 && t.intel.knowledge.avoid(p, g.rally)
            || m.u.hp.is_some_and(|hp| hp < 25) && !retained && distance > 5
            || self.alarms.iter().any(|h| {
                h.id != g.id
                    && (!h.screen || g.screen)
                    && h.observed == t.w.frame
                    && h.anchor.d(p) + 16 < g.anchor.d(p)
            })
        {
            return None;
        }
        if nearby.is_empty() {
            return ((retained || g.hurt) && m.s.primary.base > 0).then(|| offer(i32::MAX, 0));
        }
        let mut eta = i32::MAX;
        let mut power = 0;
        for e in nearby {
            let hit = m.s.hit(&e.stats);
            if hit.damage <= 0 && !m.s.can_control(&e.stats) {
                continue;
            }
            let reach = hit.range.max(m.s.primary.range).max(m.s.secondary.range);
            let gap = (point(p).distance(point(e.center())) - reach).max(0);
            eta = eta.min(gap / m.s.speed.max(1));
            let rate = if hit.damage > 0 {
                crate::valuation::output(m.s, &e.stats) / 10
            } else {
                250
            };
            power = power.max(rate.clamp(0, 500) as i32);
        }
        (eta != i32::MAX).then(|| offer(eta, power))
    }

    /// A current, healthy post can spare distant reinforcements only if
    /// the selector actually committed every member of the trusted detail.
    /// Keep intact groups with their local members, including recent relief.
    fn covered(
        &self,
        t: &Turn,
        post: &alarm::Cover,
        nearby: &[&Target],
        selected: &mut BTreeMap<Actor, Incident>,
    ) -> bool {
        let [g] = self.alarms.as_slice() else {
            return false;
        };
        if g.hurt
            || g.observed != t.w.frame
            || post.frame != t.w.frame
            || g.anchor != post.site
            || post.raiders.len() != g.count
            || nearby.len() != g.count
            || nearby
                .iter()
                .any(|e| !post.raiders.contains(e.object.id) || !t.w.enemy(e.object.id))
            || !post.defenders.iter().all(|id| selected.contains_key(id))
        {
            return false;
        }
        let close = |id: &Actor| {
            post.defenders.contains(id)
                || t.ids.get(*id).is_none_or(|u| {
                    let near = |p| u.pos.d(p) <= alarm::BODY * alarm::BODY;
                    near(post.site) || nearby.iter().any(|e| near(e.center()))
                })
        };
        let groups = selected
            .keys()
            .filter(|id| close(id))
            .filter_map(|id| self.seats.get(id).map(|s| s.home))
            .collect::<std::collections::BTreeSet<_>>();
        let before = selected.len();
        selected.retain(|id, _| {
            close(id) || self.seats.get(id).is_some_and(|s| groups.contains(&s.home))
        });
        selected.len() < before
    }

    fn rally(
        &self,
        t: &Turn,
        members: &[Member],
        a: &mut Activity,
        call: Option<&alarm::Home>,
    ) -> BTreeMap<Actor, Incident> {
        let mobilize = matches!(call, Some(alarm::Home::Mobilize(_)));
        let mut local = BTreeMap::new();
        if self.alarms.is_empty() {
            return local;
        }
        let op = &t.intel.directive.operation;
        let goal = op
            .goal
            .filter(|_| !mobilize && op.advancing && op.tank.is_some());
        let in_column = |id: &Actor| {
            goal.is_some_and(|p| {
                self.seats.get(id).is_some_and(|seat| {
                    seat.job.role == Role::Advance
                        && seat.job.goal.d(p) <= 64
                        && t.w.frame.saturating_sub(seat.seen) <= 32
                })
            })
        };
        let mut contact = false;
        let mut front = None;
        let mut replacement = |m: &Member| {
            !self.seats.contains_key(&m.id)
                && front
                    .get_or_insert_with(|| {
                        members
                            .iter()
                            .filter(|v| in_column(&v.id))
                            .map(|v| v.u.pos)
                            .collect::<Vec<_>>()
                    })
                    .iter()
                    .filter(|p| p.d(m.u.pos) <= 49)
                    .take(2)
                    .count()
                    == 2
        };
        let mut ids = Vec::new();
        let mut candidates = Vec::new();
        for g in &self.alarms {
            // A distant home alarm cannot recall the attacking column. On
            // approach, its contact stays with the assault unless a nearby
            // base, convoy or worker needs a separate local response.
            let home = goal.is_some_and(|p| g.anchor.d(p) > 32 * 32);
            let approach = goal.is_some()
                && !home
                && nearby_site(t, g.anchor).is_none()
                && g.threat.is_none_or(|q| nearby_site(t, q).is_none())
                && op.escort.is_none_or(|p| p.d(g.anchor) > 225)
                && !t.w.units.iter().any(|v| {
                    v.pos.d(g.anchor) <= 121
                        && (t.book.yard_for(v.code).is_some()
                            || t.book.has_role(v.code, UnitRole::Miner))
                });
            let nearby = g
                .threat
                .map(|p| {
                    t.intel
                        .targets
                        .iter()
                        .filter(|e| e.enemy && !e.stats.building && e.center().d(p) <= 81)
                        .take(16)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let alarm = Alarm {
                enemies: g.count,
                strength: g.weight,
                hurt: g.hurt,
                current: g.observed == t.w.frame,
                mobilize,
            };
            ids.clear();
            candidates.clear();
            for m in members {
                if !a.assignments.contains_key(&m.id)
                    && !local.contains_key(&m.id)
                    && let Some(r) = self.responder(t, m, g, &nearby, mobilize)
                {
                    // Filter before selection so other eligible units can fill
                    // every slot. A replacement ID inherits no previous order.
                    if (home || approach)
                        && (in_column(&m.id) || approach && replacement(m))
                        && crate::operations::is_ours(t, m.u)
                        && op.tank.is_some_and(|s| {
                            crate::operations::power(m.u, t.book.profile(m.u), s) > 0
                        })
                    {
                        contact = true;
                        continue;
                    }
                    ids.push(m.id);
                    candidates.push(r);
                }
            }
            // A replacement selector only has authority over this incident's
            // candidates. Duplicate indices cannot acquire another member.
            let selected = (t.policy.algorithms.response)(alarm, &candidates);
            for i in selected.into_iter().take(alarm.limit(ids.len())) {
                if let Some(&id) = ids.get(i) {
                    local.insert(id, *g);
                }
            }
            if let Some(alarm::Home::Covered(post)) = call
                && !op.recall
                && op.rush_defense.is_none()
                && a.rear_alarm.is_none()
                && post
                    .defenders
                    .iter()
                    .all(|&id| a.free_for_front(id) && !a.passenger_duty(id))
                && self.covered(t, post, &nearby, &mut local)
            {
                a.events.push("squad_post_covers");
            }
        }
        if contact {
            a.events.push("campaign_front_contact");
        }
        local
    }

    pub(super) fn reserve(
        &mut self,
        t: &Turn,
        members: &[Member],
        a: &mut Activity,
        call: Option<alarm::Home>,
    ) -> usize {
        let defense = call.as_ref().and_then(alarm::Home::defense);
        let now = t.w.frame;
        if self.now.is_some_and(|f| now <= f || now - f > 96) {
            *self = Self::default();
        }
        self.now = Some(now);
        self.rows.clear();
        self.formations.clear();
        self.switches = 0;
        self.seats
            .retain(|&id, s| t.ids.get(id).is_some() && now.saturating_sub(s.seen) <= 256);
        self.incidents(t, members, a.rear_alarm, defense);
        let op = &t.intel.directive.operation;
        let settings = &t.policy.knobs;
        let nearby = a.rear_alarm.is_some()
            || t.intel
                .targets
                .iter()
                .any(|e| e.enemy && !e.stats.building && e.center().d(t.w.home) <= 225);
        let committed = op.advancing
            && settings.get(crate::params::P::SquadsClearAlarmsAdvancing) != 0
            || op.allocation.now.assault
                && !op.recall
                && (settings.get(crate::params::P::SquadsClearAssaultAlarms) != 0
                    || settings.get(crate::params::P::FrontsAssaultIntercepts) == 0);
        if committed && defense.is_none() && !nearby {
            self.local.clear();
            return 0;
        }
        self.local = self.rally(t, members, a, call.as_ref());
        // Reserve an actual local response before requesting reinforcements.
        let mut tally = BTreeMap::new();
        for (&id, g) in &self.local {
            let column = tally.entry(g.id).or_insert(0usize);
            let mut o = Assignment::new(
                if g.threat.is_some() && !g.screen || op.rush_defense.is_some() {
                    Role::Intercept
                } else {
                    Role::Cover
                },
                g.rally,
                *column,
                0,
            );
            *column += 1;
            if !g.screen {
                o.focus = g.threat;
            }
            o.group = Some(g.id);
            a.assignments.insert(id, o);
        }
        self.alarms.iter().filter(|g| g.observed == now).count()
    }

    pub(super) fn plan(&mut self, t: &Turn, members: &[Member], a: &mut Activity) {
        let now = t.w.frame;
        let mut tickets = Vec::with_capacity(members.len());
        let mut intents = Vec::with_capacity(members.len());
        let mut ordered = members.to_vec();
        ordered.sort_by_key(|m| (!self.seats.contains_key(&m.id), !m.core(), m.id));
        let mut groups: BTreeMap<u32, Vec<Member>> = BTreeMap::new();
        for m in ordered {
            let prev = self.seats.get(&m.id).copied();
            let threat = self.local.get(&m.id).copied().filter(|g| {
                a.assignments
                    .get(&m.id)
                    .is_some_and(|o| o.group == Some(g.id))
            });
            let Some(mut proposed) = a
                .assignments
                .get(&m.id)
                .copied()
                .or_else(|| prev.map(|v| v.job))
                .or_else(|| threat.map(|v| fallback(v.anchor)))
            else {
                continue;
            };
            // A task acquired during an emergency should return to its
            // district after the alert, never resume a stale attack target.
            if threat.is_some() {
                proposed = prev.map_or_else(
                    || {
                        if proposed.role == Role::Intercept || threat.is_some_and(|g| g.screen) {
                            fallback(nearby_site(t, m.u.pos).unwrap_or(m.u.pos))
                        } else {
                            proposed
                        }
                    },
                    |v| v.job,
                );
            }
            let returning = prev.and_then(|s| {
                if s.temporary.is_some() {
                    Some(now)
                } else {
                    s.returning
                }
            });
            let same_mission = prev.is_some_and(|s| {
                s.job.lane == proposed.lane
                    && s.job.role == proposed.role
                    && s.job.focus == proposed.focus
                    && s.job.hard_trade == proposed.hard_trade
                    && s.job.bypass == proposed.bypass
                    && s.job.goal.d(proposed.goal) <= 64
            });
            let resume = t.intel.directive.operation.required == 0 || same_mission;
            let restore = resume
                && threat.is_none()
                && returning.is_some_and(|f| now.saturating_sub(f) < 80)
                && prev.is_some_and(|s| strategic(s.job.role))
                && !matches!(proposed.role, Role::Intercept | Role::Withdraw);
            let mut job = proposed;
            if let Some(old) = prev {
                let held = now.saturating_sub(old.since);
                // After relief a single late response must not erase the
                // original column before its members have time to return.
                let recovering = returning.is_some_and(|f| now.saturating_sub(f) < 192)
                    && strategic(old.job.role)
                    && strategic(proposed.role)
                    && proposed.role != Role::Advance
                    && !t.intel.knowledge.avoid(m.u.pos, old.job.goal);
                let close = m.u.pos.d(old.job.goal) <= 16;
                let reroute = old.job.goal.d(proposed.goal) > 36 || old.job.lane != proposed.lane;
                let committed = strategic(old.job.role)
                    && strategic(proposed.role)
                    && !matches!(proposed.role, Role::Advance)
                    && !matches!(old.job.role, Role::Advance)
                    && !close
                    && held < 320
                    && reroute
                    && !t.intel.knowledge.avoid(m.u.pos, old.job.goal);
                if restore || resume && (committed || recovering) {
                    job = old.job;
                }
            }
            let since = prev
                .filter(|s| clusterable(s.job, job))
                .map_or(now, |s| s.since);
            tickets.push(partition::Ticket {
                actor: m.id,
                pos: m.u.pos,
                job,
                old: prev.map(|v| v.home),
                returning: restore || threat.is_some(),
            });
            intents.push((m, prev, threat, returning, restore, job, since));
        }
        let homes = partition::bind(&mut self.serial, &mut tickets);
        for (m, prev, threat, returning, restore, job, since) in intents {
            let team = homes[&m.id];
            if prev.is_some_and(|v| v.home != team) {
                self.switches += 1;
            }
            self.seats.insert(
                m.id,
                Seat {
                    home: team,
                    job,
                    since,
                    seen: now,
                    temporary: threat.map(|v| v.id),
                    returning: returning.filter(|f| {
                        threat.is_none()
                            && now.saturating_sub(*f) < 192
                            && job.role != Role::Withdraw
                    }),
                },
            );
            let (mut order, id, mode) = if let Some(g) = threat {
                let o = a.assignments[&m.id];
                if prev.is_none_or(|v| v.temporary != Some(g.id)) {
                    a.events.push("squad_local_join");
                }
                (o, g.id, "local")
            } else if restore {
                if prev.is_some_and(|s| s.temporary.is_some()) {
                    a.events.push("squad_rejoin");
                }
                (job, team, "rejoin")
            } else {
                (job, team, "mission")
            };
            if threat.is_none() {
                order.group = Some(id);
                a.assignments.insert(m.id, order);
            }
            groups.entry(id).or_default().push(m);
            if t.policy.record_economy && self.rows.len() < 192 {
                self.rows.push(json!([
                    m.id.0,
                    m.u.code,
                    m.u.pos.0,
                    m.u.pos.1,
                    m.u.hp,
                    id,
                    arm(m),
                    mode,
                    team,
                    order.goal.0,
                    order.goal.1
                ]));
            }
        }
        for (id, group) in groups {
            let job = a.assignments[&group[0].id];
            if !matches!(job.role, Role::Scout | Role::Raid | Role::Withdraw) && group.len() >= 2 {
                regulate(t, job, &group, a);
            }
            if t.policy.record_economy {
                let c = formation::center(&group);
                let (_, spread, ready) = formation::fit(&group, job.focus.unwrap_or(job.goal));
                let mut types = BTreeMap::<_, BTreeMap<&str, usize>>::new();
                for &m in &group {
                    *types
                        .entry(arm(m))
                        .or_default()
                        .entry(m.u.code)
                        .or_default() += 1;
                }
                self.formations.push(json!({"group":id,"size":group.len(),"arms":types,
                    "position":[c.0,c.1],"spread80":spread,"inReach48":ready,"role":format!("{:?}",job.role)}));
            }
        }
    }
    pub(super) fn report(&self) -> Value {
        json!({"units":self.rows,"groups":self.formations,"changes":self.switches,"alerts":self.alarms.iter()
            .map(|g|(g.id,g.rally.0,g.rally.1,g.observed,g.hurt,g.count)).collect::<Vec<_>>()})
    }
}

/// The fastest armored leader waits a few cells ahead of the main body.
/// Give units already in range freedom to fire. Slow reinforcements must not
/// stop a mostly ready group indefinitely.
fn regulate(t: &Turn, order: Assignment, group: &[Member], a: &mut Activity) {
    if !t.policy.knobs.on("formation") {
        return;
    }
    let mut line = group
        .iter()
        .copied()
        .filter(|m| m.core())
        .collect::<Vec<_>>();
    if line.len() < 2 {
        line = group.to_vec();
    }
    let center = formation::center(&line);
    let objective = order.focus.unwrap_or(order.goal);
    let (_, spread, ready) = formation::fit(&line, objective);
    let d = point(center).distance(point(objective)) / SCALE;
    let engage = order.role == Role::Intercept && order.focus.is_some();
    let gather = engage && line.len() >= 3 && ready * 2 < line.len() && d >= 7 && spread >= 5;
    if engage {
        for m in group {
            if let Some(o) = a.assignments.get_mut(&m.id) {
                o.gather = gather;
                // A subteam that cannot immediately engage should meet the
                // rest of the screen, not pursue a moving target by itself.
                if gather {
                    o.goal = order.goal;
                }
            }
        }
    } else if (!matches!(order.role, Role::Advance | Role::Blockade | Role::Patrol))
        || d < 10
        || line.len() < 3
        || ready * 2 >= line.len()
    {
        return;
    }
    let speed = line.iter().map(|m| m.s.speed).min().unwrap_or(1);
    let limit = (speed * 64 / SCALE).clamp(3, 6);
    for m in group {
        let gap = point(m.u.pos).distance(point(objective)) / SCALE;
        let in_reach = m.s.primary.range > 0 && m.s.primary.range >= gap * SCALE;
        if gap + limit >= d || in_reach || engage && !gather || m.u.pos.d(center) > 400 {
            continue;
        }
        let step = Cell(
            center.0 + (objective.0 - center.0).signum() * 2,
            center.1 + (objective.1 - center.1).signum() * 2,
        );
        if !t.map.walk(step) || t.intel.knowledge.avoid(m.u.pos, step) {
            continue;
        }
        if let Some(o) = a.assignments.get_mut(&m.id) {
            let q = t.map.slot(center, step, o.column);
            if t.map.walk(q) && !t.intel.knowledge.avoid(m.u.pos, q) {
                let p = m.u.pos;
                o.rear_step = matches!(o.role, Role::Blockade | Role::Patrol)
                    && !o.escort()
                    && o.focus.is_none()
                    && o.station.is_none()
                    && o.goal == objective
                    && (q.0 - p.0) * (objective.0 - p.0) + (q.1 - p.1) * (objective.1 - p.1) < 0;
                o.station = Some(q);
            }
        }
    }
}

#[test]
fn committed_column_does_not_consume_the_responder_budget() {
    use super::tests::{base, unit, with_map};
    let mut v = base();
    v["units"] = json!(
        (0..4)
            .map(|i| unit(i, "APOC", 8 + i as i32, 19))
            .collect::<Vec<_>>()
    );
    v["enemies"] = json!([{"id":"enemy","type":"APOC","category":"vehicle","x":9,"y":20,"owner":"P2","health":100}]);
    with_map(&v, &[], |t| {
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: t.book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut policy = t.policy;
        policy.algorithms.response = |_, _| vec![0, 1];
        let mut intel = crate::strategic::Intel::read(t.w, t.book, policy);
        let goal = Cell(91, 19);
        let op = &mut intel.directive.operation;
        op.advancing = true;
        op.goal = Some(goal);
        op.tank = Some(members[0].s);
        let turn = Turn {
            intel: &intel,
            policy,
            ..*t
        };
        for age in [32, 33] {
            let mut roster = Roster::default();
            for m in &members[..2] {
                roster.seats.insert(
                    m.id,
                    Seat {
                        home: 17,
                        job: Assignment::new(Role::Advance, goal, 0, 0),
                        since: 0,
                        seen: t.w.frame - age,
                        temporary: None,
                        returning: None,
                    },
                );
            }
            let mut activity = Activity::default();
            roster.reserve(&turn, &members, &mut activity, None);
            let picked = activity.assignments.keys().copied().collect::<Vec<_>>();
            let pair = if age == 32 {
                &members[2..]
            } else {
                &members[..2]
            };
            assert_eq!(picked, [pair[0].id, pair[1].id], "age={age}");
            assert_eq!(
                activity.events.contains(&"campaign_front_contact"),
                age == 32
            );
        }
    });
}

#[test]
fn a_replacement_selector_can_only_claim_current_free_members() {
    use super::tests::{base, unit, with_map};
    let mut v = base();
    v["units"] = json!(
        (0..5)
            .map(|i| unit(i, "APOC", 8 + i as i32, 19))
            .collect::<Vec<_>>()
    );
    with_map(&v, &[], |t| {
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: t.book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut roster = Roster::default();
        let mut a = Activity::default();
        a.assignments
            .insert(members[0].id, Assignment::new(Role::Scout, t.w.home, 0, 0));
        let defense = Some(crate::operations::RushDefense {
            anchor: Cell(9, 19),
            focus: None,
            toward: Cell(12, 19),
        });
        let mut policy = t.policy;
        policy.algorithms.response = |_, pool| {
            assert_eq!(pool.len(), 4);
            vec![usize::MAX, 3, 3]
        };
        roster.reserve(
            &Turn { policy, ..*t },
            &members,
            &mut a,
            defense.map(alarm::Home::Mobilize),
        );
        assert_eq!(a.assignments.len(), 2);
        assert_eq!(a.assignments[&members[0].id].role, Role::Scout);
        assert_eq!(a.assignments[&members[4].id].role, Role::Cover);
        a.assignments.remove(&members[4].id);
        roster.reserve(t, &members, &mut a, defense.map(alarm::Home::Mobilize));
        assert_eq!(a.assignments.len(), 5);
    });
}

#[cfg(test)]
mod post_tests {
    use super::*;
    use crate::{
        fronts::tests::{base, unit},
        geography::Geography,
        options::Options,
        rules::tests::compile,
        strategic::Intel,
        tracking::Registry,
    };

    // Three attackers force a minimum of six responders in the ordinary
    // selector. Three defenders already at the plant have a covering gun.
    // The remaining three are within recall distance, outside the fight.
    fn view() -> Value {
        let mut v = base();
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"post","category":"building","type":"POST","health":100,"x":8,"y":19}),
        );
        v["units"] = json!(
            (0..6)
                .map(|i| unit(i, "APOC", if i < 3 { 7 } else { 28 }, 18 + (i % 3) as i32))
                .collect::<Vec<_>>()
        );
        v["enemies"]=json!((0..3).map(|i|json!({
            "id":format!("e{i}"),"category":"vehicle","type":"APOC","health":50,"owner":"P2","x":10,"y":18+i
        })).collect::<Vec<_>>());
        v
    }

    fn inspect(v: &Value, flags: &[&str], test: impl FnOnce(&Turn, &[Member])) {
        let w = World::read(v).unwrap();
        let book = compile(
            "[BuildingTypes]\n4=NACNST\n5=POST\n6=NAWEAP\n[NACNST]\nConstructionYard=yes\nCost=3000\nStrength=1000\n[NAWEAP]\nFactory=UnitType\nCost=2000\n[POST]\nPrimary=Cannon\nArmor=steel\nStrength=600\nPower=-20\nPowered=yes\nCost=500\n[Cannon]\nDamage=150\nRange=6\nProjectile=P\nROF=15\nWarhead=WH\n[APOC]\nSpeed=8",
        );
        let g = Geography::default();
        let ids = Registry::default().advance(&w, &book);
        let policy = Options::parse(flags.iter().map(std::ffi::OsString::from))
            .unwrap()
            .policy;
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            book: &book,
            map: &g,
            ids: &ids,
            policy,
            intel: &intel,
        };
        let members = w
            .units
            .iter()
            .map(|&u| Member {
                id: ids.id(u),
                u,
                s: book.profile(u),
            })
            .collect::<Vec<_>>();
        test(&t, &members);
    }

    fn assign(c: &mut Commander, t: &Turn, members: &[Member]) -> Activity {
        let mut a = Activity::default();
        let call = c.alarm(t, &mut a, members);
        c.roster.reserve(t, members, &mut a, call);
        a
    }

    // Everyone starts halfway between two plants, with the same home job.
    fn respond(roster: &mut Roster, frame: u32, count: usize, west: usize, east: bool) {
        let mut v = base();
        v["frame"] = frame.into();
        v["tick"] = (frame / 16).into();
        v["buildings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"mill","category":"building","type":"NAWEAP",
                   "health":if east { 90 } else { 100 },"x":23,"y":19}));
        v["units"] = json!(
            (0..count)
                .map(|i| unit(i, "APOC", 14, 16 + i as i32))
                .collect::<Vec<_>>()
        );
        let mut enemies = Vec::new();
        for (x, n) in [(7, west), (21, if east { 2 } else { 0 })] {
            for i in 0..n {
                enemies.push(json!({"id":format!("e{x}-{i}"),"category":"vehicle",
                    "type":"APOC","owner":"P2","health":100,"x":x,"y":18+i}));
            }
        }
        v["enemies"] = json!(enemies);
        inspect(&v, &[], |t, members| {
            let mut a = Activity::default();
            roster.reserve(t, members, &mut a, None);
            for m in members {
                a.assignments
                    .entry(m.id)
                    .or_insert_with(|| fallback(Cell(5, 19)));
            }
            roster.plan(t, members, &mut a);
        });
    }

    #[test]
    fn the_same_alarm_does_not_swap_the_two_halves_of_a_squad() {
        let mut roster = Roster::default();
        respond(&mut roster, 4800, 8, 2, false);
        let first = roster.local.keys().copied().collect::<Vec<_>>();
        assert_eq!(first.len(), 4);
        let home = roster.seats[&first[0]].home;
        for frame in [4816, 4832, 4848] {
            respond(&mut roster, frame, 8, 2, false);
            assert_eq!(
                roster.local.keys().copied().collect::<Vec<_>>(),
                first,
                "{frame}"
            );
        }
        respond(&mut roster, 4864, 8, 1, false);
        assert_eq!(roster.local.len(), 2);
        assert!(roster.local.keys().all(|id| first.contains(id)));
        // Beyond the 80-frame screen, before the roster itself times out.
        respond(&mut roster, 4960, 8, 0, false);
        assert!(roster.local.is_empty());
        assert_eq!(roster.seats.len(), 8);
        assert!(
            roster
                .seats
                .values()
                .all(|s| s.home == home && s.temporary.is_none())
        );
    }

    #[test]
    fn a_new_hit_on_the_other_plant_can_still_recall_the_detail() {
        let mut roster = Roster::default();
        respond(&mut roster, 4800, 4, 2, false);
        assert_eq!(roster.local.len(), 4);
        assert!(roster.local.values().all(|g| g.anchor == Cell(5, 19)));
        respond(&mut roster, 4816, 4, 2, true);
        assert_eq!(roster.local.len(), 4);
        assert!(
            roster
                .local
                .values()
                .all(|g| g.anchor == Cell(23, 19) && g.hurt)
        );
    }

    #[test]
    fn an_interrupted_detail_must_compete_again_before_it_can_be_retained() {
        let mut roster = Roster::default();
        respond(&mut roster, 4800, 8, 2, false);
        let first = roster.local.keys().copied().collect::<Vec<_>>();
        respond(&mut roster, 4832, 8, 2, false);
        let next = roster.local.keys().copied().collect::<Vec<_>>();
        assert_eq!(next.len(), 4);
        assert!(next.iter().all(|id| !first.contains(id)));
        respond(&mut roster, 4848, 8, 2, false);
        assert_eq!(roster.local.keys().copied().collect::<Vec<_>>(), next);
    }

    #[test]
    fn an_operating_post_can_spare_only_the_distant_part_of_one_response() {
        for case in [
            "live",
            "low power",
            "offline",
            "construction",
            "out of range",
            "ablate",
            "second site",
        ] {
            let mut v = view();
            let mut flags = vec![];
            match case {
                "low power" => v["economy"]["powerOutput"] = 0.into(),
                "offline" => v["buildings"][1]["online"] = false.into(),
                "construction" => v["buildings"][1]["underConstruction"] = true.into(),
                "out of range" => v["buildings"][1]["x"] = 23.into(),
                "ablate" => flags.extend(["--ablate", "post-cover"]),
                "second site" => {
                    v["buildings"].as_array_mut().unwrap().push(json!({"id":"east","category":"building","type":"NAWEAP","health":100,"x":70,"y":19}));
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"far","owner":"P2","category":"vehicle","type":"APOC","health":100,"x":82,"y":19}));
                }
                _ => {}
            }
            inspect(&v, &flags, |t, members| {
                let mut c = Commander::default();
                let a = assign(&mut c, t, members);
                let spared = case == "live";
                assert_eq!(
                    a.events.contains(&"squad_post_covers"),
                    spared,
                    "{case} {:?} {}",
                    a.events,
                    c.roster.report()
                );
                for (k, m) in members.iter().enumerate() {
                    assert_eq!(
                        a.assignments.contains_key(&m.id),
                        !spared || k < 3,
                        "{case} k={k}"
                    );
                }
            });
        }
    }

    #[test]
    fn new_damage_restores_the_full_request_and_the_next_observation_can_release_it() {
        let mut c = Commander::default();
        let mut v = view();
        for (frame, health, count) in [(4800, 100, 3), (4816, 90, 6), (4832, 90, 3)] {
            v["frame"] = frame.into();
            v["buildings"][0]["health"] = health.into();
            inspect(&v, &[], |t, members| {
                let a = assign(&mut c, t, members);
                assert_eq!(
                    a.assignments.len(),
                    count,
                    "frame {frame} hp {health} {:?}",
                    a.events
                );
            });
        }
    }

    #[test]
    fn coverage_cannot_reassign_a_missing_guard_split_a_team_or_survive_its_frame() {
        inspect(&view(), &[], |t, members| {
            for case in ["scout", "selector", "stale", "team", "rear"] {
                let mut c = Commander::default();
                let mut a = Activity::default();
                let mut policy = t.policy;
                let Some(alarm::Home::Covered(mut cover)) = c.alarm(t, &mut a, members) else {
                    panic!("missing live post")
                };
                match case {
                    "scout" => {
                        a.assignments.insert(
                            members[0].id,
                            Assignment::new(Role::Scout, Cell(80, 20), 0, 0),
                        );
                    }
                    "selector" => {
                        policy.algorithms.response = |_, _| vec![1, 2, 3, 4, 5, usize::MAX]
                    }
                    "stale" => cover.frame -= 16,
                    "rear" => a.rear_alarm = Some(t.w.home),
                    "team" => {
                        for m in [members[0], members[3]] {
                            c.roster.seats.insert(
                                m.id,
                                Seat {
                                    home: 17,
                                    job: fallback(t.w.home),
                                    seen: t.w.frame,
                                    since: 0,
                                    temporary: None,
                                    returning: None,
                                },
                            );
                        }
                    }
                    _ => unreachable!(),
                }
                c.roster.reserve(
                    &Turn { policy, ..*t },
                    members,
                    &mut a,
                    Some(alarm::Home::Covered(cover)),
                );
                assert_eq!(
                    a.events.contains(&"squad_post_covers"),
                    case == "team",
                    "{case}"
                );
                assert!(a.assignments.contains_key(&members[3].id), "{case}");
                assert_eq!(
                    a.assignments.len(),
                    match case {
                        "team" => 4,
                        "selector" => 5,
                        _ => 6,
                    },
                    "{case}"
                );
                if case == "scout" {
                    assert_eq!(a.assignments[&members[0].id].role, Role::Scout);
                } else if case == "selector" {
                    assert!(!a.assignments.contains_key(&members[0].id));
                }
            }
        });
    }
}
