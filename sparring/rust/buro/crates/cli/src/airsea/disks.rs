//! Floating Disks can attack a distant base without walking the
//! armour through its guns. Force the laser only inside its own range.
use super::{air_defence, bombard, explored_air_frontiers, fuse, survey};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    knowledge::YURI_LINKS as LINKS,
    rules::{Kind, Slot, Stats},
    strategic::Target,
    world::{Cell, Object},
};
use std::collections::BTreeSet;

const RESERVE_RADIUS: i32 = 40;

enum Assembly {
    Ready,
    Waiting,
    Screened,
}

/// Two fresh aircraft crossed the map one at a time. The first met the
/// flak before the second was halfway there. If a long sortie can bring
/// support, cover the mines first. A plane already committed to the far
/// fight does not turn around when the factory or a wingman is lost.
fn assembling(t: &Turn) -> Assembly {
    let w = t.w;
    let count = w.count(&["DISK"]);
    if count == 0
        || count >= 3
        || w.units
            .iter()
            .any(|u| u.code == "DISK" && u.pos.d(w.home) > RESERVE_RADIUS.pow(2))
    {
        return Assembly::Ready;
    }
    let Some(seat) = t.map.atlas.opposite else {
        return Assembly::Ready;
    };
    // Do not wait on a clear approach after losing the lab or
    // factory. Both are required for another Disk.
    if w.frame < 13_000
        && (seat.d(w.home) > 85 * 85
            || t.intel.directive.opening == crate::campaign::Opening::ForwardIndustry)
        && w.count(&[LINKS.lab]) > 0
        && w.count(&[LINKS.factory]) > 0
    {
        Assembly::Waiting
    } else if count == 1 && super::aa_along_path(t, w.home, seat) >= 2 {
        Assembly::Screened
    } else {
        Assembly::Ready
    }
}

/// Only a surveyed side trip inside the reserve perimeter. The return
/// ends at home, not necessarily at the aircraft's current position.
fn clear_flank(t: &Turn, u: Object, flyer: &Stats, goal: Cell) -> bool {
    // Sample at the outer ring of Geography::recent_coverage. Use the
    // campaign's confidence requirement, including between the endpoints.
    const RING: i32 = 13;
    let surveyed = |p| t.map.recent_coverage(p, t.w.frame) >= 12;
    let clear = |from: Cell| {
        surveyed(from)
            && !super::threatened(t, from, goal)
            && !super::hazardous_air_route(t, from, goal, flyer, flyer.hp(u))
            && !t.intel.targets.iter().any(|e| {
                e.enemy
                    && !t.book.known(e.object.code)
                    && super::distance_to_path(e.center(), from, goal, RING)
            })
            && (0..=from.d(goal).isqrt())
                .step_by(RING as usize)
                .all(|n| surveyed(bombard::stand(from, goal, n)))
    };
    goal.d(t.w.home) <= RESERVE_RADIUS.pow(2)
        && t.map.visible(goal)
        && clear(u.pos)
        && (u.pos == t.w.home || clear(t.w.home))
}

fn objective(t: &Turn, e: &Target, from: Cell, reserve: bool) -> Option<i32> {
    if !e.enemy {
        return None;
    }
    let at = e.center();
    let dist = from.d(at).isqrt();
    let aa = air_defence(e.stats);
    // Extend the cover only for raiders which can break the base.
    // A wing awaiting reinforcements must not chase a distant flak gun.
    let raider = match e.object.code {
        "GHOST" | "DESO" | "V3" => 1200,
        code if crate::economy::TANK.contains(&code) => 1100,
        _ => 0,
    };
    let cover = if reserve && raider > 0 { 36 } else { 24 };
    let battle = !e.stats.building && at.d(t.w.home) < cover * cover;
    let value = if aa > 0 && dist <= aa + 4 {
        1500
    } else if reserve && !battle {
        return None;
    } else if battle && raider > 0 {
        raider
    } else if e.stats.building {
        match t.book.kind(e.object.code) {
            Kind::ConYard => 900,
            Kind::Factory => 750,
            Kind::Dock => 680,
            Kind::Power => 620,
            Kind::Barracks => 580,
            Kind::Refinery => 490,
            _ if aa > 0 => 850,
            _ => 320,
        }
    } else if battle && !e.stats.naval && e.danger > 0 {
        500
    } else {
        return None;
    };
    Some(value - dist * 4 - e.object.hp.unwrap_or(100))
}

fn move_to<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    at: Cell,
    divert: bool,
    out: &mut Plan<'a>,
) -> bool {
    if !u.can("march") || !t.w.view["exploredTerrain"].is_array() || !t.map.in_playfield(at) {
        return false;
    }
    if !u.moving_to(at) && (divert || u.raw["moving"] != true || t.w.frame.is_multiple_of(128)) {
        out.push((194, Intent::Route(u, at, false)));
    }
    true
}

// A direct attack uses the drain beam on a power plant. The laser can
// instead hit an occupied cell within its own ground-fire range.
fn laser_aim(t: &Turn, u: Object, e: &Target, gun: Slot) -> Option<Cell> {
    (e.stats.building
        && e.stats.drainable()
        && t.policy.knobs.on("blind-fire")
        && u.can("fire_ground")
        && gun.range >= buro_search::SCALE)
        .then(|| fuse::middle(e.center(), &e.stats))
}

fn laser_post(t: &Turn, u: Object, aim: Cell, gun: Slot) -> Cell {
    let from = if u.pos == aim { t.w.home } else { u.pos };
    let reach = (gun.range / buro_search::SCALE - 2).clamp(1, 24);
    bombard::stand(from, aim, reach)
}

fn engage<'a>(
    t: &Turn<'_, 'a>,
    u: Object<'a>,
    e: &Target<'a>,
    checked: Option<Cell>,
    divert: bool,
    out: &mut Plan<'a>,
) -> bool {
    let at = e.center();
    let gun = t.book.profile(u).primary;
    if let Some(aim) = laser_aim(t, u, e, gun) {
        if bombard::shell(t, u, aim, gun, out) {
            return true;
        }
        let point = checked.unwrap_or_else(|| laser_post(t, u, aim, gun));
        if point != u.pos && move_to(t, u, point, divert, out) {
            return true;
        }
    }
    // Permission to approach a firing post does not clear a different lane.
    checked.is_none_or(|p| p == at)
        && (bombard::attack(t, u, e, out) || move_to(t, u, at, divert, out))
}

/// Check the back of the base before leaving to explore. A wing can
/// cross the map more slowly than a rotating scout sector changes. Pick
/// the next unseen cell from observations, without a patrol clock.
fn patrol(t: &Turn, from: Cell, visited: &BTreeSet<(i32, i32)>) -> Option<Cell> {
    let atlas = &t.map.atlas;
    if let Some(p) = atlas.opposite.and_then(|seat| survey::nearby(t, seat)) {
        return Some(p);
    }
    let site = atlas
        .wells
        .iter()
        .chain(&atlas.islets)
        .chain(&atlas.starts)
        .copied()
        .filter(|&p| p.d(t.w.home) > 12 * 12 && survey::open(t, p))
        .min_by_key(|&p| (p.d(from), p));
    if site.is_some() {
        return site;
    }
    if (atlas.rim.is_some() || t.map.has_terrain())
        && let Some(p) = survey::grid(8, None)
            .filter(|&p| survey::open(t, p))
            .min_by_key(|&p| (p.d(from), p))
    {
        return Some(p);
    }
    explored_air_frontiers(t, from, visited).first().copied()
}

pub(super) fn plan<'a>(
    t: &Turn<'_, 'a>,
    a: &mut Activity,
    out: &mut Plan<'a>,
    visited: &BTreeSet<(i32, i32)>,
    cover: &super::cover::Cover,
    available: impl Fn(buro_tasks::Actor) -> bool,
) {
    if !t.policy.knobs.on("yuri-disks") {
        return;
    }
    let assembly = assembling(t);
    let reserve = !matches!(assembly, Assembly::Ready);
    let course = std::cell::OnceCell::new();
    for (&id, &u) in t
        .ids
        .units
        .iter()
        .filter(|(_, u)| u.code == "DISK")
        .take(20)
    {
        if !available(id) || super::busy(id, u, a, out) {
            continue;
        }
        let flyer = t.book.profile(u);
        let blocked = |p| super::hazardous_air_route(t, u.pos, p, &flyer, flyer.hp(u));
        let select = |flank: bool| {
            let candidates = t
                .intel
                .targets
                .iter()
                .filter(|&&e| !e.miner || super::air_target(u, flyer, e))
                .filter(|e| e.object.hp != Some(0))
                .filter(|e| {
                    !flank
                        || e.stats.building
                            && e.acceptable_blast()
                            && t.map.visible(e.center())
                            && e.center().d(t.w.home) <= RESERVE_RADIUS.pow(2)
                            && super::airspace::valuable(t.book.kind(e.object.code))
                            && (flyer.hit(&e.stats).damage > 0
                                || e.stats.drainable() && flyer.drain())
                })
                .filter_map(|e| {
                    Some(((objective(t, e, u.pos, reserve && !flank)?, e.center()), e))
                });
            super::cover::select(
                candidates,
                |e| {
                    if flank && let Some(aim) = laser_aim(t, u, e, flyer.primary) {
                        return Some(laser_post(t, u, aim, flyer.primary));
                    }
                    Some(e.center())
                },
                |p| {
                    if flank {
                        !clear_flank(t, u, &flyer, p)
                    } else {
                        blocked(p)
                    }
                },
            )
        };
        use super::cover::Flight;
        let primary = select(false);
        // Unassigned spent no route checks. A denied defence must not
        // surrender this aircraft to a lower priority opportunity.
        let screened = matches!(assembly, Assembly::Screened)
            && t.policy.knobs.on("air-cover")
            && crate::operations::is_ours(t, u);
        let flank = screened
            && matches!(primary, Flight::Unassigned)
            && a.rear_alarm.is_none()
            && flyer.air
            && flyer.body_known
            && flyer.speed > 0
            && matches!(u.hp, Some(50..=100))
            && !crate::world::list(t.w.view, "production")
                .iter()
                .any(|q| q["type"] == u.code);
        let flight = if flank { select(true) } else { primary };
        let (objective, goal, denied, divert) = match flight {
            Flight::Open {
                target,
                destination,
                diverted,
            } => (
                Some(target),
                flank.then_some(destination),
                false,
                diverted || flank,
            ),
            Flight::Denied => (None, None, true, false),
            Flight::Unassigned => {
                let goal = if reserve {
                    (u.pos.d(t.w.home) > 12 * 12).then_some(t.w.home)
                } else {
                    *course.get_or_init(|| patrol(t, u.pos, visited))
                };
                // Do not continue a former flank into fog when the objective vanishes.
                let denied = goal.map_or(screened && u.raw["moving"] == true, |p| {
                    blocked(p) || screened && !cover.homeward(t, u.pos, p)
                });
                (None, goal, denied, false)
            }
        };
        if denied {
            // Keep ownership so the fallback raid cannot reissue the sortie.
            a.occupied.insert(id);
            a.events.push(if cover.hold(t, u, out) {
                "disk_suppress"
            } else {
                "disk_path_blocked"
            });
            continue;
        }
        let managed = if let Some(e) = objective {
            engage(t, u, e, goal, divert, out)
        } else if let Some(p) = goal {
            move_to(t, u, p, screened, out)
        } else {
            reserve
        };
        if !managed && divert {
            cover.hold(t, u, out);
            a.occupied.insert(id);
            a.events.push("disk_path_blocked");
        } else if managed {
            a.occupied.insert(id);
            a.daring.insert(id);
            a.events.push(if divert {
                "disk_divert"
            } else if objective.is_some() {
                "disk_pressure"
            } else if reserve {
                "disk_cover"
            } else {
                "disk_patrol"
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        execute::resolve,
        geography::Geography,
        options::{Options, Policy},
        rules::tests::compile_art,
        strategic::Intel,
        tracking::Registry,
        world::World,
    };
    use serde_json::{Value, json};

    fn scene() -> Value {
        json!({"tick":4,"frame":64,"maxOrdersPerStep":4,"rally":[5,8],
            "units":[{"id":"disk","category":"vehicle","type":"DISK","x":10,"y":8,
                       "capabilities":["fire_ground","march"],"health":100}],
            "buildings":[],"production":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],
            "enemies":[{"id":"target","category":"building","type":"PLANT","x":17,"y":8,"health":100}],
            "actions":[{"id":"hit","unit":"disk","kind":"attack","target":"target"}]})
    }
    fn raid(v: &Value, busy: bool, policy: Policy) -> Vec<String> {
        inspect(v, busy, policy, None).1
    }

    fn inspect(
        v: &Value,
        busy: bool,
        policy: Policy,
        lost: Option<crate::memory::Contact>,
    ) -> (bool, Vec<String>) {
        let book = compile_art(
            "[VehicleTypes]\n1=DISK\n2=AA\n3=HTNK\n[AA]\nArmor=light\nStrength=200\nSpeed=8\nPrimary=Flak\n[Flak]\nDamage=30\nRange=9\nROF=50\nProjectile=Shell\n[Shell]\nAA=yes\nAG=no\n[HTNK]\nArmor=heavy\nStrength=400\nCost=900\nSpeed=6\nPrimary=Laser\n[DISK]\nStrength=600\nArmor=light\nSpeed=15\nPrimary=Laser\nBalloonHover=yes\n[Laser]\nDamage=90\nRange=7\nROF=80\n[BuildingTypes]\n0=PLANT\n1=YARD\n2=WORKS\n3=TURBINE\n[TURBINE]\nDrainable=yes\nPower=100\nStrength=800\n[WORKS]\nFactory=UnitType\n[PLANT]\nPower=150\nStrength=800\nDrainable=yes\n[YARD]\nConstructionYard=yes\nStrength=1000",
            "[TURBINE]\nFoundation=4x4",
        );
        let w = World::read(v).unwrap();
        let mut g = Geography::default();
        g.update(&w);
        g.atlas.opposite = Some(Cell(70, 20));
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        intel.knowledge.contacts.extend(lost);
        let t = Turn {
            w: &w,
            map: &g,
            ids: &ids,
            intel: &intel,
            book: &book,
            policy,
        };
        let mut a = Activity::default();
        if busy {
            a.occupied.insert(ids.id(w.units[0]));
        }
        let mut intents = vec![];
        plan(
            &t,
            &mut a,
            &mut intents,
            &BTreeSet::new(),
            &Default::default(),
            |_| true,
        );
        (
            crate::airsea::Airspace::assess(&t).admits("DISK"),
            resolve(&w, intents),
        )
    }

    #[test]
    fn drainable_buildings_require_laser_range_and_permission() {
        let mut v = scene();
        assert_eq!(
            raid(&v, false, Policy::default()),
            ["r:4:fire_ground:disk:17:8"]
        );
        v["enemies"][0]["x"] = 18.into();
        assert_eq!(raid(&v, false, Policy::default()), ["r:4:march:disk:13:8"]);
        v["units"][0]["capabilities"] = json!(["march"]);
        assert_eq!(raid(&v, false, Policy::default()), ["hit"]);
        v["enemies"][0]["type"] = "YARD".into();
        v["units"][0]["target"] = "target".into();
        assert!(raid(&v, false, Policy::default()).is_empty());
    }

    #[test]
    fn a_single_disk_covers_home_while_the_flight_crosses_two_flak_guns() {
        let mut v = scene();
        v["enemies"] = json!([
            {"id":"target","category":"building","type":"YARD","x":70,"y":20},
            {"id":"left","category":"vehicle","type":"AA","x":44,"y":14},
            {"id":"right","category":"vehicle","type":"AA","x":45,"y":14}
        ]);
        assert!(
            raid(&v, false, Policy::default()).is_empty(),
            "wait for support"
        );
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"tank","category":"vehicle","type":"HTNK","x":14,"y":8}));
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"defend","unit":"disk","kind":"attack","target":"tank"}));
        assert_eq!(raid(&v, false, Policy::default()), ["defend"]);
        v["enemies"].as_array_mut().unwrap().pop();
        v["enemies"].as_array_mut().unwrap().pop();
        assert_eq!(
            raid(&v, false, Policy::default()),
            ["hit"],
            "the lane is open"
        );
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"right","category":"vehicle","type":"AA","x":45,"y":14}));
        let mut wing = v["units"][0].clone();
        wing["id"] = "wing".into();
        v["units"].as_array_mut().unwrap().push(wing);
        assert!(
            raid(&v, false, Policy::default())
                .iter()
                .any(|o| o == "hit"),
            "the pair can leave"
        );
    }

    #[test]
    fn only_current_offers_or_an_open_reconnaissance_route_are_used() {
        let mut v = scene();
        let off = Options::parse(["--ablate", "yuri-disks"].map(Into::into))
            .unwrap()
            .policy;
        assert!(raid(&v, false, off).is_empty());
        assert!(raid(&v, true, Policy::default()).is_empty());
        v["maxOrdersPerStep"] = 0.into();
        assert!(raid(&v, false, Policy::default()).is_empty());
        v["maxOrdersPerStep"] = 1.into();
        v["enemies"][0]["type"] = "YARD".into();
        v["actions"][0]["id"] = "fresh".into();
        assert_eq!(raid(&v, false, Policy::default()), ["fresh"]);
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        assert_eq!(raid(&v, false, Policy::default()), ["r:4:march:disk:70:20"]);
        v["units"][0]["moving"] = true.into();
        assert!(raid(&v, false, Policy::default()).is_empty());
    }

    #[test]
    fn a_patrol_finishes_the_nearby_search_before_crossing_the_map() {
        let mut v = scene();
        v["actions"] = json!([]);
        v["enemies"] = json!([]);
        v["exploredTerrain"] = json!([{"x":70,"y":20,"cells":"g"}]);
        let orders = |v: &Value| raid(v, false, Policy::default());
        assert_eq!(orders(&v), ["r:4:march:disk:69:20"]);
        v["frame"] = 1024.into();
        assert_eq!(
            orders(&v),
            ["r:4:march:disk:69:20"],
            "unseen after a declined order"
        );
        v["exploredTerrain"] = json!([{"x":69,"y":20,"cells":"g0"}]);
        assert_eq!(orders(&v), ["r:4:march:disk:70:19"], "new observation");
        v["enemies"] = json!([{"id":"last","type":"YARD","category":"building","x":84,"y":16}]);
        v["actions"] = json!([{"id":"strike","kind":"attack","unit":"disk","target":"last"}]);
        assert_eq!(orders(&v), ["strike"], "sight ends the tour");
    }

    #[test]
    fn an_early_wing_holds_only_while_reinforcements_can_launch() {
        let mut v = scene();
        v["enemies"] = json!([{"id":"target","category":"building","type":"YARD","x":70,"y":20}]);
        v["units"][0]["x"] = 167.into();
        v["buildings"] = json!([
            {"id":"works","type":"YAWEAP","category":"building","x":164,"y":8},
            {"id":"lab","type":"YATECH","category":"building","x":170,"y":8}
        ]);
        v["frame"] = 8000.into();
        let orders = |v: &Value| raid(v, false, Policy::default());
        assert!(orders(&v).is_empty(), "first plane covers the works");
        let mut damage = v.clone();
        damage["buildings"].as_array_mut().unwrap().pop();
        assert_eq!(orders(&damage), ["hit"], "lab lost");
        let mut late = v.clone();
        late["frame"] = 13_008.into();
        assert_eq!(orders(&late), ["hit"], "time is up");
        let mut away = v.clone();
        away["units"][0]["x"] = 98.into();
        assert_eq!(orders(&away), ["hit"], "a plane in flight");
        let mut emergency = v.clone();
        emergency["enemies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"tank","category":"vehicle","type":"HTNK","x":137,"y":10}));
        emergency["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"cover","unit":"disk","kind":"attack","target":"tank"}));
        assert_eq!(
            orders(&emergency),
            ["cover"],
            "a raider on the way to the works"
        );
        for id in ["second", "third"] {
            let mut wing = v["units"][0].clone();
            wing["id"] = id.into();
            v["units"].as_array_mut().unwrap().push(wing);
            let ready = id == "third";
            assert_eq!(orders(&v).iter().any(|s| s == "hit"), ready, "{id}");
        }
    }

    #[test]
    fn a_screened_yard_does_not_protect_a_remote_power_plant() {
        for (east, south, expected) in [
            (4, 0, Some("r:4:march:disk:10:43")),
            (4, 4, None),
            (0, 4, Some("r:4:march:disk:70:8")),
        ] {
            let mut v = scene();
            v["actions"] = json!([]);
            v["units"][0]["capabilities"] = json!(["march"]);
            v["units"][0]["moving"] = json!(east > 0);
            let mut mate = v["units"][0].clone();
            mate["id"] = json!("mate");
            mate["capabilities"] = json!([]);
            v["units"].as_array_mut().unwrap().push(mate);
            v["enemies"] = json!([
                {"id":"yard","category":"building","type":"YARD","x":70,"y":8,"health":100},
                {"id":"plant","category":"building","type":"PLANT","x":10,"y":43,"health":100}
            ]);
            for (count, x, y) in [(east, 39, 8), (south, 9, 26)] {
                for i in 0..count {
                    v["enemies"].as_array_mut().unwrap().push(json!({
                        "id":format!("flak_{x}_{i}"),"category":"vehicle","type":"AA",
                        "x":x+i,"y":y,"health":100
                    }));
                }
            }
            let want = expected.into_iter().collect::<Vec<_>>();
            assert_eq!(
                raid(&v, false, Policy::default()),
                want,
                "east={east} south={south}"
            );
        }
    }

    fn covered_seat() -> Value {
        let mut v = scene();
        v["frame"] = json!(640);
        v["units"][0]["x"] = json!(24);
        v["units"][0]["y"] = json!(24);
        v["units"][0]["capabilities"] = json!(["march", "stop"]);
        v["buildings"] = json!([
            {"id":"base","type":"YARD","category":"building","x":24,"y":24},
            {"id":"works","type":"WORKS","category":"building","x":26,"y":27}
        ]);
        v["actions"] = json!([{"id":"buy","kind":"produce","category":"vehicle","type":"DISK"}]);
        v["exploredTerrain"] = Value::Array(
            (0..76)
                .map(|y| json!({"x":0,"y":y,"cells":"g".repeat(86)}))
                .collect(),
        );
        v["enemies"] = json!([
            {"id":"yard","category":"building","type":"YARD","x":70,"y":20,"health":100},
            {"id":"plant","category":"building","type":"PLANT","x":24,"y":59,"health":100}
        ]);
        for x in 50..54 {
            v["enemies"].as_array_mut().unwrap().push(json!({
                "id":format!("flak{x}"),"category":"vehicle","type":"AA","x":x,"y":22,"health":100
            }));
        }
        v
    }

    #[test]
    fn one_disk_can_use_the_clear_flank_that_admits_an_airframe() {
        let mut v = covered_seat();
        let review = |v: &Value| inspect(v, false, Policy::default(), None);
        let open = (true, vec!["r:4:march:disk:24:59".to_owned()]);
        assert_eq!(review(&v), open, "screened seat, observed clear side");
        assert!(raid(&v, true, Policy::default()).is_empty());
        v["units"][0]["health"] = json!(49);
        assert!(review(&v).1.is_empty());
        v["units"][0]["health"] = json!(50);
        assert_eq!(review(&v), open);
        let off = Options::parse(["--ablate", "air-cover"].map(Into::into))
            .unwrap()
            .policy;
        assert!(raid(&v, false, off).is_empty());
        v["production"] =
            json!([{"category":"vehicle","type":"DISK","state":"building","progress":60}]);
        assert!(review(&v).1.is_empty(), "wait for the paid wingman");
        v["production"] = json!([]);
        v["enemies"].as_array_mut().unwrap().push(json!(
            {"id":"tank","category":"vehicle","type":"HTNK","x":28,"y":24}
        ));
        v["actions"].as_array_mut().unwrap().push(json!(
            {"id":"defend","unit":"disk","kind":"attack","target":"tank"}
        ));
        assert_eq!(review(&v).1, ["defend"]);
        v["enemies"].as_array_mut().unwrap().pop();
        v["actions"].as_array_mut().unwrap().pop();
        assert_eq!(review(&v), open, "release after defence");
        v["enemies"].as_array_mut().unwrap().remove(1);
        assert_eq!(review(&v), (false, vec![]), "do not patrol a lost target");
        v["units"][0]["moving"] = json!(true);
        assert_eq!(review(&v).1, ["r:4:stop:disk"], "withdraw the old order");
        v["units"][0]["y"] = json!(42);
        assert_eq!(
            review(&v).1,
            ["r:4:march:disk:24:24"],
            "return over clear ground"
        );
    }

    #[test]
    fn a_lost_flank_cannot_fund_a_repeat_or_retask_a_busy_disk() {
        let mut v = covered_seat();
        let mut recent = crate::memory::Contact::house("PLANT", Cell(24, 59));
        recent.seen = 624;
        recent.quality = 99;
        for (hp, busy) in [(100, false), (25, false), (100, true)] {
            v["units"][0]["health"] = json!(hp);
            let mut hidden = v.clone();
            hidden["enemies"].as_array_mut().unwrap().remove(1);
            hidden["exploredTerrain"][59]["cells"] = json!("0".repeat(86));
            let inspect_side =
                |v: &Value| inspect(v, busy, Policy::default(), Some(recent.clone()));
            assert_eq!(
                inspect_side(&hidden),
                (false, vec![]),
                "hidden hp={hp} busy={busy}"
            );
            hidden["enemies"].as_array_mut().unwrap().remove(0);
            assert!(inspect_side(&hidden).0, "no visible objective");
            // A new machine may launch along the rediscovered route. That
            // does not transfer an assigned aircraft or release a wounded one.
            let (admit, orders) = inspect_side(&v);
            assert!(admit, "visible hp={hp} busy={busy}");
            if hp == 100 && !busy {
                assert_eq!(orders, ["r:4:march:disk:24:59"]);
            } else {
                assert!(orders.is_empty(), "hp={hp} busy={busy} {orders:?}");
            }
        }
    }

    #[test]
    fn a_solo_flank_needs_two_scouted_legs_and_no_recent_screen() {
        let mut v = covered_seat();
        let orders = |v: &Value| raid(v, false, Policy::default());
        let open = ["r:4:march:disk:24:59"];
        let mut dark = v.clone();
        dark["exploredTerrain"] = json!([{"x":24,"y":59,"cells":"g"}]);
        assert!(orders(&dark).is_empty(), "only the beacon is lit");
        for code in ["AA", "UNIDENTIFIED"] {
            let mut blocked = v.clone();
            blocked["units"][0]["x"] = json!(42);
            blocked["units"][0]["y"] = json!(43);
            assert_eq!(orders(&blocked), open, "both legs clear");
            // Outside the outward leg from (42,43), inside the return to (24,24).
            blocked["enemies"].as_array_mut().unwrap().push(json!(
                {"id":"extra","category":"vehicle","type":code,"x":16,"y":48,"health":100}
            ));
            assert!(orders(&blocked).is_empty(), "unverified return: {code}");
        }
        v["exploredTerrain"][42]["cells"] = json!(format!("{}0{}", "g".repeat(27), "g".repeat(58)));
        for (age, allowed) in [(63, false), (64, true)] {
            let mut gun = crate::memory::Contact::house("AA", Cell(27, 42));
            gun.fixed = false;
            gun.category = "vehicle".into();
            gun.seen = 640 - age;
            let (admit, orders) = inspect(&v, false, Policy::default(), Some(gun));
            assert_eq!(admit, allowed, "bid, age={age}");
            if allowed {
                assert_eq!(orders, open, "reopen, age={age}");
            } else {
                assert!(orders.is_empty(), "stand down, age={age}: {orders:?}");
            }
        }
    }

    #[test]
    fn a_flank_checks_the_laser_post_and_never_falls_through_to_another_destination() {
        let mut v = covered_seat();
        v["enemies"][1]["type"] = json!("TURBINE");
        v["units"][0]["capabilities"] = json!(["fire_ground", "march", "stop"]);
        let orders = |v: &Value| raid(v, false, Policy::default());
        // Anchor (24,59), centre (26,61), laser post five cells short.
        let aimed = ["r:4:march:disk:26:56"];
        assert_eq!(orders(&v), aimed);
        // Eleven cells from the route to the anchor but nine from the post.
        v["enemies"].as_array_mut().unwrap().push(json!(
            {"id":"side","category":"vehicle","type":"AA","x":35,"y":56,"health":100}
        ));
        assert!(orders(&v).is_empty(), "flak over the firing position");
        v["enemies"].as_array_mut().unwrap().pop();
        assert_eq!(orders(&v), aimed, "the post reopens");
        v["actions"].as_array_mut().unwrap().push(json!(
            {"id":"drain","unit":"disk","kind":"attack","target":"plant"}
        ));
        v["units"][0]["capabilities"] = json!(["fire_ground", "stop"]);
        assert!(
            orders(&v).is_empty(),
            "no permission to reach the checked post"
        );
        v["units"][0]["capabilities"] = json!(["march"]);
        assert_eq!(
            orders(&v),
            ["drain"],
            "the direct route passed its own check"
        );
    }

    #[test]
    fn a_full_wing_does_not_make_a_lethal_crossing_safe() {
        for (guns, hp, attack) in [
            (3, 100, true),
            (4, 100, false),
            (2, 60, false),
            (2, 61, true),
        ] {
            let mut v = scene();
            let mut units = Vec::new();
            for id in ["disk", "second", "third"] {
                let mut u = v["units"][0].clone();
                u["id"] = id.into();
                u["health"] = json!(hp);
                units.push(u);
            }
            v["units"] = Value::Array(units);
            v["enemies"] =
                json!([{"id":"target","category":"building","type":"YARD","x":70,"y":8}]);
            for n in 0..guns {
                v["enemies"].as_array_mut().unwrap().push(json!({"id":format!("gun{n}"),"category":"vehicle","type":"AA","x":39+n,"y":8,"health":100}));
            }
            // The crossing takes 135 frames per 20-cell screen, or three
            // volleys of 30. A single machine must survive the return too.
            let orders = raid(&v, false, Policy::default());
            assert_eq!(
                orders.iter().any(|o| o == "hit"),
                attack,
                "guns={guns} hp={hp} {orders:?}"
            );
            if !attack {
                assert!(orders.is_empty(), "{orders:?}");
                let off = Options::parse(["--ablate", "air-cover"].map(Into::into))
                    .unwrap()
                    .policy;
                assert!(raid(&v, false, off).iter().any(|o| o == "hit"));
                // Resist a nearby threat instead of crossing the firing line.
                v["enemies"].as_array_mut().unwrap().push(json!({"id":"guard","category":"vehicle","type":"AA","x":13,"y":8,"health":100}));
                v["actions"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"answer","unit":"disk","kind":"attack","target":"guard"}));
                assert!(
                    raid(&v, false, Policy::default())
                        .iter()
                        .any(|o| o == "answer")
                );
            }
        }
    }

    #[test]
    fn a_wounded_scout_breaks_off_and_rechecks_a_patrol() {
        let mut v = scene();
        v["actions"] = json!([]);
        v["units"][0]["health"] = 25.into();
        v["units"][0]["moving"] = true.into();
        v["units"][0]["capabilities"] = json!(["stop", "march"]);
        v["enemies"] = json!([{"id":"aa","category":"vehicle","type":"AA","x":40,"y":14}]);
        assert_eq!(raid(&v, false, Policy::default()), ["r:4:stop:disk"]);
        v["units"][0]["moving"] = false.into();
        assert!(raid(&v, false, Policy::default()).is_empty());
        v["enemies"][0]["y"] = 40.into();
        assert_eq!(raid(&v, false, Policy::default()), ["r:4:march:disk:70:20"]);
    }
}
