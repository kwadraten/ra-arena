//! Strategic columns are allowed to be far apart. Readiness and mutual
//! support depend on arrival time at the same engagement, not a single
//! median across the whole army.
use super::*;
use crate::params::P;
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Wave {
    since: u32,
    strength: i32,
    target: Option<Cell>,
    rest: u32,
}

#[derive(Default)]
pub(super) struct Force {
    pub value: i32,
    pub core: usize,
    pub fit: usize,
    pub spread: i32,
    pub shots: usize,
    pub eta: i32,
    pub center: Option<Cell>,
    pub joint: i32,
    pub ready: bool,
    pub attack: bool,
}

pub(super) fn contact(m: &Member, goal: Cell) -> i32 {
    crate::operations::contact_time(m.u.pos, goal, &m.s)
}
fn rear(m: &Member) -> bool {
    !m.core() && !m.s.demolition && (m.s.speed < 14 || !m.s.armed_on_ground())
}

pub(super) fn count_for(core: usize, capacity: usize) -> usize {
    let lanes = 1 + core.saturating_sub(1) / 5;
    capacity.clamp(1, lanes)
}

/// Group count policy:
/// - Below 20 units, keep a single unified group.
/// - At 20+ units, split into ~10-unit groups each having at least 6 armored units.
pub(super) fn group_count(total: usize, core: usize, capacity: usize) -> usize {
    if total < 20 {
        return 1;
    }
    let by_size = total / 10;
    let by_armor = core / 6;
    capacity.clamp(1, by_size.min(by_armor).max(1))
}

/// Evaluate whether `group` wins a Lanchester Square Law engagement against
/// enemy units/defenses within `radius` cells of `target`.
pub(super) fn lanchester_can_win(t: &Turn, group: &[Member], target: Cell, radius: i32) -> bool {
    if !t.policy.knobs.on("lanchester-power") || group.is_empty() {
        return true;
    }
    use buro_strategy::lanchester::{EngagementContext, ForceEntry, evaluate};
    // The defenders are on the field now. Preserve the separation between
    // the first wing to reach them and any distant followers.
    let own_entries =
        crate::operations::attackers(group.iter().map(|m| (m.u, &m.s)), target, 0, 1200);
    if own_entries.is_empty() {
        return true;
    }
    let r2 = radius * radius;
    let mut enemy_entries = Vec::new();
    for (idx, e) in t
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.stats.body_known && e.center().d(target) <= r2)
        .take(48)
        .enumerate()
    {
        enemy_entries.push(ForceEntry {
            profile: e.stats.lanchester_profile((idx + 1) as u16),
            count_hundredths: 100,
            arrival_frame: 0,
            opening_delay: 0,
            hp_pct: e.object.hp.unwrap_or(100).clamp(1, 100),
        });
    }
    if enemy_entries.is_empty() {
        return true;
    }
    let ctx = EngagementContext::default();
    evaluate(&own_entries, &enemy_entries, &ctx).win_prob_bps >= 5200
}

/// Compute a walkable centroid for merging groups.
pub(super) fn merge_centroid(t: &Turn, members: &[Member]) -> Option<Cell> {
    if members.is_empty() {
        return None;
    }
    let sx: i32 = members.iter().map(|m| m.u.pos.0).sum();
    let sy: i32 = members.iter().map(|m| m.u.pos.1).sum();
    let n = members.len() as i32;
    let raw = Cell(sx / n, sy / n);
    let ok = |p: Cell| {
        t.map.atlas.inside(p) && (!t.map.has_terrain() || (t.map.walk(p) && !t.map.obstruction(p)))
    };
    if ok(raw) {
        return Some(raw);
    }
    for r in 1..=4 {
        for (dx, dy) in [
            (r, 0),
            (-r, 0),
            (0, r),
            (0, -r),
            (r, r),
            (-r, r),
            (r, -r),
            (-r, -r),
        ] {
            let p = Cell(raw.0 + dx, raw.1 + dy);
            if ok(p) {
                return Some(p);
            }
        }
    }
    members.first().map(|m| m.u.pos)
}

/// Choose a step from `from` toward `to` that avoids enemy fire when the direct
/// line is exposed.
pub(super) fn avoid_enemy_step(t: &Turn, from: Cell, to: Cell, s: Stats) -> Cell {
    let mid = Cell((from.0 + to.0) / 2, (from.1 + to.1) / 2);
    if withdraw::exposed(t, mid, s) == 0 && withdraw::exposed(t, to, s) == 0 {
        return to;
    }
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let len = (dx * dx + dy * dy).isqrt().max(1);
    let px = (-dy * 8 / len).clamp(-10, 10);
    let py = (dx * 8 / len).clamp(-10, 10);
    let candidates = [
        to,
        Cell(mid.0 + px, mid.1 + py),
        Cell(mid.0 - px, mid.1 - py),
        Cell(from.0 + px, from.1 + py),
        Cell(from.0 - px, from.1 - py),
        t.w.home,
    ];
    candidates
        .into_iter()
        .filter(|&p| {
            t.map.atlas.inside(p)
                && (!t.map.has_terrain() || (t.map.walk(p) && !t.map.obstruction(p)))
                && !t.intel.knowledge.avoid(from, p)
        })
        .min_by_key(|&p| (withdraw::exposed(t, p, s), p.d(to)))
        .unwrap_or(to)
}

fn strength(d: Stats, health: i32) -> i32 {
    crate::valuation::strength(d, health).min(8500)
}
/// Project the defensive force that can meet this wave. A remote unit
/// harassing our base should not also defend its own factory at full value.
fn resistance(t: &Turn, goal: Cell, tank: Stats, eta: i32, uncertain: i32) -> i32 {
    let mut infantry = 0i64;
    let mut assets = 0i64;
    let mut seen = 0;
    let mut observe = |stats: Stats, cell: Cell, hp: i32, q: i32| {
        let h = stats.hit(&tank);
        if h.damage <= 0 || stats.aircraft && stats.speed <= 0 {
            return;
        }
        let distance = point(cell).distance(point(goal));
        let gap = (distance - h.range - 5 * SCALE).max(0);
        let value = i64::from(strength(stats, hp)) * i64::from(q) / 100;
        if stats.building {
            if gap <= 0 {
                assets += value + value.min(400)
            }
            return;
        }
        seen += value;
        if gap > 0 && stats.speed <= 0 {
            return;
        }
        let time = gap / stats.speed.max(1);
        // A mobile contact might turn around, but that is not inevitable.
        let weight = if gap == 0 {
            100
        } else if time <= eta.clamp(48, 480) + 96 {
            70
        } else if time <= eta + 256 {
            30
        } else {
            0
        };
        infantry += value * weight / 100;
    };
    if t.intel.knowledge.contacts.is_empty() {
        for e in t.intel.targets.iter().filter(|e| e.enemy).take(256) {
            observe(e.stats, e.center(), e.object.hp.unwrap_or(100), 100);
        }
    } else {
        for c in t.intel.knowledge.contacts.iter().take(384) {
            let stats = t.book.get(&c.code, &c.category, 0, None);
            observe(stats, c.cell, c.health, c.quality);
        }
    }
    let unknown = (i64::from(uncertain) - seen).max(0);
    let reserve = if t.map.visible(goal) {
        unknown / 8
    } else {
        unknown / 3
    };
    (assets + infantry + reserve).min(200_000) as i32
}

pub(super) fn assess(group: &[Member], goal: Cell, formation: bool) -> Force {
    let core = group
        .iter()
        .filter(|m| m.core() && m.s.armed_on_ground())
        .copied()
        .collect::<Vec<_>>();
    let front = if core.is_empty() { group } else { &core };
    if front.is_empty() {
        return Force::default();
    }
    let mut arrivals = front.iter().map(|m| contact(m, goal)).collect::<Vec<_>>();
    arrivals.sort_unstable();
    let eta = arrivals[arrivals.len() / 2];
    let (fit, spread, shots) = formation::fit(front, goal);
    let value = group
        .iter()
        .filter(|m| m.s.armed_on_ground())
        .map(|m| {
            if contact(m, goal) <= eta + 112 {
                m.strength()
            } else {
                m.strength() / 5
            }
        })
        .sum();
    let ready = !formation
        || (front.len() <= 2 && spread <= 6)
        || (fit * 3 >= 2 * front.len() && spread <= 10)
        || shots * 2 >= front.len()
        || arrivals[front.len() * 2 / 3].saturating_sub(arrivals[0]) <= 96
            && fit * 2 >= front.len();
    Force {
        value,
        core: core.len(),
        fit,
        spread,
        shots,
        eta,
        center: Some(formation::center(front)),
        ready,
        ..Default::default()
    }
}

/// Send a majority on the main approach, reserving two or more vehicles
/// for each flank. Keep previous lanes while there are still vacancies.
pub(super) fn divide<'a>(
    c: &Commander,
    mut free: Vec<Member<'a>>,
    n: usize,
    goal: Cell,
) -> Vec<Vec<Member<'a>>> {
    let mut wings = vec![Vec::new(); n];
    let total = free.iter().filter(|m| m.core()).count();
    let side = if n == 1 {
        0
    } else {
        (total / (n + 1)).max(2).min(total / n)
    };
    let mut remaining = vec![side; n];
    remaining[0] = total - side * (n - 1);
    let last = |id| {
        c.stable
            .get(&id)
            .filter(|r| {
                r.1 < n
                    && matches!(
                        r.0,
                        Role::Blockade
                            | Role::Advance
                            | Role::Patrol
                            | Role::Rally
                            | Role::Withdraw
                    )
            })
            .map(|r| r.1)
    };
    free.sort_by_key(|m| {
        (
            !m.core(),
            last(m.id).is_none(),
            m.s.speed,
            m.u.pos.d(goal),
            m.id,
        )
    });
    for m in free {
        let lane = (0..n)
            .filter(|&j| !m.core() || remaining[j] > 0)
            .min_by_key(|&j| {
                let distance = c.network.lanes.get(j).map_or(0, |l| {
                    if let Some(p) = l.cells.get(l.nearest(m.u.pos)) {
                        p.d(m.u.pos).isqrt()
                    } else {
                        0
                    }
                });
                let balance = if m.core() {
                    -(remaining[j] as i32)
                } else {
                    wings[j].len() as i32
                };
                // Leave the longer approaches for faster vehicles.
                let detour = c.network.lanes.get(j).map_or(0, |l| {
                    let extra = l.length.saturating_sub(c.network.lanes[0].length) as i32;
                    (extra * SCALE / (10 * m.s.speed.max(1) * 64)).min(20)
                });
                (
                    distance.min(24) + detour + balance * 2 - i32::from(last(m.id) == Some(j)) * 28,
                    j,
                )
            })
            .unwrap_or(0);
        if m.core() {
            remaining[lane] = remaining[lane].saturating_sub(1)
        }
        wings[lane].push(m);
    }
    wings
}

fn pressure_tank(t: &Turn, a: &Activity, m: &Member) -> bool {
    a.free_for_front(m.id)
        && m.u.category == "vehicle"
        && m.u.hp.is_some_and(|p| p >= 60)
        && m.u.can("march")
        && !m.s.naval
        && !m.s.primary.spawner
        && !m.s.secondary.spawner
        && t.book.has_role(m.u.code, UnitRole::Tank)
        && crate::valuation::line(m.s, m.u.category)
        && crate::operations::is_ours(t, m.u)
}

fn committed(a: &Activity) -> usize {
    a.assignments
        .values()
        .filter(|o| matches!(o.detachment, Some(Detachment::Flank)) || o.role == Role::Raid)
        .count()
}

impl Commander {
    /// A funded sector patrol may harass one worker in its own area while
    /// the column attacks. Keep the patrol's route, roster and pursuit leash.
    pub(super) fn patrol_focus(
        &self,
        t: &Turn,
        a: &Activity,
        squad: &[Member],
        site: Cell,
    ) -> Option<(Actor, Cell)> {
        let d = &t.intel.directive;
        let op = &d.operation;
        if !op.has_column()
            || op.clear
            || d.raid_limit() <= committed(a)
            || d.local_pressure > 0
            || a.rear_alarm.is_some()
            || self.stats.threats > 0
            || !t.policy.knobs.on("campaign-pressure")
            || !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && e.miner && site.d(e.center()) <= 36)
        {
            return None;
        }
        for &e in swipes(t, site, Sortie::Pressure)
            .filter(|e| e.miner && site.d(e.center()) <= 36)
            .take(4)
        {
            let goal = lead(t, e);
            if site.d(goal) > 36 {
                continue;
            }
            if let Some(m) = squad
                .iter()
                .filter(|m| m.u.pos.d(site) <= 16 * 16 && pressure_tank(t, a, m))
                .filter(|m| {
                    let hit = m.s.hit(&e.stats);
                    hit.damage > 0
                        && hit.reload > 0
                        && point(m.u.pos).distance(point(e.center())) <= hit.range + 5 * SCALE
                        && can_press(t, m, e, goal)
                })
                .min_by_key(|m| (m.u.pos.d(e.center()), m.id))
            {
                return Some((m.id, e.center()));
            }
        }
        None
    }

    /// Both deployment paths consume the same optional budget. The free
    /// pool already excludes guards, escorts, scouts and relief parties.
    pub(super) fn press_supply(
        &self,
        t: &Turn,
        a: &mut Activity,
        free: &mut Vec<Member>,
        objective: Cell,
    ) -> bool {
        let d = &t.intel.directive;
        let limit = d.miner_limit(t.policy);
        if limit == 0
            || free.len() < 3
            || a.rear_alarm.is_some()
            || self.stats.threats > 0
            || self.wave == wave::Wave::March
            || !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && e.miner || d.raid_limit() > 0 && e.denial_value(t.book) > 0)
        {
            return false;
        }
        let used = committed(a);
        let budget = limit.saturating_sub(used);
        if budget == 0 {
            return false;
        }
        let tanks = free
            .iter()
            .filter(|m| pressure_tank(t, a, m))
            .copied()
            .collect::<Vec<_>>();
        let budget = budget.min(tanks.len().saturating_sub(2));
        if budget == 0 {
            return false;
        }
        for &e in swipes(t, objective, Sortie::Pressure)
            .filter(|e| e.miner || d.raid_limit() > used)
            .take(4)
        {
            // A demonstrable, quick production or tech kill can outrank
            // disruption. It cannot spend the worker-only allowance.
            let count = if e.miner {
                if e.stats.hp(e.object) > 350 { 2 } else { 1 }
            } else {
                1
            };
            if send(
                t,
                &tanks,
                &mut a.assignments,
                Sortie::Pressure,
                e,
                count.min(budget),
                &self.routes,
            ) {
                free.retain(|m| !a.assignments.contains_key(&m.id));
                a.events.push(if e.miner {
                    "raid_miner"
                } else {
                    "raid_industry"
                });
                return true;
            }
        }
        false
    }

    pub(super) fn deploy_columns(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        mut free: Vec<Member>,
        objective: Cell,
        hubs: &[response::Hub],
        home: Cell,
    ) {
        if free.is_empty() {
            return;
        }
        let w = t.w;
        let d = &t.intel.directive;
        let now = w.frame;
        let long = self.origins.main.unwrap_or(w.home).d(objective) > 2500;
        let attack_allowed = d.attack()
            && !d.trade.active()
            && (d.operation.required == 0 || d.operation.allocation.now.assault);
        let exhausted = d.phase == Phase::Finish
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
                && w.frame > 128
                && w.count_codes(t.book.codes_of_role(UnitRole::Mcv)) == 0
                && d.phase != Phase::Rebuild;
        let core = free.iter().filter(|m| m.core()).count();
        let alert = a.rear_alarm.is_some() || self.stats.threats > 0;
        let emergency = alert
            && (d.local_pressure > d.field.max(2200) / 2
                || d.local_pressure > 1400
                    && w.bases
                        .iter()
                        .any(|b| b.hp.unwrap_or(100) < 55 && t.book.kind(b.code) == Kind::ConYard));
        let mut strength = free.iter().map(Member::strength).sum::<i32>();
        let refill = !exhausted
            && (matches!(d.phase, Phase::Rebuild | Phase::Recover | Phase::Regroup)
                || d.losses > i64::from(strength) / 2 && d.losses > 1600);
        let near = t
            .intel
            .targets
            .iter()
            .any(|e| e.enemy && e.stats.building && e.center().d(objective) < 400);
        let wide = long && t.policy.knobs.on("lanes");
        let lanes = group_count(
            free.len(),
            core,
            if wide { self.network.lanes.len() } else { 1 },
        );
        let routes = self.posts(t, a, objective, home, hubs, lanes);
        // Fast armor should not stop at a median occupied by slow foot units.
        // Foot soldiers are useful along the approach to a mine or producer.
        let cleanup = self.cleared(t, objective, alert);
        if !cleanup && core >= 3 && !exhausted {
            let armor_eta = free
                .iter()
                .filter(|m| m.core())
                .map(|m| contact(m, objective))
                .min()
                .unwrap_or(0);
            let mut foot = 0;
            free.retain(|m| {
                if !rear(m) || (!long && contact(m, objective) <= armor_eta + 320) {
                    return true;
                }
                let lane = (foot / 3) % lanes;
                let (role, p) = if foot % 4 == 0 {
                    (
                        if t.policy.knobs.on("squads") {
                            Role::Patrol
                        } else {
                            Role::Cover
                        },
                        home,
                    )
                } else if let Some(k) = a.bridgehead.filter(|p| p.d(m.u.pos) < 900) {
                    (Role::Patrol, k)
                } else {
                    (Role::Patrol, routes[lane].1)
                };
                a.assignments
                    .insert(m.id, Assignment::new(role, p, foot / lanes, lane));
                foot += 1;
                false
            });
        }
        // No central column is needed at a cleared seat. A visible survivor
        // still merits a raid if every cell has already been explored.
        let raiders = if cleanup {
            free.len()
        } else if refill || emergency {
            0
        } else {
            let assigned = a
                .assignments
                .values()
                .filter(|o| matches!(o.detachment, Some(Detachment::Flank)))
                .count();
            d.raid_limit()
                .saturating_sub(assigned)
                .min(core.saturating_sub(4))
        };
        let pressing =
            !cleanup && !refill && !emergency && self.press_supply(t, a, &mut free, objective);
        let sortie = if cleanup {
            Sortie::Pursuit
        } else {
            Sortie::Raid
        };
        if !pressing
            && raiders > 0
            && let Some(&e) = swipes(t, objective, sortie).next()
        {
            let count = if e.stats.hp(e.object) > 350 { 2 } else { 1 };
            send(
                t,
                &free,
                &mut a.assignments,
                sortie,
                e,
                count.min(raiders),
                &self.routes,
            );
            free.retain(|m| !a.assignments.contains_key(&m.id))
        }
        if free.is_empty() {
            return;
        }
        let core = free.iter().filter(|m| m.core()).count();
        let n = count_for(core, lanes);
        self.waves.resize_with(n, Wave::default);
        let target = if a.outlook.rich && long {
            a.outlook.army_target.clamp(
                t.policy.knobs.get(P::FrontsPushRichMin) as usize,
                t.policy.knobs.get(P::FrontsPushRichMax) as usize,
            )
        } else {
            d.push.clamp(
                t.policy.knobs.get(P::FrontsPushMin) as usize,
                t.policy.knobs.get(P::FrontsPushMax) as usize,
            )
        };
        let use_formation = t.policy.knobs.on("formation");
        let leader = free
            .iter()
            .filter(|m| m.core() && m.s.armed_on_ground())
            .max_by_key(|m| m.strength())
            .unwrap_or(&free[0])
            .s;
        let reference = t.intel.directive.operation.tank.unwrap_or(leader);
        strength = free.iter().map(Member::strength).sum();
        let groups = divide(self, free, n, objective);
        let mut status = groups
            .iter()
            .map(|g| assess(g, objective, use_formation))
            .collect::<Vec<_>>();
        let known = t
            .intel
            .knowledge
            .primary()
            .map_or(0, |p| p.field.clamp(0, 200000) as i32);
        let uncertainty = known.max(self.peak * 2 / 3);
        let risk = resistance(t, objective, reference, status[0].eta, uncertainty);
        let safety = if long && !t.map.visible(objective) {
            750
        } else {
            250
        };
        let gate = risk + safety * t.policy.knobs.get(P::FrontsGateRiskPct) / 100;
        self.stats.strength = strength;
        self.stats.gate = gate;
        self.stats.resistance = risk;
        self.stats.mustering = status.iter().map(|s| s.fit).sum();
        self.stats.in_reach = status.iter().map(|s| s.shots).sum();
        self.stats.spread = status.iter().map(|s| s.spread).max().unwrap_or(0);
        let ready_count = status
            .iter()
            .filter(|s| s.ready)
            .map(|s| s.core)
            .sum::<usize>();
        let search_map = !alert
            && self.last_contact.is_none()
            && !self.surveys.is_empty()
            && (t.map.visible(objective) || now > 12000 && !near);
        // Visit every gap before assigning escorts. Prefer a scout already
        // en route, then the quickest safe arrival. Never send the whole army
        // to the same last pocket of shroud.
        let mut pairs = BTreeMap::new();
        if cleanup {
            for &goal in self.surveys.iter().chain(&self.surveys) {
                if let Some(m) = groups
                    .iter()
                    .flatten()
                    .filter(|m| {
                        m.s.speed > 0
                            && !pairs.contains_key(&m.id)
                            && !t.intel.knowledge.avoid(m.u.pos, goal)
                    })
                    .min_by_key(|m| {
                        let continuing = self.routes.get(&m.id).is_some_and(|r| {
                            r.mission.role == Role::Sweep && r.mission.goal == goal
                        });
                        (
                            Reverse(continuing),
                            m.u.pos.d(goal).isqrt() * SCALE / m.s.speed,
                            Reverse(m.s.sight),
                            m.id,
                        )
                    })
                {
                    pairs.insert(m.id, goal);
                }
            }
        }
        for lane in 0..n {
            let mut joined = 0;
            let mut weight = 0;
            for wing in &status {
                if !wing.ready || (wing.eta - status[lane].eta).abs() > 144 {
                    continue;
                }
                joined += wing.core;
                weight += wing.value;
            }
            let unit = &mut status[lane];
            let Some(center) = unit.center else { continue };
            unit.joint = weight;
            let foes = nearby_value(t, center).0;
            let safe = foes <= unit.value * 3 / 2 || foes <= 650;
            let siege = groups[lane].iter().any(|m| {
                m.s.primary.range >= 10 * SCALE
                    || m.s.secondary.range >= 10 * SCALE
                    || m.s.primary.spawner
                    || m.s.secondary.spawner
            });
            let enough = weight >= gate || (siege && unit.shots >= 1 && weight >= risk * 4 / 5);
            use buro_strategy::outlook::Goal;
            let close = center.d(objective) < 1156;
            let clear = near && risk < 1200 && joined >= 3;
            let launch = unit.ready
                && enough
                && safe
                && (ready_count >= target || strength >= 10500 || clear)
                && (joined >= target.min(4) || weight >= 5200 || clear)
                && (!long || core >= target || clear || now >= 14000);
            let wave = &mut self.waves[lane];
            let was = wave.target.is_some_and(|q| q.d(objective) < 400);
            let attrition = was && (unit.value * 2 < wave.strength || !safe);
            let recall = refill || emergency && !close || attrition;
            if !exhausted && recall && was {
                wave.target = None;
                wave.rest = now.saturating_add(320);
                a.events.push("front_wave_recalled");
            }
            let flank = unit.core >= 2 && joined >= target.min(4) && weight >= gate;
            let sustain = was
                && safe
                && unit.value >= wave.strength / 2
                && (now.saturating_sub(wave.since) < 512
                    || near && close && weight >= risk * 4 / 5);
            unit.attack = attack_allowed
                && (exhausted
                    || !recall
                        && now >= wave.rest
                        && (launch && (lane == 0 || flank || clear) || sustain));
            if unit.attack && !was {
                wave.target = Some(objective);
                wave.strength = unit.value;
                wave.since = now;
                a.events.push("front_wave_committed");
            } else if !unit.attack && !recall {
                wave.target = None;
            }
            self.stats.advance |= unit.attack;
            let pressure = t.policy.knobs.on("containment")
                && d.phase.permits_pressure(d.development.goal)
                && !d.operation.halted()
                && !d.trade.active()
                && (known <= 0 || i64::from(strength) * 2 >= i64::from(known) * 3)
                && !emergency
                && !refill
                && (attack_allowed
                    || d.development.goal == Some(Goal::Contain)
                    || near && strength >= 3000 && d.phase != Phase::Establish
                    || close)
                && (core >= 3 || close && unit.core >= 2)
                && (!long || core >= target.min(5) || now > 6400 || near && close)
                && self.origins.main.unwrap_or(w.home).d(objective) >= 784
                && safe;
            for (column, m) in groups[lane].iter().enumerate() {
                let fallback = hubs
                    .iter()
                    .min_by_key(|h| h.pos.d(m.u.pos))
                    .map_or(home, |h| h.pos);
                let (role, goal) = if !exhausted && (recall || now < wave.rest) {
                    if m.u.pos.d(fallback) > 256 {
                        (Role::Withdraw, fallback)
                    } else {
                        (Role::Cover, fallback)
                    }
                } else if cleanup {
                    pairs
                        .get(&m.id)
                        .map_or((Role::Cover, fallback), |&p| (Role::Sweep, p))
                } else if search_map && (unit.attack || core >= 3 || exhausted) {
                    (
                        Role::Sweep,
                        self.surveys[(column / 2 + lane) % self.surveys.len()],
                    )
                } else if unit.attack {
                    (Role::Advance, objective)
                } else if pressure {
                    (Role::Blockade, routes[lane].0)
                } else if let Some(anchor) = a.bridgehead.filter(|p| p.d(w.home) > 196)
                    && (column < 2 || core < 3)
                    && m.core()
                {
                    (Role::Patrol, anchor)
                } else if hubs.len() > 1 || long && (lane > 0 || column >= 2 && core >= 3) {
                    (Role::Patrol, routes[lane].1)
                } else {
                    (Role::Rally, home)
                };
                let mut order = Assignment::new(role, goal, column, lane);
                if matches!(role, Role::Blockade | Role::Patrol | Role::Advance) && !exhausted {
                    let danger = nearby_value(t, m.u.pos).0;
                    let help = groups
                        .iter()
                        .flatten()
                        .filter(|f| f.u.pos.d(m.u.pos) <= 100)
                        .map(Member::strength)
                        .sum::<i32>();
                    if danger > help * 3 / 2
                        && danger > 1100
                        && m.u.pos.d(w.home) > 289
                        && (role != Role::Advance || unit.eta > 128 || !safe)
                    {
                        order.role = Role::Withdraw;
                        order.goal = if m.u.pos.d(center) > 144 && center.d(objective) > 144 {
                            center
                        } else {
                            routes[lane].1
                        };
                        if order.goal.d(m.u.pos) < 100 {
                            order.goal = home
                        }
                    }
                }
                a.assignments.insert(m.id, order);
            }
        }
        self.stats.wings = status;
    }
}
