//! Persistent maneuver groups and temporary, geographically local responses.
//! Actor is a conservative correspondence from Registry. Ambiguous actors can
//! join the nearest coherent group as new members, never inherit a command.
use super::*;
mod partition;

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
}
fn arm(m: Member) -> &'static str {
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

impl Roster {
    fn incidents(&mut self, t: &Turn, members: &[Member]) {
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
            let site = nearby_site(t, p)
                .filter(|q| q.d(p) <= (reach + if special { 7 } else { 4 }).clamp(7, 15).pow(2));
            let Some(anchor) = site.or(harmed) else {
                continue;
            };
            let value =
                crate::valuation::strength(e.stats, e.object.hp.unwrap_or(100).clamp(20, 100))
                    .min(10000);
            hits.push((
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
        for (_, anchor, p, value, hurt) in hits {
            let g = self.merge(t, anchor, Some(p), hurt);
            if let Some(g) = g {
                g.weight += value;
                g.count += 1;
            }
        }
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
            .sort_by_key(|g| (Reverse((g.observed, g.hurt, g.weight)), g.id));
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
                });
                self.alarms.len() - 1
            }
            None => return None,
        };
        let g = &mut self.alarms[idx];
        g.hurt |= hurt;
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
                g.rally = q;
            }
            g.threat = Some(p);
        }
        Some(g)
    }

    /// Select only nearby capable responders. Prefer pulling a coherent
    /// existing task group instead of peeling one unit from several squads.
    fn rally(&self, t: &Turn, members: &[Member], a: &Activity) -> BTreeMap<Actor, Incident> {
        let mut local = BTreeMap::new();
        let mut teams: BTreeMap<u32, Vec<&Member>> = BTreeMap::new();
        for m in members {
            if let Some(seat) = self.seats.get(&m.id)
                && seat.temporary.is_none()
            {
                teams.entry(seat.home).or_default().push(m);
            }
        }
        for g in &self.alarms {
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
            let retained =
                |m: &Member| self.seats.get(&m.id).and_then(|x| x.temporary) == Some(g.id);
            let candidate = |m: &Member, limit: i32| -> Option<(i32, i32)> {
                let p = m.u.pos;
                if t.intel.directive.operation.advancing
                    && crate::valuation::anti_air(m.s).0 > 0
                    && !nearby.iter().any(|e| e.stats.air)
                    && t.intel
                        .directive
                        .operation
                        .tank
                        .is_some_and(|s| crate::operations::power(m.u, m.s, s) == 0)
                {
                    return None;
                }
                let kept = retained(m);
                let dist = p.d(g.rally).isqrt();
                if dist > limit
                    || t.intel.knowledge.avoid(p, g.rally) && dist > 3
                    || a.assignments
                        .get(&m.id)
                        .is_some_and(|o| o.role == Role::Scout && dist > 7)
                    || m.u.hp.is_some_and(|hp| hp < 25) && !kept && dist > 5
                    || self.alarms.iter().any(|h| {
                        h.id != g.id
                            && h.observed == t.w.frame
                            && h.anchor.d(p) + 16 < g.anchor.d(p)
                    })
                {
                    return None;
                }
                let mut eta = i32::MAX;
                let mut max_rate = 0;
                for e in &nearby {
                    let hit = m.s.hit(&e.stats);
                    if hit.damage <= 0 && !m.s.can_control(&e.stats) {
                        continue;
                    }
                    let reach = hit.range.max(m.s.primary.range).max(m.s.secondary.range);
                    let gap = (point(p).distance(point(e.center())) - reach).max(0);
                    let time = gap / m.s.speed.max(1);
                    eta = eta.min(time);
                    let rate = if hit.damage > 0 {
                        crate::valuation::output(m.s, &e.stats) / 10
                    } else {
                        250
                    };
                    max_rate = max_rate.max(rate.clamp(0, 500) as i32);
                }
                if !nearby.is_empty() && eta == i32::MAX {
                    return None;
                }
                if nearby.is_empty() && !kept && !g.hurt {
                    return None;
                }
                if nearby.is_empty() && m.s.primary.base <= 0 {
                    return None;
                }
                let defended = a.assignments.get(&m.id).is_some_and(|o| {
                    o.role == Role::Intercept && o.focus.is_some_and(|q| q.d(g.rally) <= 196)
                });
                let cost = eta.min(240) + dist * 3
                    - max_rate / 10
                    - 80 * i32::from(kept)
                    - 36 * i32::from(defended);
                Some((cost, m.strength()))
            };
            let minimum = if g.count >= 3 {
                (g.count + 3).min(12)
            } else if g.hurt || g.count == 2 {
                4
            } else {
                2
            };
            let maximum = if g.count <= 1 && !g.hurt {
                3
            } else {
                (2 * g.count + 5).min(24)
            };
            let mut total = 0;
            let mut selected = 0;
            let mut squads = Vec::new();
            for (&team, ms) in &teams {
                let mut group = Vec::new();
                let mut score = 0;
                for &m in ms {
                    if local.contains_key(&m.id) {
                        continue;
                    }
                    let limit = if retained(m) {
                        28
                    } else if g.hurt || g.count >= 3 {
                        24
                    } else {
                        19
                    };
                    if let Some((cost, strength)) = candidate(m, limit) {
                        score += cost;
                        group.push((m, strength));
                    }
                }
                if group.len() >= 2 {
                    squads.push((score / group.len() as i32, team, group));
                }
            }
            squads.sort_by_key(|x| (x.0, x.1));
            for (_, _, group) in squads {
                if selected >= maximum {
                    break;
                }
                if selected >= minimum && total >= g.weight * 13 / 10 && g.observed == t.w.frame {
                    break;
                }
                for (m, strength) in group.into_iter().take(maximum - selected) {
                    local.insert(m.id, *g);
                    total += strength;
                    selected += 1;
                }
            }
            let mut pool = members
                .iter()
                .filter_map(|m| {
                    if local.contains_key(&m.id) {
                        return None;
                    }
                    let limit = if retained(m) {
                        22
                    } else if g.hurt || g.count >= 3 {
                        18
                    } else {
                        13
                    };
                    let (cost, strength) = candidate(m, limit)?;
                    Some((cost, m.id, strength))
                })
                .collect::<Vec<_>>();
            pool.sort_unstable();
            for (_, id, value) in pool {
                if selected >= maximum {
                    break;
                }
                if selected >= minimum && total >= g.weight * 13 / 10 && g.observed == t.w.frame {
                    break;
                }
                total += value;
                selected += 1;
                local.insert(id, *g);
            }
        }
        local
    }

    pub(super) fn reserve(&mut self, t: &Turn, members: &[Member], a: &mut Activity) {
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
        self.incidents(t, members);
        self.local = self.rally(t, members, a);
        let op = &t.intel.directive.operation;
        if (t
            .policy
            .knobs
            .get(crate::params::P::SquadsClearAlarmsAdvancing)
            != 0
            && op.advancing)
            || (t
                .policy
                .knobs
                .get(crate::params::P::SquadsClearAssaultAlarms)
                != 0
                && op.assault
                && !op.recall)
        {
            self.local.clear();
        }
        if op.advancing
            && let Some(goal) = op.goal
            && !self.local.is_empty()
        {
            // A loss on the approach is precisely what an offensive column
            // is meant to respond to. Reserving the same members as a new
            // local alarm removed their weight and sent the other half home.
            // Keep the squad together through the real strength recheck,
            // including an ordered withdrawal if it no longer passes.
            let in_column = |id: &Actor| {
                self.seats.get(id).is_some_and(|seat| {
                    seat.job.role == Role::Advance
                        && seat.job.goal.d(goal) <= 64
                        && now.saturating_sub(seat.seen) <= 32
                })
            };
            let front = members
                .iter()
                .filter(|m| in_column(&m.id))
                .map(|m| m.u.pos)
                .collect::<Vec<_>>();
            let count = self.local.len();
            self.local.retain(|id, g| {
                let Some(u) = t.ids.get(*id) else { return true };
                let committed = in_column(id)
                    && crate::operations::is_ours(t, u)
                    && op
                        .tank
                        .is_some_and(|s| crate::operations::power(u, t.book.profile(u), s) > 0);
                let home_alarm = g.anchor.d(goal) > 32 * 32;
                if committed && home_alarm {
                    return false;
                }
                if g.anchor.d(goal) > 32 * 32
                    || nearby_site(t, g.anchor).is_some()
                    || g.threat.is_some_and(|q| nearby_site(t, q).is_some())
                    || op.escort.is_some_and(|p| p.d(g.anchor) <= 225)
                    || a.assignments.contains_key(id)
                    || t.w.units.iter().any(|v| {
                        v.pos.d(g.anchor) <= 121
                            && (t.book.yard_for(v.code).is_some()
                                || t.book.has_role(v.code, UnitRole::Miner))
                    })
                {
                    return true;
                }
                // A replacement id in the middle of the column may be
                // evaluated afresh. Never pass along an old order or actor.
                let attached = in_column(id)
                    || !self.seats.contains_key(id)
                        && front.iter().filter(|p| p.d(u.pos) <= 49).take(2).count() == 2;
                !(attached
                    && crate::operations::is_ours(t, u)
                    && op
                        .tank
                        .is_some_and(|s| crate::operations::power(u, t.book.profile(u), s) > 0))
            });
            if count > self.local.len() {
                a.events.push("campaign_front_contact");
            }
        }
        // Reserve an actual local response before requesting reinforcements.
        for (&id, g) in &self.local {
            let mut o = Assignment::new(
                if g.threat.is_some() {
                    Role::Intercept
                } else {
                    Role::Cover
                },
                g.rally,
                0,
                0,
            );
            o.focus = g.threat;
            o.group = Some(g.id);
            a.assignments.insert(id, o);
        }
    }

    pub(super) fn plan(&mut self, t: &Turn, members: &[Member], a: &mut Activity) {
        let now = t.w.frame;
        let mut tickets = Vec::with_capacity(members.len());
        let mut intents = Vec::with_capacity(members.len());
        let mut ordered = members.to_vec();
        ordered.sort_by_key(|m| (!self.seats.contains_key(&m.id), !m.core(), m.id));
        let mut groups: BTreeMap<u32, Vec<Member>> = BTreeMap::new();
        let mut tally = BTreeMap::new();
        for m in ordered {
            let prev = self.seats.get(&m.id).copied();
            let threat = self.local.get(&m.id).copied();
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
                        if proposed.role == Role::Intercept {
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
                let index = tally.entry(g.id).or_insert(0usize);
                let mut o = Assignment::new(
                    if g.threat.is_some() {
                        Role::Intercept
                    } else {
                        Role::Cover
                    },
                    g.rally,
                    *index,
                    job.lane,
                );
                o.focus = g.threat;
                *index += 1;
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
            order.group = Some(id);
            a.assignments.insert(m.id, order);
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
                o.station = Some(q);
            }
        }
    }
}
