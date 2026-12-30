//! The only construction yard on its way to another place, from the moment it
//! is packed until something at the new place can defend it.
//!
//! The race and the expansion decide where it goes. Here is only what the
//! guards need to know, and what the vehicle does once they cannot save it.
use super::*;
use crate::execute::{Dispatch, Issued};

pub(crate) const HAUL_AUTHOR: &str = "haul";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Leg {
    /// On the road.
    Travel,
    /// At its place, turning, or waiting for the ground to clear.
    Unpack,
    /// The yard stands, and no gun protects it yet.
    Settle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Haul {
    pub at: Cell,
    pub goal: Cell,
    pub leg: Leg,
}

/// The vehicle may be out of the records for this long, and keeps its guards.
const BLINK: u32 = 128;
/// Without a gun the guards stay for as long as two pillboxes take.
const SETTLE: u32 = 960;
/// A gun that was ordered in that time still belongs to the new place when it
/// is finished later.
const LATE: u32 = 2_400;
/// Cells between the yard and its first gun.
const AHEAD: i32 = 5;
/// From here on the vehicle looks for its place.
const NEAR: i32 = 7 * 7;
/// How long danger on the road may stretch the journey.
const DELAY: u32 = 1_200;
/// The last part of the way, on which the money for a gun is put aside.
const SAVING: i32 = 640;
/// Whoever was seen this close to the new place may come for it.
const REACH: i32 = 45;
/// Older sightings say nothing about where he is now.
const FRESH: u32 = 1_600;

#[derive(Default)]
pub(super) struct Log {
    now: Option<Haul>,
    seen: u32,
    /// First frame of the present leg.
    since: u32,
    /// Where the vehicle has been, the latest place last.
    trail: Vec<Cell>,
    delayed: u32,
    /// The gun for the new place, and what it costs.
    gun: Option<(&'static str, i32)>,
    /// The yard that waits for its first gun, and when the gun was last asked for.
    post: Option<(Cell, u32)>,
}

impl Log {
    /// `car` and `yard` are places seen in this frame. `goal` is that of the
    /// journey, `safe` tells whether a gun covers the yard.
    fn observe(
        &mut self,
        now: u32,
        car: Option<Cell>,
        yard: Option<Cell>,
        goal: Option<Cell>,
        safe: bool,
    ) -> Option<Haul> {
        let last = self.now;
        let next = match (car, yard) {
            (Some(at), None) => goal.or(last.map(|h| h.goal)).map(|goal| Haul {
                at,
                goal,
                leg: if at.d(goal) <= NEAR {
                    Leg::Unpack
                } else {
                    Leg::Travel
                },
            }),
            (None, None) => last.filter(|_| now.saturating_sub(self.seen) < BLINK),
            (_, Some(at)) => last
                .filter(|h| {
                    !safe
                        && h.at.d(at) <= 100
                        && (h.leg != Leg::Settle || now.saturating_sub(self.since) < SETTLE)
                })
                .map(|h| Haul {
                    at,
                    leg: Leg::Settle,
                    ..h
                }),
        };
        if next.map(|h| h.leg) != last.map(|h| h.leg) {
            self.since = now;
        }
        if car.is_some() || yard.is_some() {
            self.seen = now;
        }
        match next {
            None => *self = Self::default(),
            Some(h) => {
                if self.trail.last() != Some(&h.at) {
                    self.trail.push(h.at);
                }
            }
        }
        self.now = next;
        next
    }
}

/// The cheapest gun of each side that stops soldiers.
fn sentry(yard: &str) -> Option<&'static str> {
    match yard {
        "GACNST" => Some("GAPILL"),
        "NACNST" => Some("NALASR"),
        "YACNST" => Some("YAGGUN"),
        _ => None,
    }
}

/// Whether the map book names this place. It lies on the way of every column,
/// and the first one comes unseen. In three of eight matches ten tanks found
/// the camp without a single gun, up to 5,600 frames after the yard landed.
fn booked(heart: Option<(Cell, Cell)>, goal: Cell) -> bool {
    heart.is_some_and(|(_, pad)| pad.d(goal) <= 100)
}

/// Whether the purse is kept for the first gun. `way` is the rest of the
/// journey in frames.
fn saves(leg: Leg, way: i32, expected: bool) -> bool {
    expected && (leg != Leg::Travel || way <= SAVING)
}

/// How far a site is from the place in front of the yard.
fn guard_post(yard: Cell, foe: Option<Cell>, at: Cell) -> i32 {
    let post = foe.map_or(yard, |f| {
        let len = yard.d(f).isqrt().max(1);
        Cell(
            yard.0 + (f.0 - yard.0) * AHEAD / len,
            yard.1 + (f.1 - yard.1) * AHEAD / len,
        )
    });
    (at.d(post).isqrt() * 240).min(9_600)
}

/// What the vehicle can do when an enemy comes that its guards cannot stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Go,
    Here,
    Back(Cell),
    Cover,
}

/// All figures are frames. `fire` is the time until the first shot falls. A
/// yard that stands by then can sell itself or call for guns, a vehicle that
/// is caught while it turns can do nothing at all.
fn choose(fire: i32, go: i32, here: Option<i32>, back: Option<(i32, Cell)>) -> Choice {
    if go <= fire {
        Choice::Go
    } else if here.is_some_and(|n| n <= fire) {
        Choice::Here
    } else if let Some((_, p)) = back.filter(|b| b.0 <= fire) {
        Choice::Back(p)
    } else {
        Choice::Cover
    }
}

impl Investment {
    pub(super) fn track_haul(&mut self, t: &Turn, a: &mut Activity) {
        if !t.policy.knobs.on("convoy-hold") {
            return;
        }
        let journey = self.transfer.as_ref();
        let car = journey
            .and_then(|j| j.actor)
            .and_then(|id| t.ids.get(id))
            .or_else(|| {
                let known = journey.is_some() || self.haul.now.is_some();
                let mut units = t.w.units.iter().copied();
                units.find(|u| known && t.book.yard_for(u.code).is_some())
            });
        let waiting = self.haul.post.map(|p| p.0);
        let from = self.haul.now.map(|h| h.at).or(waiting);
        let yard =
            t.w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::ConYard)
                .map(|b| b.pos)
                .min_by_key(|p| from.map_or(0, |q| q.d(*p)));
        let covered = |p: Cell| {
            t.w.bases
                .iter()
                .any(|b| b.pos.d(p) <= 100 && crate::shelters::armed(t, *b).is_some())
        };
        let safe = yard.is_some_and(covered);
        let post = self.haul.post.filter(|&(p, since)| {
            !covered(p) && t.w.frame.saturating_sub(since) < LATE && yard == Some(p)
        });
        a.haul = self.haul.observe(
            t.w.frame,
            car.map(|u| u.pos),
            yard,
            journey.map(|j| j.goal),
            safe,
        );
        self.haul.gun = self.landing(t, a.haul, car);
        self.haul.post = match (self.landing_gun(), yard) {
            (Some(_), Some(p)) => Some((p, t.w.frame)),
            _ => post,
        };
        let posted = self.haul.post.filter(|_| t.policy.knobs.on("gun-site"));
        a.landing = posted.map(|p| p.0);
    }

    /// The gun that the new place needs before anything else. The guards leave
    /// it one day, and a yard that arrived with an empty purse stood without a
    /// gun for sixteen hundred frames and more in every one of sixteen games.
    /// Ten of fifty-seven were visited in that time.
    fn landing(
        &self,
        t: &Turn,
        haul: Option<Haul>,
        car: Option<Object>,
    ) -> Option<(&'static str, i32)> {
        // The first harvester is worth more than any gun.
        let h = haul.filter(|_| t.policy.knobs.on("haul-purse") && self.active > 0)?;
        let way = car.map_or(0, |u| travel(u.pos, h.goal, t.book.profile(u).speed));
        let expected = self.imminent
            || t.policy.knobs.on("camp-gun") && booked(t.map.atlas.heart, h.goal)
            || crate::economy::mechanical(t)
            || t.intel.knowledge.contacts.iter().any(|c| {
                let s = t.book.get(&c.code, &c.category, 0, None);
                !c.fixed
                    && t.w.frame.saturating_sub(c.seen) <= FRESH
                    && c.cell.d(h.goal) <= REACH * REACH
                    && s.primary.base > 0
                    && s.primary.ground
                    && !s.air
            });
        if !saves(h.leg, way, expected) {
            return None;
        }
        let yard = match car {
            Some(u) => t.book.yard_for(u.code),
            None => (t.w.bases.iter())
                .map(|b| b.code)
                .find(|c| t.book.kind(c) == Kind::ConYard),
        };
        let gun = sentry(yard?)?;
        // Without a barracks nobody can build it, and nothing waits for it.
        let known = |x: &&serde_json::Value| x["type"] == gun;
        let possible = h.leg != Leg::Settle
            || list(t.w.view, "production").iter().any(|q| known(&q))
            || (t.w.offers.iter()).any(|x| x["kind"] == "produce" && known(x));
        let s = t.book.get(gun, "building", 0, None);
        (possible && s.cost_known && s.price > 0).then_some((gun, s.price))
    }

    /// The first gun of the new place once the yard stands there.
    pub(crate) fn landing_gun(&self) -> Option<&'static str> {
        let standing = self.haul.now.is_some_and(|h| h.leg == Leg::Settle);
        self.haul.gun.filter(|_| standing).map(|g| g.0)
    }

    /// The first gun covers the yard that has just landed, on the side of the
    /// rival. Lower is better. It used to end up beside the old houses, thirty
    /// cells and more behind the yard that had asked for it.
    pub(crate) fn landing_site(&self, t: &Turn, code: &str, at: Cell) -> i32 {
        let Some((yard, _)) = self.haul.post.filter(|_| t.policy.knobs.on("gun-site")) else {
            return 0;
        };
        if !crate::knowledge::YARD_CODES
            .iter()
            .any(|y| sentry(y) == Some(code))
        {
            return 0;
        }
        let rival = t.intel.knowledge.primary().and_then(|p| p.capital);
        guard_post(yard, rival.or(t.map.atlas.opposite), at)
    }

    /// Credits that nothing but that gun may take.
    pub(crate) fn landing_purse(&self) -> i32 {
        self.haul.gun.map_or(0, |g| g.1)
    }

    /// Charge a detour only if the guard's command really won. The normal
    /// journey can order deployment too, but cannot spend the guard's delay.
    pub(super) fn record_haul(&mut self, t: &Turn, a: &Activity, orders: &Dispatch) {
        let Some(j) = self.transfer.as_mut() else {
            return;
        };
        let Some(id) = j.actor else {
            return;
        };
        match orders.get(&id) {
            Some(Issued::Deploy) => {}
            Some(Issued::March(..) | Issued::Move(_)) => j.issued = Some(t.w.frame),
            _ => return,
        }
        if a.authors.get(&id) == Some(&HAUL_AUTHOR) {
            let extra = DELAY.saturating_sub(self.haul.delayed).min(16);
            self.haul.delayed += extra;
            j.until = j.until.saturating_add(extra);
        }
    }

    /// Called once the guards are told. `a.peril` is the time until the first
    /// shot, and nothing unless the guards will lose.
    pub(crate) fn steer_haul<'a>(&self, t: &Turn<'_, 'a>, a: &mut Activity, out: &mut Plan<'a>) {
        let (Some(h), Some(fire)) = (a.haul.filter(|h| h.leg != Leg::Settle), a.peril) else {
            return;
        };
        let Some(j) = self.transfer.as_ref() else {
            return;
        };
        let Some(id) = j.actor else {
            return;
        };
        let Some(u) = t.ids.get(id) else {
            return;
        };
        let deploy = t.w.actions(u).find(|x| x["kind"] == "deploy");
        if self.haul.delayed >= DELAY
            || a.deploying.turning(id)
            || (deploy.is_some() && a.deploying.reserved(id))
        {
            return;
        }
        let speed = t.book.profile(u).speed;
        let turn = 2 * t.book.builds;
        let shape = t
            .book
            .yard_for(u.code)
            .map(|yard| crate::construction::shape(t, yard));
        let back = shape.and_then(|shape| {
            self.haul
                .trail
                .iter()
                .rev()
                .filter(|p| p.d(u.pos) > 4)
                .take(24)
                .find(|&&p| {
                    t.map
                        .buildable(t.w, crate::construction::origin(p, shape), shape)
                })
                .map(|&p| (travel(u.pos, p, speed) + turn, p))
        });
        let go = travel(h.at, h.goal, speed) * 3 / 2 + turn;
        match choose(fire, go, deploy.map(|_| turn), back) {
            Choice::Go => (),
            Choice::Here => {
                if let Some(x) = deploy {
                    a.deploying.reserve(id, u.pos);
                    out.push((255, Intent::Offered(x)));
                }
                a.events.push("haul_unpacks_early");
            }
            Choice::Back(p) => {
                out.push((254, Intent::Route(u, p, false)));
                a.events.push("haul_steps_back");
            }
            Choice::Cover => {
                let Some(p) = cover(t, a, u) else {
                    return;
                };
                out.push((254, Intent::Route(u, p, false)));
                a.events.push("haul_seeks_cover");
            }
        }
    }
}

/// The place within reach where most of the army stands.
fn cover(t: &Turn, a: &Activity, car: Object) -> Option<Cell> {
    let guns =
        t.w.bases
            .iter()
            .filter(|b| crate::shelters::armed(t, **b).is_some())
            .map(|b| (b.pos, t.book.profile(*b).price));
    let men = a.assignments.keys().filter_map(|&id| {
        let u = t.ids.get(id)?;
        let s = a.unit_profile(t, id, u);
        (!s.air && s.primary.base > 0).then_some((u.pos, s.price))
    });
    let all = guns.chain(men).take(128).collect::<Vec<_>>();
    all.iter()
        .filter(|(p, _)| p.d(car.pos) <= 40 * 40)
        .map(|&(p, _)| {
            let near = all.iter().filter(|(q, _)| q.d(p) <= 36);
            let value = near.map(|x| x.1.max(0)).sum::<i32>();
            (value - p.d(car.pos).isqrt() * 60, p)
        })
        .max_by_key(|&(v, p)| (v, std::cmp::Reverse(p)))
        .map(|(_, p)| p)
        .filter(|p| p.d(car.pos) > 4)
}

#[cfg(test)]
mod tests;
