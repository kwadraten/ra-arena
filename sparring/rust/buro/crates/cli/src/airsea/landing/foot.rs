//! A soldier still ashore after a landing cannot sail after the ships.
//! Track only marches that actually survived arbitration for this soldier.
use super::*;
use crate::execute::{Dispatch, Issued};
use std::collections::BTreeMap;

const INTERVAL: u32 = 96;
const STUCK: u32 = 4 * INTERVAL;
const RETRY: u32 = STUCK + 8 * INTERVAL;

struct Walk {
    from: Cell,
    to: Cell,
    first: u32,
    sent: u32,
}

#[derive(Default)]
pub(super) struct Patrol {
    legs: BTreeMap<Actor, Walk>,
    pending: Vec<(Actor, Cell, bool)>,
}

pub(super) fn claim(tasks: &mut Activity, id: Actor) {
    tasks.daring.insert(id);
    tasks.occupied.insert(id);
}

impl Patrol {
    pub(super) fn begin(&mut self, t: &Turn, tasks: &Activity, out: &Plan) {
        self.pending.clear();
        self.legs.retain(|&id, leg| {
            t.w.frame
                .checked_sub(leg.first)
                .is_some_and(|age| age < RETRY)
                && leg.sent <= t.w.frame
                && (1..=INTERVAL).contains(&t.ids.elapsed)
                && t.ids.previous.contains_key(&id)
                && t.ids
                    .get(id)
                    .is_some_and(|u| u.pos == leg.from && !busy(id, u, tasks, out))
        });
    }

    /// Between two surveys keep a confirmed march, not an indefinite
    /// claim on every idle soldier who happens to be on this island.
    pub(super) fn hold(&self, t: &Turn, u: Object, tasks: &mut Activity) {
        let id = t.ids.id(u);
        if self
            .legs
            .get(&id)
            .is_some_and(|l| t.w.frame.saturating_sub(l.sent) < INTERVAL)
            || u.raw["moving"] == true && t.ids.previous.get(&id).is_some_and(|s| s.0 != u.pos)
        {
            claim(tasks, id);
        }
    }

    pub(super) fn march<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        u: Object<'a>,
        to: Cell,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        event: &'static str,
    ) {
        if !u.can("march") || !afar(u.pos, to, 2) {
            return;
        }
        let id = t.ids.id(u);
        if t.map.has_observed_terrain(u.pos)
            && t.map.has_observed_terrain(to)
            && (t.map.land_reachable(to) || !t.intel.directive.operation.connected(u.pos, to))
        {
            self.legs.remove(&id);
            return;
        }
        let now = t.w.frame;
        let prior = self.legs.get(&id).filter(|l| l.to == to);
        if prior.is_some_and(|l| now - l.first >= STUCK) {
            return;
        }
        if u.moving_to(to)
            || u.raw["moving"] == true && u.destination().is_none()
            || prior.is_some_and(|l| now - l.sent < INTERVAL)
        {
            self.hold(t, u, tasks);
            return;
        }
        let attack = u.can("attack_march");
        claim(tasks, id);
        self.pending.push((id, to, attack));
        out.push((206, Intent::Route(u, to, attack)));
        tasks.events.push(event);
    }

    pub(super) fn submitted(&mut self, t: &Turn, dispatch: &Dispatch) {
        let now = t.w.frame;
        for (id, to, attack) in self.pending.drain(..) {
            let Some(u) = t.ids.get(id) else {
                continue;
            };
            if dispatch.get(&id) != Some(&Issued::March(to, attack)) {
                continue;
            }
            let first = self
                .legs
                .get(&id)
                .filter(|l| l.to == to)
                .map_or(now, |l| l.first);
            self.legs.insert(
                id,
                Walk {
                    from: u.pos,
                    to,
                    first,
                    sent: now,
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        execute::{dispatched, resolve},
        geography::Geography,
        rules::Book,
        strategic::Intel,
        tracking::Registry,
        world::World,
    };
    use serde_json::json;

    #[test]
    fn a_stalled_march_yields_and_only_a_matching_receipt_slows_the_retry() {
        let book = Book::default();
        let mut registry = Registry::default();
        let mut map = Geography::default();
        let mut patrol = Patrol::default();
        let mut step = |i: u32, to: Cell, case: &str| {
            let v = json!({"tick":i,"frame":i*16,"rally":[5,5],"maxOrdersPerStep":if case=="rejected" {0} else {2},
                "buildings":[{"id":"home","type":"NACNST","category":"building","x":5,"y":5}],
                "units":[{"id":format!("man{i}"),"type":"E2","category":"infantry","health":100,
                    "x":if case=="moved" {46} else {45},"y":5,"capabilities":["march","attack_march"],
                    "mission":"Move","moving":case=="moving","destinationX":58,"destinationY":5}],
                "exploredTerrain":[{"x":5,"y":5,"cells":format!("{}{}{}","0".repeat(12),"2".repeat(20),"0".repeat(30))}],
                "terrain":[],"actions":[],"production":[],"neutralBuildings":[],"enemies":[]});
            let w = World::read(&v).unwrap();
            map.update(&w);
            let ids = registry.advance(&w, &book);
            let intel = Intel::read(&w, &book, Default::default());
            let t = Turn {
                w: &w,
                map: &map,
                book: &book,
                ids: &ids,
                intel: &intel,
                policy: Default::default(),
            };
            let mut tasks = Activity::default();
            let mut plan = vec![];
            patrol.begin(&t, &tasks, &plan);
            let u = w.units[0];
            patrol.march(&t, u, to, &mut tasks, &mut plan, "landing_sail");
            if case == "overruled" {
                plan.push((240, Intent::Route(u, Cell(52, 5), false)));
            }
            let orders = resolve(&w, plan);
            patrol.submitted(&t, &dispatched(&t, &orders));
            (tasks.occupied.contains(&ids.id(u)), !orders.is_empty())
        };
        let to = Cell(58, 5);
        assert_eq!(step(0, to, "rejected"), (true, false));
        assert_eq!(step(1, to, "overruled"), (true, true));
        assert_eq!(step(2, to, "accepted"), (true, true));
        assert_eq!(step(3, to, "moving"), (true, false));
        for i in 4..26 {
            assert_eq!(
                step(i, to, ""),
                (true, (i - 2).is_multiple_of(6)),
                "tick {i}"
            );
        }
        for i in 26..74 {
            assert_eq!(step(i, to, ""), (false, false), "yield on tick {i}");
        }
        assert_eq!(step(74, to, ""), (true, true), "a fresh attempt");
        assert_eq!(step(75, to, "moved"), (true, true));
        assert_eq!(step(76, Cell(57, 5), ""), (true, true));
        assert_eq!(step(77, Cell(12, 5), ""), (false, false), "the home island");
        assert_eq!(step(78, to, "moving"), (false, false), "no duplicate");
    }
}
