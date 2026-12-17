//! Multi-seat and conventional combat crew boarding (BFRT / FV).
//! Boarding exclusively uses offered `board` actions after stopping the carrier;
//! it never issues `enter` toward a vehicle.
use super::{away_from_fire, loaded, vehicle};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    world::{Cell, Object, text},
};
use ares_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Crew {
    carriers: BTreeMap<Actor, Track>,
    cool: BTreeMap<Actor, u32>,
    pending_unload: BTreeSet<Actor>,
}

struct Track {
    passengers: Vec<String>,
    used_size: i32,
    pending: Option<Pending>,
    failed_riders: BTreeSet<Actor>,
}

struct Pending {
    rider: Actor,
    code: String,
    size: i32,
    last_pos: Cell,
    sent: Option<u32>,
    started: u32,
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

impl Crew {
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
            let s = turn.book.profile(u);
            let seat = loaded(turn, u);
            if pending_unload.remove(&cid) && !seat && !track.passengers.is_empty() {
                track.passengers.clear();
                track.used_size = 0;
            }
            if !seat && !track.passengers.is_empty() && track.pending.is_none() && s.gunner {
                track.passengers.clear();
                track.used_size = 0;
            }
            if let Some(p) = &mut track.pending {
                let rider_obj = turn.ids.get(p.rider);
                if let Some(ro) = rider_obj {
                    p.last_pos = ro.pos;
                    if w.frame.saturating_sub(p.started) >= 320 {
                        track.failed_riders.insert(p.rider);
                        track.pending = None;
                        cool.insert(cid, w.frame + 160);
                        tasks.interrupted += 1;
                        tasks.events.push("crew_timeout");
                    }
                } else if p.sent.is_some_and(|f| w.frame.saturating_sub(f) <= 224)
                    && (seat || p.last_pos.d(u.pos) <= 36)
                {
                    track.passengers.push(p.code.clone());
                    track.used_size += p.size.max(1);
                    track.pending = None;
                    tasks.verified += 1;
                    tasks.events.push("crew_boarded");
                } else {
                    track.pending = None;
                    tasks.interrupted += 1;
                    tasks.events.push("crew_lost");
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
        // Register already-tracked passenger weapons into tasks.riders.
        for (&cid, track) in &self.carriers {
            if let Some(first) = track.passengers.first() {
                tasks.riders.entry(cid).or_insert_with(|| first.clone());
            }
        }
        let mut claimed_riders: BTreeSet<Actor> = self
            .carriers
            .values()
            .filter_map(|t| t.pending.as_ref().map(|p| p.rider))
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
                pending: None,
                failed_riders: BTreeSet::new(),
            });
            let remaining = carrier.seats - track.used_size;
            let full = remaining <= 0
                || (carrier.gunner && (loaded(turn, u) || !track.passengers.is_empty()));
            if full || track.pending.is_some() {
                continue;
            }
            // If BFRT already has >= 3 passengers, only pick up right next to it (<= 8 cells).
            let max_dist_sq = if track.passengers.len() >= 3 { 64 } else { 256 };
            let option = turn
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
                    let offer = w
                        .actions(rider)
                        .any(|a| a["kind"] == "board" && a["target"] == u.id);
                    if !offer && !rider.can("march") {
                        return None;
                    }
                    Some((
                        base_score * 8 - rider.pos.d(u.pos) + if offer { 250 } else { 0 },
                        rid,
                        rider,
                        rs.size.max(1),
                    ))
                })
                .max_by_key(|c| c.0);

            if let Some((_, rid, rider, size)) = option {
                claimed_riders.insert(rid);
                track.pending = Some(Pending {
                    rider: rid,
                    code: rider.code.to_owned(),
                    size,
                    last_pos: rider.pos,
                    sent: None,
                    started: w.frame,
                });
                tasks.opportunities += 1;
                tasks.events.push("crew_claim");
            }
        }

        for (&cid, track) in &mut self.carriers {
            let Some(u) = turn.ids.get(cid) else {
                continue;
            };
            if let Some(first) = track.passengers.first() {
                tasks.riders.entry(cid).or_insert_with(|| first.clone());
            }
            let Some(p) = &mut track.pending else {
                continue;
            };
            let Some(rider) = turn.ids.get(p.rider) else {
                continue;
            };
            // Release carrier once it already has passengers and loading isn't actively adjacent?
            // While boarding a chosen rider, hold both carrier and rider briefly so carrier stays stopped.
            tasks.occupied.insert(cid);
            tasks.occupied.insert(p.rider);
            if p.sent.is_some_and(|f| w.frame.saturating_sub(f) < 64) {
                continue;
            }
            if let Some(a) = w
                .actions(rider)
                .find(|a| a["kind"] == "board" && a["target"] == u.id)
            {
                out.push((235, Intent::Offered(a)));
            } else if w.frame.saturating_sub(p.started) % 64 < 16 {
                if u.can("stop") {
                    out.push((225, Intent::Stance(u, "stop")));
                }
                if u.pos.d(rider.pos) > 1 && rider.can("march") {
                    out.push((228, Intent::Route(rider, u.pos, false)));
                }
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
            if let Some(p) = &mut track.pending
                && let Some(r) = turn.ids.get(p.rider)
                && w.actions(r).any(|a| {
                    a["kind"] == "board"
                        && a["target"] == car.id
                        && orders.iter().any(|k| text(a, "id") == *k)
                })
            {
                p.sent = Some(w.frame);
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
            (facts.open_top && facts.seats > 0).then_some(facts.seats.clamp(1, 4) as usize)
        })
        .sum::<usize>();
    let empty_fv = turn
        .w
        .units
        .iter()
        .filter(|u| {
            crate::knowledge::contains_code(crate::knowledge::CodeSet::Ifv, u.code)
                && !turn.w.actions(**u).any(|a| a["kind"] == "unload")
                && text(u.raw, "mode") != "repair"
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
