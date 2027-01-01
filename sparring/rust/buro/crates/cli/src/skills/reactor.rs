//! One emergency intake during an observed shortage. Grid recovery is
//! visible, but an individual reactor has no public passenger manifest.
use super::*;
use crate::knowledge::{BASIC_INFANTRY_CODES, CodeSet, YURI_LINKS, contains_code};

/// Allow a short walk from the local garrison radius, even on a diagonal.
const REACH: i32 = 12;
const WAIT: u32 = 384;

#[derive(Clone, Copy)]
struct Entry {
    id: Actor,
    plant: Cell,
    frame: u32,
    output: i32,
}

#[derive(Default)]
pub(super) struct Relief {
    pending: Option<Entry>,
    sent: Option<Entry>,
}

impl Relief {
    pub(super) fn submitted(&mut self, now: u32, sent: &Dispatch) {
        if let Some(e) = self.pending.take()
            && e.frame == now
            && sent.get(&e.id) == Some(&Issued::Enter(e.plant))
        {
            self.sent = Some(e);
        }
    }

    fn observe(&mut self, t: &Turn, a: &mut Activity, output: i32) -> bool {
        self.pending = None;
        let Some(e) = self.sent else { return false };
        let w = t.w;
        let Some(plant) = w.bases.iter().find(|b| {
            w.frame >= e.frame
                && b.pos == e.plant
                && b.hp != Some(0)
                && t.book.infantry_power(b.code) > 0
        }) else {
            self.sent = None;
            return false;
        };
        let actor = t.ids.get(e.id);
        let recent = w.frame - e.frame <= WAIT;
        if w.surplus.is_some_and(|s| s >= 0) {
            if recent && actor.is_none() && output > e.output {
                a.events.push("reactor_grid_restored");
            }
            self.sent = None;
        } else if recent
            && a.free_for_front(e.id)
            && !a.riders.contains_key(&e.id)
            && let Some(u) = actor
            && text(u.raw, "mission") == "Enter"
            && (text(u.raw, "target").is_empty() || text(u.raw, "target") == plant.id)
        {
            a.occupied.insert(e.id);
        }
        // Release a stalled or interrupted walker. Even if the plant was
        // full, never keep spending more men on the same continuous outage.
        true
    }
}

fn entry<'a>(t: &Turn<'_, 'a>, u: Object<'a>, b: Object<'a>) -> Option<Intent<'a>> {
    if let Some(o) =
        t.w.actions(u)
            .find(|o| o["kind"] == "enter" && o["target"] == b.id)
    {
        return Some(Intent::Offered(o));
    }
    // Only this stock pair was verified with the actor's enter capability.
    (u.can("enter") && contains_code(CodeSet::Init, u.code) && b.code == YURI_LINKS.power)
        .then_some(Intent::Interact(u, "enter", b))
}

fn booked(out: &Plan, id: &str) -> bool {
    out.iter().any(|&(_, i)| match i {
        Intent::Offered(o) => text(o, "unit") == id || text(o, "target") == id,
        Intent::Route(u, ..) | Intent::Stance(u, _) | Intent::Shell(u, _) => u.id == id,
        Intent::Interact(u, _, other) => u.id == id || other.id == id,
        Intent::Drop(..) => false,
    })
}

fn ready(a: &Activity, id: Actor, u: Object) -> bool {
    u.category == "infantry"
        && BASIC_INFANTRY_CODES.contains(&u.code)
        && a.free_for_front(id)
        && !a.riders.contains_key(&id)
        && !a.site_defense.contains_key(&id)
        && !a.guard_steps.contains_key(&id)
        && !a.braced.contains(&id)
        && !a.transit.contains_key(&id)
        && u.hp.is_some_and(|hp| hp > 0)
        && matches!(text(u.raw, "mission"), "Guard" | "Area_Guard")
        && text(u.raw, "target").is_empty()
        && u.raw["moving"] != true
        && u.raw["deployed"] != true
        && u.raw["targetInRange"] != true
        && u.raw["canFireAtTarget"] != true
}

impl Manager {
    pub(crate) fn restore_power<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        a: &mut Activity,
        out: &mut Plan<'a>,
    ) {
        let w = t.w;
        let output = num(&w.view["economy"], "powerOutput").unwrap_or(0);
        if self.reactor.observe(t, a, output) || out.len() >= w.limit || a.rear_alarm.is_some() {
            return;
        }
        // A shield or a temporary grid shutdown can also show zero output.
        let Some(short) = w
            .surplus
            .and_then(i32::checked_neg)
            .filter(|&n| n > 0 && output > 0)
        else {
            return;
        };
        let mut best = None;
        for &b in &w.bases {
            if t.book.infantry_power(b.code) < short
                || b.hp.is_none_or(|hp| hp <= 50)
                || b.raw["underConstruction"] == true
                || b.raw["online"] == false
                || a.retiring.contains(&b.pos)
                || booked(out, b.id)
            {
                continue;
            }
            let stats = t.book.profile(b);
            let cap = num(b.raw, "capacity")
                .unwrap_or(stats.seats)
                .min(stats.seats);
            if stats.power <= 0
                || cap <= 0
                || (b.raw.get("occupants").is_some() || b.raw.get("passengers").is_some())
                    && b.occupants().is_none_or(|n| n >= cap)
            {
                continue;
            }
            for (&id, &u) in &t.ids.units {
                let distance = u.pos.d(b.pos);
                if distance > REACH * REACH
                    || !ready(a, id, u)
                    || self.risk.contains_key(&id)
                    || booked(out, u.id)
                    || t.intel.knowledge.avoid(u.pos, b.pos)
                {
                    continue;
                }
                let s = t.book.profile(u);
                if !s.occupier
                    || s.engineer
                    || s.veteran > 0
                    || !s.cost_known
                    || !(1..=250).contains(&s.price)
                {
                    continue;
                }
                let Some(order) = entry(t, u, b) else {
                    continue;
                };
                let key = (
                    matches!(order, Intent::Interact(..)),
                    distance,
                    s.price,
                    id,
                    b.pos,
                );
                if best.as_ref().is_none_or(|(old, _)| key < *old) {
                    best = Some((key, order));
                }
            }
        }
        if let Some(((_, _, _, id, plant), order)) = best {
            self.reactor.pending = Some(Entry {
                id,
                plant,
                frame: w.frame,
                output,
            });
            a.occupied.insert(id);
            a.events.push("reactor_entry_request");
            // Leave every earlier command ahead of this last-resort request.
            out.push((0, order));
        }
    }
}

#[cfg(test)]
mod tests;
