//! An engineer takes a construction yard in full health with one step. The
//! armored car that brings him stops beside the wall, and the guards stand at
//! the front seven cells away. A vehicle cannot be captured. So the yard packs
//! up as soon as such a car touches it, and unfolds again when the man is dead.
use crate::{
    combat::{Activity, Turn},
    execute::{Dispatch, Intent, Issued, Plan},
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};
use buro_tasks::Actor;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
mod scenarios;

/// Cells from the wall at which an engineer, or a car that may carry one, is
/// too close.
const MAN: i32 = 3;
const CAR: i32 = 1;
/// Cells around the vehicle that have to be free of them again.
const FREE: i32 = 7;
/// Frames after which the yard is worth more than the caution.
const HIDE: u32 = 900;
/// Frames between two alarms by a car alone. It may be here for a fight.
const AGAIN: u32 = 1_800;
/// Do not infer a conversion across a gap longer than Registry's matching window.
const HANDOFF: u32 = 192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Submitted,
    Packed(Actor),
    Landed,
}

#[derive(Debug)]
struct Shelter {
    code: String,
    since: u32,
    stage: Stage,
}

#[derive(Debug, Default)]
pub struct Duck {
    frame: Option<u32>,
    requests: BTreeSet<Cell>,
    sites: BTreeMap<Cell, Shelter>,
}

/// Cells between a house and a cell outside of it.
pub(crate) fn gap(at: Cell, (w, h): (i32, i32), p: Cell) -> i32 {
    let side = |from: i32, size: i32, x: i32| (from - x).max(x - (from + size.max(1) - 1)).max(0);
    side(at.0, w, p.0).max(side(at.1, h, p.1))
}

/// Whether the yard has to go down now.
fn alarm(man: Option<i32>, car: Option<i32>, last: Option<u32>, now: u32) -> bool {
    let rested = last.is_none_or(|f| now.saturating_sub(f) >= AGAIN);
    man.is_some_and(|d| d <= MAN) || rested && car.is_some_and(|d| d <= CAR)
}

/// Whether the vehicle still waits.
fn hidden(near: Option<i32>, last: Option<u32>, now: u32) -> bool {
    last.is_some_and(|f| now.saturating_sub(f) < HIDE) && near.is_some_and(|d| d <= FREE)
}

fn car(t: &Turn, e: &Target) -> bool {
    t.book.facts(e.object.code).is_crew_carrier && !e.stats.air && !e.stats.naval
}

fn nearest(t: &Turn, kind: impl Fn(&Target) -> bool, way: impl Fn(Cell) -> i32) -> Option<i32> {
    (t.intel.targets.iter())
        .filter(|e| e.enemy && e.object.hp != Some(0) && !e.stats.building && kind(e))
        .map(|e| way(e.center()))
        .min()
}

impl Duck {
    fn enabled(t: &Turn) -> bool {
        // A legacy view may omit the room flag. Only an explicit current
        // undeploy offer can authorize the fold, never an inferred action.
        t.policy.knobs.on("yard-duck") && t.policy.redeploy != Some(false)
    }

    pub(crate) fn observe(&mut self, t: &Turn, a: &mut Activity) {
        self.refresh(t, a);
        if !Self::enabled(t) || t.w.limit == 0 {
            return;
        }
        // Publish the urgency before an existing journey can claim the
        // exact same action. An alarm alone never starts a cooldown.
        for b in &t.w.bases {
            if t.book.kind(b.code) != Kind::ConYard {
                continue;
            }
            let shape = crate::construction::shape(t, b.code);
            let way = |p: Cell| gap(b.pos, shape, p);
            let man = nearest(t, |e| e.stats.engineer, way);
            let near = nearest(t, |e| car(t, e), way);
            let last = self
                .sites
                .get(&b.pos)
                .filter(|s| s.stage == Stage::Landed)
                .map(|s| s.since);
            if alarm(man, near, last, t.w.frame)
                && (t.policy.redeploy.is_some() || t.w.actions(*b).any(|q| q["kind"] == "undeploy"))
            {
                a.deploying.alarm(b.pos);
            }
        }
    }

    fn refresh(&mut self, t: &Turn, a: &mut Activity) {
        self.requests.clear();
        let now = t.w.frame;
        if self.frame.replace(now).is_some_and(|f| now <= f) || !Self::enabled(t) {
            self.sites.clear();
            return;
        }
        self.sites.retain(|&at, site| {
            let age = now.saturating_sub(site.since);
            if age >= AGAIN {
                return false;
            }
            if let Some(&b) = t.w.bases.iter().find(|b| b.pos == at) {
                if b.code != site.code {
                    return false;
                }
                if site.stage == Stage::Submitted {
                    // The engine still offers a pack. Retry only on a new alarm.
                    return age <= HANDOFF && !t.w.actions(b).any(|q| q["kind"] == "undeploy");
                }
                site.stage = Stage::Landed;
                return true;
            }
            let shape = crate::construction::shape(t, &site.code);
            let belongs = |u: Object| {
                u.hp != Some(0)
                    && t.book.yard_for(u.code) == Some(site.code.as_str())
                    && crate::construction::origin(u.pos, shape) == at
            };
            match site.stage {
                Stage::Submitted if age <= HANDOFF => {
                    let mut here = t.ids.units.iter().filter(|(_, u)| belongs(**u));
                    let Some((&id, _)) = here.next() else {
                        return true;
                    };
                    if here.next().is_some() || !t.ids.fresh(id) {
                        return false;
                    }
                    site.stage = Stage::Packed(id);
                    site.since = now;
                    a.events.push("yard_pack_observed");
                    a.verified += 1;
                    true
                }
                Stage::Packed(id) => {
                    t.ids.previous.contains_key(&id) && t.ids.get(id).is_some_and(belongs)
                }
                _ => false,
            }
        });
    }

    pub fn plan<'a>(&mut self, t: &Turn<'_, 'a>, tasks: &mut Activity, out: &mut Plan<'a>) {
        if !Self::enabled(t) || t.w.limit == 0 {
            return;
        }
        for b in &t.w.bases {
            if tasks.deploying.urgent(b.pos)
                && let Some(order) = t.w.actions(*b).find(|a| a["kind"] == "undeploy")
                && tasks.deploying.claim_fold(b.pos)
            {
                out.push((255, Intent::Offered(order)));
                tasks.events.push("yard_ducks");
                self.requests.insert(b.pos);
            }
        }
    }

    /// A submitted order is permission to watch for a new vehicle, not a
    /// reason to hide any existing one. Neither aliases nor order IDs persist.
    pub(crate) fn submitted(&mut self, t: &Turn, issued: &Dispatch, orders: &[String]) {
        if !self.requests.is_empty() {
            for &b in &t.w.bases {
                if self.requests.contains(&b.pos)
                    && t.w
                        .actions(b)
                        .find(|q| q["kind"] == "undeploy")
                        .is_some_and(|q| orders.iter().any(|s| q["id"] == *s))
                {
                    self.sites.insert(
                        b.pos,
                        Shelter {
                            code: b.code.to_owned(),
                            since: t.w.frame,
                            stage: Stage::Submitted,
                        },
                    );
                }
            }
            self.requests.clear();
        }
        self.sites.retain(|_, s| match s.stage {
            Stage::Packed(id) => {
                !matches!(issued.get(&id), Some(Issued::Move(_) | Issued::March(..)))
            }
            _ => true,
        });
    }

    pub(crate) fn release(&mut self, actor: Actor) {
        self.sites.retain(|_, s| s.stage != Stage::Packed(actor));
    }

    /// Whether this construction vehicle stays a vehicle for the moment.
    pub fn waits(&self, t: &Turn, actor: Actor, u: Object) -> bool {
        let Some(site) = self
            .sites
            .values()
            .find(|s| s.stage == Stage::Packed(actor))
        else {
            return false;
        };
        let way = |p: Cell| gap(u.pos, (1, 1), p);
        hidden(
            nearest(t, |e| e.stats.engineer || car(t, e), way),
            Some(site.since),
            t.w.frame,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_gap_is_counted_from_the_wall() {
        let yard = (Cell(10, 10), (4, 4));
        assert_eq!(gap(yard.0, yard.1, Cell(14, 12)), 1, "beside it");
        assert_eq!(gap(yard.0, yard.1, Cell(9, 9)), 1);
        assert_eq!(gap(yard.0, yard.1, Cell(12, 12)), 0);
        assert_eq!(gap(yard.0, yard.1, Cell(20, 12)), 7);
    }

    #[test]
    fn a_man_at_the_wall_always_alarms_and_a_car_only_once_in_a_while() {
        assert!(alarm(Some(2), None, None, 8_000));
        assert!(alarm(Some(2), None, Some(7_900), 8_000), "he comes again");
        assert!(!alarm(Some(6), None, None, 8_000), "the guns have time");
        assert!(alarm(None, Some(1), None, 8_000));
        assert!(!alarm(None, Some(1), Some(7_000), 8_000), "it only fights");
        assert!(!alarm(None, Some(4), None, 8_000), "it drives past");
        assert!(!alarm(None, None, None, 8_000));
    }

    #[test]
    fn the_vehicle_unfolds_when_nobody_is_near_or_after_a_while() {
        assert!(hidden(Some(3), Some(8_000), 8_200));
        assert!(!hidden(None, Some(8_000), 8_200), "they are dead");
        assert!(!hidden(Some(12), Some(8_000), 8_200));
        assert!(!hidden(Some(3), Some(8_000), 8_000 + HIDE));
        assert!(!hidden(Some(3), None, 100), "the first yard of the game");
    }
}
