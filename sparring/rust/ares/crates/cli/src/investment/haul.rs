//! The only construction yard on its way to another place, from the moment it
//! is packed until something at the new place can defend it.
//!
//! The race and the expansion decide where it goes. Here is only what the
//! guards need to know, and what the vehicle does once they cannot save it.
use super::*;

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
/// From here on the vehicle looks for its place.
const NEAR: i32 = 7 * 7;
/// How long danger on the road may stretch the journey.
const DELAY: u32 = 1_200;

#[derive(Default)]
pub(super) struct Log {
    now: Option<Haul>,
    seen: u32,
    /// First frame of the present leg.
    since: u32,
    /// Where the vehicle has been, the latest place last.
    trail: Vec<Cell>,
    delayed: u32,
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
        let from = self.haul.now.map(|h| h.at);
        let yard =
            t.w.bases
                .iter()
                .filter(|b| t.book.kind(b.code) == Kind::ConYard)
                .map(|b| b.pos)
                .min_by_key(|p| from.map_or(0, |q| q.d(*p)));
        let safe = yard.is_some_and(|p| {
            t.w.bases
                .iter()
                .any(|b| b.pos.d(p) <= 100 && crate::shelters::armed(t, *b).is_some())
        });
        a.haul = self.haul.observe(
            t.w.frame,
            car.map(|u| u.pos),
            yard,
            journey.map(|j| j.goal),
            safe,
        );
    }

    /// Called once the guards are told. `a.peril` is the time until the first
    /// shot, and nothing unless the guards will lose.
    pub(crate) fn steer_haul<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let (Some(h), Some(fire)) = (a.haul.filter(|h| h.leg != Leg::Settle), a.peril) else {
            return;
        };
        let Some(j) = self.transfer.as_mut() else {
            return;
        };
        let Some(u) = j.actor.and_then(|id| t.ids.get(id)) else {
            return;
        };
        if self.haul.delayed >= DELAY {
            return;
        }
        let speed = t.book.profile(u).speed;
        let turn = 2 * t.book.builds;
        let deploy = t.w.actions(u).find(|x| x["kind"] == "deploy");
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
            Choice::Go => return,
            Choice::Here => {
                if let Some(x) = deploy {
                    a.deploying.push(u.pos);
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
        self.haul.delayed += 16;
        j.until = j.until.saturating_add(16);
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
