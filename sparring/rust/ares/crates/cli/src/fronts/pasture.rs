//! Three riflemen stay where the harvesters work.
//!
//! The army follows the construction yard to its new place, and every other
//! rule hands out soldiers by where the enemy is. One terror drone then went
//! from harvester to harvester for three thousand frames. It killed all three
//! of them, forty cells behind ten riflemen, and the house stood with thirteen
//! credits until it fell. The drone has a hundred hit points: three rifles
//! need forty-five frames for it, before it reaches the second harvester.
use super::*;
use crate::operations::{Seat, is_ours};

/// Rifles on the field.
const MEN: usize = 3;
/// Closer to the yard than this the home guard does the work.
const FAR: i32 = 20;
/// Harvesters this close to each other share one guard.
const HERD: i32 = 12;
/// A place is kept for so long as somebody works there.
const KEEP: i32 = 16;
/// The first drone needs a war factory and the way across the map.
const START: u32 = 2_800;
/// Rifles go for a drone within this distance of their field.
const CHASE: i32 = 14;

#[derive(Default)]
pub(super) struct Pasture {
    place: Option<Cell>,
    seats: BTreeMap<Actor, Seat>,
}

/// The herd that is worth most. `docks` are refineries, which stand still.
fn herd(cars: &[Cell], docks: &[Cell], old: Option<Cell>) -> Option<Cell> {
    let near = |p: Cell, r: i32| cars.iter().filter(|q| q.d(p) <= r * r).count();
    if let Some(p) = old.filter(|p| near(*p, KEEP) > 0) {
        return Some(p);
    }
    cars.iter()
        .map(|&p| {
            let dock = docks.iter().filter(|q| q.d(p) <= HERD * HERD).count();
            (2 * near(p, HERD) + dock, Reverse(p), p)
        })
        .max()
        .map(|x| x.2)
}

impl Commander {
    pub(super) fn guard_field(&mut self, t: &Turn, a: &mut Activity, members: &mut Vec<Member>) {
        let drone = t.book.get(knowledge::DRONE_CODE, "vehicle", 0, None);
        let seen = || {
            let mut old = t.intel.knowledge.contacts.iter();
            let mut now = t.intel.targets.iter();
            old.any(|c| c.code == knowledge::DRONE_CODE)
                || now.any(|e| e.enemy && e.object.code == knowledge::DRONE_CODE)
        };
        if !t.policy.knobs.on("ore-guard")
            || t.policy.maritime()
            || t.w.frame < START
            || !(crate::economy::soviets(t) || seen())
        {
            self.pasture = Pasture::default();
            return;
        }
        let places = |list: &[Object], kind: &dyn Fn(&str) -> bool| {
            let all = list.iter().filter(|u| kind(u.code));
            all.map(|u| u.pos).collect::<Vec<_>>()
        };
        let cars = places(&t.w.units, &|c| t.book.has_role(c, UnitRole::Miner));
        let docks = places(&t.w.bases, &|c| t.book.kind(c) == Kind::Refinery);
        self.pasture.place = herd(&cars, &docks, self.pasture.place);
        // The yard counts where it will stand, and not where it is packed.
        let race = a.race.filter(|r| r.escort.is_some()).map(|r| r.pad);
        let seat = race.or(a.haul.map(|h| h.goal)).unwrap_or(t.w.home);
        let Some(place) = self.pasture.place.filter(|p| p.d(seat) >= FAR * FAR) else {
            self.pasture.seats.clear();
            return;
        };
        let rifle = |m: &Member| {
            expedition::foot(m)
                && !m.core()
                && m.s.price <= 200
                && m.s.primary.ground
                && m.s.hit(&drone).damage > 0
                && a.free_for_front(m.id)
                && is_ours(t, m.u)
        };
        let known = Seat::resolve(t, &self.pasture.seats, 12, |_, id, _| {
            members.iter().any(|m| m.id == id && rifle(m))
        });
        let mut men = members.iter().filter(|m| rifle(m)).collect::<Vec<_>>();
        men.sort_by_key(|m| (!known.contains(&m.id), m.u.pos.d(place), m.id));
        men.truncate(MEN);
        let prey = t
            .intel
            .targets
            .iter()
            .filter(|e| e.enemy && e.object.code == knowledge::DRONE_CODE)
            .map(|e| e.center())
            .filter(|p| p.d(place) <= CHASE * CHASE)
            .min_by_key(|p| p.d(place));
        let post = prey.unwrap_or(place);
        let mut seats = BTreeMap::new();
        for (i, m) in men.into_iter().enumerate() {
            seats.insert(m.id, Seat::new(m.u));
            a.assignments
                .insert(m.id, Assignment::new(Role::Cover, post, i, 0));
        }
        if !seats.is_empty() {
            a.events.push("ore_guard");
        }
        self.pasture.seats = seats;
        members.retain(|m| !a.assignments.contains_key(&m.id));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{base, unit, with_map};
    use super::*;

    const FIELD: Cell = Cell(40, 19);

    fn farm(drone: Option<i32>, country: &str, car: i32) -> Value {
        let mut v = base();
        v["players"] = json!([{"own":true,"country":"French"},{"own":false,"country":country}]);
        let mut units = (0..6)
            .map(|i| unit(i, "E2", 6 + i as i32, 23))
            .collect::<Vec<_>>();
        units.push(unit(6, "APOC", 8, 24));
        for (i, x) in [car, car + 4].into_iter().enumerate() {
            units.push(json!({"id":format!("c{i}"),"type":"HARV","category":"vehicle","x":x,"y":19,"health":100}));
        }
        v["units"] = json!(units);
        if let Some(x) = drone {
            v["enemies"] = json!([{"id":"d","type":"DRON","category":"vehicle","x":x,"y":19,"owner":"P2","health":100}]);
        }
        v
    }

    fn posts(v: &Value, options: &[&str]) -> Vec<Cell> {
        let mut out = Vec::new();
        with_map(v, options, |t| {
            let book = crate::rules::tests::compile(
                "[BuildingTypes]\n1=NACNST\n2=NAREFN\n[VehicleTypes]\n1=HARV\n2=DRON\n3=APOC\n[InfantryTypes]\n1=E2\n\
                 [NACNST]\nStrength=1000\nConstructionYard=yes\n\
                 [NAREFN]\nStrength=900\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\n\
                 [HARV]\nStrength=600\nSpeed=4\nCost=1400\nStorage=40\nHarvester=yes\nDock=NAREFN\n\
                 [DRON]\nStrength=100\nArmor=light\nSpeed=10\nCost=500\nPrimary=Gun\n\
                 [APOC]\nStrength=800\nArmor=heavy\nSpeed=4\nCost=1750\nPrimary=Gun\n\
                 [E2]\nStrength=100\nArmor=flak\nSpeed=4\nCost=100\nPrimary=Gun\n",
            );
            let intel = {
                let mut i = crate::strategic::Intel::read(t.w, &book, t.policy);
                i.directive = t.intel.directive.clone();
                i
            };
            let t = &Turn {
                book: &book,
                intel: &intel,
                ..*t
            };
            let mut a = Activity::default();
            Commander::default().plan(t, &mut a);
            let guard = a.events.contains(&"ore_guard");
            out = (a.assignments.iter())
                .filter(|(id, o)| {
                    guard && o.role == Role::Cover && t.ids.get(**id).unwrap().code == "E2"
                })
                .map(|(_, o)| o.goal)
                .filter(|p| p.d(HOME) > 400)
                .collect();
        });
        out
    }
    const HOME: Cell = Cell(5, 19);

    #[test]
    fn three_rifles_stay_with_a_distant_herd_and_meet_the_drone() {
        assert_eq!(posts(&farm(None, "Arabs", 40), &[]), [FIELD; 3]);
        assert_eq!(posts(&farm(Some(50), "Arabs", 40), &[]), [Cell(50, 19); 3]);
        assert_eq!(
            posts(&farm(Some(50), "French", 40), &[]).len(),
            3,
            "a stolen one"
        );
    }

    #[test]
    fn nobody_is_sent_without_a_reason() {
        assert!(posts(&farm(None, "French", 40), &[]).is_empty());
        assert!(posts(&farm(None, "Arabs", 12), &[]).is_empty(), "at home");
        assert!(posts(&farm(None, "Arabs", 40), &["--ablate", "ore-guard"]).is_empty());
        let mut early = farm(None, "Arabs", 40);
        early["frame"] = json!(1_600);
        early["tick"] = json!(100);
        assert!(posts(&early, &[]).is_empty());
    }

    #[test]
    fn the_guard_does_not_run_after_every_single_harvester() {
        let (a, b) = (Cell(10, 10), Cell(50, 10));
        let cars = [a, Cell(12, 10), Cell(8, 12), b];
        assert_eq!(herd(&cars, &[], None).map(|p| p.d(a) <= 9), Some(true));
        // Two of them drive to another field. The place still has a worker.
        assert_eq!(herd(&[Cell(12, 10), b, b], &[], Some(a)), Some(a));
        assert_eq!(herd(&[b, b], &[], Some(a)), Some(b));
        // A dock decides between equal herds.
        assert_eq!(herd(&[a, b], &[Cell(52, 10)], None), Some(b));
        assert_eq!(herd(&[], &[a], None), None);
    }
}
