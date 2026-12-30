//! Floating Disks can attack a distant base without walking the
//! armour through its guns. Force the laser only inside its own range.
use super::{air_defence, bombard, explored_air_frontiers, fuse, survey};
use crate::{
    combat::{Activity, Turn},
    execute::{Intent, Plan},
    knowledge::YURI_LINKS as LINKS,
    rules::Kind,
    strategic::Target,
    world::{Cell, Object},
};
use std::collections::BTreeSet;

/// Two fresh aircraft crossed the map one at a time. The first met the
/// flak before the second was halfway there. If a long sortie can bring
/// support, cover the mines first. A plane already committed to the far
/// fight does not turn around when the factory or a wingman is lost.
fn assembling(t: &Turn) -> bool {
    let w = t.w;
    let count = w.count(&["DISK"]);
    if count == 0
        || count >= 3
        || w.units
            .iter()
            .any(|u| u.code == "DISK" && u.pos.d(w.home) > 40 * 40)
    {
        return false;
    }
    let Some(seat) = t.map.atlas.opposite else {
        return false;
    };
    if count == 1 && super::aa_along_path(t, w.home, seat) >= 2 {
        return true;
    }
    // Do not wait on a clear approach after losing the lab or
    // factory. Both are required for another Disk.
    w.frame < 13_000
        && (seat.d(w.home) > 85 * 85
            || t.intel.directive.opening == crate::campaign::Opening::ForwardIndustry)
        && w.count(&[LINKS.lab]) > 0
        && w.count(&[LINKS.factory]) > 0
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

fn move_to<'a>(t: &Turn<'_, 'a>, u: Object<'a>, at: Cell, out: &mut Plan<'a>) -> bool {
    if !u.can("march") || !t.w.view["exploredTerrain"].is_array() || !t.map.in_playfield(at) {
        return false;
    }
    if !u.moving_to(at) && (u.raw["moving"] != true || t.w.frame.is_multiple_of(128)) {
        out.push((194, Intent::Route(u, at, false)));
    }
    true
}

fn engage<'a>(t: &Turn<'_, 'a>, u: Object<'a>, e: &Target<'a>, out: &mut Plan<'a>) -> bool {
    let at = e.center();
    // A direct attack uses the drain beam on a power plant. The laser
    // can instead hit an occupied cell within its own ground-fire range.
    let gun = t.book.profile(u).primary;
    if e.stats.building
        && e.stats.drainable()
        && t.policy.knobs.on("blind-fire")
        && u.can("fire_ground")
        && gun.range >= buro_search::SCALE
    {
        let aim = fuse::middle(at, &e.stats);
        if bombard::shell(t, u, aim, gun, out) {
            return true;
        }
        let from = if u.pos == aim { t.w.home } else { u.pos };
        let reach = (gun.range / buro_search::SCALE - 2).clamp(1, 24);
        let point = bombard::stand(from, aim, reach);
        if point != u.pos && move_to(t, u, point, out) {
            return true;
        }
    }
    bombard::attack(t, u, e, out) || move_to(t, u, at, out)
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
) {
    if !t.policy.knobs.on("yuri-disks") {
        return;
    }
    let reserve = assembling(t);
    let course = std::cell::OnceCell::new();
    for (&id, &u) in t
        .ids
        .units
        .iter()
        .filter(|(_, u)| u.code == "DISK")
        .take(20)
    {
        if super::busy(id, u, a, out) {
            continue;
        }
        let objective = t
            .intel
            .targets
            .iter()
            .filter_map(|e| Some((objective(t, e, u.pos, reserve)?, e)))
            .max_by_key(|(value, e)| (*value, e.center()));
        let managed = if let Some((_, e)) = objective {
            engage(t, u, e, out)
        } else if reserve {
            u.pos.d(t.w.home) <= 12 * 12 || move_to(t, u, t.w.home, out)
        } else {
            course
                .get_or_init(|| patrol(t, u.pos, visited))
                .is_some_and(|p| move_to(t, u, p, out))
        };
        if managed {
            a.occupied.insert(id);
            a.daring.insert(id);
            a.events.push(if objective.is_some() {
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
        rules::tests::compile,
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
        let book = compile(
            "[VehicleTypes]\n1=DISK\n2=AA\n3=HTNK\n[AA]\nArmor=light\nStrength=200\nSpeed=8\nPrimary=Flak\n[Flak]\nDamage=30\nRange=9\nROF=50\nProjectile=Shell\n[Shell]\nAA=yes\nAG=no\n[HTNK]\nArmor=heavy\nStrength=400\nCost=900\nSpeed=6\nPrimary=Laser\n[DISK]\nStrength=600\nSpeed=15\nPrimary=Laser\nBalloonHover=yes\n[Laser]\nDamage=90\nRange=7\nROF=80\n[BuildingTypes]\n0=PLANT\n1=YARD\n[PLANT]\nPower=150\nStrength=800\nDrainable=yes\n[YARD]\nConstructionYard=yes\nStrength=1000",
        );
        let w = World::read(v).unwrap();
        let mut g = Geography::default();
        g.update(&w);
        g.atlas.opposite = Some(Cell(70, 20));
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, policy);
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
        plan(&t, &mut a, &mut intents, &BTreeSet::new());
        resolve(&w, intents)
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
}
