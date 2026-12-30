use super::*;
use crate::rules::tests::compile;
use serde_json::json;

// Shared lanes have distinct producers. Airport positions are a shared
// resource even for two different aircraft types.
const TYPES: &str = r#"
[General]
PadAircraft=JET,ACE
PrerequisiteRadar=FIELD,RADAR2
PrerequisiteFactory=WEST,EAST
[BuildingTypes]
10=HQ
11=WORKS
12=FIELD
13=RADAR2
14=WEST
15=EAST
16=LAB
17=HALL
18=OVERRIDE
19=FOREIGN
[VehicleTypes]
11=HEAVY
12=SCOUT
13=STOLEN
[InfantryTypes]
11=FLIER
[AircraftTypes]
11=JET
12=ACE
[HQ]
Owner=Local
Factory=BuildingType
[FOREIGN]
Owner=Abroad
Factory=BuildingType
[WORKS]
Factory=UnitType
Owner=Local
[WEST]
Factory=UnitType
Owner=Local,Abroad
Prerequisite=HQ
[EAST]
Factory=UnitType
Owner=Local,Abroad
Prerequisite=FOREIGN
[FIELD]
Factory=AircraftType
Helipad=yes
NumberOfDocks=2
Owner=Local,Abroad
Prerequisite=HQ
[RADAR2]
Radar=yes
[HALL]
Factory=InfantryType
[LAB]
TechLevel=6
Prerequisite=RADAR,HQ
[OVERRIDE]
Power=10
[HEAVY]
Owner=Local
TechLevel=7
BuildLimit=2
Prerequisite=LAB,WEST
PrerequisiteOverride=OVERRIDE
[SCOUT]
TechLevel=3
Owner=Abroad
Prerequisite=EAST
[STOLEN]
RequiresStolenAlliedTech=yes
Prerequisite=WEST
[FLIER]
Prerequisite=HALL,RADAR
BalloonHover=yes
[JET]
AirportBound=yes
Dock=FIELD
Prerequisite=RADAR
ForbiddenHouses=Special
[ACE]
AirportBound=yes
Dock=FIELD
Prerequisite=RADAR
RequiredHouses=Special
"#;

pub(in crate::rules) fn state(owned: &[&str], house: &str) -> Value {
    let bases = owned
        .iter()
        .enumerate()
        .map(|(i, code)| {
            json!({
                "id":format!("b{i}"), "type":code, "category":"building", "x":10+i, "y":12,
                "underConstruction":false,"online":true
            })
        })
        .collect::<Vec<_>>();
    json!({"tick":9,"frame":144,"rally":[10,12],"terrain":[],"units":[],
        "players":[{"own":true,"country":house}],"buildings":bases,
        "neutralBuildings":[],"enemies":[],"actions":[],"production":[]})
}

#[test]
fn current_cap_ban_recipe_and_lane_override_an_old_tech_path() {
    let mut book = compile(TYPES);
    let state = state(&["HQ", "WEST"], "Local");
    let w = World::read(&state).unwrap();
    let chain = ["RADAR2", "LAB"];
    assert!(book.unlocks(&w, false).opens("HEAVY", &chain));
    for (cap, row, expected) in [
        (6, json!({}), false),
        (7, json!({"access":"banned"}), false),
        (7, json!({"access":"unknown"}), false),
        (
            7,
            json!({"access":"allowed","prerequisites":["HALL"]}),
            false,
        ),
        (7, json!({"access":"allowed","prerequisites":[]}), false),
        (
            7,
            json!({"access":"allowed","factories":["infantry"]}),
            false,
        ),
        (7, json!({"access":"allowed","factories":[]}), false),
        (
            7,
            json!({"access":"allowed","factories":["vehicle"],"prerequisites":["LAB","WEST"]}),
            true,
        ),
    ] {
        book.tech
            .options(&json!({"currentOptions":{"techLevel":cap}}))
            .unwrap();
        book.tech.insert("HEAVY", &row).unwrap();
        assert_eq!(
            book.unlocks(&w, false).opens("HEAVY", &chain),
            expected,
            "{cap} {row}"
        );
    }
    assert!(!book.unlocks(&w, false).possible("STOLEN", &[]));
    assert!(!book.unlocks(&w, false).possible("UNKNOWN", &chain));
}

#[test]
fn an_override_can_open_the_recipe_but_never_replaces_a_producer() {
    let b = compile(TYPES);
    let mut v = state(&["HQ", "WEST"], "Local");
    for (online, building, expected) in [
        (true, false, true),
        (true, true, false),
        (false, false, false),
        (true, false, true),
    ] {
        v["buildings"][1]["online"] = json!(online);
        v["buildings"][1]["underConstruction"] = json!(building);
        let w = World::read(&v).unwrap();
        let tech = b.unlocks(&w, false);
        assert_eq!(
            tech.opens("HEAVY", &["OVERRIDE"]),
            expected,
            "online={online} building={building}"
        );
        assert!(!tech.opens("HEAVY", &["OVERRIDE", "LAB"]));
    }
    v["actions"] = json!([{"id":"available","kind":"produce","type":"HEAVY","category":"vehicle"}]);
    assert!(
        !b.unlocks(&World::read(&v).unwrap(), false)
            .opens("HEAVY", &["LAB"])
    );
}

#[test]
fn an_acquired_foreign_factory_must_be_present_and_operational() {
    let b = compile(TYPES);
    let mut v = state(&["HQ", "WEST", "EAST"], "Local");
    for online in [true, false, true] {
        v["buildings"][2]["online"] = json!(online);
        let w = World::read(&v).unwrap();
        assert_eq!(b.unlocks(&w, false).possible("SCOUT", &[]), online, "{v}");
    }
    v["buildings"].as_array_mut().unwrap().pop();
    v["production"] = json!([{"type":"EAST","category":"building","state":"active","queued":0}]);
    let w = World::read(&v).unwrap();
    assert!(!b.unlocks(&w, false).possible("SCOUT", &[]));
}

#[test]
fn a_captured_plant_checks_its_own_owner_mask_and_lifetime_limits() {
    let v = state(&["EAST"], "Local");
    let w = World::read(&v).unwrap();
    let restricted = compile(&format!("{TYPES}\n[EAST]\nOwner=Local\n"));
    assert!(!restricted.unlocks(&w, false).possible("SCOUT", &[]));
    let mut b = compile(TYPES);
    assert!(b.unlocks(&w, false).possible("SCOUT", &[]));
    for limit in [0, -1, -5, 1] {
        b.tech
            .insert("SCOUT", &json!({"access":"allowed", "buildLimit":limit}))
            .unwrap();
        assert_eq!(b.unlocks(&w, false).possible("SCOUT", &[]), limit == 1);
    }
}

#[test]
fn only_open_helipads_supply_slots_and_the_pad_list_reserves_them() {
    let b = compile(&format!(
        "{TYPES}\n[General]\nPadAircraft=JET,ACE,AUX\n[AircraftTypes]\n13=AUX\n[AUX]\nCost=75\n"
    ));
    let mut v = state(&["FIELD"], "Local");
    let no_pads = compile(&format!("{TYPES}\n[FIELD]\nHelipad=no\n"));
    assert!(
        !no_pads
            .unlocks(&World::read(&v).unwrap(), false)
            .possible("JET", &[])
    );
    v["production"] = json!([{"type":"AUX","category":"aircraft","state":"active","queued":1}]);
    let w = World::read(&v).unwrap();
    let tech = b.unlocks(&w, false);
    assert!(!tech.possible("JET", &[]));
    assert!(tech.opens("JET", &["FIELD"]));
    v["production"] = json!([]);
    for (building, online, allowed) in [
        (true, true, false),
        (false, false, false),
        (false, true, true),
    ] {
        v["buildings"][0]["underConstruction"] = json!(building);
        v["buildings"][0]["online"] = json!(online);
        let w = World::read(&v).unwrap();
        assert_eq!(b.unlocks(&w, false).possible("JET", &[]), allowed);
    }
}

#[test]
fn installed_and_queued_aircraft_share_pads_but_hover_infantry_do_not() {
    let b = compile(TYPES);
    let mut v = state(&["HQ", "HALL", "FIELD"], "Local");
    v["units"] = json!([{"id":"u","type":"JET","category":"aircraft","x":45,"y":10}]);
    for (country, queued, jet, ace) in [
        ("Local", false, true, false),
        ("Special", false, false, true),
        ("Special", true, false, false),
        ("", false, false, false),
        ("Local", false, true, false),
    ] {
        v["players"][0]["country"] = json!(country);
        v["production"] = if queued {
            json!([{"type":"JET","category":"aircraft","queued":1,"state":"queued"}])
        } else {
            json!([])
        };
        let w = World::read(&v).unwrap();
        let tech = b.unlocks(&w, false);
        assert_eq!(tech.possible("JET", &[]), jet, "{v}");
        assert_eq!(tech.possible("ACE", &[]), ace, "{v}");
        assert!(tech.possible("FLIER", &[]));
        assert!(!tech.possible("JET", &["JET"]));
    }
    v["buildings"].as_array_mut().unwrap().pop();
    let w = World::read(&v).unwrap();
    let tech = b.unlocks(&w, false);
    assert!(!tech.possible("JET", &["RADAR2"]));
    assert!(tech.opens("JET", &["FIELD"]));
    assert!(tech.opens("FLIER", &["RADAR2"]));
}

#[test]
fn unfinished_orders_consume_limits_without_granting_prerequisites() {
    let mut book = compile(TYPES);
    let mut v = state(&["HQ", "WEST"], "Local");
    for (phase, tail, allowed) in [
        ("active", 1, false),
        ("paused", 1, false),
        ("queued", 2, false),
        ("queued", 1, true),
        ("active", 0, true),
    ] {
        v["production"] =
            json!([{"type":"HEAVY","category":"vehicle","state":phase,"queued":tail}]);
        let w = World::read(&v).unwrap();
        assert_eq!(
            book.unlocks(&w, false).possible("HEAVY", &["LAB"]),
            allowed,
            "{v}"
        );
    }
    let w = World::read(&v).unwrap();
    book.tech
        .insert("HEAVY", &json!({"access":"allowed","buildLimit":1}))
        .unwrap();
    assert!(!book.unlocks(&w, false).possible("HEAVY", &["LAB"]));
}
