//! Carry a local breakoff across actor reassociation and short changes of
//! visibility. Local combat owns the first evasive command. Subsequent
//! turns are a regroup order, irrespective of the old squad's rally target.
use super::*;
use std::collections::BTreeSet;
const MAX_GROUPS: usize = 16;
const MIN_REST: u32 = 80;
const MAX_REST: u32 = 512;
#[derive(Default)]
pub(super) struct Retreat {
    flights: Vec<Flight>,
    last: Option<u32>,
    leaving: BTreeSet<Actor>,
    protecting: BTreeSet<Actor>,
}
struct Flight {
    id: u32,
    since: u32,
    seen: u32,
    goal: Cell,
    at: Cell,
    roster: BTreeMap<Actor, (String, Cell)>,
    interrupted: BTreeMap<Actor, u32>,
    initial: i32,
    active: u32,
    until: u32,
    refuge: Option<Cell>,
    independent: bool,
}
fn valuation_fire(s: Stats) -> bool {
    (s.primary.ground && s.primary.base > 0) || (s.secondary.ground && s.secondary.base > 0)
}
fn shield(t: &Turn, p: Cell) -> i32 {
    t.w.bases
        .iter()
        .filter(|o| o.pos.d(p) <= 144)
        .take(24)
        .map(|&o| {
            let s = t.book.profile(o);
            if valuation_fire(s) && (!s.powered || t.w.surplus.is_some_and(|z| z >= 0)) {
                crate::valuation::strength(s, o.hp.unwrap_or(100)).min(2500)
            } else {
                0
            }
        })
        .sum()
}
pub(super) fn exposed(t: &Turn, p: Cell, subject: Stats) -> i32 {
    t.intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.center().d(p) <= 576)
        .take(64)
        .map(|e| {
            let h = e.stats.hit(&subject);
            if h.damage <= 0 || point(e.center()).distance(point(p)) > h.range + 3 * SCALE {
                return 0;
            }
            crate::valuation::strength(e.stats, e.object.hp.unwrap_or(100)).clamp(100, 6000)
        })
        .sum()
}
fn protect(t: &Turn, m: &Member) -> Option<(Cell, Cell)> {
    site_response(t, m.u, m.s)
}
pub(crate) fn site_response(t: &Turn, u: Object, s: Stats) -> Option<(Cell, Cell)> {
    // A local fallback can expose the very asset the group exists to
    // support. Recheck live shots independently of an old role or alias.
    let mut best = None;
    for &b in
        t.w.bases
            .iter()
            .filter(|o| {
                o.pos.d(u.pos) <= 169
                    && (matches!(
                        t.book.kind(o.code),
                        Kind::ConYard | Kind::Factory | Kind::Refinery | Kind::Barracks | Kind::Lab
                    ) || TECH.contains(&o.code))
            })
            .take(24)
    {
        let facility = t.book.profile(b);
        for e in t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.center().d(b.pos) <= 576)
            .take(48)
        {
            let p = e.center();
            let h = e.stats.hit(&facility);
            let threat = h.damage > 0
                && point(b.pos).distance(point(p))
                    <= h.range + 2 * SCALE + e.stats.speed.clamp(0, 32) * 32
                || (e.stats.engineer || e.stats.demolition) && b.pos.d(p) <= 36;
            let answer = s.hit(&e.stats);
            if !threat
                || answer.damage <= 0
                || point(u.pos).distance(point(p)) > answer.range + 8 * SCALE
            {
                continue;
            }
            let key = (
                t.book.kind(b.code) != Kind::ConYard,
                b.hp.unwrap_or(100),
                u.pos.d(p),
                b.pos,
                p,
            );
            if best.is_none_or(|v| key < v) {
                best = Some(key);
            }
        }
    }
    best.map(|(_, _, _, b, p)| (b, p))
}
fn safe_leg(t: &Turn, from: Cell, to: Cell, subject: Stats) -> Cell {
    let anchor =
        t.w.bases
            .iter()
            .filter(|b| {
                matches!(
                    t.book.kind(b.code),
                    Kind::ConYard | Kind::Refinery | Kind::Factory
                )
            })
            .min_by_key(|b| b.pos.d(from))
            .map_or(t.w.home, |o| o.pos);
    let d = from.d(anchor).isqrt().max(1);
    let back = |n| {
        Cell(
            from.0 + (anchor.0 - from.0) * n / d,
            from.1 + (anchor.1 - from.1) * n / d,
        )
    };
    [to, back(d.min(9)), back(d.min(14)), anchor]
        .into_iter()
        .filter(|&p| {
            t.map.atlas.inside(p)
                && (t.map.walk(p) || !t.map.has_terrain())
                && !t.intel.knowledge.avoid(from, p)
        })
        .min_by_key(|&p| (exposed(t, p, subject), u8::from(p != to), from.d(p)))
        .unwrap_or(anchor)
}
impl Retreat {
    pub(super) fn returning(&self, id: Actor) -> bool {
        self.flights.iter().any(|f| f.roster.contains_key(&id))
    }
    pub(super) fn reserved(&self, id: Actor) -> bool {
        self.leaving.contains(&id) || self.protecting.contains(&id)
    }
    pub fn active(&self, id: Actor) -> bool {
        self.leaving.contains(&id)
    }
    fn begin(
        &mut self,
        t: &Turn,
        id: u32,
        goal: Cell,
        members: impl IntoIterator<Item = Actor>,
        independent: bool,
    ) {
        if !t.map.atlas.inside(goal) {
            return;
        }
        let mut roster = BTreeMap::new();
        let mut strength = 0;
        let mut sum = Cell(0, 0);
        for actor in members.into_iter().take(64) {
            // A second tactical claim can update some members of a larger
            // flight. Neither reset their timeouts nor drop the other seats.
            if self.returning(actor) || roster.contains_key(&actor) {
                continue;
            }
            let Some(u) = t.ids.get(actor) else {
                continue;
            };
            sum.0 += u.pos.0;
            sum.1 += u.pos.1;
            strength +=
                crate::valuation::strength(t.book.profile(u), u.hp.unwrap_or(100)).min(10000);
            roster.insert(actor, (u.code.to_owned(), u.pos));
        }
        let n = roster.len() as i32;
        if n == 0 {
            return;
        }
        if self.flights.len() == MAX_GROUPS {
            self.flights.remove(0);
        }
        let center = Cell(sum.0 / n, sum.1 / n);
        // Other groups leaving this same firefight are already part of the
        // current balance. Only a real increase in local support justifies
        // turning around before reaching the assigned rear area.
        let neighborhood = t
            .ids
            .units
            .values()
            .filter(|u| u.pos.d(center) <= 144 && crate::operations::is_ours(t, **u))
            .filter_map(|&u| {
                let s = t.book.profile(u);
                (valuation_fire(s) && !s.air && !s.aircraft && !s.naval)
                    .then(|| crate::valuation::strength(s, u.hp.unwrap_or(100)).min(10000))
            })
            .sum::<i32>();
        self.flights.push(Flight {
            id,
            since: t.w.frame,
            seen: t.w.frame,
            goal,
            at: center,
            roster,
            interrupted: BTreeMap::new(),
            initial: strength.max(neighborhood),
            active: t.w.frame,
            until: t.w.frame.saturating_add(MAX_REST),
            refuge: None,
            independent,
        });
    }
    pub fn observe(&mut self, t: &Turn, a: &Activity) {
        if !t.policy.knobs.on("disengage") {
            return;
        }
        // A strike group may be formed from several front groups. Its
        // explicit participants remain authoritative when local planning
        // has reassigned or already put a member on Withdraw.
        let mut directed = BTreeMap::<Cell, (u32, Vec<Actor>)>::new();
        for (&actor, &goal) in &a.breaking_goals {
            let id = a.assignments.get(&actor).and_then(|o| o.group).unwrap_or(0);
            directed
                .entry(goal)
                .or_insert_with(|| (id, Vec::new()))
                .1
                .push(actor);
        }
        for (goal, (id, members)) in directed.into_iter().take(MAX_GROUPS) {
            self.begin(t, id, goal, members, false);
        }
        for (&id, &goal) in a.breaks.iter().take(MAX_GROUPS) {
            let members = a
                .assignments
                .iter()
                .filter(|(k, o)| {
                    o.group == Some(id)
                        && !a.breaking_goals.contains_key(k)
                        && (a.breaking.contains(k)
                            || a.breaking.is_empty()
                                && a.breaking_goals.is_empty()
                                && !a.occupied.contains(k))
                })
                .map(|(&k, _)| k);
            self.begin(t, id, goal, members, false);
        }
    }
    pub fn submitted(&mut self, t: &Turn, a: &Activity, orders: &[String]) {
        self.observe(t, a);
        if !t.policy.knobs.on("disengage") {
            return;
        }
        let contact = a.events.iter().any(|s| {
            matches!(
                *s,
                "standoff_strike"
                    | "standoff_peel"
                    | "standoff_cover"
                    | "standoff_watch"
                    | "standoff_release"
                    | "standoff_disengage"
            )
        });
        let op = &t.intel.directive.operation;
        // A march is still a real commitment if no special standoff ability
        // triggered. Accept only the actual recipient in an understrength
        // hostile district, never its patrol, convoy or reused group id.
        let isolated = !contact
            && op.required > op.available
            && !op.ready
            && !op.assault
            && !t.intel.directive.trade.active();
        if !contact && !isolated {
            return;
        }
        // A nearby vehicle may already have received a real retreat order
        // from fronts on the strike tick and be excluded from the volley.
        // Do not infer its membership solely from a reused group number.
        let mut groups = Vec::<(u32, Cell, Cell, Vec<Actor>)>::new();
        for s in orders {
            let mut parts = s.split(':');
            if parts.next() != Some("r")
                || parts.next().and_then(|x| x.parse::<u32>().ok()) != Some(t.w.tick)
                || !matches!(parts.next(), Some("march" | "march_path"))
            {
                continue;
            }
            let Some(name) = parts.next() else {
                continue;
            };
            let Some(&u) =
                t.w.units
                    .iter()
                    .find(|u| u.id == name && u.category == "vehicle")
            else {
                continue;
            };
            let id = t.ids.id(u);
            let Some(o) = a.assignments.get(&id) else {
                continue;
            };
            if o.role != Role::Withdraw
                || self.returning(id)
                || a.occupied.contains(&id)
                || a.riders.contains_key(&id)
                || a.psychic.contains_key(&id)
                || t.intel.directive.trade.force.contains(&id)
                || t.w.bases.iter().any(|b| b.pos.d(u.pos) <= 144)
            {
                continue;
            }
            let profile = t.book.profile(u);
            if isolated {
                let Some(x) = parts.next().and_then(|s| s.parse::<i32>().ok()) else {
                    continue;
                };
                let Some(y) = parts.next().and_then(|s| s.parse::<i32>().ok()) else {
                    continue;
                };
                let step = Cell(x, y);
                if op.goal.is_none_or(|p| p.d(u.pos) > 24 * 24)
                    || op.escort.is_some_and(|p| p.d(u.pos) <= 225)
                    || o.goal.d(u.pos) <= 81
                    || step == u.pos
                    || !t.map.atlas.inside(step)
                    || !crate::operations::is_ours(t, u)
                    || exposed(t, u.pos, profile)
                        < crate::valuation::strength(profile, 100).min(400)
                    || t.w
                        .units
                        .iter()
                        .any(|v| v.pos.d(u.pos) <= 144 && t.book.yard_for(v.code).is_some())
                {
                    continue;
                }
            }
            if t.intel
                .targets
                .iter()
                .any(|e| e.enemy && e.center().d(u.pos) <= 144 && e.stats.hit(&profile).damage > 0)
            {
                // Short legal legs can differ by one cell. Rejoin the
                // accepted recipients sharing the same rear objective so
                // that one member is never counted as another's relief.
                if let Some((_, _, _, seats)) = groups
                    .iter_mut()
                    .find(|(_, origin, goal, _)| origin.d(u.pos) <= 100 && goal.d(o.goal) <= 36)
                {
                    seats.push(id);
                } else {
                    groups.push((o.group.unwrap_or(0), u.pos, o.goal, vec![id]));
                }
            }
        }
        for (group, _, goal, seats) in groups.into_iter().take(MAX_GROUPS) {
            self.begin(t, group, goal, seats, isolated);
        }
    }

    pub fn apply(
        &mut self,
        t: &Turn,
        members: &[Member],
        a: &mut Activity,
        hard_trade: &BTreeSet<Actor>,
    ) {
        let now = t.w.frame;
        self.leaving.clear();
        self.protecting.clear();
        let defending = t.intel.directive.operation.rush_defense.is_some()
            || t.intel.directive.phase == Phase::Contain
            || t.intel.directive.local_pressure > 0;
        if defending {
            self.flights.clear();
            return;
        }
        if !t.policy.knobs.on("disengage") || self.last.is_some_and(|f| now <= f || now - f > 96) {
            self.flights.clear();
        }
        self.last = Some(now);
        let returning = self
            .flights
            .iter()
            .flat_map(|f| f.roster.keys().copied())
            .collect::<BTreeSet<_>>();
        self.flights.retain_mut(|f| {
            if now > f.until || now.saturating_sub(f.active) > 96 {
                return false;
            }
            // Preserve has its own short dodge lease and must keep every
            // action it reserved. A wounded member can rejoin this flight
            // immediately after the lease, without re-entering pursuit.
            let mut waiting = BTreeMap::new();
            for (&id, (code, previous)) in &f.roster {
                let Some(u) = t.ids.get(id) else { continue };
                if !a.occupied.contains(&id)
                    || u.hp.is_none_or(|h| h >= 50)
                    || code != u.code
                    || previous.d(u.pos) > 64
                    || !u.can("march")
                    || text(u.raw, "mode") == "repair"
                    || a.psychic.contains_key(&id)
                    || a.riders.contains_key(&id)
                    || t.intel.directive.trade.force.contains(&id)
                    || !(f.interrupted.contains_key(&id) || a.events.contains(&"preserve_claim"))
                {
                    continue;
                }
                let since = *f.interrupted.entry(id).or_insert(now);
                if now.saturating_sub(since) < 64 {
                    waiting.insert(id, (code.clone(), u.pos));
                }
            }
            let mut group = Vec::new();
            let mut gaps = f
                .roster
                .iter()
                .filter(|(id, _)| t.ids.get(**id).is_none() && !f.interrupted.contains_key(id))
                .map(|(_, seat)| seat)
                .collect::<Vec<_>>();
            for m in members {
                if self.leaving.contains(&m.id)
                    || t.intel.directive.trade.active()
                        && t.intel.directive.trade.force.contains(&m.id)
                    || a.occupied.contains(&m.id)
                    || hard_trade.contains(&m.id)
                    || a.assignments.get(&m.id).is_some_and(|o| o.hard_trade)
                {
                    continue;
                }
                let o = a.assignments.get(&m.id);
                let exact = f
                    .roster
                    .get(&m.id)
                    .is_some_and(|(code, p)| code == m.u.code && m.u.pos.d(*p) <= 144);
                let rebound = !t.ids.previous.contains_key(&m.id)
                    && m.u.pos.d(f.at) < 100
                    && gaps
                        .iter()
                        .position(|(code, p)| code == m.u.code && m.u.pos.d(*p) <= 16)
                        .is_some_and(|i| {
                            gaps.swap_remove(i);
                            true
                        });
                if exact || rebound {
                    if let Some((post, target)) = protect(t, m) {
                        if o.is_none_or(|job| job.role != Role::Intercept) {
                            let mut job = Assignment::new(
                                Role::Intercept,
                                post,
                                o.map_or(0, |job| job.column),
                                0,
                            );
                            job.group = Some(f.id);
                            job.focus = Some(target);
                            a.assignments.insert(m.id, job);
                        }
                        self.protecting.insert(m.id);
                        a.events.push("column_protect_site");
                        continue;
                    }
                    group.push(*m);
                    if group.len() >= 64 {
                        break;
                    }
                }
            }
            let returned = group.iter().any(|m| f.interrupted.contains_key(&m.id));
            f.interrupted.retain(|id, _| waiting.contains_key(id));
            if group.is_empty() {
                f.roster = waiting;
                return !f.roster.is_empty();
            }
            let at = formation::center(&group);
            f.at = at;
            f.active = now;
            let leader = group.iter().max_by_key(|m| m.strength()).unwrap().s;
            let hostile = exposed(t, at, leader);
            if hostile > 0 {
                f.seen = now;
            }
            // The local search supplies the first lateral move. Once the
            // group is clear, follow an uncrowded route to a real base.
            // Reaching an intermediate bend is not a successful regroup.
            let op = &t.intel.directive.operation;
            let path = op.homeward(at);
            // With shroud the explored components can be disconnected even
            // though both endpoints have been observed. A short march or
            // another retreating tank is not a safe destination. Keep the
            // actual known home asset as the release condition. Local
            // navigation remains responsible for legal intermediate steps.
            let home = path.or_else(|| {
                if op.required == 0 {
                    return None;
                }
                let target =
                    t.w.bases
                        .iter()
                        .filter(|b| {
                            (matches!(
                                t.book.kind(b.code),
                                Kind::ConYard | Kind::Factory | Kind::Refinery
                            )) && (!t.map.has_terrain() || op.connected(at, b.pos))
                        })
                        .min_by_key(|b| (b.pos.d(at), b.pos))?
                        .pos;
                let aim = if now.saturating_sub(f.since) < 64 && f.goal.d(at) > 16 {
                    f.goal
                } else {
                    target
                };
                Some(crate::operations::Return {
                    step: safe_leg(t, at, aim, leader),
                    target,
                    distance: (at.d(target).isqrt().max(1) as u32) * 3 / 2,
                    detour: false,
                })
            });
            let partial = path.is_none();
            let mut leg = match home {
                Some(path) => {
                    let first = f.refuge.is_none();
                    f.refuge = Some(path.target);
                    if first {
                        let speed = group.iter().map(|m| m.s.speed.max(1)).min().unwrap_or(1);
                        let travel = path.distance.saturating_mul(SCALE as u32) / speed as u32;
                        f.until = f
                            .since
                            .saturating_add(travel.saturating_add(384).clamp(MAX_REST, 4096));
                    }
                    if partial {
                        a.events.push("column_home_partial");
                    } else if path.detour {
                        a.events.push("column_home_detour");
                    } else {
                        a.events.push("column_home_route");
                    }
                    path.step
                }
                None => safe_leg(t, at, f.goal, leader),
            };
            if hostile > 0 && (now.saturating_sub(f.since) < 64 || exposed(t, leg, leader) > 0) {
                let first = safe_leg(t, at, f.goal, leader);
                if first.d(at) > 16 && exposed(t, first, leader) <= exposed(t, leg, leader) {
                    leg = first;
                }
            }
            f.goal = leg;
            let nearby = members
                .iter()
                .filter(|m| {
                    m.u.pos.d(at) <= 64
                        && valuation_fire(m.s)
                        && (!returning.contains(&m.id) || f.roster.contains_key(&m.id))
                        && crate::operations::is_ours(t, m.u)
                })
                .map(Member::strength)
                .sum::<i32>();
            let support = nearby + shield(t, at);
            let stronger = support >= f.initial + 500 && support >= hostile * 2;
            let end = home.map_or(leg, |p| p.target);
            let range = if home.is_some() { 100 } else { 36 };
            let arrived = waiting.is_empty() && group.iter().all(|m| m.u.pos.d(end) <= range);
            let relieved = stronger
                && waiting.is_empty()
                && (home.is_none() || group.iter().all(|m| m.u.pos.d(end) <= 144));
            let cool = now.saturating_sub(f.since) >= MIN_REST;
            if cool && (relieved || arrived && hostile == 0 && now.saturating_sub(f.seen) >= 160) {
                a.events.push("column_regrouped");
                return false;
            }
            f.roster = waiting;
            if returned {
                a.events.push("column_resumed");
            }
            for (j, m) in group.iter().enumerate() {
                self.leaving.insert(m.id);
                f.roster.insert(m.id, (m.u.code.to_owned(), m.u.pos));
                let mut order = Assignment::new(Role::Withdraw, leg, j, 0);
                order.group = Some(f.id);
                a.assignments.insert(m.id, order);
            }
            a.events.push("column_breakoff_held");
            if f.independent {
                a.events.push("column_campaign_return");
            }
            true
        });
    }
}
