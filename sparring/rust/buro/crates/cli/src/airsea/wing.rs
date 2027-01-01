//! Enough planes to end a house in one pass. Seven Black Eagles drop a bit
//! more than a thousand points of damage, and that is a whole reactor or a
//! construction yard. The same planes one by one only feed the repairs. So
//! they wait on their pads until the wing is complete, and leave together. A
//! house that was seen once is bombed at its cell, without anybody to see it.
use super::{Actor, DECK, PLANES, air_defence, blow, distance_to_path, pad};
use crate::{
    combat::{Activity, Turn},
    execute::{Dispatch, Intent, Issued, Plan},
    rules::Stats,
    world::{Cell, Object},
};

const EAGLE: &str = "BEAG";
const HARRIER: &str = "ORCA";
/// Credits of prism towers or coils for which the others collect a wing too.
const SIEGE: i64 = 3_000;
/// Planes that Korea collects, two airfields full of them.
const WING: usize = 8;
/// Credits that a pass must be worth.
const TROPHY: i64 = 1_500;
/// Guns on the way that a wing accepts, with one more plane for each.
const FLAK: usize = 2;
/// Planes that may be missing while the others wait for them.
const SPARE: usize = 2;
/// Frames after which a pass is over, and after which an order is repeated.
const PASS: u32 = 900;
const AGAIN: u32 = 96;
const PRIORITY: u8 = 219;
/// Confidence in a house that nobody sees at the moment.
const TRUST: i32 = 30;

/// A house and the planes that end it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Trophy {
    pub at: Cell,
    pub planes: usize,
}

struct Flight {
    at: Cell,
    since: u32,
    order: u32,
    crew: Vec<Actor>,
}

#[derive(Default)]
pub(super) struct Wing {
    flight: Option<Flight>,
    launch: Option<Flight>,
}

/// Reconcile remembered guns with current sightings once for this search.
/// Only the path through the batteries varies from house to house.
fn batteries(t: &Turn) -> Vec<(Cell, i32)> {
    let seen = (t.intel.targets.iter())
        .filter(|e| e.enemy)
        .map(|e| (e.center(), air_defence(e.stats)));
    let known = (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed && !t.intel.targets.iter().any(|e| e.center() == c.cell))
        .map(|c| {
            (
                c.cell,
                air_defence(t.book.get(&c.code, &c.category, 0, None)),
            )
        });
    seen.chain(known).filter(|&(_, r)| r > 0).collect()
}

/// The house that pays best for each of these planes, if this many can do it.
pub(super) fn trophy(t: &Turn, plane: &Stats, from: Cell, most: usize) -> Option<Trophy> {
    if !t.policy.knobs.on("full-wing") {
        return None;
    }
    let mut flak = None;
    (t.intel.knowledge.contacts.iter())
        .filter(|c| c.fixed && c.quality >= TRUST)
        .filter_map(|c| {
            let house = t.book.get(&c.code, &c.category, 0, None);
            let seen = (t.intel.targets.iter()).find(|e| e.enemy && e.center() == c.cell);
            // Nobody knows what has been repaired in the dark.
            let hp = seen.map_or(100, |e| e.object.hp.unwrap_or(100));
            let left = i64::from(house.full) * i64::from(hp.clamp(1, 100)) / 100;
            let hit = plane.hit(&house);
            let bomb = i64::from(hit.damage) * i64::from(hit.burst.max(1));
            if !house.building || house.full <= 0 || bomb <= 0 {
                return None;
            }
            let bombs = usize::try_from((left + bomb - 1) / bomb).ok()?.max(1);
            if bombs > most {
                return None;
            }
            let guns = flak
                .get_or_insert_with(|| batteries(t))
                .iter()
                .filter(|&&(at, r)| distance_to_path(at, from, c.cell, r))
                .take(FLAK + 1)
                .count();
            let planes = bombs + guns;
            if guns > FLAK || planes > most {
                return None;
            }
            let worth = i64::from(house.price.max(0))
                + super::fuse::prize(t, &c.code, c.cell)
                + super::blackout::prize(t, &c.code, c.cell);
            (worth >= TROPHY).then_some((worth / planes as i64, Trophy { at: c.cell, planes }))
        })
        .max_by_key(|&(worth, x)| (worth, -from.d(x.at), x.at))
        .map(|x| x.1)
}

/// Whether the rival lives behind electric guns.
fn besieged(t: &Turn) -> bool {
    t.policy.knobs.on("air-siege") && super::blackout::guns(t, None) >= SIEGE
}

/// Whether this belongs to the wing that puts out his lights. Every new tank
/// came before it, and the eighth plane never stood on its pad.
pub(crate) fn urgent(t: &Turn, code: &str) -> bool {
    let planes = t.w.count(PLANES);
    (code == HARRIER && planes < WING || DECK.contains(&code) && t.w.count(DECK) == 1)
        && besieged(t)
}

/// The next thing that is bought for a full wing: a plane for every pad, and
/// a second airfield once the first one is full. Korea always wants one, the
/// other Allies only against a base that lives behind electric guns.
pub(super) fn shopping(t: &Turn, korea: bool, planes: usize, docks: usize) -> Option<&'static str> {
    if !korea && !besieged(t) {
        return None;
    }
    let code = if korea { EAGLE } else { HARRIER };
    let eagle = t.book.get(code, "aircraft", 0, None);
    let from = (t.w.bases.iter())
        .find(|b| DECK.contains(&b.code))
        .map_or(t.w.home, |b| b.pos);
    trophy(t, &eagle, from, WING)?;
    if planes < docks.min(WING) {
        Some(code)
    } else if docks < WING {
        (DECK.iter().copied()).find(|c| t.w.count(&[c]) > 0)
    } else {
        None
    }
}

/// Whether this plane stands on its pad with all its bombs.
pub(super) fn ready(t: &Turn, u: Object) -> bool {
    let load = |k: &str| u.raw[k].as_i64();
    let full = match (load("ammo"), load("maxAmmo")) {
        (Some(now), Some(most)) => now >= most && now > 0,
        (Some(now), None) => now > 0,
        _ => true,
    };
    full && u.raw["reloading"] != true
        && u.hp.unwrap_or(100) >= 50
        && pad(t, u).is_some_and(|p| p.d(u.pos) <= 25)
}

fn empty(u: Object) -> bool {
    u.raw["ammo"].as_i64() == Some(0)
}

/// The order against the house at this cell.
fn bomb<'a>(t: &Turn<'_, 'a>, u: Object<'a>, at: Cell) -> Option<Intent<'a>> {
    let seen = (t.intel.targets.iter()).find(|e| e.enemy && e.center() == at);
    if let Some(blow::Blow::Give(order)) = seen.and_then(|e| blow::blow(t, u, e)) {
        return Some(order);
    }
    u.can("fire_ground").then_some(Intent::Shell(u, at))
}

impl Wing {
    /// A proposal becomes a flight only for the actors that received the
    /// order. A quiet tick preserves an earlier launch. A different order
    /// releases that actor and no receipt ever proves damage.
    pub(super) fn submitted(&mut self, t: &Turn, orders: &[String], dispatch: &Dispatch) {
        let now = t.w.frame;
        if self.flight.as_ref().is_some_and(|f| f.order == now) {
            return;
        }
        let launch = self.launch.take().filter(|f| f.since == now);
        let first = launch.is_some();
        let Some(mut f) = launch.or_else(|| self.flight.take()) else {
            return;
        };
        let at = f.at;
        let due = first || now.saturating_sub(f.order) >= AGAIN;
        let mut sent = false;
        f.crew.retain(|&id| {
            let Some(issued) = dispatch.get(&id) else {
                return !first;
            };
            let compatible = match issued {
                Issued::Fire(Some(p)) => *p == at,
                Issued::Other => true,
                _ => false,
            };
            if !due || !compatible {
                return false;
            }
            let Some(u) = t.ids.get(id).filter(|&u| ready(t, u)) else {
                return false;
            };
            let Some(intent) = bomb(t, u, at) else {
                return false;
            };
            // A ground shot is decoded as Other. Reuse the execution
            // layer's encoding in this same view to disambiguate it.
            let accepted = crate::execute::resolve(t.w, vec![(PRIORITY, intent)])
                .first()
                .is_some_and(|request| orders.contains(request));
            sent |= accepted;
            accepted
        });
        if sent {
            f.order = now;
        }
        self.flight = (!f.crew.is_empty()).then_some(f);
    }

    pub(super) fn plan<'a>(
        &mut self,
        t: &Turn<'_, 'a>,
        tasks: &mut Activity,
        out: &mut Plan<'a>,
        cool: &super::BTreeMap<Actor, u32>,
        intercept: bool,
    ) {
        self.launch = None;
        if !t.policy.knobs.on("full-wing") {
            self.flight = None;
            return;
        }
        let now = t.w.frame;
        let all: Vec<(Actor, Object)> = (t.ids.units.iter())
            .filter_map(|(&id, &u)| {
                (PLANES.contains(&u.code)
                    && !cool.contains_key(&id)
                    && !super::busy(id, u, tasks, out))
                .then_some((id, u))
            })
            .collect();
        if let Some(mut f) = self.flight.take() {
            let gone = t.map.visible(f.at)
                && !(t.intel.targets.iter()).any(|e| e.enemy && e.center() == f.at);
            f.crew
                .retain(|id| all.iter().any(|(x, u)| x == id && !empty(*u)));
            if !gone && !f.crew.is_empty() && now.saturating_sub(f.since) < PASS {
                let again = now.saturating_sub(f.order) >= AGAIN;
                for &(id, u) in all.iter().filter(|x| f.crew.contains(&x.0)) {
                    tasks.occupied.insert(id);
                    if again
                        && ready(t, u)
                        && let Some(order) = bomb(t, u, f.at)
                    {
                        tasks.events.push("wing_bomb");
                        out.push((PRIORITY, order));
                    }
                }
                self.flight = Some(f);
                return;
            }
        }
        let Some(&(_, first)) = all.first() else {
            return;
        };
        // An enemy at the door is worth more than any house of his.
        let alarm = intercept
            || (t.intel.targets.iter()).any(|e| {
                e.enemy && e.danger > 0 && !e.stats.building && e.center().d(t.w.home) <= 144
            });
        if alarm {
            return;
        }
        let from = pad(t, first).unwrap_or(t.w.home);
        // Nobody waits for planes that no pad can hold.
        let pads = (t.w.bases.iter())
            .filter(|b| DECK.contains(&b.code))
            .map(|b| t.book.profile(*b).docks.clamp(0, 32) as usize)
            .sum::<usize>();
        let most = all.len() + SPARE.min(pads.saturating_sub(all.len()));
        let Some(goal) = trophy(t, &t.book.profile(first), from, most) else {
            return;
        };
        let idle: Vec<_> = all.iter().filter(|x| ready(t, x.1)).copied().collect();
        if idle.len() < goal.planes {
            tasks.occupied.extend(idle.iter().map(|x| x.0));
            if !idle.is_empty() {
                tasks.events.push("wing_waits");
            }
            return;
        }
        let mut crew = vec![];
        for &(id, u) in &idle {
            if let Some(order) = bomb(t, u, goal.at) {
                crew.push(id);
                tasks.occupied.insert(id);
                out.push((PRIORITY, order));
            }
        }
        if !crew.is_empty() {
            tasks.events.push("wing_leaves");
            self.launch = Some(Flight {
                at: goal.at,
                since: now,
                order: now,
                crew,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::Options;

    const RULES: &str = "[AircraftTypes]\n1=BEAG\n2=ORCA\n[BuildingTypes]\n1=GACNST\n2=NANRCT\n\
        3=NAHAND\n4=NAFLAK\n5=GAAIRC\n6=NATECH\n7=TESLA\n\
        [NATECH]\nStrength=1100\nCost=2000\nArmor=wood\n\
        [TESLA]\nStrength=600\nCost=1500\nArmor=steel\nPower=-75\nPowered=yes\n\
        IsBaseDefense=yes\nPrimary=Coil\n\
        [Coil]\nDamage=200\nROF=120\nRange=6\nWarhead=ORCAAP\nProjectile=Shell\n\
        [ORCA]\nStrength=150\nCost=1200\nAmmo=1\nPrimary=Bomb\nSpeed=14\n\
        [BEAG]\nStrength=200\nCost=1200\nAmmo=1\nPrimary=Bomb\nSpeed=14\n\
        [Bomb]\nDamage=200\nROF=10\nRange=6\nWarhead=ORCAAP\nProjectile=Shell\n[Shell]\nAG=yes\n\
        [ORCAAP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,75%,100%,100%\n\
        [NANRCT]\nStrength=1000\nCost=2000\nArmor=concrete\n\
        [NAHAND]\nStrength=500\nCost=500\nArmor=steel\n\
        [NAFLAK]\nStrength=900\nCost=1000\nArmor=steel\nPrimary=Flak\n\
        [Flak]\nDamage=40\nROF=20\nRange=10\nWarhead=ORCAAP\nProjectile=Air\n[Air]\nAA=yes\nAG=no\n\
        [GAAIRC]\nStrength=1000\nHelipad=yes\nUnitReload=yes\nNumberOfDocks=4\n\
        [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n";

    /// The events of one step with planes that carry this many bombs, while
    /// these houses stand far away, in sight or only remembered.
    fn step(
        wing: &mut Wing,
        frame: u32,
        bombs: &[i64],
        houses: &[(&str, i32)],
        (lit, switches): (bool, &[&str]),
    ) -> (Vec<&'static str>, usize, usize) {
        look(wing, frame, bombs, houses, (lit, switches), |t, wing| {
            let (mut tasks, mut out) = (Activity::default(), vec![]);
            wing.plan(t, &mut tasks, &mut out, &Default::default(), false);
            let orders = crate::execute::resolve(t.w, out);
            wing.submitted(t, &orders, &crate::execute::dispatched(t, &orders));
            (tasks.events, orders.len(), tasks.occupied.len())
        })
    }

    fn look<R>(
        wing: &mut Wing,
        frame: u32,
        bombs: &[i64],
        houses: &[(&str, i32)],
        (lit, switches): (bool, &[&str]),
        read: impl Fn(&Turn, &mut Wing) -> R,
    ) -> R {
        let book = crate::rules::tests::compile(RULES);
        let units: Vec<_> = (bombs.iter().enumerate())
            .map(|(i, n)| {
                serde_json::json!({"id":format!("b{i}"),"type":"BEAG","category":"aircraft",
                    "x":8,"y":6,"health":100,"ammo":n,"maxAmmo":1,"reloading":false,
                    "capabilities":["fire_ground","attack_move_target"]})
            })
            .collect();
        let foes: Vec<_> = (houses.iter().enumerate())
            .map(|(i, (code, x))| {
                serde_json::json!({"id":format!("e{i}"),"type":code,"category":"building",
                    "x":x,"y":5,"health":100})
            })
            .collect();
        // A second airfield once the first one is full.
        let mut bases = vec![
            serde_json::json!({"id":"h","type":"GACNST","category":"building",
                "x":5,"y":5,"health":100}),
        ];
        for i in 0..bombs.len().max(1).div_ceil(4) {
            bases.push(
                serde_json::json!({"id":format!("d{i}"),"type":"GAAIRC","category":"building",
                "x":8,"y":5,"health":100}),
            );
        }
        let v = serde_json::json!({"tick":frame / 16,"frame":frame,"rally":[5,5],"units":units,"maxOrdersPerStep":8,
            "actions":[],"terrain":[],"neutralBuildings":[],"production":[],
            "enemies":if lit { foes } else { vec![] },
            "buildings":bases});
        let w = crate::world::World::read(&v).unwrap();
        let mut map = crate::geography::Geography::default();
        map.update(&w);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let mut intel = crate::strategic::Intel::read(&w, &book, Default::default());
        intel.knowledge.contacts = (houses.iter())
            .map(|&(code, x)| crate::memory::Contact::house(code, Cell(x, 5)))
            .collect();
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &map,
            book: &book,
            policy: Options::parse(switches.iter().map(|&x| x.into()))
                .unwrap()
                .policy,
        };
        read(&t, wing)
    }

    const DARK: (bool, &[&str]) = (false, &[]);

    #[test]
    fn a_different_cell_or_a_stale_order_cannot_launch_a_wing() {
        let mut wing = Wing::default();
        look(&mut wing, 1600, &[1; 7], &[("NANRCT", 60)], DARK, |t, w| {
            let (mut tasks, mut out) = (Activity::default(), vec![]);
            w.plan(t, &mut tasks, &mut out, &Default::default(), false);
            assert_eq!(out.len(), 7);
            let wrong = Intent::Shell(t.w.units[0], Cell(59, 5));
            let mut orders = crate::execute::resolve(t.w, vec![(PRIORITY, wrong)]);
            orders.push("r:99:fire_ground:b1:60:5".into());
            w.submitted(t, &orders, &crate::execute::dispatched(t, &orders));
            assert!(w.flight.is_none());
        });
        let retry = step(&mut wing, 1616, &[1; 7], &[("NANRCT", 60)], DARK);
        assert_eq!(retry.1, 7);
    }

    #[test]
    fn a_dropped_retry_keeps_the_last_launch_clock_and_reassigned_members_leave() {
        let mut wing = Wing::default();
        let reactor = [("NANRCT", 60)];
        assert_eq!(step(&mut wing, 1600, &[1; 7], &reactor, DARK).1, 7);
        look(&mut wing, 1696, &[1; 7], &reactor, DARK, |t, w| {
            let (mut tasks, mut out) = (Activity::default(), vec![]);
            w.plan(t, &mut tasks, &mut out, &Default::default(), false);
            assert_eq!(out.len(), 7);
            let id = t.ids.id(t.w.units[0]);
            w.submitted(t, &[], &Dispatch::from([(id, Issued::Move(Cell(9, 6)))]));
            let active = w.flight.as_ref().unwrap();
            assert_eq!((active.order, active.crew.len()), (1600, 6));
            assert!(!active.crew.contains(&id));
            assert_eq!(tasks.verified, 0);
        });
        assert_eq!(step(&mut wing, 1712, &[1; 7], &reactor, DARK).1, 6);
        assert_eq!(step(&mut wing, 1728, &[1; 7], &reactor, DARK).1, 0);
    }

    #[test]
    fn seven_planes_leave_together_for_a_reactor_in_the_dark() {
        let reactor = [("NANRCT", 60)];
        let mut wing = Wing::default();
        let six = step(&mut wing, 1_600, &[1; 6], &reactor, DARK);
        assert_eq!(six, (vec!["wing_waits"], 0, 6));
        let seven = step(&mut wing, 1_616, &[1; 7], &reactor, DARK);
        assert_eq!(seven, (vec!["wing_leaves"], 7, 7));
        let next = step(&mut wing, 1_632, &[1; 7], &reactor, DARK);
        assert_eq!(next, (vec![], 0, 7), "they are on their way");
        // Whoever has dropped his bomb flies home, and the pass is over.
        let home = step(&mut wing, 1_900, &[0; 7], &reactor, DARK);
        assert_eq!(home, (vec![], 0, 0));
    }

    #[test]
    fn nobody_waits_for_a_plane_without_a_pad() {
        // Two planes are missing for the yard, and all four pads are taken.
        let mut wing = Wing::default();
        let hut = [("NATECH", 60)];
        let four = step(&mut wing, 1_600, &[1; 4], &hut, DARK);
        assert_eq!(four, (vec![], 0, 0), "they stay free for other work");
        let five = step(&mut wing, 1_616, &[1; 5], &hut, DARK);
        assert_eq!(five.0, ["wing_waits"], "with a second airfield");
    }

    #[test]
    fn harriers_gather_only_against_electric_guns() {
        let shop = |houses: &[(&str, i32)], switches: &[&str]| {
            let mut wing = Wing::default();
            look(&mut wing, 1_600, &[], houses, (false, switches), |t, _| {
                shopping(t, false, 2, 4)
            })
        };
        let base = [("NATECH", 60), ("TESLA", 58), ("TESLA", 62)];
        assert_eq!(shop(&base, &[]), Some("ORCA"));
        assert_eq!(shop(&base[..2], &[]), None, "one coil");
        assert_eq!(shop(&base, &["--ablate", "air-siege"]), None);
    }

    #[test]
    fn a_plane_that_still_loads_is_waited_for() {
        let mut wing = Wing::default();
        let load = [1, 1, 1, 1, 1, 1, 0];
        let seen = step(&mut wing, 1_600, &load, &[("NANRCT", 60)], DARK);
        assert_eq!(seen, (vec!["wing_waits"], 0, 6));
    }

    #[test]
    fn small_houses_few_planes_and_strong_flak_are_left_alone() {
        let free = (vec![], 0, 0);
        let mut wing = Wing::default();
        let barracks = [("NAHAND", 60)];
        assert_eq!(step(&mut wing, 1_600, &[1; 7], &barracks, DARK), free);
        let reactor = [("NANRCT", 60)];
        assert_eq!(step(&mut wing, 1_600, &[1; 3], &reactor, DARK), free);
        // One tower costs one more plane, three towers too many of them.
        let one = [("NANRCT", 60), ("NAFLAK", 58)];
        let waits = step(&mut wing, 1_600, &[1; 7], &one, DARK);
        assert_eq!(waits.0, ["wing_waits"]);
        assert_eq!(
            step(&mut wing, 1_616, &[1; 8], &one, DARK).0,
            ["wing_leaves"]
        );
        let mut wing = Wing::default();
        let three = [
            ("NANRCT", 60),
            ("NAFLAK", 58),
            ("NAFLAK", 57),
            ("NAFLAK", 56),
        ];
        assert_eq!(step(&mut wing, 1_600, &[1; 8], &three, DARK), free);
        let off = (false, &["--ablate", "full-wing"][..]);
        assert_eq!(step(&mut wing, 1_600, &[1; 7], &reactor, off), free);
    }

    #[test]
    fn two_routes_count_one_battery_only_on_the_crossing() {
        let houses = [("NANRCT", 60), ("NAFLAK", 42), ("NANRCT", 22)];
        for lit in [true, false] {
            let mut wing = Wing::default();
            look(&mut wing, 1600, &[1; 7], &houses, (lit, &[]), |t, w| {
                let plane = t.book.profile(t.w.units[0]);
                // Seven bombs destroy a reactor. From the battery both
                // routes need one escort, even when the gun is also seen.
                for (x, most, want) in [
                    (8, 7, Some((22, 7))),
                    (78, 7, Some((60, 7))),
                    (38, 7, None),
                    (38, 8, Some((22, 8))),
                ] {
                    assert_eq!(
                        trophy(t, &plane, Cell(x, 5), most).map(|g| (g.at.0, g.planes)),
                        want,
                        "lit={lit} x={x} most={most}"
                    );
                }
                let (mut tasks, mut out) = (Activity::default(), vec![]);
                w.plan(t, &mut tasks, &mut out, &Default::default(), true);
                assert!(
                    out.is_empty() && tasks.occupied.is_empty(),
                    "alarm lit={lit}"
                );
                w.plan(t, &mut tasks, &mut out, &Default::default(), false);
                assert_eq!(out.len(), 7, "released lit={lit}");
            });
        }
    }

    #[test]
    fn korea_fills_its_pads_and_then_builds_more_of_them() {
        let shop = |planes: usize, houses: &[(&str, i32)], switches: &[&str]| {
            let mut wing = Wing::default();
            look(&mut wing, 1_600, &[], houses, (false, switches), |t, _| {
                shopping(t, true, planes, 4)
            })
        };
        let yard = [("NANRCT", 60)];
        assert_eq!(shop(0, &yard, &[]), Some("BEAG"));
        assert_eq!(shop(3, &yard, &[]), Some("BEAG"));
        assert_eq!(shop(4, &yard, &[]), Some("GAAIRC"));
        assert_eq!(shop(0, &[("NAHAND", 60)], &[]), None, "nothing to bomb");
        assert_eq!(shop(0, &yard, &["--ablate", "full-wing"]), None);
    }

    #[test]
    fn a_house_in_sight_is_attacked_and_a_ruin_is_not() {
        let mut wing = Wing::default();
        let lit = (true, &[][..]);
        let first = step(&mut wing, 1_600, &[1; 7], &[("NANRCT", 60)], lit);
        assert_eq!((first.0, first.1), (vec!["wing_leaves"], 7));
    }
}
