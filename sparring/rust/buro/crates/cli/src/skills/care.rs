//! Evidence shared by an existing repair vehicle and a borrowed IFV.
use super::*;

pub(super) fn free(t: &Turn, a: &Activity, id: Actor) -> bool {
    a.free_for_front(id)
        && !a.riders.contains_key(&id)
        && !t.intel.directive.trade.force.contains(&id)
}

pub(super) fn parasite(t: &Turn, u: Object) -> Option<bool> {
    if u.category != "vehicle" || !t.policy.knobs.on("parasite-report") {
        return None;
    }
    u.raw["parasite"].as_bool()
}

/// A loaded chrono miner can jump to a compatible refinery and leave the
/// parasite behind. An isolation move would cancel the harvest or return.
pub(super) fn delivering(t: &Turn, u: Object) -> bool {
    if !t.book.teleporter(u.code) {
        return false;
    }
    let cap = t.book.profile(u).storage;
    num(u.raw, "cargo").is_some_and(|load| {
        (1..=cap).contains(&load) && (load == cap || text(u.raw, "mission") == "Harvest")
    }) && t
        .w
        .bases
        .iter()
        .any(|b| b.hp.is_some_and(|hp| hp > 0) && t.book.deposits_at(u.code, b.code))
}

pub(super) fn repair_offer<'a>(
    w: &World<'a>,
    car: Object,
    patient: Object,
) -> Option<&'a serde_json::Value> {
    w.actions(car)
        .find(|a| a["kind"] == "repair_vehicle" && a["target"] == patient.id)
}

fn mobile(t: &Turn, car: Object, patient: Object) -> bool {
    let gap = car.pos.d(patient.pos);
    gap <= 625
        && (repair_offer(t.w, car, patient).is_some()
            || text(car.raw, "mode") == "repair"
                && car.can("march")
                && gap > 4
                && away_from_fire(t, patient.pos)
                && !t.intel.knowledge.avoid(car.pos, patient.pos))
}

#[derive(Default)]
pub(super) struct Treatment {
    // A successful order is not proof that the parasite is gone.
    infected: bool,
    last: Option<(u32, i32)>,
    improved: bool,
}

impl Treatment {
    fn new(t: &Turn, u: Object) -> Self {
        Self {
            infected: parasite(t, u) == Some(true),
            ..Self::default()
        }
    }
    pub(super) fn elapsed(&self, now: u32) -> Option<u32> {
        self.last.map(|(then, _)| now.saturating_sub(then))
    }
    pub(super) fn recent(&self, now: u32) -> bool {
        self.elapsed(now).is_some_and(|age| age < 112)
    }
    pub(super) fn accepted(&mut self, now: u32, u: Object) {
        self.last = u.hp.map(|hp| (now, hp));
    }
    /// True if the vehicle no longer needs isolation. A missing bit
    /// cannot clear a confirmed parasite, even if health has gone up.
    pub(super) fn cleared(&mut self, t: &Turn, u: Object, a: &mut Activity) -> bool {
        let report = parasite(t, u);
        if !self.infected && report == Some(true) {
            *self = Self::new(t, u);
        }
        let clear = self.infected && report == Some(false);
        if !self.improved
            && let Some((when, initial)) = self.last
            && t.w.frame > when
            && (clear || !self.infected && u.hp.is_some_and(|hp| hp > initial))
        {
            self.improved = true;
            a.events.push(if clear {
                "parasite_removed"
            } else {
                "repair_hp_up"
            });
            a.verified += 1;
        }
        clear
    }
}

pub(super) struct Service {
    treatment: Treatment,
    until: u32,
    pub(super) medic: Option<Actor>,
    station: Option<Cell>,
}

impl Manager {
    pub(super) fn service<'a>(
        &mut self,
        turn: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let w = turn.w;
        self.healing.retain(|&car, m| {
            let Some(u) = turn.ids.get(car) else {
                tasks.interrupted += 1;
                return false;
            };
            if m.treatment.cleared(turn, u, tasks) || m.treatment.improved || u.hp == Some(100) {
                self.cool.insert(car, w.frame + 64);
                return false;
            }
            let alive = m.medic.is_none_or(|k| {
                free(turn, tasks, k)
                    && !self.risk.contains_key(&k)
                    && turn.ids.get(k).is_some_and(|o| {
                        medic(turn, o) && (m.treatment.recent(w.frame) || mobile(turn, o, u))
                    })
            }) && m.station.is_none_or(|p| {
                w.bases
                    .iter()
                    .any(|b| b.pos == p && turn.book.profile(*b).repair)
            });
            if !alive || w.frame >= m.until || !free(turn, tasks, car) {
                if w.frame >= m.until {
                    self.cool.insert(car, w.frame + 160);
                }
                tasks.interrupted += 1;
                tasks.events.push("service_interrupted");
                return false;
            }
            true
        });
        let mut queue = turn
            .ids
            .units
            .iter()
            .filter_map(|(&id, &o)| {
                let hp = o.hp?;
                if !(1..100).contains(&hp)
                    || !vehicle(turn.book, o)
                    || self.cool.contains_key(&id)
                        && !matches!(self.risk.get(&id), Some(Exposure::Reported))
                    || self.healing.contains_key(&id)
                    || self.bay.contains_key(&id)
                    || !free(turn, tasks, id)
                    || medic(turn, o)
                {
                    return None;
                }
                let s = turn.book.profile(o);
                let contact = self.risk.contains_key(&id);
                let importance = match self.risk.get(&id) {
                    Some(Exposure::Reported) => 3000,
                    Some(Exposure::Suspected(_)) => 1500,
                    None => 0,
                } + s.veteran as i32 * 300
                    + 100
                    - hp;
                if !contact && s.veteran == 0 && hp > 50 {
                    return None;
                }
                Some((importance, id, o))
            })
            .collect::<Vec<_>>();
        queue.sort_by_key(|v| std::cmp::Reverse(v.0));
        for (_, id, o) in queue {
            // After a timeout a confirmed carrier may still take an
            // immediate repair. A blocked approach cannot renew itself.
            let cooling = self.cool.contains_key(&id);
            let doctor = turn
                .ids
                .units
                .iter()
                .filter(|(k, u)| {
                    **k != id
                        && free(turn, tasks, **k)
                        && !self.bay.contains_key(k)
                        && !self.healing.contains_key(k)
                        && !self.risk.contains_key(k)
                        && (!cooling || repair_offer(w, **u, o).is_some())
                        && mobile(turn, **u, o)
                        && !self.healing.values().any(|m| m.medic == Some(**k))
                })
                .min_by_key(|(_, u)| (repair_offer(w, **u, o).is_none(), o.pos.d(u.pos)))
                .map(|(&k, _)| k);
            let base =
                w.bases
                    .iter()
                    .filter(|&&b| {
                        turn.policy.experimental_entry
                            && !cooling
                            && (!turn.policy.knobs.on("depot-repair")
                                || turn.book.has_role(o.code, UnitRole::Miner))
                            && b.category == "building"
                            && turn.book.profile(b).repair
                            && b.hp.is_some_and(|h| h > 50)
                            && o.pos.d(b.pos) <= 625
                            && w.cash.unwrap_or(0) > 150
                            && self.healing.values().all(|m| m.station != Some(b.pos))
                            && o.can("enter")
                            && !w.units.iter().any(|u| {
                                u.id != o.id && vehicle(turn.book, *u) && u.pos.d(b.pos) <= 9
                            })
                    })
                    .min_by_key(|u| u.pos.d(o.pos))
                    .map(|u| u.pos);
            if doctor.is_none() && base.is_none() {
                continue;
            }
            self.healing.insert(
                id,
                Service {
                    treatment: Treatment::new(turn, o),
                    until: w.frame + 640,
                    medic: doctor,
                    station: base.filter(|_| doctor.is_none()),
                },
            );
            tasks.opportunities += 1;
            tasks.events.push("service_claim");
        }
        for (&id, m) in &self.healing {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            tasks.occupied.insert(id);
            if let Some(k) = m.medic {
                tasks.occupied.insert(k);
            }
            if m.treatment.recent(w.frame) {
                continue;
            }
            if let Some(medic) = m.medic.and_then(|k| turn.ids.get(k)) {
                if let Some(a) = repair_offer(w, medic, u) {
                    out.push((243, Intent::Offered(a)));
                } else if !medic.moving_to(u.pos)
                    && (medic.raw["moving"] != true || w.frame % 64 < 16)
                {
                    out.push((213, Intent::Route(medic, u.pos, false)));
                }
            } else if let Some(b) = w.bases.iter().find(|b| Some(b.pos) == m.station) {
                let d = b.pos.d(u.pos);
                if d > 36 {
                    if w.frame % 64 < 16 {
                        out.push((222, Intent::Route(u, b.pos, false)));
                    }
                } else if m.treatment.last.is_none()
                    && w.surplus.is_some_and(|x| x >= 0)
                    && turn.map.visible(b.pos)
                    && w.units
                        .iter()
                        .all(|x| x.id == u.id || !vehicle(turn.book, *x) || x.pos.d(b.pos) > 16)
                {
                    out.push((239, Intent::Interact(u, "enter", *b)));
                }
            }
        }
    }

    pub(super) fn service_submitted(&mut self, turn: &Turn, orders: &[String], sent: &Dispatch) {
        let w = turn.w;
        for (&id, m) in &mut self.healing {
            let Some(u) = turn.ids.get(id) else {
                continue;
            };
            if let Some(medic) = m.medic.and_then(|k| turn.ids.get(k)) {
                if repair_offer(w, medic, u).is_some_and(|a| orders.iter().any(|s| a["id"] == *s)) {
                    m.treatment.accepted(w.frame, u);
                }
            } else if m
                .station
                .is_some_and(|p| sent.get(&id) == Some(&Issued::Enter(p)))
            {
                m.treatment.accepted(w.frame, u);
            }
        }
    }
}
