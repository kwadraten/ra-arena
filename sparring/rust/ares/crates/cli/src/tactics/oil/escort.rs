//! One cheap armed scout for nearby cash sites on the same approach.
//! A gate is a potential crossing. Only a fresh view can confirm passage.
use super::*;

const SCOUTS: &[&str] = &["E1", "E2", "INIT"];

struct Trip {
    actor: Actor,
    from: Cell,
    sent: Option<u32>,
    site: Cell,
    start: u32,
    moved: u32,
}

#[derive(Default)]
pub(super) struct Escort {
    lead: Option<Trip>,
    next: u32,
}

fn threatened(t: &Turn, u: Object) -> bool {
    t.intel.targets.iter().any(|e| {
        e.enemy && (e.center().d(u.pos) <= 144 || e.center().d(t.w.home) <= 324) && e.danger > 0
    })
}

impl Escort {
    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
        lots: &[Lot],
        running: &BTreeMap<Actor, Job>,
    ) {
        let w = t.w;
        let now = w.frame;
        if !t.policy.knobs.on("oil-escort")
            || !t.policy.knobs.on("escort")
            || t.intel.directive.operation.recall
            || a.rear_alarm.is_some()
            || a.forward.is_some()
            || now > 16000
            || w.count_codes(t.book.codes_of_kind(Kind::ConYard)) == 0
            || w.count_codes(t.book.codes_of_kind(Kind::Refinery)) == 0
        {
            self.lead = None;
            return;
        }
        let funded = !running.is_empty()
            || list(w.view, "production")
                .iter()
                .any(|q| t.book.has_role(text(q, "type"), UnitRole::Engineer));
        let Some(lot) = lots
            .iter()
            .find(|l| self.lead.as_ref().is_some_and(|j| j.site == l.site))
            .or_else(|| {
                lots.iter()
                    .find(|l| running.values().any(|j| j.site == l.site))
            })
            .or_else(|| lots.first())
        else {
            self.lead = None;
            return;
        };
        if !funded || w.home.d(lot.site) < 26 * 26 {
            self.lead = None;
            return;
        }
        if self.lead.as_ref().is_some_and(|j| j.site != lot.site) {
            self.lead = None;
        }
        if self.lead.is_none() && now >= self.next && w.count(SCOUTS) >= 3 {
            let best = t
                .ids
                .units
                .iter()
                .filter_map(|(&id, &u)| {
                    if !SCOUTS.contains(&u.code)
                        || !u.can("march")
                        || u.hp.is_none_or(|h| h < 80)
                        || num(u.raw, "veterancy").is_some_and(|v| v > 0)
                        || a.occupied.contains(&id)
                        || a.riders.contains_key(&id)
                        || a.breaking.contains(&id)
                        || threatened(t, u)
                        || t.intel.knowledge.avoid(u.pos, lot.door)
                        || !t.intel.directive.operation.connected(u.pos, lot.door)
                        || u.pos.d(lot.door) > w.home.d(lot.door) + 144
                    {
                        return None;
                    }
                    let s = t.book.profile(u);
                    if !s.primary.ground
                        || s.primary.base <= 0
                        || s.speed <= 0
                        || !t.book.known(u.code)
                        || s.price <= 0
                        || i64::from(s.price) > lot.net
                        || s.demolition
                        || s.spy
                    {
                        return None;
                    }
                    Some((
                        u.pos.d(lot.door).isqrt() * 256 / s.speed + s.price,
                        id,
                        u.pos,
                    ))
                })
                .min();
            if let Some((_, actor, from)) = best {
                self.lead = Some(Trip {
                    actor,
                    from,
                    sent: None,
                    site: lot.site,
                    start: now,
                    moved: now,
                });
                self.next = now.saturating_add(1500);
                a.events.push("oil_escort_claim");
            }
        }
        let Some(trip) = self.lead.as_mut() else {
            return;
        };
        let id = trip.actor;
        let Some(u) = t.ids.get(id) else {
            self.lead = None;
            return;
        };
        if u.pos != trip.from {
            trip.from = u.pos;
            trip.moved = now;
        }
        if u.pos.d(lot.door) <= 9
            || now.saturating_sub(trip.start) > 6400
            || now.saturating_sub(trip.moved) > 640
            || !SCOUTS.contains(&u.code)
            || !u.can("march")
            || !w.view["exploredTerrain"].is_array()
            || u.hp.is_none_or(|hp| hp < 70)
            || a.occupied.contains(&id)
            || a.riders.contains_key(&id)
            || a.breaking.contains(&id)
            || threatened(t, u)
            || t.intel.knowledge.avoid(u.pos, lot.door)
        {
            self.lead = None;
            self.next = self.next.max(now.saturating_add(600));
            return;
        }
        a.occupied.insert(id);
        if trip
            .sent
            .is_none_or(|at| now.saturating_sub(at.max(trip.moved)) >= 320)
        {
            a.direct_legs.insert(id, lot.door);
            out.push((WALK, Route(u, lot.door, false)));
            a.events.push("oil_escort_route");
        }
    }

    pub(super) fn submitted(&mut self, t: &Turn, issued: &Dispatch) {
        if let Some(trip) = self.lead.as_mut()
            && let Some(Issued::March(_, false)) = issued.get(&trip.actor)
        {
            trip.sent = Some(t.w.frame);
        }
    }
}
