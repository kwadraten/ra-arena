//! Multi-seat and conventional combat crew boarding (BFRT / FV).
//! Use the shared boarding contract. Never infer a passenger from a
//! disappearance alone and never hold a fighting carrier at the front.
use super::{away_from_fire, vehicle};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    world::{Object, num, text},
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct Crew {
    carriers: BTreeMap<Actor, Track>,
    cool: BTreeMap<Actor, u32>,
    pending_unload: BTreeSet<Actor>,
}

struct Track {
    passengers: Vec<String>,
    used_size: i32,
    pending: Vec<Pending>,
    failed_riders: BTreeSet<Actor>,
}

struct Pending {
    rider: Actor,
    code: String,
    size: i32,
    // A change in headcount cannot identify several concurrent riders.
    require_name: bool,
    before: Option<i32>,
    alias: Option<String>,
    sent: Option<u32>,
    started: u32,
}

impl Pending {
    fn boarded(&self, car: Object, now: u32) -> bool {
        let limit = if self.require_name { 320 } else { 224 };
        if self.sent.is_none_or(|f| now < f || now - f > limit) {
            return false;
        }
        let Some(n) = car.occupants().filter(|&n| n > 0) else {
            return false;
        };
        if let Some(ids) = car.raw["passengers"].as_array() {
            return self
                .alias
                .as_ref()
                .is_some_and(|k| ids.iter().filter(|id| **id == *k).count() == 1)
                && self.before.is_none_or(|old| n > old);
        }
        !self.require_name && self.before.is_some_and(|old| n == old + 1)
    }
}

fn spare(car: Object, seats: i32, tracked: i32) -> i32 {
    let capacity = num(car.raw, "capacity")
        .unwrap_or(seats)
        .clamp(0, seats.max(0));
    let used = num(car.raw, "passengerSizeUsed").unwrap_or(0).max(tracked);
    let Some(n) = car.occupants() else {
        if car.raw.get("occupants").is_some() || car.raw.get("passengers").is_some() {
            return 0;
        }
        return capacity.saturating_sub(used);
    };
    capacity.saturating_sub(used.max(n))
}

fn crew_priority(code: &str) -> Option<i32> {
    crate::knowledge::crew_priority(code)
}

fn is_crew_carrier(turn: &Turn, u: Object) -> bool {
    let s = turn.book.profile(u);
    vehicle(turn.book, u)
        && !turn.book.has_role(u.code, crate::rules::Role::Miner)
        && !s.naval
        && !s.air
        && s.seats > 0
        && (s.gunner || s.open_topped())
}

/// Keep the actual chassis. Select one confirmed firing option for the
/// short combat model, never one tank-sized combatant per passenger.
/// The next contact can change this choice without changing the manifest.
fn gunner<'a>(turn: &Turn, u: Object, passengers: &'a [String]) -> Option<&'a str> {
    let hull = turn.book.profile(u);
    if !hull.fortress() {
        return passengers.first().map(String::as_str);
    }
    let locked = text(u.raw, "target");
    let target = turn
        .intel
        .targets
        .iter()
        .filter(|e| e.enemy && e.object.hp != Some(0) && e.center().d(u.pos) <= 18 * 18)
        .min_by_key(|e| {
            (
                e.object.id != locked,
                e.danger <= 0,
                u.pos.d(e.center()),
                e.center(),
                e.object.code,
            )
        })
        .map(|e| {
            (
                e.stats,
                crate::strategic::point(e.center()).distance(crate::strategic::point(u.pos)),
            )
        });
    let contact = target.or_else(|| turn.intel.directive.operation.tank.map(|s| (s, 0)));
    turn.book.fortress_rider(hull, passengers, contact)
}

impl Crew {
    pub(super) fn commitments(&self, booked: &mut BTreeSet<Actor>) {
        for (&car, track) in &self.carriers {
            for pickup in &track.pending {
                booked.extend([car, pickup.rider]);
            }
        }
    }

    pub(super) fn observe(&mut self, turn: &Turn, tasks: &mut Activity) {
        let w = turn.w;
        self.cool
            .retain(|id, until| w.frame < *until && turn.ids.get(*id).is_some());
        let pending_unload = &mut self.pending_unload;
        let cool = &mut self.cool;
        self.carriers.retain(|&cid, track| {
            let Some(u) = turn.ids.get(cid) else {
                tasks.interrupted += 1;
                return false;
            };
            if !is_crew_carrier(turn, u) || turn.ids.slot_only(cid) {
                return false;
            }
            let left = pending_unload.remove(&cid);
            if !track.passengers.is_empty()
                && (u
                    .occupants()
                    .is_none_or(|n| (n as usize) < track.passengers.len())
                    || left && !w.loaded(u))
            {
                // After an ambiguous partial unload, never invent which
                // weapon stayed aboard. The observed capacity still applies.
                track.passengers.clear();
                track.used_size = 0;
            }
            track.failed_riders.retain(|id| turn.ids.get(*id).is_some());
            track.pending.retain(|p| {
                let rider_obj = turn.ids.get(p.rider);
                if let Some(ro) = rider_obj {
                    if ro.code != p.code
                        || turn.ids.slot_only(p.rider)
                        || w.frame < p.started
                        || w.frame.saturating_sub(p.started) >= 320
                    {
                        track.failed_riders.insert(p.rider);
                        cool.insert(cid, w.frame + 160);
                        tasks.interrupted += 1;
                        tasks.events.push("crew_timeout");
                    } else {
                        return true;
                    }
                } else if p.boarded(u, w.frame)
                    && u.occupants()
                        .is_some_and(|n| n > track.passengers.len() as i32)
                {
                    track.passengers.push(p.code.clone());
                    track.used_size += p.size.max(1);
                    tasks.verified += 1;
                    tasks.events.push("crew_boarded");
                } else {
                    tasks.interrupted += 1;
                    tasks.events.push("crew_lost");
                }
                false
            });
            if !track.passengers.is_empty() && turn.policy.knobs.on("carrier-crew") {
                if turn.book.profile(u).fortress() {
                    tasks.mounted.insert(cid);
                }
                if let Some(first) = gunner(turn, u, &track.passengers) {
                    tasks.riders.entry(cid).or_insert_with(|| first.to_owned());
                }
            }
            true
        });
    }

    pub(super) fn plan<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        if !turn.policy.knobs.on("carrier-crew") {
            self.carriers.clear();
            self.cool.clear();
            return;
        }
        let w = turn.w;
        let mut claimed_riders: BTreeSet<Actor> = self
            .carriers
            .values()
            .flat_map(|t| t.pending.iter().map(|p| p.rider))
            .collect();

        for (&cid, &u) in &turn.ids.units {
            if self.cool.contains_key(&cid)
                || tasks.occupied.contains(&cid)
                || !is_crew_carrier(turn, u)
                || !away_from_fire(turn, u.pos)
            {
                continue;
            }
            let carrier = turn.book.profile(u);
            let track = self.carriers.entry(cid).or_insert_with(|| Track {
                passengers: Vec::new(),
                used_size: 0,
                pending: Vec::new(),
                failed_riders: BTreeSet::new(),
            });
            let remaining = spare(u, carrier.seats, track.used_size);
            let full = remaining <= 0
                || (carrier.gunner && (turn.w.loaded(u) || !track.passengers.is_empty()));
            if full || !track.pending.is_empty() {
                continue;
            }
            // A fortress that is moving into the fight does not wait
            // for a distant fifth rider to walk up from the barracks.
            let moving = carrier.fortress()
                && (u.raw["moving"] == true || turn.intel.directive.operation.advancing);
            let max_dist_sq = if moving {
                9
            } else if track.passengers.len() >= 3 {
                36
            } else if carrier.fortress() {
                100
            } else {
                256
            };
            // Nearby infantry can queue in parallel. Keep the old single
            // hand-off for gunner vehicles, moving columns and distant walks.
            let parallel = carrier.fortress() && !moving && u.occupants().is_some();
            let mut options: Vec<_> = turn
                .ids
                .units
                .iter()
                .filter_map(|(&rid, &rider)| {
                    if rid == cid
                        || claimed_riders.contains(&rid)
                        || tasks.occupied.contains(&rid)
                        || track.failed_riders.contains(&rid)
                        || rider.category != "infantry"
                        || rider.pos.d(u.pos) > max_dist_sq
                    {
                        return None;
                    }
                    let base_score = crew_priority(rider.code)?;
                    let rs = turn.book.profile(rider);
                    if !carrier.may_board(&rs) || rs.size > remaining {
                        return None;
                    }
                    if carrier.gunner {
                        let in_car = turn.book.get(u.code, u.category, 0, Some(rider.code));
                        if in_car.primary.base <= 0 {
                            return None;
                        }
                    }
                    if carrier.fortress() && turn.book.rider(carrier, rs).is_none() {
                        return None;
                    }
                    let offer = crate::execute::board(turn, rider, u).is_some();
                    if !offer && (moving || !rider.can("march")) {
                        return None;
                    }
                    Some((
                        base_score * 8 - rider.pos.d(u.pos) + if offer { 250 } else { 0 },
                        rid,
                        rider,
                        rs.size.max(1),
                        parallel && offer && rider.pos.d(u.pos) <= 9,
                    ))
                })
                .collect();
            options.sort_unstable_by_key(|c| std::cmp::Reverse((c.0, c.1)));
            let mut room = remaining;
            for (_, rid, rider, size, join) in options {
                if size > room || (!join && !track.pending.is_empty()) {
                    continue;
                }
                room -= size;
                claimed_riders.insert(rid);
                track.pending.push(Pending {
                    require_name: false,
                    rider: rid,
                    code: rider.code.to_owned(),
                    size,
                    alias: None,
                    before: None,
                    sent: None,
                    started: w.frame,
                });
                tasks.opportunities += 1;
                tasks.events.push("crew_claim");
                if !join || room == 0 || track.pending.len() >= 5 {
                    break;
                }
            }
            if track.pending.len() > 1 {
                for p in &mut track.pending {
                    p.require_name = true;
                }
            }
        }

        for (&cid, track) in &mut self.carriers {
            let Some(u) = turn.ids.get(cid) else {
                continue;
            };
            if track.pending.is_empty() {
                continue;
            }
            let hull = turn.book.profile(u);
            let mut room = spare(u, hull.seats, track.used_size);
            let free = !tasks.occupied.contains(&cid) && away_from_fire(turn, u.pos);
            let moving = hull.fortress()
                && (u.raw["moving"] == true || turn.intel.directive.operation.advancing);
            // A threatened carrier is released together with its whole
            // queue. A conflicting claim on one rider affects only that seat.
            track.pending.retain(|p| {
                let rider = turn.ids.get(p.rider).filter(|rider| {
                    free && p.size <= room
                        && !tasks.occupied.contains(&p.rider)
                        && (!moving || rider.pos.d(u.pos) <= 9)
                        && away_from_fire(turn, rider.pos)
                });
                let Some(rider) = rider else {
                    tasks.events.push("crew_released");
                    tasks.interrupted += 1;
                    return false;
                };
                room -= p.size;
                tasks.occupied.insert(p.rider);
                if p.sent.is_some_and(|f| {
                    w.frame.saturating_sub(f) < 64
                        || p.require_name && text(rider.raw, "mission") == "Enter"
                }) {
                    return true;
                }
                if let Some(intent) = crate::execute::board(turn, rider, u) {
                    out.push((235, intent));
                } else if w.frame.saturating_sub(p.started) % 64 < 16 {
                    if !p.require_name && u.can("stop") {
                        out.push((225, Intent::Stance(u, "stop")));
                    }
                    if u.pos.d(rider.pos) > 1 && rider.can("march") {
                        out.push((228, Intent::Route(rider, u.pos, false)));
                    }
                }
                true
            });
            if !track.pending.is_empty() {
                tasks.occupied.insert(cid);
            }
        }
    }

    pub(super) fn submitted(&mut self, turn: &Turn, orders: &[String]) {
        let w = turn.w;
        for (&cid, track) in &mut self.carriers {
            let Some(car) = turn.ids.get(cid) else {
                continue;
            };
            if w.actions(car)
                .any(|a| a["kind"] == "unload" && orders.iter().any(|k| text(a, "id") == *k))
            {
                self.pending_unload.insert(cid);
            }
            for p in &mut track.pending {
                if let Some(r) = turn.ids.get(p.rider)
                    && crate::execute::board_sent(turn, r, car, orders)
                {
                    p.before = car.occupants();
                    p.alias = Some(r.id.to_owned());
                    p.sent = Some(w.frame);
                }
            }
        }
    }
}

pub(crate) fn open_seats(turn: &Turn) -> usize {
    if !turn.policy.knobs.on("carrier-crew") {
        return 0;
    }
    let open_crew = turn
        .w
        .units
        .iter()
        .filter_map(|u| {
            let facts = turn.book.facts(u.code);
            (facts.open_top && facts.seats > 0)
                .then(|| spare(*u, facts.seats, 0).clamp(0, 4) as usize)
        })
        .sum::<usize>();
    let empty_fv = turn
        .w
        .units
        .iter()
        .filter(|u| {
            crate::knowledge::contains_code(crate::knowledge::CodeSet::Ifv, u.code)
                && !turn.w.loaded(**u)
        })
        .count();
    let desired = open_crew + empty_fv.min(2);
    let current = turn
        .w
        .units
        .iter()
        .filter(|u| u.category == "infantry" && crew_priority(u.code).is_some())
        .count();
    desired.saturating_sub(current).min(5)
}
