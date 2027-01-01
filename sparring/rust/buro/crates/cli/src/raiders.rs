//! An exposed base is a short window for a coordinated sortie. This module
//! assigns the passengers and objectives. Relay owns the car, boarding,
//! landing and capture receipts. Takeover alone evaluates acquired houses.
use crate::{
    combat::{Activity, Turn},
    duck::gap,
    execute::Plan,
    navigation::corridors::Network,
    relay::ride::{Ride, Status},
    rules::{Kind, Role},
    strategic::Target,
    world::{Cell, Object, list, text},
};
use buro_tasks::Actor;
use std::collections::BTreeSet;
mod brief;
mod pickup;
mod targets;
pub(crate) use brief::{Brief, exposed};
use brief::{car_type, vacant};
pub(crate) use targets::enterable;

const TEAM: usize = 5;
const HOME: i32 = 30;
const BASE: i32 = 34;
const TANKS: &[&str] = &["MTNK", "HTNK", "LTNK"];

#[derive(Default)]
pub struct Raiders {
    jobs: Vec<Job>,
    landed: Vec<Delivery>,
    last: Option<u32>,
    observed: Option<u32>,
}
struct Job {
    spy: bool,
    ride: Ride,
    site: Cell,
}
struct Delivery {
    id: Actor,
    goal: Cell,
    at: u32,
}

#[derive(Clone, Copy, Debug)]
struct Goal<'a> {
    at: Cell,
    shape: (i32, i32),
    kind: Kind,
    id: &'a str,
}

fn far(a: Cell, b: Cell, cells: i32) -> bool {
    a.d(b) > cells * cells
}

pub(crate) fn seat(t: &Turn) -> Option<Cell> {
    let seen = t.intel.knowledge.primary().and_then(|p| p.capital);
    if t.w.multiple_rivals() {
        seen
    } else {
        seen.or(t.map.atlas.opposite)
    }
}

fn operative(t: &Turn, u: Object) -> bool {
    t.book.has_role(u.code, Role::Spy) && t.book.profile(u).spy && u.hp.is_some_and(|p| p >= 50)
}
fn soldier(t: &Turn, u: Object) -> bool {
    t.book.has_role(u.code, Role::Engineer)
        && t.book.profile(u).engineer
        && u.hp.is_some_and(|p| p >= 50)
}
fn objective(t: &Turn, e: Target, at: Cell) -> bool {
    e.enemy
        && e.stats.building
        && enterable(t, e, false)
        && !far(e.center(), at, BASE)
        && matches!(
            t.book.kind(e.object.code),
            Kind::ConYard | Kind::Factory | Kind::Barracks | Kind::Refinery
        )
}
/// What to buy next, given the men and cars at home and cars on their way.
fn lacks(team: usize, men: usize, cars: usize, abroad: usize) -> (bool, bool) {
    let open = abroad == 0;
    (open && men < team, open && cars < team)
}

/// The budget protects priority defenders and basic income. At most
/// one rider and one car can be nominated for vacant seats this step.
pub(crate) fn urgent(t: &Turn, code: &str) -> bool {
    let plan = t.policy.raid;
    if plan.hold {
        return false;
    }
    plan.armor && TANKS.contains(&code)
        || plan.wants.0 && t.book.has_role(code, Role::Engineer)
        || plan.wants.1 && car_type(t, code) && !t.book.facts(code).open_top
}

pub(crate) fn requests(t: &Turn) -> Vec<(u8, String)> {
    let plan = t.policy.raid;
    if !(plan.scout || plan.armor || plan.wants.0 || plan.wants.1) {
        return vec![];
    }
    let dogs = crate::knowledge::SCOUT_CODES;
    let scout = plan.scout
        && t.w.count(dogs) == 0
        && !list(t.w.view, "production")
            .iter()
            .any(|q| dogs.contains(&text(q, "type")));
    t.w.offers
        .iter()
        .filter(|v| v["kind"] == "produce")
        .filter_map(|x| {
            let c = text(x, "type");
            if urgent(t, c) {
                Some((241, c.to_owned()))
            } else if scout && dogs.contains(&c) {
                Some((229, c.to_owned()))
            } else {
                None
            }
        })
        .collect()
}

pub(crate) fn besieged(t: &Turn) -> bool {
    t.policy.raid.hold
}

/// What the loss of a house means to him, in cells of way.
pub(crate) fn worth(kind: Kind) -> i32 {
    match kind {
        Kind::ConYard => 60,
        Kind::Factory => 40,
        Kind::Barracks => 24,
        Kind::Refinery => 16,
        Kind::Radar | Kind::Lab => 8,
        _ => 0,
    }
}

/// The house for each man. A man on foot takes the closest door, since the
/// next house may be too far. The best pair is fixed first, so nobody has to
/// leave a door to a man who comes from further away.
fn pair(price: &[Vec<i32>]) -> Vec<Option<usize>> {
    let mut all: Vec<(i32, usize, usize)> = (price.iter().enumerate())
        .flat_map(|(m, row)| row.iter().enumerate().map(move |(g, &v)| (v, m, g)))
        .collect();
    all.sort_unstable();
    let mut out = vec![None; price.len()];
    for (_, m, g) in all {
        if out[m].is_none() && !out.contains(&Some(g)) {
            out[m] = Some(g);
        }
    }
    out
}

/// One goal for each of these places, the dearest house first and always to
/// the closest one that has none. The others share the best goal near them.
fn assign<'a>(from: &[Cell], goals: &[Goal<'a>]) -> Vec<Option<Goal<'a>>> {
    let way = |p: Cell, g: &Goal| gap(g.at, g.shape, p);
    let mut out = vec![None; from.len()];
    let mut order: Vec<&Goal> = goals.iter().collect();
    order.sort_by_key(|g| (std::cmp::Reverse(worth(g.kind)), g.at));
    for g in order {
        let free = (0..from.len())
            .filter(|&i| out[i].is_none())
            .min_by_key(|&i| (way(from[i], g), i));
        let Some(i) = free else { break };
        out[i] = Some(*g);
    }
    for (i, o) in out.iter_mut().enumerate() {
        let best = |g: &&Goal| (way(from[i], g) - worth(g.kind), g.at);
        *o = o.or_else(|| goals.iter().min_by_key(best).copied());
    }
    out
}

fn goals<'a>(t: &Turn<'_, 'a>, a: &Activity, at: Cell) -> Vec<Goal<'a>> {
    let mut list: Vec<_> = t
        .intel
        .targets
        .iter()
        .copied()
        .filter(|&e| {
            objective(t, e, at)
                && !a.assault_sites.contains(&e.center())
                && exposed(t, e.center(), false)
        })
        .map(|e| Goal {
            at: e.center(),
            shape: e.stats.footprint,
            kind: t.book.kind(e.object.code),
            id: e.object.id,
        })
        .collect();
    list.sort_by_key(|x| (x.at, x.id));
    list
}

impl Raiders {
    fn pair_up(&mut self, t: &Turn, a: &mut Activity, at: Cell, goals: &[Goal]) {
        let brief = t.policy.raid;
        if brief.crew == 0 || !self.jobs.is_empty() || !self.landed.is_empty() {
            return;
        }
        let mut vehicles = vec![];
        let mut passengers = vec![];
        for (&id, &u) in &t.ids.units {
            let selected = brief.pickup.map_or_else(
                || !far(u.pos, t.w.home, HOME),
                |(rider, car)| id == rider || id == car,
            );
            if !selected || a.occupied.contains(&id) || a.riders.contains_key(&id) {
                continue;
            }
            if soldier(t, u) || brief.spy.is_some() && operative(t, u) {
                passengers.push((id, u))
            } else if vacant(t, u) {
                vehicles.push((id, u))
            }
        }
        passengers.sort_by_key(|(id, u)| (!operative(t, *u), u.pos.d(t.w.home), *id));
        if brief.spy.is_some() && passengers.first().is_none_or(|&(_, u)| !operative(t, u)) {
            // The purchase has its own queue and budget. Until a spy
            // appears the AA screen continues to own its vehicles.
            return;
        }
        let mut spy = false;
        passengers.retain(|&(_, u)| !operative(t, u) || !std::mem::replace(&mut spy, true));
        passengers.truncate(brief.crew);
        vehicles.sort_by_key(|(id, v)| {
            let near = passengers
                .iter()
                .filter(|(_, p)| t.book.profile(*v).may_board(&t.book.profile(*p)))
                .map(|(_, p)| v.pos.d(p.pos))
                .min()
                .unwrap_or(i32::MAX);
            (near, *id)
        });
        vehicles.truncate(brief.crew);
        if passengers.is_empty() || vehicles.is_empty() {
            // Protect only a partner that can be met, never every vehicle.
            if brief.wants.0 || brief.wants.1 {
                for (id, _) in passengers.into_iter().chain(vehicles) {
                    a.occupied.insert(id);
                }
            }
            return;
        }
        let costs: Vec<Vec<_>> = passengers
            .iter()
            .map(|(_, p)| {
                vehicles
                    .iter()
                    .map(|(_, v)| {
                        if t.book.profile(*v).may_board(&t.book.profile(*p)) {
                            p.pos.d(v.pos)
                        } else {
                            i32::MAX
                        }
                    })
                    .collect()
            })
            .collect();
        let bindings: Vec<_> = pair(&costs)
            .into_iter()
            .enumerate()
            .filter_map(|(i, j)| {
                let j = j?;
                (costs[i][j] <= 24 * 24).then_some((passengers[i], vehicles[j]))
            })
            .collect();
        let from = bindings
            .iter()
            .filter(|((_, p), _)| soldier(t, *p))
            .map(|(_, (_, v))| v.pos)
            .collect::<Vec<_>>();
        let mut offers = assign(&from, goals);
        if brief.mass
            && !offers.is_empty()
            && let Some(first) = brief.opening
            && let Some(&preferred) = goals.iter().find(|g| g.at == first)
            && !offers.iter().flatten().any(|g| g.at == first)
        {
            offers[0] = Some(preferred);
        }
        let mut assigned = offers.into_iter();
        for ((actor, p), (car, v)) in bindings {
            let spy = operative(t, p);
            let site = if spy {
                brief.spy.unwrap_or(at)
            } else if brief.pickup.is_some() {
                brief.opening.unwrap_or(at)
            } else {
                assigned
                    .next()
                    .flatten()
                    .map_or(brief.opening.unwrap_or(at), |g| g.at)
            };
            if self.jobs.iter().any(|j| j.site == site) {
                continue;
            }
            self.jobs.push(Job {
                spy,
                ride: Ride::new(t, car, actor, p.code, site, v.pos).dedicated(),
                site,
            });
            a.opportunities += 1;
            a.events
                .push(if spy { "raid_spy_pair" } else { "raid_pair" });
        }
        if !self.jobs.is_empty() {
            self.last = Some(t.w.frame)
        }
    }

    fn on_foot(&mut self, t: &Turn, a: &mut Activity, goals: &[Goal]) {
        let mut taken = BTreeSet::new();
        self.landed.retain_mut(|guest| {
            let Some(u) = t.ids.get(guest.id) else {
                return false;
            };
            if t.w.frame.saturating_sub(guest.at) > 480
                || !soldier(t, u)
                || a.occupied.contains(&guest.id)
                || a.riders.contains_key(&guest.id)
                || t.w.bases.iter().any(|b| b.pos == guest.goal)
            {
                return false;
            }
            let chosen = goals
                .iter()
                .filter(|g| !taken.contains(&g.at) && gap(g.at, g.shape, u.pos) <= 8)
                .min_by_key(|g| {
                    (
                        g.at != guest.goal,
                        4 * gap(g.at, g.shape, u.pos) - worth(g.kind),
                        g.at,
                    )
                });
            let Some(g) = chosen else { return false };
            guest.goal = g.at;
            taken.insert(g.at);
            a.raid_entries.push((guest.id, g.at));
            a.occupied.insert(guest.id);
            a.assault_sites.insert(g.at);
            true
        });
    }

    pub fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        network: &Network,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let now = t.w.frame;
        if self
            .observed
            .replace(now)
            .is_some_and(|f| now < f || now - f > 64)
        {
            self.jobs.clear();
            self.landed.clear();
            self.last = None;
        }
        let brief = t.policy.raid;
        if brief.armor {
            a.events.push("raid_mob");
        }
        if brief.crew == 0 && self.jobs.is_empty() && self.landed.is_empty() {
            return;
        }
        let Some(at) = seat(t)
            .or_else(|| self.jobs.first().map(|j| j.site))
            .or_else(|| self.landed.first().map(|d| d.goal))
        else {
            return;
        };
        let targets = goals(t, a, at);
        self.pair_up(t, a, at, &targets);
        let mut routes = Vec::with_capacity(self.jobs.len());
        self.jobs.retain_mut(|job| {
            let car = job.ride.driver();
            if a.occupied.contains(&car) || !job.ride.available(t, a) {
                a.events.push("raid_preempted");
                return false;
            }
            let Some(v) = t.ids.get(car) else {
                return false;
            };
            let from = v.pos;
            if job.spy {
                a.raid_rest = true;
            }
            let target = if job.spy {
                targets::spy_target(t, a, at, from, t.book.profile(v).speed, Some(job.site))
                    .map(|(p, _)| p)
            } else {
                targets::capture(t, a, &targets, v, job.site)
            };
            if let Some(site) = target {
                if job.site != site && !job.ride.unloading() {
                    a.events.push("raid_retarget");
                    job.site = site;
                }
                a.assault_sites.insert(job.site);
            } else if a.assault_sites.contains(&job.site)
                || t.map.visible(job.site)
                || !far(from, job.site, 12)
            {
                if !job.ride.loaded(t) {
                    return false;
                }
                // A rejected destination must not become a direct unload
                // just because the vehicle is already next to it.
                job.ride.pause(t);
            }
            if brief.hold && !far(from, t.w.home, 16) {
                if !job.ride.loaded(t) {
                    return false;
                }
                job.ride.abort();
            }
            if let Some(p) = job.ride.guide(t, job.site, network, &routes) {
                routes.push(p);
            }
            match job.ride.advance(t, a, out, Some(job.site), false) {
                Status::Working => true,
                Status::Passenger(id) if job.spy => {
                    a.spy_entry = Some((id, job.site));
                    a.events.push("raid_spy_drop");
                    false
                }
                Status::Passenger(id) => {
                    self.landed.push(Delivery {
                        id,
                        goal: job.site,
                        at: now,
                    });
                    a.events.push("raid_drop");
                    false
                }
                Status::Failed => {
                    a.events.push("raid_interrupted");
                    a.interrupted += 1;
                    false
                }
            }
        });
        self.on_foot(t, a, &targets);
    }
    pub fn submitted(
        &mut self,
        t: &Turn,
        orders: &[String],
        sent: &crate::execute::Dispatch,
        a: &mut Activity,
    ) {
        for job in &mut self.jobs {
            job.ride.submitted(t, orders, sent, a);
        }
    }
}

#[cfg(test)]
mod tests;
