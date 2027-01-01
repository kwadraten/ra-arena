//! Translate an operational split into live, mutually exclusive assignments.
//! Recheck the force *after* specialists, repairs, scouting and local defense
//! have taken their seats; a count in the strategy report grants no actors.
use super::*;
use crate::operations::{Directive, is_ours, power};
use crate::params::P;

pub(super) const ESCORT: usize = crate::navigation::corridors::TASK_ROUTE;
pub(super) const CONTROL: usize = ESCORT + 1;
pub(super) const MAIN: usize = ESCORT + 2;
pub(super) const PRESSURE: usize = ESCORT + 3;
pub(crate) const ARRIVAL_WINDOW: i32 = 144;
impl Assignment {
    // The proximity fallback below sends stragglers home even while
    // building up. Actual recalls and breaks are checked by the caller.
    pub(crate) fn returning_to_muster(&self) -> bool {
        self.role == Role::Withdraw && self.lane == MAIN
    }
    pub(crate) fn awaiting_main(&self) -> bool {
        self.role == Role::Rally && self.lane == MAIN
    }
}
// Keep the front in a safe rally area while nearby laggards join it.
// Never let a lone forward scout choose a camp inside hostile fire.
fn rendezvous(
    t: &Turn,
    reach: &[Member],
    team: &std::collections::BTreeSet<Actor>,
    objective: Cell,
    camp: Cell,
    previous: Option<Cell>,
) -> Option<Cell> {
    let op = &t.intel.directive.operation;
    if (!op.advancing && !t.policy.knobs.on("campaign-muster"))
        || !op.has_column()
        || team.len() < 2
    {
        return None;
    }
    let lead = reach
        .iter()
        .filter(|m| team.contains(&m.id))
        .copied()
        .collect::<Vec<_>>();
    if lead.len() < 2 {
        return None;
    }
    let middle = formation::center(&lead);
    let goal = camp.d(objective).isqrt();
    previous
        .into_iter()
        .chain(lead.iter().map(|m| m.u.pos))
        .filter(|&p| {
            let range = p.d(objective).isqrt();
            range >= 23
                && range + 3 < goal
                && p.d(middle) <= 144
                && t.map.walk(p)
                && !t.map.obstruction(p)
                && op.connected(p, objective)
                && op
                    .ownership(p)
                    .is_none_or(|(_, danger)| danger < op.unit_price() / 2)
                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(p))
                && !t.intel.targets.iter().any(|e| {
                    if !e.enemy || e.center().d(p) > 32 * 32 {
                        return false;
                    }
                    let hit = e.stats.hit(&lead[0].s);
                    hit.damage > 0 && point(p).distance(point(e.center())) <= hit.range + 5 * SCALE
                })
        })
        .min_by_key(|&p| (Some(p) != previous, p.d(middle), p))
}
const BATTLE: i32 = 24;

/// An ordinary home muster considers the same radius as the engagement
/// estimate. Alarms and field operations keep their wider warning area.
fn merge_threat<'a>(t: &Turn<'_, 'a>, goal: Cell, muster: Option<Cell>) -> Option<Target<'a>> {
    let sites = muster.map(|p| [t.w.home, goal, p]);
    // Use observed closing distance. Index the same current associations
    // as lead() once, before choosing the nearest threat, so a static
    // screen cannot hide a second column.
    let mut inbound = std::collections::BTreeSet::new();
    if let Some(sites) = sites {
        for c in &t.intel.knowledge.contacts {
            if !c.fixed
                && c.seen == t.w.frame
                && let Some(last) = c.previous
                && sites.iter().any(|&q| c.cell.d(q) < last.d(q))
            {
                inbound.insert((c.cell, c.code.as_str(), c.owner.as_str()));
            }
        }
    }
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && !e.stats.building && e.center().d(t.w.home) <= 65 * 65)
        .filter(|e| {
            sites.is_none_or(|s| s.iter().any(|&q| e.center().d(q) <= BATTLE * BATTLE))
                || inbound.contains(&(e.center(), e.object.code, text(e.object.raw, "owner")))
        })
        .min_by_key(|e| e.center().d(t.w.home))
        .copied()
}

pub(super) fn weight(m: &Member, op: &Directive) -> i32 {
    op.tank.map_or(0, |x| power(m.u, m.s, x))
}
fn ground(t: &Turn, m: &Member, p: Cell) -> bool {
    let d = &t.intel.directive.operation;
    !t.map.has_terrain() || d.connected(m.u.pos, p)
}
fn suitable(t: &Turn, m: &Member, p: Cell) -> bool {
    ground(t, m, p) && !t.intel.knowledge.avoid(m.u.pos, p)
}
fn support(t: &Turn, p: Cell, hubs: &[response::Hub]) -> Cell {
    hubs.iter()
        .filter(|h| t.intel.directive.operation.connected(p, h.pos))
        .min_by_key(|h| p.d(h.pos).isqrt() - h.support.min(3000) / 300)
        .map_or(t.w.home, |h| h.pos)
}

fn air_range(s: Stats) -> i32 {
    crate::valuation::range_cells(s, true).clamp(0, 32)
}
// Bid the cost of breaking an actual armoured movement, never an
// unescorted hull or a route that merely points away from home.
fn accompanying(m: &Member, free: &[Member], op: &Directive) -> bool {
    let bound = |v: &Member| v.core() && op.advancing_with_column(v.u);
    m.s.fortress()
        && m.u.occupants().is_some_and(|n| n > 0)
        && bound(m)
        && free
            .iter()
            .filter(|v| v.id != m.id && m.u.pos.d(v.u.pos) <= 81 && bound(v))
            .take(2)
            .count()
            == 2
}

fn near_yard(t: &Turn, site: Cell, target: Cell) -> Cell {
    let dx = (target.0 - site.0).signum();
    let dy = (target.1 - site.1).signum();
    [4, 3, 5]
        .into_iter()
        .map(|r| Cell(site.0 + dx * r, site.1 + dy * r))
        .find(|&p| {
            t.map.atlas.inside(p)
                && t.map.walk(p)
                && !t.intel.knowledge.avoid(site, p)
                && t.w.bases.iter().all(|b| b.pos.d(p) > 5)
        })
        .unwrap_or(site)
}
// Only call after the primary cohort has independently passed its
// full arrival/strength test. A convoy that fans out round an obstacle
// can put a nearby rear vehicle outside the 144-frame contact window.
// Keep it supporting the actual admitted front instead of sending it
// several dozen cells back. Never chain support from another follower.
pub(super) fn can_follow(
    t: &Turn,
    m: &Member,
    front: &[Member],
    objective: Cell,
    returning: bool,
) -> bool {
    if m.u.hp.is_some_and(|x| x < 55) || front.len() < 2 {
        return false;
    }
    let from = m.u.pos;
    let reach =
        m.s.primary
            .range
            .max(m.s.secondary.range)
            .clamp(SCALE, 8 * SCALE);
    let support = reach + m.s.speed.clamp(1, 32) * 112;
    let radius = if returning { 12 } else { 7 };
    let limit = (radius * SCALE).min(support);
    let distance = point(from).distance(point(objective));
    let eta = wings::contact(m, objective);
    let mut nearby = 0;
    for other in front {
        let p = other.u.pos;
        if point(p).distance(point(from)) > limit
            || distance + 3 * SCALE < point(p).distance(point(objective))
            || eta + 96 < wings::contact(other, objective) && distance > reach + 2 * SCALE
        {
            continue;
        }
        let steps = (p.0 - from.0).abs().max((p.1 - from.1).abs());
        let clear = (1..steps).all(|i| {
            let q = Cell(
                from.0 + (p.0 - from.0) * i / steps,
                from.1 + (p.1 - from.1) * i / steps,
            );
            t.map.walk(q)
                && !t.map.obstruction(q)
                && !t.intel.knowledge.hazards.iter().any(|h| h.contains(q))
        });
        if clear {
            nearby += 1;
            if nearby >= 2 {
                return true;
            }
        }
    }
    false
}

struct Task {
    goal: Cell,
    lane: usize,
    count: usize,
}

/// Soldiers walk.
pub(super) fn foot(m: &Member) -> bool {
    m.u.category == "infantry"
}

/// Where the riflemen of the escort go while the tanks are still being built.
/// They need almost twice the time of the vehicle. When both left together,
/// they were twenty-five cells behind as it began to unpack.
fn van(t: &Turn, r: &crate::investment::RaceOrders) -> Option<Cell> {
    if !t.policy.knobs.on("vanguard") {
        return None;
    }
    r.escort?;
    let toward = r.focus.or(t.map.atlas.opposite).unwrap_or(r.goal);
    custody::screen(t, r.pad, toward, custody::YARD)
}

impl Commander {
    pub(super) fn reserve_field(&mut self, t: &Turn, a: &mut Activity, free: &mut Vec<Member>) {
        let Some(r) = a.race else { return };
        let op = &t.intel.directive.operation;
        if op.recall
            || op.rush_defense.is_some()
            || a.rear_alarm.is_some()
            || t.intel.directive.trade.active()
        {
            return;
        }
        if r.scout {
            if let Some(m) = free
                .iter()
                .filter(|m| {
                    a.free_for_front(m.id)
                        && scouting::score(t, m.u.code, m.u.category).is_some()
                        && suitable(t, m, r.goal)
                })
                .min_by_key(|m| (m.u.pos.d(r.goal).isqrt() * 256 / m.s.speed.max(1), m.id))
            {
                a.assignments
                    .insert(m.id, Assignment::new(Role::Scout, r.goal, 0, 0));
                free.retain(|m| !a.assignments.contains_key(&m.id));
            }
            return;
        }
        self.assign_escort(t, a, free);
    }

    fn assign_escort(&mut self, t: &Turn, a: &mut Activity, free: &mut Vec<Member>) {
        let op = &t.intel.directive.operation;
        if let Some(goal) = op.escort {
            self.detach(
                t,
                a,
                free,
                Task {
                    goal,
                    lane: ESCORT,
                    count: op.allocation.now.escort,
                },
            );
        }
    }

    fn detach(&mut self, t: &Turn, a: &mut Activity, free: &mut Vec<Member>, job: Task) {
        let Task { goal, lane, count } = job;
        if count == 0 || !t.map.atlas.inside(goal) {
            return;
        }
        let op = &t.intel.directive.operation;
        let field = a.field_escort().filter(|_| lane == ESCORT);
        let mut seats = free
            .iter()
            .copied()
            .filter(|m| {
                a.free_for_front(m.id)
                    && weight(m, op) > 0
                    && suitable(t, m, goal)
                    && is_ours(t, m.u)
            })
            .collect::<Vec<_>>();
        let price = op.unit_price();
        let steady = t.policy.knobs.on("steady-posts") && lane == CONTROL;
        let mut limit = price * count as i32;
        // Those who stayed with the vehicle are on the strength already.
        if lane == ESCORT {
            let held = a.assignments.iter().filter(|(_, job)| job.escort());
            limit -= held
                .filter_map(|(&id, _)| {
                    let u = t.ids.get(id)?;
                    Some(op.tank.map_or(0, |x| power(u, a.unit_profile(t, id, u), x)))
                })
                .sum::<i32>();
            if limit <= 0 {
                a.events.push("campaign_escort");
                return;
            }
        }
        let van = field.and_then(|r| van(t, &r));
        if steady && op.clear && op.risk <= price / 2 {
            // A real armored guard at the ore field already covers it.
            // A distant order to go there, a passing convoy or an infantry
            // screen is not grounds for releasing the field detachment.
            for (&id, job) in &a.assignments {
                let covering = job.role == Role::Cover
                    || job.escort() && a.expansion.is_none_or(|p| p.d(goal) <= 64);
                if covering
                    && job.goal.d(goal) <= 64
                    && let Some(u) = t.ids.get(id)
                    && is_ours(t, u)
                    && u.pos.d(goal) <= 64
                {
                    limit -= op.tank.map_or(0, |x| power(u, t.book.profile(u), x));
                }
            }
            if limit <= 0 {
                a.events.push("campaign_control_covered");
                return;
            }
        }
        seats.sort_by_key(|m| {
            let ahead = van.filter(|_| foot(m));
            let near = |p: Cell| p.d(goal) < 144 || ahead.is_some_and(|q| p.d(q) < 144);
            let prior = self
                .stable
                .get(&m.id)
                .is_some_and(|r| r.1 == lane && near(r.2));
            let fit = weight(m, op);
            let way = wings::contact(m, goal);
            (
                ahead.map_or(way, |q| way.min(wings::contact(m, q)))
                    - i32::from(prior) * if steady { 320 } else { 180 }
                    + i32::from(fit * 2 < price) * 128,
                m.id,
            )
        });
        // The numerical split is computed before tactical reservations.
        // A nearby patrol may otherwise pick the very vehicle that makes a
        // cohesive attack viable and leave a distant substitute behind.
        let mut protected = if lane == CONTROL && op.allocation.now.assault {
            op.goal.map(|goal| {
                let ready = free
                    .iter()
                    .copied()
                    .filter(|m| suitable(t, m, goal))
                    .collect::<Vec<_>>();
                let (joint, cohort) = coordinated(&ready, goal, op, t.policy.knobs.on("formation"));
                (joint - op.gate(), cohort)
            })
        } else {
            None
        };
        // A mixed opening column needs a real armoured lead. Infantry
        // can pay the remaining strength, even if no third tank exists.
        if field.is_some()
            && let Some(i) = seats.iter().position(|m| TANK.contains(&m.u.code))
        {
            seats[..=i].rotate_right(1);
        }
        let limit_members = if field.is_some() {
            crate::operations::ESCORT_LIMIT
        } else {
            count * 2 + 1
        };
        let mut squad = Vec::new();
        let mut sent = 0;
        for m in seats {
            let value = weight(&m, op);
            if let Some((budget, members)) = &mut protected
                && members.contains(&m.id)
            {
                if value > *budget {
                    continue;
                }
                *budget -= value;
            }
            if squad.len() >= limit_members {
                break;
            }
            sent += value;
            squad.push(m);
            if sent >= limit {
                break;
            }
        }
        if squad.is_empty() || lane == CONTROL && sent < limit {
            if steady && count > 1 && op.risk > price / 2 {
                self.shortfall = Some((goal, t.w.frame));
            }
            return;
        }
        // A contested objective can alternate between funded and short as
        // defenders answer a local alarm. Do not relaunch a distant patrol
        // until that shortage has actually cleared. Never delay a nearby
        // reinforcement, a convoy request or a defense of our own site.
        if steady
            && count > 1
            && op.risk > price / 2
            && self
                .shortfall
                .is_some_and(|(site, at)| site.d(goal) <= 16 && t.w.frame.saturating_sub(at) < 64)
            && op.escort.is_none_or(|p| p.d(goal) > 144)
            && t.w.bases.iter().all(|b| b.pos.d(goal) > 256)
            && squad.iter().all(|m| m.u.pos.d(goal) > 20 * 20)
        {
            a.events.push("campaign_control_recheck");
            return;
        }
        // Reinforcements rendezvous before crossing an exposed sector. Do
        // not let one fast vehicle undertake the whole clearing mission.
        let meet = formation::center(&squad);
        let wide = squad.len() > 1 && squad.iter().any(|m| m.u.pos.d(meet) > 144);
        let escort = lane == ESCORT;
        let direction = if escort && let Some(front) = a.expansion.or_else(|| field.map(|r| r.goal))
        {
            Cell((front.0 - goal.0).signum(), (front.1 - goal.1).signum())
        } else {
            Cell(
                (t.w.home.0 - goal.0).signum(),
                (t.w.home.1 - goal.1).signum(),
            )
        };
        // Stay off the deploying MCV's footprint and the mineral center.
        let margin = if escort { 4 } else { 3 };
        let q = Cell(goal.0 + direction.0 * margin, goal.1 + direction.1 * margin);
        let screen = if t.map.walk(q) && t.map.atlas.inside(q) && op.connected(goal, q) {
            q
        } else {
            goal
        };
        let wait = wide && !escort && op.risk > 200 && meet.d(goal) > 144;
        let pressure = if lane == CONTROL && !wait {
            self.patrol_focus(t, a, &squad, goal)
        } else {
            None
        };
        if pressure.is_some() {
            a.events.push("campaign_disrupt_mine");
        }
        for (i, m) in squad.iter().enumerate() {
            let dest = if wait && t.map.walk(meet) {
                meet
            } else {
                van.filter(|_| foot(m)).unwrap_or(screen)
            };
            let mut order =
                Assignment::new(if wait { Role::Rally } else { Role::Patrol }, dest, i, lane);
            order.focus = field
                .and_then(|r| r.focus)
                .or_else(|| pressure.filter(|(id, _)| *id == m.id).map(|(_, p)| p));
            a.assignments.insert(m.id, order);
        }
        free.retain(|m| !a.assignments.contains_key(&m.id));
        a.events.push(if escort {
            "campaign_escort"
        } else if wait {
            "campaign_control_assembling"
        } else {
            "campaign_control"
        });
    }

    /// A seen landing is already handled by watch and the intercept layer.
    /// Pre-position a mobile AA screen over productive districts *before*
    /// first contact, if stationary defenses cannot cover them. The forward
    /// column still needs an escort of its own when no raid is expected.
    fn screen(
        &self,
        t: &Turn,
        a: &mut Activity,
        free: &mut Vec<Member>,
        hubs: &[response::Hub],
    ) -> usize {
        let op = &t.intel.directive.operation;
        let mut guards = op.allocation.now.home;
        if guards == 0 {
            return 0;
        }
        let air = a.rear_alarm.is_some()
            || t.intel.knowledge.enemies.values().any(|e| e.air > 0)
            || t.intel.targets.iter().any(|g| {
                let strict = crate::economy::flak::strict(t);
                g.enemy
                    && (g.stats.air || g.stats.aircraft)
                    && (!strict || crate::economy::flak::raider(&g.stats, true))
            });
        let mut count = free
            .iter()
            .filter(|m| air_range(m.s) > 0 && is_ours(t, m.u))
            .count();
        let mut duties = 0;
        for h in hubs.iter().filter(|h| h.value >= 2400).take(guards.min(2)) {
            let site = h.pos;
            if count == 0 || !air && count == 1 && op.allocation.now.assault {
                break;
            }
            if t.w.bases.iter().filter(|b| b.pos.d(site) <= 400).any(|&b| {
                let s = t.book.profile(b);
                let r = air_range(s);
                r > 0
                    && b.pos.d(site) <= ((r - 1).max(1)).pow(2)
                    && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
            }) {
                continue;
            }
            let candidates = free
                .iter()
                .enumerate()
                .filter(|(_, m)| is_ours(t, m.u) && air_range(m.s) > 0 && suitable(t, m, site));
            let bid = |m: &Member| {
                let same = self
                    .stable
                    .get(&m.id)
                    .is_some_and(|r| r.0 == Role::Cover && r.2.d(site) <= 49);
                let (aa, reach) = crate::valuation::anti_air(m.s);
                let capable = (aa / 80).clamp(0, 24);
                let line = i32::from(weight(m, op) * 2 >= op.unit_price()) * 8;
                (
                    m.u.pos.d(site).isqrt() - i32::from(same) * 10 - reach * 2 - capable + line,
                    m.id,
                )
            };
            let Some((mut index, first)) = candidates.clone().min_by_key(|(_, m)| bid(m)) else {
                continue;
            };
            // Never vacate either district. A confirmed local gun may
            // relieve the escort only if it can cover this post in time.
            if !air && self.stats.threats == 0 && accompanying(first, free, op) {
                let eta = |m: &Member| {
                    let gap =
                        point(m.u.pos).distance(point(site)) - (air_range(m.s) - 1).max(0) * SCALE;
                    let speed = m.s.speed.max(1);
                    (gap.max(0) + speed - 1) / speed
                };
                let limit = eta(first).min(ARRIVAL_WINDOW);
                if let Some((i, _)) = candidates
                    .filter(|(_, m)| {
                        !m.s.fortress()
                            && m.u.hp.is_some_and(|hp| hp >= 55)
                            && m.u.raw["moving"] != true
                            && m.u.raw["targetInRange"] != true
                            && text(m.u.raw, "target").is_empty()
                            && (!m.s.gunner
                                || m.u.occupants() == Some(0) && !t.w.loaded(m.u)
                                || m.u.occupants() == Some(1) && a.riders.contains_key(&m.id))
                            && m.u.pos.d(site) <= 144
                            && !hubs.iter().any(|b| {
                                b.pos != site && b.value >= 2400 && b.pos.d(m.u.pos) <= 144
                            })
                            && eta(m) <= limit
                    })
                    .min_by_key(|(_, m)| bid(m))
                {
                    index = i;
                }
            }
            let m = free.remove(index);
            let post = near_yard(t, site, op.goal.unwrap_or(t.w.rally));
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, post, duties, 0));
            a.events.push("campaign_air_guard");
            count -= 1;
            duties += 1;
            // A light AA-only vehicle is not a preserved medium tank.
            if weight(&m, op) * 2 >= op.unit_price() {
                guards = guards.saturating_sub(1);
            }
        }
        guards
    }
    fn blockade(&mut self, t: &Turn, a: &mut Activity, free: &[Member]) -> bool {
        let op = &t.intel.directive.operation;
        let Some(post) = op.pressure else {
            return false;
        };
        let mining = post.focus == "miner";
        if mining
            && (t.intel.directive.local_pressure > 0
                || a.rear_alarm.is_some()
                || self.stats.threats > 0
                || op.halted()
                || op.has_column())
        {
            return false;
        }
        let target = post.fire_target().filter(|_| mining);
        let worker = target.and_then(|at| {
            t.intel
                .targets
                .iter()
                .find(|e| e.enemy && e.miner && e.center() == at && e.object.hp != Some(0))
        });
        if target.is_some() && worker.is_none() {
            return false;
        }
        let viable = free
            .iter()
            .copied()
            .filter(|m| suitable(t, m, post.step))
            .filter(|m| !mining || wings::pressure_tank(t, a, m))
            .filter(|m| {
                worker.is_none_or(|e| {
                    let hit = m.s.hit(&e.stats);
                    hit.damage > 0
                        && !hit.suicide
                        && post.stations().is_none_or(|slots| {
                            slots.iter().all(|&p| {
                                (hit.min..=hit.range)
                                    .contains(&point(p).distance(point(e.center())))
                            })
                        })
                })
            })
            .collect::<Vec<_>>();
        let total = viable.iter().map(|m| weight(m, op)).sum::<i32>();
        if total < post.minimum && (post.regroup.is_none() || total < op.unit_price() * 3) {
            return false;
        }
        // Rounding down the quote when a regroup point exists would let
        // a depleted column continue directly into the risk it should avoid.
        let mut ranked = viable.clone();
        if mining {
            let (_, cohort) = coordinated(&viable, target.unwrap_or(post.step), op, false);
            ranked.retain(|m| cohort.contains(&m.id));
        }
        ranked.sort_by_key(|m| (wings::contact(m, post.step), Reverse(weight(m, op)), m.id));
        let capacity = post.stations().map_or(12, <[Cell]>::len);
        let mut line = Vec::new();
        let mut joint = 0;
        for m in ranked.into_iter().take(capacity) {
            joint += weight(&m, op);
            line.push(m);
            if line.len() >= 3 && joint >= post.minimum {
                break;
            }
        }
        if line.len() < 3 || joint < post.minimum {
            if let Some(at) = post.regroup
                && viable.iter().filter(|m| m.u.pos.d(at) <= 144).count() >= 3
            {
                for (i, m) in viable.iter().enumerate() {
                    a.assignments
                        .insert(m.id, Assignment::new(Role::Rally, at, i, PRESSURE));
                }
                a.events.push("campaign_pressure_reform");
                return true;
            }
            a.events.push("campaign_pressure_wait");
            return false;
        }
        for (i, m) in line.iter().enumerate() {
            let mut order = Assignment::new(Role::Blockade, post.step, i, PRESSURE);
            order.focus = post.fire_target();
            order.station = post.stations().map(|slots| slots[i]);
            a.assignments.insert(m.id, order);
        }
        let mut wave = wings::assess(&line, post.step, t.policy.knobs.on("formation"));
        wave.joint = joint;
        self.stats.wings.push(wave);
        self.stats.mustering = line.len();
        a.events.push(if post.held >= 64 {
            "campaign_pressure_held"
        } else {
            "campaign_pressure"
        });
        true
    }

    /// A forward deployment often clears the convoy request immediately.
    /// Let one member already present inherit the post instead of sending
    /// every escort home on the same tick. Never debit another active task.
    fn retain_yard_guard(&self, t: &Turn, a: &mut Activity, free: &mut Vec<Member>) {
        let op = &t.intel.directive.operation;
        let Some(p) = a.bridgehead else { return };
        if !t.policy.knobs.on("steady-posts")
            || op.recall
            || op.allocation.now.assault
            || op.advancing
            || op.pressure.is_some()
            || op.allocation.now.primary == 0
            || op.escort.is_some_and(|q| q.d(p) <= 144)
            || op.sector.is_some_and(|q| q.d(p) <= 144)
            || !t
                .w
                .bases
                .iter()
                .any(|b| t.book.kind(b.code) == Kind::ConYard && b.pos.d(p) <= 25)
            || !t
                .w
                .bases
                .iter()
                .any(|b| t.book.kind(b.code) == Kind::ConYard && b.pos.d(p) > 196)
        {
            return;
        }
        let Some(tank) = op.tank else { return };
        if t.w.bases.iter().filter(|b| b.pos.d(p) <= 144).any(|&b| {
            let s = a
                .positions
                .get(&b.pos)
                .copied()
                .unwrap_or_else(|| t.book.profile(b));
            let hit = s.hit(&tank);
            hit.damage > 0
                && point(b.pos).distance(point(p)) <= hit.range
                && (!s.powered || t.w.surplus.is_some_and(|v| v >= 0))
        }) || a.assignments.iter().any(|(&id, o)| {
            matches!(o.role, Role::Cover | Role::Intercept | Role::Patrol)
                && o.goal.d(p) <= 144
                && t.ids.get(id).is_some_and(|u| {
                    u.pos.d(p) <= 144 && power(u, t.book.profile(u), tank) * 2 >= tank.price
                })
        }) {
            return;
        }
        let pending = if a.field_escort().is_some() {
            0
        } else {
            op.allocation.now.escort
        };
        let left = free.iter().map(|m| weight(m, op)).sum::<i32>()
            - (pending + op.allocation.now.capture) as i32 * tank.price;
        let Some((i, _)) = free
            .iter()
            .enumerate()
            .filter(|(_, m)| {
                let w = weight(m, op);
                w <= left
                    && w * 2 >= tank.price
                    && m.u.pos.d(p) <= 144
                    && m.u.hp.is_none_or(|h| h >= 55)
                    && suitable(t, m, p)
                    && self.stable.get(&m.id).is_some_and(|&(role, _, goal, _)| {
                        matches!(role, Role::Patrol | Role::Cover) && goal.d(p) <= 196
                    })
            })
            .min_by_key(|(_, m)| (m.u.pos.d(p), m.id))
        else {
            return;
        };
        let m = free.remove(i);
        let goal = near_yard(t, p, op.goal.unwrap_or(t.w.rally));
        a.assignments
            .insert(m.id, Assignment::new(Role::Cover, goal, 0, MAIN));
        a.events.push("campaign_bridge_guard");
    }

    pub(super) fn expedition(
        &mut self,
        t: &Turn,
        a: &mut Activity,
        mut free: Vec<Member>,
        hubs: &[response::Hub],
        home: Cell,
    ) {
        let op = &t.intel.directive.operation;
        let objective = op.goal.unwrap_or(t.w.rally);
        let goal = op.staging.unwrap_or(home);
        // Count actual home responders once, before screen() takes its own
        // seats. A covering tank cannot fill two district quotas at once.
        let mut responders = a
            .assignments
            .iter()
            .filter_map(|(&id, o)| {
                if !matches!(o.role, Role::Intercept | Role::Cover) {
                    return None;
                }
                let u = t.ids.get(id)?;
                (is_ours(t, u)
                    && op.tank.is_some_and(|tank| {
                        power(u, t.book.profile(u), tank) * 2 >= op.unit_price()
                    }))
                .then_some((u.pos, o.goal, o.role))
            })
            .collect::<Vec<_>>();
        let guards = self.screen(t, a, &mut free, hubs);
        let mut cover = 0usize;
        let mut support_guard = Vec::new();
        let stable = t.policy.knobs.on("district-cover");
        // Reserve nearby anti-air and infantry for separate home districts;
        // they cannot substitute for main battle vehicles in the siege sum.
        free.retain(|m| {
            if is_ours(t, m.u)
                && (weight(m, op) > 0
                    || crate::valuation::anti_air(m.s).0 > 0
                    || m.s.fortress()
                        && m.core()
                        && m.u.can("move_target")
                        && t.policy.knobs.on("micro")
                        && m.u
                            .hp
                            .is_some_and(|h| h > t.policy.knobs.get(crate::params::P::CrushMinHp)))
            {
                return true;
            }
            if stable {
                support_guard.push(*m);
                return false;
            }
            let at = if let Some(anchor) = a.bridgehead.filter(|&p| m.u.pos.d(p) < 324) {
                anchor
            } else {
                hubs.get(cover % hubs.len().max(1))
                    .map_or(home, |h| if t.w.home.d(h.pos) < 100 { home } else { h.pos })
            };
            let p = if ground(t, m, at) {
                at
            } else {
                support(t, m.u.pos, hubs)
            };
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, p, cover, 0));
            cover += 1;
            false
        });
        if !support_guard.is_empty() {
            self.district_cover(t, a, &support_guard, hubs, home);
            a.events.push("district_cover");
        }
        // The allocator already funded the assault from the remaining force.
        for j in 0..guards {
            let site = hubs.get(j % hubs.len().max(1)).map_or(home, |h| h.pos);
            let pos = near_yard(t, site, objective);
            // A response over a distant ore field cannot stand in for a
            // reserve by the construction yard it just left behind.
            if let Some((i, _)) = responders
                .iter()
                .enumerate()
                .filter(|(_, (pos, goal, role))| {
                    // A holding position must sit by the hub. Interceptors
                    // can already be facing an inbound group a little farther out.
                    let radius = if *role == Role::Cover { 11 } else { 18 };
                    pos.d(site) <= 14 * 14 && goal.d(site) <= radius * radius
                })
                .min_by_key(|(_, (pos, goal, _))| (pos.d(site), goal.d(site)))
            {
                responders.swap_remove(i);
                a.events.push("campaign_local_guard");
                continue;
            }
            let Some((k, _)) = free
                .iter()
                .enumerate()
                .filter(|(_, m)| ground(t, m, pos) && weight(m, op) * 2 >= op.unit_price())
                .min_by_key(|(_, m)| {
                    let prior = self
                        .stable
                        .get(&m.id)
                        .is_some_and(|r| r.0 == Role::Cover && r.2.d(pos) < 49);
                    let thin = i32::from(weight(m, op) * 2 < op.unit_price());
                    (
                        m.u.pos.d(pos).isqrt() - i32::from(prior) * 8 + thin * 18,
                        m.id,
                    )
                })
            else {
                break;
            };
            let m = free.remove(k);
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, pos, j, 0));
        }
        self.retain_yard_guard(t, a, &mut free);
        if a.field_escort().is_none() {
            self.assign_escort(t, a, &mut free);
        }
        if !op.recall
            && let Some(p) = op.sector
        {
            self.detach(
                t,
                a,
                &mut free,
                Task {
                    goal: p,
                    lane: CONTROL,
                    count: op.allocation.now.capture,
                },
            );
        }
        self.press_supply(t, a, &mut free, objective);
        let power = free.iter().map(|m| weight(m, op)).sum::<i32>();
        let costs = op.gate();
        self.stats.gate = costs;
        self.stats.resistance = costs.saturating_sub(op.unit_price() / 2);
        self.stats.strength = power;
        if free.is_empty() {
            return;
        }
        let mut reach = free
            .iter()
            .filter(|m| suitable(t, m, objective))
            .copied()
            .collect::<Vec<_>>();
        // A road that somebody has to avoid still leads to the camp.
        let marchers = free
            .iter()
            .filter(|m| ground(t, m, objective))
            .copied()
            .collect::<Vec<_>>();
        let siege = self
            .massing
            .plan(t, &self.network, &marchers, objective, costs);
        if let Some(order) = &siege {
            massing::gather(a, &marchers, order, objective);
            a.events.push(if order.storm.is_empty() {
                "siege_gather"
            } else {
                "siege_storm"
            });
            if order.storm.is_empty() {
                self.stats.wings.push(wings::assess(
                    &reach,
                    objective,
                    t.policy.knobs.on("formation"),
                ));
                return;
            }
            reach.retain(|m| order.storm.contains(&m.id));
        }
        let reach = reach;
        let (joint, cohort) = coordinated(&reach, objective, op, t.policy.knobs.on("formation"));
        let fit = formation::fit(&free, objective);
        self.stats.mustering = cohort.len();
        self.stats.spread = fit.1;
        self.stats.in_reach = fit.2;
        let original: Vec<_> = reach
            .iter()
            .filter(|m| cohort.contains(&m.id))
            .copied()
            .collect();
        let active_power = reach.iter().map(|m| weight(m, op)).sum::<i32>();
        let muster =
            t.policy.knobs.on("campaign-muster") && op.has_column() && active_power >= costs;
        let follow = op.has_column()
            && op.ready
            && t.policy.knobs.on("campaign-pressure")
            && t.policy.knobs.on("campaign-follow");
        let mut committed = Vec::new();
        let mut extra = 0;
        if follow && (joint >= costs || muster && !op.engaged && joint * 4 >= costs * 3) {
            // Measure a delay beyond the shared arrival window. A tightly
            // spaced front may use only a few frames of that window.
            let tail = original
                .iter()
                .map(|m| wings::contact(m, objective))
                .min()
                .unwrap_or(0)
                .saturating_add(ARRIVAL_WINDOW);
            for m in reach.iter().filter(|m| !cohort.contains(&m.id)) {
                let prior = self
                    .stable
                    .get(&m.id)
                    .is_some_and(|v| v.0 == Role::Advance && v.2.d(objective) <= 18 * 18)
                    || self.launched.get(&m.id).is_some_and(|&(site, f)| {
                        t.w.frame > f && t.w.frame - f <= 112 && site.d(objective) <= 18 * 18
                    });
                if !can_follow(t, m, &original, objective, prior) {
                    continue;
                }
                // A known rear member close to two leaders can continue
                // the march. Never count a chain of other late followers.
                if prior && wings::contact(m, objective) <= tail.saturating_add(96) {
                    extra += weight(m, op);
                }
                committed.push(*m);
            }
        }
        let supported = muster
            && !op.engaged
            && joint < costs
            && joint * 4 >= costs * 3
            && joint + extra >= costs;
        let sustain = op.unit_price() * t.policy.knobs.get(P::FrontsSustainUnits).max(1);
        let retry_pct =
            100 + op.losses.min(4) as i32 * t.policy.knobs.get(P::FrontsRetryGrowthPct).max(0);
        let launch_base =
            op.unit_price() * t.policy.knobs.get(P::FrontsLaunchUnits).max(1) * retry_pct / 100;
        let launch_frame = t.policy.knobs.get(P::FrontsLaunchFrame).max(0) as u32;
        let window_due = op.departure_pct < 100;
        let launch = launch_power(launch_base, op.unit_price(), window_due, op.departure_pct);
        let mut lanes = if t.policy.knobs.on("lanes")
            && !self.network.lanes.is_empty()
            && self.network.lanes[0]
                .cells
                .last()
                .is_some_and(|p| p.d(objective) < 400)
            && (reach.iter().all(|m| m.u.pos.d(objective) > 1600)
                || op.advancing
                    && reach.iter().any(|m| {
                        self.stable
                            .get(&m.id)
                            .is_some_and(|r| r.0 == Role::Advance && r.1 > 0 && r.1 < ESCORT)
                    })) {
            let reach_core = reach.iter().filter(|m| m.core()).count();
            wings::group_count(reach.len(), reach_core, self.network.lanes.len())
        } else {
            1
        };
        let band = t.policy.knobs.get(P::FrontsFollowCells).max(0);
        let front = reach.iter().map(|m| m.u.pos.d(objective).isqrt()).min();
        let fighters: Vec<Member> = reach
            .iter()
            .filter(|m| {
                front.is_none_or(|f| m.u.pos.d(objective).isqrt() <= f.saturating_add(band))
            })
            .copied()
            .collect();
        let mut columns = wings::divide(self, fighters.clone(), lanes, objective);
        let mut raw_targets: Vec<Option<super::targeting::TargetChoice>> = columns
            .iter()
            .enumerate()
            .map(|(j, group)| {
                if group.is_empty() {
                    return None;
                }
                let power = group.iter().map(|m| weight(m, op)).sum::<i32>();
                let formation = group.iter().map(|m| m.strength()).sum::<i32>();
                self.targeting
                    .choose(t, objective, j, group, power, formation)
            })
            .collect();
        while lanes > 1 {
            let all_win = columns.iter().enumerate().all(|(j, group)| {
                if group.is_empty() {
                    return true;
                }
                let target = raw_targets
                    .get(j)
                    .and_then(|c| c.as_ref())
                    .map_or(objective, |c| c.pos);
                wings::lanchester_can_win(t, group, target, 24)
            });
            if all_win {
                break;
            }
            lanes -= 1;
            columns = wings::divide(self, fighters.clone(), lanes, objective);
            raw_targets = columns
                .iter()
                .enumerate()
                .map(|(j, group)| {
                    if group.is_empty() {
                        return None;
                    }
                    let power = group.iter().map(|m| weight(m, op)).sum::<i32>();
                    let formation = group.iter().map(|m| m.strength()).sum::<i32>();
                    self.targeting
                        .choose(t, objective, j, group, power, formation)
                })
                .collect();
        }
        let overwhelming = ((!op.advancing && active_power >= 6000) || costs >= 10_000)
            && active_power >= costs.saturating_mul(5) / 4
            && joint * 2 >= costs;
        let launch_ok = if siege.is_some() {
            true
        } else if op.advancing {
            joint >= costs || supported || active_power >= sustain || overwhelming
        } else {
            launch_frame_ok(t.w.frame, launch_frame, window_due || op.riposte)
                && active_power >= launch
                && (joint >= costs || supported || overwhelming)
        };
        let blind_early = t.w.frame < 8400
            && active_power < 5400
            && !t
                .intel
                .targets
                .iter()
                .any(|e| e.enemy && t.map.visible(e.center()));
        let can = op.allocation.now.assault && !op.halted() && !blind_early && launch_ok;
        if supported {
            a.events.push("campaign_close_rear");
        }
        let now = t.w.frame;
        let prior = self
            .camp
            .take()
            .filter(|&(site, enemy, last)| {
                muster
                    && !can
                    && enemy == objective
                    && now > last
                    && now - last <= 64
                    && original
                        .iter()
                        .filter(|m| m.u.pos.d(site) <= 144)
                        .take(2)
                        .count()
                        == 2
            })
            .map(|c| c.0);
        let join = if (op.advancing || muster && !can)
            && active_power >= costs
            && joint * 3 >= costs * 2
        {
            rendezvous(t, &reach, &cohort, objective, goal, prior)
        } else {
            None
        };
        if muster && !can {
            self.camp = join.map(|site| (site, objective, now));
            a.events.push("campaign_assemble");
        }
        let goal = siege.map_or(join.unwrap_or(goal), |s| s.camp);
        let mut advanced = 0usize;
        if can {
            for _ in committed {
                a.events.push("campaign_follow_through");
            }
            let mut massing = false;
            for (j, group) in columns.iter().enumerate() {
                if group.is_empty() {
                    continue;
                }
                let target = raw_targets[j];
                let power = group.iter().map(|m| weight(m, op)).sum::<i32>();
                if target.is_some_and(|choice| {
                    choice.required > power && !choice.hard_trade && !op.engaged
                }) {
                    massing = true;
                    continue;
                }
                let mut wave = wings::assess(group, objective, t.policy.knobs.on("formation"));
                wave.attack = true;
                wave.joint = joint;
                self.stats.wings.push(wave);
                for (i, m) in group.iter().enumerate() {
                    let mut order = Assignment::new(Role::Advance, objective, i, j);
                    if let Some(choice) = target {
                        order.focus = Some(choice.pos);
                        order.hard_trade = choice.hard_trade;
                        order.bypass = choice.bypass;
                    }
                    a.assignments.insert(m.id, order);
                    advanced += 1;
                }
            }
            if advanced > 0 {
                self.stats.advance = true;
                if op.advancing {
                    a.events.push("campaign_sustain");
                } else {
                    a.events.push("campaign_launch");
                    if self.first_launch.is_none() {
                        self.first_launch =
                            Some((t.w.frame, self.stats.spread, self.stats.in_reach));
                        self.first_launch_power = Some((
                            self.stats.strength,
                            self.stats.resistance,
                            self.stats.wings.len(),
                        ));
                    }
                }
            }
            if massing {
                a.events.push("campaign_target_mass");
            }
        } else if muster || op.advancing || op.recall || !self.blockade(t, a, &free) {
            let mut wave = wings::assess(&free, objective, t.policy.knobs.on("formation"));
            wave.joint = joint;
            self.stats.wings.push(wave);
            a.events.push(if op.recall {
                "campaign_regroup"
            } else if join.is_some() {
                "campaign_join"
            } else if op.allocation.now.assault {
                "campaign_muster"
            } else {
                "campaign_build"
            });
        }
        // Pickets support an actual launch. An economic pressure order
        // only pays for its own post, never for an extra trip to the base.
        let chokes = if advanced > 0 && t.policy.knobs.get(P::FrontsChokepoint) != 0 {
            self.chokes.list(
                t,
                objective,
                &self.network.lanes,
                t.w.home,
                t.policy.knobs.get(P::FrontsChokeMax).max(1) as usize,
                t.policy.knobs.get(P::FrontsChokeRadius).max(8),
            )
        } else {
            Vec::new()
        };
        let mut choke_loads = vec![0usize; chokes.len()];
        for o in a.assignments.values() {
            if o.role != Role::Blockade {
                continue;
            }
            if let Some(j) = chokes.iter().position(|p| p.d(o.goal) <= 4) {
                choke_loads[j] += 1;
            }
        }
        let free_core = free.iter().filter(|m| m.core()).count();
        let choke_limit = wings::group_count(free.len(), free_core, chokes.len());
        // A home muster can alternate between its staging post and a rear
        // merge as the estimated odds against a distant garrison fluctuate.
        // Require contact with the battle area or evidence of an approach.
        let rush = crate::campaign::rushing(t);
        let quiet = !rush
            && !op.halted()
            && !op.has_column()
            && !op.advancing
            && self.stats.threats == 0
            && a.rear_alarm.is_none()
            && t.w.home.d(goal) <= BATTLE * BATTLE;
        let body = (quiet && !t.intel.targets.is_empty())
            .then(|| wings::merge_centroid(t, &free))
            .flatten();
        let incoming = merge_threat(t, goal, body);
        let bunker_post =
            t.w.bases
                .iter()
                .filter(|b| {
                    let s = t.book.profile(**b);
                    (s.can_occupy || s.bunker) && b.pos.d(t.w.home) <= 30 * 30
                })
                .min_by_key(|b| b.pos.d(objective))
                .map(|b| b.pos);
        let rush_bunker = (rush || incoming.is_some())
            .then_some(bunker_post)
            .flatten();
        let regroup_merge = incoming
            .filter(|_| free.len() >= 2)
            .map_or(rush_bunker.is_some(), |threat| {
                !wings::lanchester_can_win(t, &free, threat.center(), BATTLE)
            });
        let merge_center = if let Some(bpos) = rush_bunker {
            bpos
        } else if regroup_merge {
            let c = body
                .or_else(|| wings::merge_centroid(t, &free))
                .unwrap_or(goal);
            if let Some(threat) = incoming
                && c.d(threat.center()) < t.w.home.d(threat.center())
            {
                Cell((c.0 + t.w.home.0) / 2, (c.1 + t.w.home.1) / 2)
            } else {
                c
            }
        } else {
            goal
        };
        for (i, m) in free.iter().enumerate() {
            if a.assignments.contains_key(&m.id) {
                continue;
            }
            if regroup_merge {
                let step = if m.u.pos.d(merge_center) <= 64 {
                    merge_center
                } else {
                    wings::avoid_enemy_step(t, m.u.pos, merge_center, m.s)
                };
                a.assignments
                    .insert(m.id, Assignment::new(Role::Rally, step, i, MAIN));
                continue;
            }
            if !chokes.is_empty()
                && (!rush || free.len() >= 6)
                && let Some(j) = chokes[..choke_limit]
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| ground(t, m, **p))
                    // A picket is one or two soldiers. The home guard must not
                    // stand half a map away when the crowd arrives.
                    .filter(|(j, p)| {
                        m.core()
                            || !t.policy.knobs.on("muster")
                            || choke_loads[*j] < 2
                            || p.d(t.w.home) <= 24 * 24
                    })
                    .min_by_key(|(j, p)| (choke_loads[*j], m.u.pos.d(**p), *j))
                    .map(|(j, _)| j)
            {
                let column = choke_loads[j];
                choke_loads[j] += 1;
                a.assignments
                    .insert(m.id, Assignment::new(Role::Blockade, chokes[j], column, j));
                a.events.push("campaign_chokepoint");
                continue;
            }
            let endangered = op.recall || m.u.pos.d(objective) < 24 * 24 && !can;
            let at = if op.recall || !ground(t, m, goal) {
                support(t, m.u.pos, hubs)
            } else {
                goal
            };
            let role = if endangered && m.u.pos.d(at) > 81 {
                Role::Withdraw
            } else {
                Role::Rally
            };
            a.assignments
                .insert(m.id, Assignment::new(role, at, i, MAIN));
        }
    }
}
fn launch_power(base: i32, unit: i32, due: bool, departure_pct: i32) -> i32 {
    if due {
        (base * departure_pct.clamp(50, 100) / 100).max(unit.max(1))
    } else {
        base
    }
}

fn launch_frame_ok(frame: u32, launch_frame: u32, due: bool) -> bool {
    due || frame >= launch_frame
}

/// Value of the largest common arrival window, excluding damage and
/// missing actors already accounted for by the operational estimate.
fn coordinated(
    members: &[Member],
    goal: Cell,
    d: &Directive,
    formation: bool,
) -> (i32, std::collections::BTreeSet<Actor>) {
    let pace = formation
        .then(|| {
            members
                .iter()
                .filter(|m| m.s.speed > 0 && !m.s.air && (m.core() || weight(m, d) > 0))
                .map(|m| m.s.speed)
                .min()
        })
        .flatten();
    let mut order = members
        .iter()
        .map(|m| {
            let mut eta = wings::contact(m, goal);
            if let Some(reference) = pace
                && m.s.speed > reference
            {
                let range = m.s.primary.range.max(m.s.secondary.range);
                let gap = point(m.u.pos).distance(point(goal)) - range;
                eta = eta.max(gap / reference.max(1));
            }
            (eta, m.id, weight(m, d), m.u.pos)
        })
        .collect::<Vec<_>>();
    order.sort_unstable();
    // Equal arrival times do not make two columns one formation when
    // separated by a valley. Search a common time window *and* a common
    // assembly area. Once columns have launched they may take separate
    // tactical lanes; their original gate is not re-imposed on each lane.
    let radius = 12 + (members.len().isqrt() as i32).min(6);
    let mut best = (0, 0, 0, None);
    let mut sweep = |center: Option<Cell>| {
        let in_range = |p: Cell| center.is_none_or(|c| p.d(c) <= radius * radius);
        let mut left = 0;
        let mut value = 0;
        for (j, &(time, _, w, p)) in order.iter().enumerate() {
            if in_range(p) {
                value += w;
            }
            while time - order[left].0 > ARRIVAL_WINDOW {
                if in_range(order[left].3) {
                    value -= order[left].2;
                }
                left += 1;
            }
            if value > best.0 {
                best = (value, left, j + 1, center);
            }
        }
    };
    if d.advancing || order.len() <= 1 {
        sweep(None);
    } else {
        for v in &order {
            sweep(Some(v.3));
        }
    }
    let cohort = order[best.1..best.2]
        .iter()
        .filter(|v| best.3.is_none_or(|c| c.d(v.3) <= radius * radius))
        .map(|v| v.1)
        .collect();
    (best.0, cohort)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_window_can_start_an_early_launch_but_frame_is_the_fallback() {
        assert!(!launch_frame_ok(15_984, 16_000, false));
        assert!(launch_frame_ok(16_000, 16_000, false));
        assert!(launch_frame_ok(0, 16_000, true));
        assert_eq!(launch_power(5_400, 900, false, 70), 5_400);
        assert_eq!(launch_power(5_400, 900, true, 70), 3_780);
        assert_eq!(launch_power(0, 900, true, 70), 900);
    }

    #[test]
    fn a_ready_fortress_stays_with_its_column_when_a_local_guard_is_free() {
        use super::super::tests::{base, unit};
        use crate::{
            geography::Geography, rules::tests::compile, strategic::Intel, tracking::Registry,
        };
        let book = compile(
            "[VehicleTypes]\n4=BFRT\n5=MTNK\n[APOC]\nSpeed=6\n[Flak]\nWarhead=WH\n\
             [BFRT]\nOpenTopped=yes\nOmniCrusher=yes\nPassengers=5\nSpeed=4\n\
             Armor=heavy\nStrength=800\nCost=2000\nPrimary=Gun\nSecondary=Flak\n\
             [MTNK]\nSpeed=6\nArmor=heavy\nStrength=600\nCost=1000\nPrimary=Gun",
        );
        let map = Geography::default();
        let mut commander = Commander::default();
        let mut registry = Registry::default();
        for (step, case) in [
            "column",
            "alarm",
            "halt",
            "recall",
            "empty",
            "hurt",
            "alone",
            "different goal",
            "idle",
            "no assault",
            "guard taken",
            "last gun",
            "distant",
            "in transit",
            "late",
            "weak",
            "unknown gunner",
            "rally",
            "other hub",
            "alarm at home",
            "unfunded",
            "resumed",
        ]
        .into_iter()
        .enumerate()
        {
            let mut v = base();
            v["tick"] = json!(300 + step);
            v["frame"] = json!(4800 + step * 16);
            v["units"] = json!([
                unit(0, "BFRT", 24, 19),
                unit(1, "APOC", 16, 19),
                unit(2, "MTNK", 25, 18),
                unit(3, "MTNK", 25, 20)
            ]);
            for j in [0, 2, 3] {
                let u = &mut v["units"][j];
                u["mission"] = json!("Move");
                u["moving"] = json!(!(case == "idle" && j == 0 || case == "alone" && j == 3));
                u["destinationX"] = json!(if case == "different goal" && j == 0 {
                    35
                } else {
                    85
                });
                u["destinationY"] = json!(19);
            }
            v["units"][0]["occupants"] = json!(if case == "empty" { 0 } else { 3 });
            if case == "hurt" {
                v["units"][0]["health"] = json!(40);
            }
            if case == "distant" {
                v["units"][1]["x"] = json!(18);
            }
            if case == "weak" {
                v["units"][1]["health"] = json!(54);
            }
            if case == "in transit" {
                v["units"][1]["moving"] = json!(true);
            }
            let w = World::read(&v).unwrap();
            let ids = registry.advance(&w, &book);
            let mut intel = Intel::read(&w, &book, Default::default());
            let op = &mut intel.directive.operation;
            op.tank = Some(book.profile(w.units[1]));
            op.goal = Some(Cell(90, 19));
            op.ready = true;
            op.required = 2;
            op.available = if case == "unfunded" { 1 } else { 4 };
            op.advancing = case != "rally";
            op.pause = case == "halt";
            op.recall = case == "recall";
            op.allocation.now.home = 1;
            op.allocation.now.assault = case != "no assault";
            let t = Turn {
                w: &w,
                book: &book,
                ids: &ids,
                intel: &intel,
                map: &map,
                policy: Default::default(),
            };
            let mut a = Activity::default();
            let fort = ids.id(w.units[0]);
            let reserve = ids.id(w.units[1]);
            if matches!(case, "guard taken" | "last gun") {
                a.occupied.insert(reserve);
            }
            if matches!(case, "alarm" | "last gun") {
                a.rear_alarm = Some(w.home);
            }
            // The previous post grants a ten-cell preference. A moving
            // fortress would otherwise beat the stationary local guard.
            commander
                .stable
                .insert(fort, (Role::Cover, 0, w.home, 4700));
            let mut free = Member::ground(&t, &a).collect::<Vec<_>>();
            if let Some(m) = free.iter_mut().find(|m| m.id == reserve) {
                if case == "late" {
                    m.s.speed = 1;
                }
                if case == "unknown gunner" {
                    m.s.gunner = true;
                }
            }
            let hub = response::Hub {
                pos: w.home,
                value: 3500,
                support: 0,
                count: 1,
            };
            let mut hubs = vec![hub];
            if case == "other hub" {
                hubs.push(response::Hub {
                    pos: Cell(24, 19),
                    ..hub
                });
            }
            commander.stats.threats = usize::from(case == "alarm at home");
            let guards = commander.screen(&t, &mut a, &mut free, &hubs);
            if case == "guard taken" {
                assert_eq!(guards, 1, "the reserve is still due");
                assert!(a.assignments.is_empty());
                continue;
            }
            let expected = if matches!(case, "column" | "resumed") {
                reserve
            } else {
                fort
            };
            assert_eq!(guards, usize::from(case == "hurt"), "{case}");
            assert_eq!(a.assignments.len(), 1, "{case}");
            assert_eq!(
                a.assignments.get(&expected).map(|q| q.role),
                Some(Role::Cover),
                "{case} {:?}",
                a.assignments
            );
        }
    }
}
