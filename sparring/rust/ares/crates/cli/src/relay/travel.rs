//! Compare the fastest available courier with a transfer on the same clock.
//! This module projects only our own public queue and the observed seat map.
use super::*;
use crate::{navigation::Navigation, production::Production, rules::Stats};
use std::cmp::Reverse;

#[derive(Default, Copy, Clone, Debug)]
pub(crate) struct Times {
    pub walk: Option<i32>,
    pub wait: i32,
    pub foot_pickup: i32,
    pub car_pickup: i32,
    pub board: i32,
    pub drive: i32,
    pub drop: i32,
    pub last_walk: i32,
    pub tentative: bool,
}
impl Times {
    pub fn total(self) -> i32 {
        self.foot_pickup.max(self.wait + self.car_pickup)
            + self.board
            + self.drive
            + self.drop
            + self.last_walk
    }
    fn advantage(self, new: bool) -> i32 {
        // Cover one dispatch and one stop. New purchases must repay a longer delay.
        let margin = 32 + 32 * i32::from(self.tentative) + 96 * i32::from(new);
        self.walk.unwrap_or(3200) - self.total() - margin
    }
    pub fn log(self, code: &str, decision: &str) -> serde_json::Value {
        serde_json::json!({"walk":self.walk,"wait":self.wait,"footToMeeting":self.foot_pickup,
        "carToMeeting":self.car_pickup,"board":self.board,"drive":self.drive,"unload":self.drop,
        "lastWalk":self.last_walk,"ride":self.total(),"uncertain":self.tentative,
        "carrier":code,"decision":decision})
    }
}

pub(super) enum Pick {
    Go(ride::Ride),
    Wait {
        rider: Actor,
        order: Option<&'static str>,
        meet: Cell,
    },
    Walk(Actor),
    None,
}
fn tick(n: i32) -> i32 {
    ((n.max(0) + 15) / 16) * 16
}

struct Candidate<'a> {
    vehicle: Object<'a>,
    car: Option<Actor>,
    s: Stats,
    wait: i32,
    order: Option<&'static str>,
}

fn garage<'a>(t: &Turn<'_, 'a>, prod: &Production, code: &'static str) -> Option<Candidate<'a>> {
    let w = t.w;
    let s = t.book.get(code, "vehicle", 0, None);
    let busy = list(w.view, "production")
        .iter()
        .any(|x| x["category"] == "vehicle" && x["type"] == code && x["state"] != "queued");
    if !busy
        && (!prod.can_request("vehicle")
            || w.cash.unwrap_or(0) < s.price + 300
            || !w
                .offers
                .iter()
                .any(|x| x["kind"] == "produce" && x["type"] == code))
    {
        return None;
    }
    let factory = w
        .bases
        .iter()
        .filter(|u| t.book.kind(u.code) == Kind::Factory)
        .min_by_key(|u| (u.can("primary_factory"), u.pos.d(w.home)))?;
    let wait = prod.ready_in(t, code, "vehicle")?;
    // A factory still holding the unit or a stalled queue gives no reliable ETA.
    if wait > 768
        || !s.cost_known
        || s.explodes
        || s.naval
        || s.air
        || s.speed <= 0
        || s.seats == 0
        || (busy && w.cash.unwrap_or(0) <= 0 && wait > 0)
    {
        return None;
    }
    let (width, height) = t.book.profile(*factory).footprint;
    let p = Cell(factory.pos.0 + width / 2, factory.pos.1 + height);
    if !t.map.atlas.inside(p) {
        return None;
    }
    Some(Candidate {
        vehicle: Object {
            pos: p,
            code,
            category: "vehicle",
            ..*factory
        },
        s,
        car: None,
        order: (!busy).then_some(code),
        wait: tick(wait as i32 + 32),
    })
}

fn meet(t: &Turn, u: Object, c: &Candidate, speed: i32) -> Cell {
    let p = u.pos;
    let q = c.vehicle.pos;
    // The engine takes over an offered boarding action. A nearby carrier
    // stays put. Distant carriers and pedestrians can move concurrently.
    if p.d(q) <= 9
        || c.car.is_some()
            && t.w
                .actions(u)
                .any(|x| x["kind"] == "board" && x["target"] == c.vehicle.id)
    {
        return q;
    }
    let len = point(p).distance(point(q)).max(1);
    let advance = (speed * (len + c.wait * c.s.speed) / (speed + c.s.speed).max(1)).min(len);
    let target = Cell(
        p.0 + (q.0 - p.0) * advance / len,
        p.1 + (q.1 - p.1) * advance / len,
    );
    if (t.map.walk(target) || !t.map.has_terrain()) && !t.intel.knowledge.avoid(p, target) {
        target
    } else {
        q
    }
}
fn compare(
    t: &Turn,
    nav: &mut Navigation,
    u: Object,
    c: &Candidate,
    p: Cell,
    foot: Option<(i32, bool)>,
) -> Option<(Cell, Times)> {
    let f = t.book.profile(u);
    if !c.s.may_board(&f)
        || f.speed <= 0
        || (!u.can("march")
            && !t
                .w
                .actions(u)
                .any(|x| x["kind"] == "board" && x["target"] == c.vehicle.id))
    {
        return None;
    }
    let place = meet(t, u, c, f.speed);
    let end = ride::stop(t, p, place);
    let (pick, f1) = nav.travel(t, u, place, f.speed)?;
    let (get, f2) = nav.travel(t, c.vehicle, place, c.s.speed)?;
    let (travel, f3) = nav.travel(
        t,
        Object {
            pos: place,
            ..c.vehicle
        },
        end,
        c.s.speed,
    )?;
    let (last, f4) = nav.travel(t, Object { pos: end, ..u }, p, f.speed)?;
    Some((
        place,
        Times {
            walk: foot.map(|f| tick(f.0)),
            wait: c.wait,
            foot_pickup: tick(pick),
            car_pickup: tick(get),
            board: 48,
            drive: tick(travel),
            drop: 32,
            last_walk: tick(last),
            tentative: !(f1 && f2 && f3 && f4 && foot.is_none_or(|f| f.1)),
        },
    ))
}

pub(super) fn choose(
    t: &Turn,
    a: &mut Activity,
    p: Cell,
    prod: &Production,
    nav: &mut Navigation,
) -> Pick {
    let forced = t.policy.entry == Entry::Ride;
    let max = t
        .policy
        .knobs
        .get(crate::params::P::RelayMaxDistanceCells)
        .max(16);
    let mut runners: Vec<_> = t
        .ids
        .units
        .iter()
        .filter(|(id, u)| {
            !a.occupied.contains(id)
                && soldier(t, **u)
                && u.pos.d(p) <= max * max
                && u.hp.unwrap_or(100) >= 30
                && !a.deploying.iter().any(|b| b.d(u.pos) <= 25)
        })
        .map(|(&id, &u)| (id, u))
        .collect();
    runners.sort_by_key(|&(_, u)| {
        (
            point(p).distance(point(u.pos)) / t.book.profile(u).speed.max(1),
            u.pos,
        )
    });
    let Some(&(id, u)) = runners.first() else {
        return Pick::None;
    };
    if t.policy.entry == Entry::Relay {
        return Pick::Walk(id);
    }
    let mut cars: Vec<_> = t
        .ids
        .units
        .iter()
        .filter(|(i, v)| !a.occupied.contains(i) && ride::car(t, **v))
        .map(|(&k, &vehicle)| Candidate {
            car: Some(k),
            s: t.book.profile(vehicle),
            vehicle,
            wait: 0,
            order: None,
        })
        .collect();
    for &code in crate::knowledge::group_codes(crate::knowledge::Group::CrewCarrier) {
        if t.book.known(code)
            && crate::knowledge::group(t.book.facts(code), crate::knowledge::Group::CrewCarrier)
            && let Some(c) = garage(t, prod, code)
        {
            cars.push(c)
        }
    }
    if cars.is_empty() {
        return Pick::Walk(id);
    }
    let foot = nav.travel(t, u, p, t.book.profile(u).speed);
    let mut pairs = vec![];
    for &(rider, r) in runners.iter().take(4) {
        let speed = t.book.profile(r).speed.max(1);
        for (j, c) in cars.iter().enumerate() {
            let v = c.vehicle;
            let d = point(r.pos).distance(point(v.pos));
            let fast = c.s.speed.max(1);
            let rough = (d / (fast + speed)).max(c.wait) + point(v.pos).distance(point(p)) / fast;
            pairs.push((rough, Reverse(c.s.crusher()), rider, j, r));
        }
    }
    pairs.sort_by_key(|&(dt, crush, rider, j, _)| (dt, crush, rider, j));
    let mut best: Option<(i32, &Candidate<'_>, Actor, Object<'_>, Cell, Times)> = None;
    for (_, _, rider, j, r) in pairs.into_iter().take(2) {
        let c = &cars[j];
        if let Some((place, times)) = compare(t, nav, r, c, p, foot) {
            let score = times.advantage(c.order.is_some());
            if best.as_ref().is_none_or(|&(old, ..)| score > old) {
                best = Some((score, c, rider, r, place, times));
            }
        }
    }
    let Some((adv, c, rider, r, place, times)) = best else {
        return if foot.is_some() {
            Pick::Walk(id)
        } else {
            Pick::None
        };
    };
    let can_drive = times.total()
        < t.policy
            .knobs
            .get(crate::params::P::RelayRideMaxFrames)
            .max(160)
        && (adv >= 0 || forced && c.car.is_some() && u.pos.d(p) >= 100);
    if t.policy.record_economy {
        let decision = if !can_drive {
            "walk"
        } else if c.car.is_some() {
            "board"
        } else {
            "wait"
        };
        a.travel = Some(times.log(c.vehicle.code, decision));
    }
    if !can_drive {
        a.events.push("relay_walk_earlier");
        return if foot.is_some() {
            Pick::Walk(id)
        } else {
            Pick::None
        };
    }
    if let Some(car) = c.car {
        Pick::Go(ride::Ride::new(t, car, rider, r.code, p, place))
    } else {
        Pick::Wait {
            rider,
            order: c.order,
            meet: place,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_travelers_meet_on_one_clock() {
        let mut a = Times {
            walk: Some(960),
            wait: 80,
            foot_pickup: 128,
            car_pickup: 48,
            board: 48,
            drive: 480,
            drop: 32,
            last_walk: 64,
            tentative: false,
        };
        assert_eq!(a.total(), 752);
        assert!(a.advantage(false) > 0);
        a.wait = 320;
        assert!(a.advantage(false) < 0);
        a.wait = 128;
        a.last_walk = 176;
        assert!(a.advantage(false) > 0);
        assert!(a.advantage(true) < 0);
        a.drive += 96;
        assert!(a.advantage(false) < 0);
    }
}
