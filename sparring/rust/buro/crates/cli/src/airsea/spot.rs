//! A ferry freed from landing and oil duty can uncover the shore for
//! missile ships. Its caller decides which crews it can spare.
use super::{Activity, Actor, Cell, Intent, Plan, Turn, busy, ferry, survey};
use crate::campaign::island::assault;

#[derive(Clone, Copy)]
struct Tour {
    id: Actor,
    start: u32,
    step: (Cell, u32),
}

#[derive(Default)]
pub(super) struct Watch {
    last: Option<u32>,
    tour: Option<Tour>,
    rest: Option<(Actor, u32)>,
}

/// A free ferry can reach an uncharted well on the rival's island.
/// A camera can cover that shore first. Neither proposal marks a cell seen.
fn destination(t: &Turn, tasks: &Activity, seat: Cell, from: Cell) -> Option<Cell> {
    let mut wells = crate::campaign::island::survey_wells(t)
        .filter_map(|(p, near)| (near && survey::open(t, p)).then_some(p))
        .peekable();
    if wells.peek().is_none() {
        return survey::nearby(t, seat);
    }
    let camera = crate::support::camera_coverage(t, tasks);
    let free = |&p: &Cell| camera.is_none_or(|(at, r)| at.d(p) > r * r);
    wells
        .filter(free)
        .min_by_key(|&p| (from.d(p), p))
        .or_else(|| survey::nearby(t, seat).filter(free))
}

impl Watch {
    /// The caller nominates eligible boats for new tours. On every step
    /// preserve the current actor only while available. Owners earlier in
    /// the pipeline and landing parties have first claim on their ferry.
    pub(super) fn assign<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        transport: &str,
        seat: Cell,
        eligible: impl Fn(Actor) -> bool,
    ) -> Option<Actor> {
        let now = t.w.frame;
        if self.last.is_some_and(|last| now <= last) {
            *self = Self::default();
        }
        let last = self.last.replace(now);
        let prior = self
            .tour
            .take()
            .filter(|_| last.is_some_and(|f| now - f <= 96));
        if !crate::campaign::island::scout_ferry(t) {
            return None;
        }
        let continuing = |id| prior.is_some_and(|tour| tour.id == id);
        let (&id, &u) = t
            .ids
            .units
            .iter()
            .filter(|(id, u)| {
                u.code == transport
                    && (continuing(**id) || eligible(**id))
                    && !self
                        .rest
                        .is_some_and(|(other, until)| other == **id && now < until)
                    && u.can("march")
                    && !busy(**id, **u, tasks, out)
                    && ferry::empty(t, **u)
            })
            .min_by_key(|(id, _)| (!continuing(**id), **id))?;
        if assault::home_claims(t) || assault::mission(t).is_some() {
            return None;
        }
        let mut tour = prior.filter(|q| q.id == id).unwrap_or(Tour {
            id,
            start: now,
            step: (u.pos, now),
        });
        if u.pos != tour.step.0 {
            tour.step = (u.pos, now);
        }
        // A repeatedly declined route cannot reserve a boat forever.
        if now - tour.start >= 4800 || now - tour.step.1 >= 720 {
            self.rest = Some((id, now.saturating_add(900)));
            return None;
        }
        let goal = destination(t, tasks, seat, u.pos)?;
        self.tour = Some(tour);
        tasks.occupied.insert(id);
        tasks.daring.insert(id);
        if !u.moving_to(goal) && (u.raw["moving"] != true || now.is_multiple_of(160)) {
            out.push((198, Intent::Route(u, goal, false)));
            tasks.events.push("fleet_spotter");
        }
        Some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        execute::resolve, geography::Geography, options::Policy, rules::Book, strategic::Intel,
        tracking::Registry, world::World,
    };
    use serde_json::{Value, json};

    fn view() -> Value {
        json!({"tick":200,"frame":3200,"rally":[32,8],"maxOrdersPerStep":3,
            "buildings":[],"units":[{"id":"ferry","type":"SAPC","category":"naval","x":10,"y":8,
                "occupants":0,"health":100,"capabilities":["march"]}],
            "actions":[], "production":[],"terrain":[],"exploredTerrain":[],
            "neutralBuildings":[], "enemies":[]})
    }

    fn assign(watch: &mut Watch, v: &Value, busy: bool) -> (bool, Vec<String>) {
        let book = Book::default();
        let w = World::read(v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let policy = Policy {
            mode: crate::options::MatchMode::NavalWar,
            ..Policy::default()
        };
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive.opening = crate::campaign::Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            intel: &intel,
            book: &book,
            policy,
        };
        let mut tasks = Activity::default();
        if busy {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = vec![];
        let chosen = watch.assign(&t, &mut tasks, &mut out, "SAPC", Cell(65, 9), |_| true);
        (chosen.is_some(), resolve(&w, out))
    }

    #[test]
    fn cargo_boarding_and_earlier_owners_prevent_scouting() {
        let probe = |v: &Value, busy| assign(&mut Watch::default(), v, busy).0;
        let mut v = view();
        assert!(probe(&v, false));
        assert!(!probe(&v, true));
        for cargo in [json!(1), Value::Null] {
            v["units"][0]["occupants"] = cargo;
            assert!(!probe(&v, false));
        }
        v["units"][0]["occupants"] = 0.into();
        v["units"].as_array_mut().unwrap().push(
            json!({"id":"crew","type":"E2","category":"infantry","x":13,"y":9,"mission":"Enter"}),
        );
        assert!(!probe(&v, false));
        v["units"][1]["x"] = 44.into();
        assert!(probe(&v, false));
    }

    #[test]
    fn no_repeated_destination_and_a_stalled_scout_releases_the_ferry() {
        let mut watch = Watch::default();
        let mut v = view();
        assert_eq!(assign(&mut watch, &v, false).1, ["r:200:march:ferry:65:9"]);
        let u = &mut v["units"][0];
        u["mission"] = "Move".into();
        u["moving"] = true.into();
        u["destinationX"] = 65.into();
        u["destinationY"] = 9.into();
        for i in 1..10 {
            v["frame"] = (3200 + 80 * i).into();
            assert_eq!(assign(&mut watch, &v, false), (i < 9, vec![]));
        }
        v["frame"] = 4000.into();
        assert!(!assign(&mut watch, &v, false).0);
        v["frame"] = 5200.into();
        assert!(assign(&mut watch, &v, false).0);
        v["frame"] = 3200.into();
        assert!(assign(&mut watch, &v, false).0);
    }

    #[test]
    fn the_empty_scout_checks_only_free_uncharted_home_wells_in_the_finale() {
        use crate::{combat::Camera, memory::Contact};
        let seat = Cell(65, 9);
        let well = Cell(85, 9);
        let distant = Cell(18, 18);
        let probe = |finale, camera, known, seen| {
            let book = Book::default();
            let mut v = view();
            if seen {
                v["exploredTerrain"] = json!([{"x":well.0,"y":well.1,"cells":"g"}]);
            }
            let w = World::read(&v).unwrap();
            let mut map = Geography::default();
            map.update(&w);
            map.atlas.opposite = Some(seat);
            map.atlas.islets = vec![distant, well];
            map.atlas.finale = finale;
            let ids = Registry::default().advance(&w, &book);
            let policy = Policy {
                mode: crate::options::MatchMode::NavalWar,
                ..Default::default()
            };
            let mut intel = Intel::read(&w, &book, policy);
            intel.directive.opening = crate::campaign::Opening::Island;
            if known {
                let mut house = Contact::house("GACNST", Cell(54, 19));
                house.quality = 65;
                intel.knowledge.contacts.push(house);
            }
            let t = Turn {
                w: &w,
                map: &map,
                ids: &ids,
                intel: &intel,
                book: &book,
                policy,
            };
            let mut tasks = Activity::default();
            if let Some(camera) = camera {
                tasks.cameras.push(camera);
            }
            let mut out = vec![];
            Watch::default().assign(&t, &mut tasks, &mut out, "SAPC", seat, |_| true);
            resolve(&w, out)
        };
        let last = Some(2800);
        let explore = ["r:200:march:ferry:65:9"];
        let check = ["r:200:march:ferry:85:9"];
        assert_eq!(probe(None, None, false, false), explore, "opening");
        assert_eq!(probe(last, None, false, false), check);
        assert_eq!(probe(last, None, true, false), explore, "fixed target");
        assert_eq!(probe(last, None, false, true), explore, "already checked");
        let offer = Camera::Candidate {
            radius: 6,
            gap: None,
        };
        assert_eq!(
            probe(last, Some(offer), false, false),
            explore,
            "camera proposal"
        );
        let flight = |x| {
            Some(Camera::Pending {
                center: Cell(x, 9),
                radius: 6,
            })
        };
        assert_eq!(probe(last, flight(79), false, false), explore, "disc edge");
        assert_eq!(probe(last, flight(78), false, false), check, "outside disc");
        assert_eq!(probe(last, None, false, false), check, "released");
    }
}
