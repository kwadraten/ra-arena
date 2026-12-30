//! Compare withdrawal, one committed volley then exit, and sustained combat
//! at the same impact horizon. Recheck the assigned task and public contact
//! at every observation before continuing a limited approach.
use super::*;
use crate::{execute::resolve, fronts::Role};
use buro_search::{Point, planning::Fragments};
use serde_json::{Value, json};

mod cover;
pub(super) use cover::Cover;
mod forecast;
mod lanes;
mod strike;
pub(super) use strike::{Memory, Pending};
#[cfg(test)]
mod tests;

const STEP: i32 = 16;
const HORIZON: i32 = 128;
const MEMBERS: usize = 16;
const HOSTILES: usize = 24;
const GROUPS: usize = 8;

#[derive(Default)]
pub(super) struct Record {
    data: Value,
    pending: Vec<String>,
    cover: Vec<String>,
}
impl Record {
    pub(super) fn submitted(&mut self, orders: &[String]) {
        if !self.cover.is_empty() {
            self.data["coverAccepted"] =
                json!(self.cover.iter().filter(|o| orders.contains(o)).count());
        }
        self.data["accepted"] = json!(self.pending.iter().filter(|o| orders.contains(o)).count());
    }
    pub(super) fn diagnostic(&self) -> &Value {
        &self.data
    }
}

#[derive(Clone, Copy)]
struct Member<'a> {
    id: Actor,
    u: Object<'a>,
    s: Stats,
    ready: i32,
    hp: i32,
}
struct Foe<'a> {
    target: Target<'a>,
    shots: Vec<Hit>,
    flights: Vec<i32>,
    /// An identified deployer may already be in its stationary mode.
    /// The moving response keeps the ordinary profile instead.
    stationary: Vec<(Hit, i32)>,
    fragments: Option<Fragments>,
}
struct Group<'a> {
    at: Cell,
    id: u32,
    members: Vec<Member<'a>>,
    enemies: Vec<Foe<'a>>,
    responders: BTreeMap<Actor, (Cell, Cell)>,
    conventional: bool,
}

fn member<'a>(combat: &Combat, t: &Turn<'_, 'a>, id: Actor) -> Option<Member<'a>> {
    let u = t
        .ids
        .get(id)
        .filter(|u| u.category == "vehicle" && combatant(t.book, u.code))?;
    let s = t.book.profile(u);
    if s.speed <= 0
        || s.air
        || s.naval
        || !s.body_known
        || s.control_slots > 0
        || s.primary.effect != Effect::Damage
        || s.primary.suicide
        || s.primary.spawner
    {
        return None;
    }
    let ready = combat
        .last
        .get(&id)
        .filter(|c| c.rider.is_none())
        .map_or(0, |c| {
            c.ready.saturating_sub(t.w.frame).min(HORIZON as u32 + 1) as i32
        });
    Some(Member {
        id,
        u,
        s,
        ready,
        hp: s.hp(u).max(1),
    })
}

fn available<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &Activity,
) -> BTreeMap<u32, Vec<Member<'a>>> {
    let mut squads = BTreeMap::<u32, Vec<_>>::new();
    for (&id, o) in a.assignments.iter().take(256) {
        let Some(group) = o.group.filter(|&x| x != 0) else {
            continue;
        };
        if matches!(o.role, Role::Scout | Role::Withdraw)
            || o.hard_trade
            || a.occupied.contains(&id)
            || a.psychic.contains_key(&id)
            || a.riders.contains_key(&id)
            || t.intel.directive.trade.active() && t.intel.directive.trade.force.contains(&id)
        {
            continue;
        }
        if let Some(m) = member(combat, t, id) {
            squads.entry(group).or_default().push(m);
        }
    }
    squads
}
fn roster<'a>(combat: &Combat, t: &Turn<'_, 'a>, a: &Activity) -> BTreeMap<u32, Vec<Member<'a>>> {
    let squads = available(combat, t, a);
    // Separate task groups can share the same local firing line. Evaluate
    // the common threat once, only when the two formations are close and
    // the same visible enemy can already cover both. Do not merge distant
    // reserve forces merely because they have compatible unit types.
    let mut merged = BTreeMap::<u32, Vec<Member>>::new();
    let mut local = BTreeMap::<u32, Vec<Member>>::new();
    for (id, mut team) in squads {
        let nearby = t
            .intel
            .targets
            .iter()
            .copied()
            .filter(|e| {
                e.enemy
                    && !e.stats.naval
                    && !e.stats.air
                    && !e.stats.primary.spawner
                    && team.iter().any(|m| m.u.pos.d(e.center()) <= 24 * 24)
                    && standoff(*e, &team)
            })
            .take(8)
            .collect::<Vec<_>>();
        if nearby.is_empty() {
            // No long-range opponent. A concentration of ordinary firing
            // units can still threaten a detached formation. Do not let
            // the cheap broad-phase check suppress an actual standoff.
            if t.policy.knobs.on("outnumbered")
                && t.intel
                    .targets
                    .iter()
                    .filter(|e| {
                        e.enemy
                            && !e.stats.naval
                            && !e.stats.air
                            && !e.stats.building
                            && e.stats.primary.effect == Effect::Damage
                            && team.iter().any(|m| m.u.pos.d(e.center()) <= 144)
                    })
                    .take(3)
                    .count()
                    >= 3
            {
                if let Some(other) = local.values_mut().find(|other| {
                    other.len() + team.len() <= MEMBERS
                        && other
                            .iter()
                            .all(|m| team.iter().all(|u| m.u.pos.d(u.u.pos) <= 100))
                        && other
                            .iter()
                            .any(|m| team.iter().any(|u| m.u.pos.d(u.u.pos) <= 16))
                }) {
                    other.append(&mut team);
                } else {
                    local.insert(id, team);
                }
            }
            continue;
        }
        if let Some(other) = merged.values_mut().find(|other| {
            other.len() + team.len() <= MEMBERS
                && other
                    .iter()
                    .all(|m| team.iter().all(|u| m.u.pos.d(u.u.pos) <= 144))
                && other
                    .iter()
                    .any(|m| team.iter().any(|u| m.u.pos.d(u.u.pos) <= 16))
                && nearby.iter().any(|&e| standoff(e, other))
        }) {
            other.append(&mut team);
        } else {
            merged.insert(id, team);
        }
    }
    let extra = GROUPS.saturating_sub(merged.len());
    merged.extend(local.into_iter().take(extra));
    merged
}

fn group<'a>(t: &Turn<'_, 'a>, id: u32, members: Vec<Member<'a>>) -> Option<Group<'a>> {
    if members.is_empty() || members.len() > MEMBERS {
        return None;
    }
    let n = members.len() as i32;
    let at = Cell(
        members.iter().map(|m| m.u.pos.0).sum::<i32>() / n,
        members.iter().map(|m| m.u.pos.1).sum::<i32>() / n,
    );
    if members.iter().any(|m| m.u.pos.d(at) > 144) {
        return None;
    }
    let mut nearby = t
        .intel
        .targets
        .iter()
        .copied()
        .filter(|q| {
            q.enemy
                && !q.stats.air
                && !q.stats.naval
                && q.center().d(at) <= 24 * 24
                && q.stats.primary.effect == Effect::Damage
                && !q.stats.primary.spawner
                && !q.stats.primary.suicide
        })
        .collect::<Vec<_>>();
    nearby.sort_by_key(|&q| (!standoff(q, &members), q.center().d(at), q.center()));
    let nearby_standoff = nearby.first().is_some_and(|q| standoff(*q, &members));
    let stats = members.iter().map(|m| m.s).collect::<Vec<_>>();
    let enemies = nearby
        .into_iter()
        .take(HOSTILES)
        .filter_map(|q| {
            let shots = members
                .iter()
                .map(|m| q.stats.hit(&m.s))
                .collect::<Vec<_>>();
            let stationary = if q.stats.deployer
                && q.stats.deployed.effect == Effect::Damage
                && q.stats.deployed.ground
                && !q.stats.deployed.suicide
                && !q.stats.deployed.spawner
            {
                let mut variant = q.stats;
                variant.primary = variant.deployed;
                variant.secondary = Default::default();
                members
                    .iter()
                    .map(|m| {
                        let h = variant.hit(&m.s);
                        let d = point(q.center()).distance(point(m.u.pos));
                        let flight = variant.primary.flight(d.min(h.range)).unwrap_or(STEP);
                        (h, flight.clamp(0, HORIZON))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if shots.iter().all(|h| h.damage <= 0) && stationary.iter().all(|(h, _)| h.damage <= 0)
            {
                return None;
            }
            let flights = members
                .iter()
                .zip(&shots)
                .map(|(m, h)| {
                    let d = point(q.center()).distance(point(m.u.pos));
                    q.stats
                        .selected(&m.s)
                        .and_then(|p| p.flight(d.min(h.range)))
                        .unwrap_or(STEP)
                        .clamp(0, HORIZON)
                })
                .collect();
            let fragments = if t.policy.knobs.on("fragments") {
                refraction::profile(t.book, q.object.code, q.stats, stats.len(), &stats)
            } else {
                None
            };
            Some(Foe {
                target: q,
                shots,
                flights,
                stationary,
                fragments,
            })
        })
        .collect();
    let responders = members
        .iter()
        .filter_map(|m| crate::fronts::site_response(t, m.u, m.s).map(|p| (m.id, p)))
        .collect();
    // Continued retreats after a lost target use the same deployment
    // risk regardless of the toggle for initiating a *new* fallback.
    let conventional = !nearby_standoff;
    Some(Group {
        conventional,
        responders,
        at,
        id,
        members,
        enemies,
    })
}

fn standoff(e: Target, allies: &[Member]) -> bool {
    if e.stats.building {
        return false;
    }
    allies.iter().any(|m| {
        let h = e.stats.hit(&m.s);
        let counter = m.s.hit(&e.stats);
        if h.damage <= 0 || h.suicide || counter.damage <= 0 || h.range < counter.range + 2 * SCALE
        {
            return false;
        }
        let d = point(e.center()).distance(point(m.u.pos));
        d >= h.min && d <= h.range + 2 * SCALE
    })
}

fn protect(t: &Turn, a: &Activity, g: &Group) -> bool {
    protected_on(t, a, g, None)
}

fn protected_on(t: &Turn, a: &Activity, g: &Group, goal: Option<Cell>) -> bool {
    if !g.responders.is_empty()
        && (goal.is_none()
            || g.members.iter().any(|m| {
                g.responders.contains_key(&m.id)
                    && crate::fronts::fallback_response(t, m.u, m.s, goal).is_some()
            }))
    {
        return true;
    }
    let intercept = g
        .members
        .iter()
        .any(|m| a.assignments[&m.id].role == Role::Intercept);
    t.w.bases.iter().take(64).copied().any(|u| {
        if u.pos.d(g.at) > 196 {
            return false;
        }
        let base = t.book.profile(u);
        // A temporary Cover or Rally assignment must not abandon a yard
        // threatened now or two decisions ahead. Do not extend this veto
        // to a remote post or a harmless unit behind the line.
        if !intercept
            && !matches!(
                t.book.kind(u.code),
                crate::rules::Kind::ConYard
                    | crate::rules::Kind::Factory
                    | crate::rules::Kind::Barracks
                    | crate::rules::Kind::Refinery
                    | crate::rules::Kind::Lab
            )
            && base.factory.is_empty()
            && base.income <= 0
            && base.storage <= 0
        {
            return false;
        }
        g.enemies.iter().any(|e| {
            let h = e.target.stats.hit(&base);
            let p = e.target.center();
            let near = Cell(
                u.pos.0 + (p.0 - u.pos.0).clamp(0, (base.footprint.0 - 1).max(0)),
                u.pos.1 + (p.1 - u.pos.1).clamp(0, (base.footprint.1 - 1).max(0)),
            );
            let step = (e.target.stats.speed * 2 * STEP).clamp(0, 4 * SCALE);
            let d = point(p).distance(point(near));
            h.damage > 0
                && !h.suicide
                && d + step >= h.min
                && d <= h.range + step + SCALE / 2
                && !crate::fronts::may_yield(t, u, &e.target, goal)
        })
    })
}

/// The usual rule keeps a firing line beside a threatened production site.
/// Only reconsider a losing conventional exchange. The normal withdrawal
/// test must already have ruled out a quick kill and timely supporting fire.
fn post_fallback(t: &Turn, a: &Activity, g: &Group, q: &forecast::Estimate) -> bool {
    q.withdraw
        && g.conventional
        && !g.responders.is_empty()
        && t.policy.knobs.on("post-fallback")
        && q.pressure
            .as_ref()
            .is_some_and(|p| p.enemy > q.value && p.threats > g.members.len())
        && q.scores[0].zip(q.scores[2]).is_some_and(|(back, hold)| {
            (i64::from(back) - i64::from(hold)) * 4 >= i64::from(q.value.max(1))
        })
        && !protected_on(t, a, g, Some(q.goal))
}

fn columns(a: &Activity, g: &Group) -> BTreeSet<u32> {
    g.members
        .iter()
        .filter_map(|m| a.assignments[&m.id].group)
        .collect()
}
fn dispatch<'a>(
    t: &Turn,
    r: &mut Report,
    out: &mut Plan<'a>,
    actor: Actor,
    command: Intent<'a>,
    priority: u8,
) -> Option<String> {
    let key = resolve(t.w, vec![(priority, command)]).pop()?;
    out.push((priority, command));
    r.claims.push(actor);
    Some(key)
}
fn leave<'a>(
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    r: &mut Report,
    out: &mut Plan<'a>,
    g: &Group<'a>,
    (goal, target): (Cell, Cell),
    occupied: &mut BTreeSet<Cell>,
) -> Vec<String> {
    let mut pending = Vec::new();
    for column in columns(a, g) {
        a.breaks.insert(column, goal);
    }
    let mut order = (0..g.members.len()).collect::<Vec<_>>();
    order.sort_by_key(|&j| {
        let m = g.members[j];
        (m.u.pos.d(target), m.hp, m.id)
    });
    for j in order {
        let m = g.members[j];
        a.breaking_goals.insert(m.id, goal);
        if a.occupied.contains(&m.id) || a.assignments[&m.id].role == Role::Withdraw {
            continue;
        }
        if let Some(cmd) = lanes::escape(t, a, g, m, goal, target, occupied)
            && let Some(key) = dispatch(t, r, out, m.id, cmd, 180)
        {
            if let Some(step) = a.guard_steps.get_mut(&m.id) {
                *step = match cmd {
                    Intent::Route(_, p, false) => Some(p),
                    Intent::Offered(o) if o["kind"] == "move" => Cell::at(o),
                    _ => None,
                };
            }
            pending.push(key)
        }
        a.occupied.insert(m.id);
        a.breaking.insert(m.id);
    }
    pending
}
fn reserve(a: &mut Activity, g: &Group, e: Target, shooters: &[Actor]) {
    for m in &g.members {
        a.occupied.insert(m.id);
        if shooters.contains(&m.id) {
            let booked = a.static_damage.entry(e.object.id.to_owned()).or_default();
            *booked = booked.saturating_add(m.s.hit(&e.stats).damage)
        }
    }
}

pub(super) fn plan<'a>(
    combat: &Combat,
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    r: &mut Report,
    out: &mut Plan<'a>,
) {
    if !t.policy.knobs.on("micro")
        || !t.policy.knobs.on("disengage")
        || t.policy.budget.algorithm != buro_search::Algorithm::Asymmetric
    {
        return;
    }
    let mut occupied = BTreeSet::new();
    combat.strikes.resume(combat, t, a, r, out, &mut occupied);
    if t.intel.targets.is_empty() {
        return;
    }
    cover::screen(combat, t, a, r, out);
    let groups = roster(combat, t, a)
        .into_iter()
        .filter_map(|(id, v)| group(t, id, v));
    for g in groups.take(GROUPS) {
        // Keep the same home-post exception throughout campaign and local
        // search. An interception at a threatened post has bounded reach.
        if !g.conventional {
            a.site_defense.extend(&g.responders);
        }
        let Some(q) = forecast::assess(combat, t, a, &g) else {
            continue;
        };
        let enemy = g.enemies[q.target].target;
        let mut pending = Vec::new();
        let mut held = 0;
        let mut cover = Vec::new();
        let mut mode = "hold";
        let strike = !q.strike.is_empty();
        let fallback = post_fallback(t, a, &g, &q);
        let mut leased = None;
        let mut confirmations = Vec::new();
        if strike || !q.focus.is_empty() {
            mode = if strike { "strike" } else { "focus" };
            let shots = if strike { &q.strike } else { &q.focus };
            for &(i, cmd) in shots {
                let m = g.members[i];
                let ongoing = combat.last.get(&m.id).is_some_and(|c| {
                    c.kind == "attack"
                        && t.w
                            .frame
                            .checked_sub(c.frame)
                            .is_some_and(|f| (16..=48).contains(&f))
                        && c.contact(t.intel.targets.iter().copied())
                            .is_some_and(|e| e.object.id == enemy.object.id)
                });
                let key = if ongoing {
                    held += 1;
                    None
                } else {
                    let Some(key) = dispatch(t, r, out, m.id, cmd, 179) else {
                        continue;
                    };
                    pending.push(key.clone());
                    Some(key)
                };
                confirmations.push((m.id, key));
            }
            if strike && confirmations.len() == shots.len() {
                reserve(
                    a,
                    &g,
                    enemy,
                    &confirmations.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                );
                for &(i, j, cmd) in &q.cover {
                    let m = g.members[i];
                    let e = g.enemies[j].target;
                    if combat.last.get(&m.id).is_some_and(|c| {
                        c.kind == "attack"
                            && t.w.frame.saturating_sub(c.frame) <= 48
                            && c.contact(t.intel.targets.iter().copied())
                                .is_some_and(|q| q.object.id == e.object.id)
                    }) {
                        continue;
                    }
                    if let Some(key) = dispatch(t, r, out, m.id, cmd, 176) {
                        let booked = a.static_damage.entry(e.object.id.to_owned()).or_default();
                        *booked = booked.saturating_add(m.s.hit(&e.stats).damage);
                        cover.push(key);
                    }
                }
                let lease = Pending::new(t, &g, enemy, q.kill.unwrap_or(HORIZON), confirmations);
                leased = Some(lease.deadline());
                r.strikes.push(lease);
                a.events.push("standoff_strike");
            } else {
                mode = "focus";
                for m in g
                    .members
                    .iter()
                    .filter(|m| confirmations.iter().any(|(id, _)| m.id == *id))
                {
                    a.occupied.insert(m.id);
                    let booked = a
                        .static_damage
                        .entry(enemy.object.id.to_owned())
                        .or_default();
                    *booked = booked.saturating_add(m.s.hit(&enemy.stats).damage);
                }
                a.events.push("standoff_focus");
            }
        } else if q.withdraw && (fallback || !protect(t, a, &g)) {
            mode = "disengage";
            if fallback {
                a.guard_steps.extend(g.members.iter().map(|m| (m.id, None)));
                a.events.push("post_fallback");
            }
            pending = leave(t, a, r, out, &g, (q.goal, enemy.center()), &mut occupied);
            if g.conventional {
                a.events.push("outnumbered_exit");
            }
            a.events.push("standoff_disengage");
        }
        if t.policy.record_economy {
            let data = json!({"group":g.id,"members":g.members.iter().map(|m|m.id.0).collect::<Vec<_>>(),
                "outnumbered":q.pressure.map(|p|json!({"threats":p.threats,"projected":p.incoming,"enemyValue":p.enemy,"hold":i32::from(p.killable),
                    "controller":p.controller,"supportValue":p.support,"possibleFire":p.possible_fire,"contested":p.contested})),
                "defending":g.responders.keys().map(|id|id.0).collect::<Vec<_>>(),
                "mode":mode,"postFallback":fallback,"target":[enemy.object.code,enemy.center().0,enemy.center().1],
                "first":q.first,"kill":q.kill,"guardians":q.guardians,"beforeFirst":q.before_first,
                "loss":q.loss,"fragmentLoss":q.fragment_loss,"withdrawLoss":q.withdraw_loss,
                "guardValue":q.guards,"atRisk":q.value,"goal":[q.goal.0,q.goal.1],
                "scores":q.scores,"exitLoss":q.exit_loss,"followValue":q.follow,"latestImpact":q.latest,"deadline":leased,"originFrame":leased.map(|_|t.w.frame),
                "coverOrdered":cover.len(),"coverAccepted":0,"targetVisible":true,"columns":columns(a,&g),"ordered":pending.len(),"held":held,"accepted":0});
            r.forecast.disengage.push(Record {
                data,
                pending,
                cover,
            });
        }
    }
}
