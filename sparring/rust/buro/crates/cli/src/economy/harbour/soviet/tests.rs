//! A small island with an offered slip. Cross the actual production and
//! fleet interfaces so tests also catch overlaps in the policy dispatch.
use super::super::{self as harbour, Doctrine};
use super::*;
use crate::{
    airsea::AirSea,
    campaign::Country,
    combat::Activity,
    execute,
    geography::Geography,
    memory::Contact,
    options::{MatchMode, Options},
    strategic::Intel,
    tracking::Registry,
};
use serde_json::json;
const RULES: &str = "
[BuildingTypes]
1=NACNST
2=NAPOWR
3=NAREFN
4=NAHAND
5=NAYARD
6=NARADR
7=NATECH
8=GACNST
9=CAOILD
[VehicleTypes]
1=SUB
2=DRED
3=HYD
4=SAPC
5=HTNK
6=HARV
[InfantryTypes]
1=GHOST
2=E2
3=SENGINEER
[NACNST]
Strength=1000
ConstructionYard=yes
Factory=BuildingType
[NAPOWR]
Strength=750
Power=150
[NAREFN]
Strength=1000
Refinery=yes
Power=-50
[NAHAND]
Strength=500
Power=-10
Factory=InfantryType
[NAYARD]
Strength=1500
Naval=yes
Factory=UnitType
Power=-20
[NARADR]
Strength=1000
Power=-50
[NATECH]
Strength=500
Power=-100
[GACNST]
Strength=1000
ConstructionYard=yes
Factory=BuildingType
[SUB]
Strength=600
Speed=4
Naval=yes
Primary=Gun
[DRED]
Strength=800
Speed=4
Naval=yes
Primary=Missiles
[Missiles]
Damage=50
Range=25
MinimumRange=8
Warhead=AP
Spawner=yes
[HYD]
Strength=400
Speed=8
Naval=yes
Primary=Gun
[HTNK]
Strength=400
Speed=5
Primary=Gun
[HARV]
Strength=500
Speed=4
Primary=Gun
Harvester=yes
[GHOST]
Strength=125
Speed=5
NavalTargeting=4
[SAPC]
Strength=300
Passengers=12
Naval=yes
SpeedType=Hover
MovementZone=AmphibiousDestroyer
[E2]
Strength=125
Cost=100
Primary=Gun
[SENGINEER]
Strength=75
Engineer=yes
[CAOILD]
Capturable=yes
Strength=500
ProduceCashAmount=20
ProduceCashDelay=100
Explodes=yes
DeathWeapon=OilExplosion
[OilExplosion]
Projectile=Invisible
Damage=600
Warhead=Spill
[Spill]
CellSpread=4
PercentAtMax=.5
Verses=150%,100%,100%,90%,70%,50%,200%,200%,200%,100%,100%
[Gun]
Range=7
Damage=100
ROF=120
Warhead=AP
[AP]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
";

fn vessel(id: &str, code: &str, x: i32) -> Value {
    json!({"id":id, "type":code,"category":"vehicle","x":x,"y":10,
        "health":100,"capabilities":["march","fire_ground"]})
}

fn scene() -> Value {
    let houses = ["NACNST", "NAPOWR", "NAREFN", "NAHAND", "NAYARD"];
    let offers = ["NAREFN", "NAPOWR", "NAYARD", "NARADR", "SUB", "DRED", "HYD"];
    json!({
        "tick":300,"frame":4800,"rally":[40,10],"maxOrdersPerStep":8,
        "players":[{"own":true,"country":"Arabs"},{"own":false,"country":"Russians"}],
        "economy":{"credits":3500,"powerOutput":300,"powerDrain":100},
        "units":[],"enemies":[],"neutralBuildings":[],"terrain":[],"production":[],
        "exploredTerrain": [{"x":9,"y":10,"cells":"2".repeat(50)}],
        "actions":offers.iter().enumerate().map(|(i,c)| json!({"id":format!("o{i}"),"kind":"produce",
            "category":if i>=4 {"naval"} else {"building"},"type":c})).collect::<Vec<_>>(),
        "buildings":houses.iter().enumerate().map(|(i,c)| json!({"id":format!("b{i}"),
            "type":c,"x":2+i*2,"y":10,"category":"building","health":100})).collect::<Vec<_>>()
    })
}

fn check<T>(v: &Value, flags: &[&str], f: impl FnOnce(&Turn) -> T) -> T {
    let w = World::read(v).unwrap();
    let book = crate::rules::tests::compile_art(RULES, "[GACNST]\nFoundation=4x4\n");
    let mut map = Geography::default();
    map.update(&w);
    map.atlas.opposite = Some(match v["shift"].as_str() {
        Some("works") => Cell(49, 10),
        Some("inland") => Cell(60, 18),
        _ => Cell(60, 10),
    });
    if v["local"] == true {
        map.atlas.wells = vec![Cell(5, 4)];
        map.atlas.islets = vec![Cell(25, 54)];
    }
    let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    policy.mode = MatchMode::NavalWar;
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    intel.directive.country = Country::read(&w);
    intel.directive.opening = Opening::Island;
    if v["known"] == true {
        let mut c = Contact::house("GACNST", Cell(60, 10));
        if let Some(age) = v["age"].as_u64() {
            c.seen = w.frame.saturating_sub(age as u32);
            c.quality = 75;
            if v["dock"] == true {
                c.cell = Cell(58, 10);
            }
        }
        intel.knowledge.contacts.push(c);
    }
    if v["robot"] == true {
        intel.knowledge.contacts.push(Contact::house(
            crate::knowledge::ROBO_CONTROL.0,
            Cell(60, 10),
        ));
    }
    if v["dock"] == true {
        intel
            .knowledge
            .contacts
            .push(Contact::house("NAYARD", Cell(60, 10)));
    }
    let turn = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        map: &map,
        book: &book,
        policy,
    };
    f(&turn)
}

#[test]
fn doctrine_requires_a_soviet_island_and_naval_mode() {
    for owner in [
        "Arabs",
        "Africans",
        "Confederation",
        "Russians",
        "French",
        "Unknown",
    ] {
        let mut v = scene();
        v["players"][0]["country"] = json!(owner);
        let active = check(&v, &[], |t| {
            let mut plain = Turn { ..*t };
            plain.policy.mode = MatchMode::Standard;
            assert!(
                harbour::doctrine(&plain) == Doctrine::Standard,
                "{owner} in battle"
            );
            harbour::doctrine(t) == Doctrine::Soviet
        });
        assert_eq!(active, !matches!(owner, "French" | "Unknown"), "{owner}");
    }
    assert!(check(
        &scene(),
        &["--ablate", "soviet-fleet"],
        |t| harbour::doctrine(t) == Doctrine::Standard
    ));
}

fn slip(v: &Value) -> Vec<String> {
    check(v, &[], |t| {
        let market = Investment::default();
        let report = crate::economy::Assessment::default();
        let requests = report.requests(t, &market);
        let mut naval = vec![];
        for (_, code) in requests {
            assert!(
                harbour::keeps(t, &market, &report, &code),
                "policy rejected {code}"
            );
            if matches!(code.as_str(), "SUB" | "HYD" | "DRED" | "SAPC") {
                assert!(report.weight(t, &market, &code).is_some());
                naval.push(code);
            }
        }
        assert!(!harbour::rush(t));
        naval
    })
}

#[test]
fn an_escorted_battery_requires_a_real_dock_and_a_live_offer() {
    let mut v = scene();
    assert_eq!(slip(&v), ["SUB"]);
    v["units"] = json!(
        (0..6)
            .map(|i| vessel(&format!("s{i}"), "SUB", 15 + i))
            .collect::<Vec<_>>()
    );
    assert_eq!(slip(&v), ["DRED"]);
    let dread = v["actions"].as_array_mut().unwrap().remove(5);
    assert_eq!(slip(&v), ["SUB"], "lost the laboratory");
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(vessel("s7", "SUB", 21));
    assert!(slip(&v).is_empty(), "leave the laboratory a budget");
    v["units"].as_array_mut().unwrap().pop();
    v["actions"].as_array_mut().unwrap().push(dread);
    assert_eq!(slip(&v), ["DRED"], "laboratory back");
    v["buildings"].as_array_mut().unwrap().pop();
    assert!(slip(&v).is_empty(), "dock sunk");
}

#[test]
fn rebuild_the_dock_when_water_is_revealed_and_restore_power_first() {
    let mut v = scene();
    v["buildings"].as_array_mut().unwrap().pop();
    let next = |v: &Value| {
        check(v, &[], |t| {
            super::building(t, super::stock(t), super::patrol(t))
        })
    };
    assert_eq!(next(&v), Some("NAYARD"));
    v["placeable"] = json!([]);
    assert_ne!(next(&v), Some("NAYARD"));
    v["placeable"] = json!([{"type":"NAYARD","keys":[1]}]);
    v["economy"]["powerDrain"] = json!(281);
    assert_eq!(next(&v), Some("NAPOWR"));
    v["economy"]["powerDrain"] = json!(280);
    assert_eq!(next(&v), Some("NAYARD"));
}

/// Use the same planner that claims ships before generic combat.
fn orders(v: &Value, taken: bool) -> Vec<String> {
    check(v, &[], |t| {
        let mut activity = Activity::default();
        if taken {
            activity.occupied.extend(t.ids.units.keys());
        }
        let mut out = vec![];
        AirSea::default().plan(t, &mut activity, &mut out);
        assert!(
            out.len() <= t.w.units.len(),
            "a ship received competing proposals"
        );
        execute::resolve(t.w, out)
    })
}

#[test]
fn a_torpedo_uses_only_the_current_attack_offer_and_yields_to_a_prior_claim() {
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 15)]);
    v["enemies"] = json!([vessel("healthy", "SUB", 18), vessel("weak", "SUB", 20)]);
    v["enemies"][1]["health"] = json!(25);
    v["actions"] = json!([
        {"kind":"attack","unit":"s","target":"healthy","id":"old"},
        {"kind":"attack","unit":"s","target":"weak","id":"finish"}
    ]);
    assert_eq!(orders(&v, false), ["finish"]);
    assert!(orders(&v, true).is_empty());
    v["units"][0]["target"] = json!("weak");
    v["units"][0]["targetInRange"] = json!(true);
    assert!(orders(&v, false).is_empty(), "already firing");
    v["enemies"].as_array_mut().unwrap().pop();
    v["actions"].as_array_mut().unwrap().pop();
    assert_eq!(orders(&v, false), ["old"]);
    v["maxOrdersPerStep"] = json!(0);
    assert!(orders(&v, false).is_empty());
}

#[test]
fn only_a_confirmed_structure_in_the_missile_envelope_can_be_shelled() {
    let mut v = scene();
    v["units"] = json!([vessel("d", "DRED", 38)]);
    assert!(
        !orders(&v, false).iter().any(|o| o.contains("fire_ground")),
        "a guess"
    );
    v["known"] = json!(true);
    assert_eq!(orders(&v, false), ["r:300:fire_ground:d:62:12"]);
    for (id, x) in [("too near", 55), ("too far", 26)] {
        v["units"][0]["x"] = json!(x);
        assert!(
            orders(&v, false).iter().any(|o| o.contains("march")),
            "{id} x={x}"
        );
    }
    v["units"][0]["x"] = json!(38);
    v["frame"] = json!(12_800);
    assert_eq!(orders(&v, false), ["r:300:fire_ground:d:62:12"]);
    v["enemies"] =
        json!([{"id":"h","type":"GACNST","category":"building","x":60,"y":10,"health":100}]);
    v["actions"] = json!([{"id":"direct","kind":"attack","unit":"d","target":"h"}]);
    assert_eq!(
        orders(&v, false),
        ["direct"],
        "recognise the visible building by its origin"
    );
    v["units"][0]["x"] = json!(35);
    assert_eq!(orders(&v, false), ["direct"], "the anchor is within range");
    v["actions"] = json!([]);
    assert!(
        !orders(&v, false).iter().any(|o| o.contains("fire_ground")),
        "the center is still beyond maximum range"
    );
    v["units"] = json!([]);
    assert!(orders(&v, false).is_empty(), "launcher lost");
}

#[test]
fn home_claims_and_the_observed_manifest_decide_who_embarks() {
    let mut v = scene();
    v["local"] = json!(true);
    v["frame"] = json!(2_500);
    let crew = |v: &Value, flags: &[&str]| {
        check(v, flags, |t| {
            let mission = assault::mission(t)?;
            Some((mission.boat.is_some(), mission.recruit))
        })
    };
    assert_eq!(crew(&v, &[]), None, "home oil comes first");
    v["units"] = json!([{"id":"local","type":"SENGINEER","category":"infantry",
        "x":7,"y":10,"health":100}]);
    assert_eq!(slip(&v), ["SAPC"], "the yard can build while he walks");
    assert_eq!(crew(&v, &[]), None, "the ferry cannot take him");
    v["units"] = json!([]);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"oil","type":"CAOILD","x":5,"y":4,"category":"building","health":100
    }));
    v["buildings"][5]["x"] = json!(59);
    assert!(crew(&v, &[]).is_none(), "an unrelated oil site");
    v["buildings"][5]["x"] = json!(5);
    assert_eq!(crew(&v, &["--ablate", "beachhead"]), None);
    assert_eq!(crew(&v, &["--ablate", "specials"]), None);
    assert_eq!(crew(&v, &[]), Some((true, Some("E2"))));
    assert_eq!(slip(&v), ["SAPC"]);
    v["units"] = json!([vessel("boat", "SAPC", 10)]);
    v["units"][0]["occupants"] = json!(8);
    assert_eq!(crew(&v, &[]), Some((false, Some("SENGINEER"))));
    assert_eq!(slip(&v), ["SUB"]);
    v["units"][0]["occupants"] = json!(12);
    assert_eq!(crew(&v, &[]), Some((false, None)));
    v["units"][0]["x"] = json!(52);
    v["units"][0]["occupants"] = json!(7);
    assert_eq!(crew(&v, &[]), Some((false, None)), "landing");
    v["units"][0]["occupants"] = json!(0);
    assert!(crew(&v, &[]).is_none(), "no second attack");
    v["units"] = json!([]);
    v["frame"] = json!(6_000);
    assert!(crew(&v, &[]).is_none(), "a late loss");
}

#[test]
fn a_patrol_uses_the_live_swimmer_offer_and_yields_the_port_to_a_submarine() {
    let mut v = scene();
    v["players"][1]["country"] = json!("French");
    assert_eq!(slip(&v), ["HYD"]);
    v["units"] = json!([vessel("h", "HYD", 10)]);
    v["enemies"] =
        json!([{"id":"g","type":"GHOST","category":"infantry","x":14,"y":10,"health":100}]);
    v["actions"] = json!([{"kind":"attack","unit":"h","target":"g","id":"intercept"}]);
    assert_eq!(orders(&v, false), ["intercept"]);
    assert!(orders(&v, true).is_empty());
    v["enemies"] = json!([]);
    v["actions"] = scene()["actions"].clone();
    v["frame"] = json!(14_000);
    assert_eq!(slip(&v), ["SUB"]);
}

/// A full assault is larger than the usual three-man oil trip. An order to
/// board can fail, and disembarking all twelve can take several observations.
#[test]
fn the_ferry_waits_for_passengers_and_releases_the_landing_party() {
    let mut v = scene();
    v["local"] = json!(true);
    v["frame"] = json!(3_200);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"oil","type":"CAOILD","x":5,"y":4,"category":"building","health":100
    }));
    v["exploredTerrain"] = json!(
        (0..24)
            .map(|y| json!({"x":0,"y":y,
        "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
            .collect::<Vec<_>>()
    );
    v["units"] = json!([vessel("boat","SAPC",11),
        {"id":"m","type":"E2","category":"infantry","x":10,"y":10,"health":100,
            "capabilities":["march"]}]);
    v["units"][0]["occupants"] = json!(0);
    v["actions"] = json!([{"id":"embark","kind":"board","unit":"m","target":"boat"}]);
    let mut fleet = AirSea::default();
    let mut act = |v: &Value| {
        check(v, &[], |t| {
            let mut activity = Activity::default();
            let mut out = vec![];
            fleet.plan(t, &mut activity, &mut out);
            (execute::resolve(t.w, out), activity.events)
        })
    };
    let (offers, events) = act(&v);
    assert!(
        offers.iter().any(|o| o == "embark"),
        "{offers:?} {events:?}"
    );
    v["units"].as_array_mut().unwrap().pop();
    v["actions"] = json!([]);
    v["frame"] = json!(3_216);
    assert!(
        !act(&v).1.contains(&"outing_sail"),
        "a missing man is no proof of boarding"
    );
    v["units"][0]["occupants"] = json!(12);
    v["frame"] = json!(3_232);
    let (_, events) = act(&v);
    assert!(events.contains(&"outing_sail"), "{events:?}");
    v["frame"] = json!(3_248);
    let (orders, events) = act(&v);
    assert!(
        orders.iter().any(|o| o.contains("march:boat")),
        "{orders:?} {events:?}"
    );
    v["frame"] = json!(3_264);
    v["units"][0]["x"] = json!(49);
    v["shift"] = json!("works");
    v["exploredTerrain"] = json!([{"x":48,"y":10,"cells":"ggggggggggggggg"}]);
    v["actions"] = json!([{"id":"premature","kind":"unload","unit":"boat"}]);
    let (offers, events) = act(&v);
    assert!(
        !offers.iter().any(|o| o == "premature"),
        "{offers:?} {events:?}"
    );
    v["frame"] = json!(3_280);
    v["units"][0]["x"] = json!(60);
    v["actions"] = json!([{"id":"ashore","kind":"unload","unit":"boat"}]);
    let (offers, events) = act(&v);
    assert!(
        offers.iter().any(|o| o == "ashore"),
        "{offers:?} {events:?}"
    );
    for i in 1..=22 {
        v["frame"] = json!(3_280 + 16 * i);
        v["units"][0]["occupants"] = json!(12 - i / 2);
        let (_, events) = act(&v);
        assert!(
            !events.contains(&"outing_blocked"),
            "still disembarking at tick {i}"
        );
    }
    v["frame"] = json!(3_648);
    v["units"][0]["occupants"] = json!(0);
    v["units"].as_array_mut().unwrap().push(json!({
        "id":"e","type":"SENGINEER","x":61,"y":10,"category":"infantry","health":100,
        "capabilities":["march"]}));
    v["actions"] = json!([{"id":"reboard","kind":"board","unit":"e","target":"boat"}]);
    let (offers, events) = act(&v);
    assert!(
        !events.contains(&"outing_reboard") && !offers.iter().any(|o| o == "reboard"),
        "{offers:?} {events:?}"
    );
}

#[test]
fn missile_envelope_uses_the_actual_weapon_and_the_center_of_the_house() {
    let mut v = scene();
    v["known"] = json!(true);
    v["units"] = json!([vessel("d", "DRED", 38)]);
    let fires = |v: &Value| orders(v, false).iter().any(|o| o.contains("fire_ground"));
    for (x, y, hits) in [
        (54, 12, true),
        (55, 12, false),
        (37, 12, true),
        (37, 11, false),
        (62, 12, false),
    ] {
        v["units"][0]["x"] = json!(x);
        v["units"][0]["y"] = json!(y);
        assert_eq!(fires(&v), hits, "at {x}/{y}");
    }
    v["units"][0]["x"] = json!(45);
    v["units"][0]["capabilities"] = json!(["march"]);
    assert!(!fires(&v), "the launcher is unavailable");
    v["units"][0]["capabilities"] = json!(["march", "fire_ground"]);
    v["maxOrdersPerStep"] = json!(0);
    assert!(!fires(&v), "no order budget");
    v["maxOrdersPerStep"] = json!(8);
    assert!(fires(&v), "there is room again");
}

#[test]
fn a_landed_squad_defends_its_beach_and_lets_home_guards_keep_their_jobs() {
    let mut v = scene();
    v["local"] = json!(true);
    v["frame"] = json!(7_000);
    v["units"] = json!([{"id":"c","type":"E2","category":"infantry","x":60,"y":10,
        "health":100,"capabilities":["march","attack_march"]}]);
    v["enemies"] = json!([{"id":"g","type":"E2","category":"infantry","x":63,"y":10,"health":100}]);
    v["actions"] = json!([{"id":"cover","kind":"attack","unit":"c","target":"g"}]);
    assert_eq!(orders(&v, false), ["cover"]);
    assert!(orders(&v, true).is_empty(), "a prior claim");
    v["units"][0]["x"] = json!(5);
    v["enemies"][0]["x"] = json!(7);
    assert!(orders(&v, false).is_empty(), "home");
    v["enemies"] = json!([]);
    v["actions"] = json!([]);
    v["units"][0]["x"] = json!(43);
    v["known"] = json!(true);
    let offered = orders(&v, false);
    assert!(offered.iter().any(|o| o.contains("march:c")), "{offered:?}");
}

#[test]
fn the_pack_prefers_observed_water_beside_an_inland_destination() {
    let mut v = scene();
    v["shift"] = json!("inland");
    v["units"] = json!(
        (0..6)
            .map(|i| vessel(&format!("s{i}"), "SUB", 14 + i))
            .collect::<Vec<_>>()
    );
    let proposals = orders(&v, false);
    assert_eq!(proposals.len(), 6);
    assert!(
        proposals.iter().all(|o| o.ends_with(":10")),
        "{proposals:?}"
    );
}

#[test]
fn a_remote_factory_needs_a_local_refinery_to_support_a_miner() {
    let mut v = scene();
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"works", "type":"NAWEAP",
        "x":60, "y":10, "category":"building", "health":100}));
    let builds = |v: &Value| {
        check(v, &[], |t| {
            super::procurement(t, 0, &Assessment::default())
                .requests()
                .iter()
                .any(|(_, c)| c == "HARV")
        })
    };
    assert!(!builds(&v));
    v["buildings"][5]["x"] = json!(10);
    assert!(builds(&v));
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"remote","type":"NAWEAP","x":60,"y":10,"category":"building","health":100
    }));
    assert!(!builds(&v), "an ambiguous exit could strand the worker");
    v["buildings"][5]["capabilities"] = json!(["primary_factory"]);
    assert!(!builds(&v), "the active factory is overseas");
    v["buildings"][6]["capabilities"] = json!(["primary_factory"]);
    assert!(!builds(&v), "neither factory is active");
    v["buildings"][5]["capabilities"] = json!([]);
    assert!(builds(&v), "the local factory took over");
}

#[test]
fn the_oil_crew_and_the_ship_share_admission_without_an_extra_engineer() {
    let mut v = scene();
    let bids = |v: &Value, crew| {
        check(v, &[], |t| {
            super::procurement(t, crew, &Assessment::default())
        })
    };
    let empty = bids(&v, 0);
    assert!(empty.keeps("SUB"));
    assert!(!empty.keeps("SENGINEER") && !empty.keeps("SAPC"));
    let sail = bids(&v, 1);
    assert!(sail.keeps("SENGINEER") && sail.keeps("SAPC"));
    assert_eq!(sail.weight("SUB"), None, "one naval queue");
    assert_eq!(
        sail.requests()
            .iter()
            .filter(|(_, s)| s == "SENGINEER")
            .count(),
        1
    );
    v["units"] =
        json!([{"id":"man","type":"SENGINEER","category":"infantry","x":6,"y":8,"health":100}]);
    let staffed = bids(&v, 1);
    assert!(!staffed.keeps("SENGINEER"), "enough passengers");
    assert!(staffed.keeps("SAPC"));
    v["units"] = json!([vessel("boat", "SAPC", 11)]);
    v["units"][0]["occupants"] = json!(1);
    let loaded = bids(&v, 1);
    assert!(!loaded.keeps("SENGINEER") && !loaded.keeps("SAPC"));
    assert!(loaded.keeps("SUB"));
    v["units"] = json!([]);
    assert!(bids(&v, 1).keeps("SAPC"), "a loss frees the slip");
}

#[test]
fn unobserved_shores_need_a_short_leg_until_the_fleet_knows_the_water() {
    let mut v = scene();
    v["units"] = json!(
        (0..6)
            .map(|i| vessel(&format!("s{i}"), "SUB", 14 + i))
            .collect::<Vec<_>>()
    );
    // Home port at (10, 10), destination at (60, 10), patrol twelve
    // cells off the beach. Initially only water up to x=19 is known.
    v["exploredTerrain"][0]["cells"] = json!("2".repeat(11));
    let crossing = orders(&v, false);
    for i in 0..6 {
        let goal = format!("march:s{i}:{}:10", 30 + i);
        assert!(
            crossing.iter().any(|o| o.ends_with(&goal)),
            "{goal} {crossing:?}"
        );
    }
    v["exploredTerrain"][0]["cells"] = json!("2".repeat(40));
    let known = orders(&v, false);
    assert_eq!(known.len(), 6);
    assert!(known.iter().all(|o| o.ends_with(":48:10")), "{known:?}");
}

#[test]
fn an_escort_fires_at_a_visible_dock_or_walks_to_the_nearest_bank() {
    let mut v = scene();
    v["local"] = json!(true);
    v["dock"] = json!(true);
    v["frame"] = json!(11_000);
    v["units"] = json!([{"id":"c","type":"E2","category":"infantry","x":43,"y":10,
        "health":100,"capabilities":["march","attack_march"]}]);
    v["exploredTerrain"] = json!([{"x":54,"y":10,"cells":"222222222222"},
        {"x":54,"y":14,"cells":"000000000000"}]);
    v["enemies"] =
        json!([{"id":"d","type":"NAYARD","category":"building","x":60,"y":10,"health":100}]);
    v["actions"] = json!([{"id":"siege","kind":"attack","unit":"c","target":"d"}]);
    assert_eq!(orders(&v, false), ["siege"]);
    v["actions"] = json!([]);
    assert_eq!(
        orders(&v, false),
        ["r:300:attack_march:c:60:14"],
        "an inland soldier cannot march into water"
    );
    v["enemies"] = json!([]);
    v["exploredTerrain"].as_array_mut().unwrap().pop();
    assert!(orders(&v, false).is_empty(), "no dry approach known");
    v["exploredTerrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":61,"y":12,"cells":"0"}));
    assert_eq!(
        orders(&v, false),
        ["r:300:attack_march:c:61:12"],
        "a new landing place"
    );
}

#[test]
fn a_far_dock_does_not_call_out_one_submarine_at_a_time() {
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 18)]);
    v["enemies"] =
        json!([{"id":"d","type":"NAYARD","category":"building","x":60,"y":10,"health":100}]);
    v["actions"] = json!([{"id":"sink","kind":"attack","unit":"s","target":"d"}]);
    assert!(orders(&v, false).is_empty(), "a lone ship holds the port");
    v["enemies"][0]["x"] = json!(25);
    assert_eq!(orders(&v, false), ["sink"], "a threat on our doorstep");
    v["enemies"][0]["x"] = json!(60);
    v["units"][0]["x"] = json!(52);
    assert_eq!(
        orders(&v, false),
        ["sink"],
        "finish the crossing after a loss"
    );
    v["units"][0]["x"] = json!(18);
    for i in 1..6 {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(vessel(&format!("wing{i}"), "SUB", 16 + i));
    }
    assert!(
        orders(&v, false).iter().any(|o| o == "sink"),
        "the escort is ready"
    );
    v["units"].as_array_mut().unwrap().truncate(1);
    v["buildings"].as_array_mut().unwrap().pop();
    assert_eq!(orders(&v, false), ["sink"], "no dock can reinforce us");
}

#[test]
fn a_patrol_on_the_far_shore_cannot_draw_the_escort_off_a_near_dock() {
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 52)]);
    v["enemies"] = json!([
        {"id":"yard","type":"NAYARD","category":"building","x":60,"y":10,"health":100},
        vessel("patrol","HYD",19)
    ]);
    v["actions"] = json!([
        {"id":"chase","kind":"attack","unit":"s","target":"patrol"},
        {"id":"siege","kind":"attack","unit":"s","target":"yard"}
    ]);
    assert_eq!(orders(&v, false), ["siege"]);
    v["enemies"][1] = vessel("patrol", "SUB", 54);
    assert_eq!(
        orders(&v, false),
        ["chase"],
        "a submarine already in firing range"
    );
    v["enemies"].as_array_mut().unwrap().remove(1);
    assert_eq!(orders(&v, false), ["siege"], "the immediate threat is gone");
}

#[test]
fn a_far_vehicle_does_not_consume_the_escorts_drone_budget() {
    let mut v = scene();
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"works","type":"NAWEAP","category":"building","x":60,"y":10,"health":100
    }));
    let asks = |v: &Value| {
        check(v, &[], |t| {
            super::procurement(t, 0, &Assessment::default()).keeps("DRON")
        })
    };
    v["enemies"] = json!([vessel("tank", "HTNK", 58)]);
    assert!(!asks(&v), "overseas");
    v["enemies"][0]["x"] = json!(8);
    assert!(asks(&v), "armour at home");
    v["enemies"][0]["type"] = json!("HARV");
    assert!(!asks(&v), "an armed miner");
    v["enemies"] = json!([]);
    assert!(!asks(&v), "the raiders have gone");
}

#[test]
fn the_oil_ferry_is_reserved_only_while_the_assault_needs_it() {
    let mut v = scene();
    v["local"] = json!(true);
    v["frame"] = json!(3_200);
    let crew = |v: &Value, flags: &[&str]| check(v, flags, crate::airsea::outing::crew);
    assert_eq!(crew(&v, &[]), 0, "local wells have first claim");
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"oil","type":"CAOILD","x":5,"y":4,"category":"building","health":100
    }));
    assert_eq!(crew(&v, &[]), 0, "the landing party is forming");
    for flag in ["beachhead", "amphibious", "sea-landing"] {
        assert_eq!(crew(&v, &["--ablate", flag]), 1, "disabled {flag}");
    }
    v["players"][1]["country"] = json!("French");
    assert_eq!(crew(&v, &[]), 1, "a different opponent");
    v["players"][1]["country"] = json!("Arabs");
    v["units"] = json!([vessel("boat", "SAPC", 60)]);
    v["units"][0]["occupants"] = json!(12);
    assert_eq!(crew(&v, &[]), 0, "the party is at sea");
    v["frame"] = json!(7_680);
    v["units"][0]["occupants"] = json!(1);
    assert_eq!(crew(&v, &[]), 0, "the last passenger is still disembarking");
    v["units"][0]["occupants"] = json!(0);
    assert_eq!(crew(&v, &[]), 1, "the party landed");
    v["units"] = json!([vessel("boat", "SAPC", 12)]);
    v["units"][0]["occupants"] = json!(3);
    assert_eq!(crew(&v, &[]), 1, "a new derrick crew is not an assault");
    assert_eq!(crew(&v, &["--ablate", "specials"]), 0);
    v["units"] = json!([]);
    v["frame"] = json!(10_000);
    assert_eq!(crew(&v, &[]), 1, "the opening expired");
    assert_eq!(crew(&v, &["--ablate", "sea-oil"]), 0, "oil disabled");
}

#[test]
fn a_late_swimmer_meets_the_escort_but_not_the_last_home_guard() {
    let mut v = scene();
    v["players"][1]["country"] = json!("French");
    v["frame"] = json!(18_000);
    v["units"] = json!([
        vessel("d", "DRED", 40),
        vessel("a", "HYD", 42),
        vessel("b", "HYD", 43)
    ]);
    assert_eq!(slip(&v), ["HYD"], "one patrol for home");
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(vessel("h", "HYD", 18));
    assert_eq!(slip(&v), ["SUB"], "the patrol is full");
    v["enemies"] =
        json!([{"id":"g","type":"GHOST","category":"infantry","x":45,"y":10,"health":100}]);
    v["actions"] = json!(["a", "b", "h"].map(|u| json!({
        "kind":"attack","unit":u,"target":"g","id":format!("save-{u}")
    })));
    let saves = |v: &Value| {
        let mut o = orders(v, false);
        o.retain(|s| s.starts_with("save-"));
        o.sort();
        o
    };
    assert_eq!(saves(&v), ["save-a", "save-b"]);
    v["enemies"][0]["x"] = json!(16);
    assert_eq!(saves(&v), ["save-h"], "the swimmer is now at home");
    v["units"].as_array_mut().unwrap().remove(0);
    assert_eq!(
        saves(&v),
        ["save-a", "save-b", "save-h"],
        "no more launchers to cover"
    );
}

#[test]
fn a_crossing_tank_needs_to_threaten_the_ship_or_its_launcher() {
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 46), vessel("d", "DRED", 35)]);
    v["enemies"] = json!([vessel("r", "HTNK", 12)]);
    v["actions"] = json!([{"id":"cover","kind":"attack","unit":"s","target":"r"}]);
    let attacks = |v: &Value| orders(v, false).iter().any(|o| o == "cover");
    assert!(!attacks(&v), "a passing hovercraft on the other shore");
    v["enemies"][0]["x"] = json!(28);
    assert!(attacks(&v), "danger to the launcher");
    v["enemies"][0]["x"] = json!(51);
    assert!(attacks(&v), "danger to the escort");
}

#[test]
fn a_confirmed_move_is_held_and_retried_after_a_stop() {
    let mut v = scene();
    v["units"] = json!([vessel("h", "HYD", 10)]);
    let path = orders(&v, false);
    assert_eq!(path, ["r:300:march:h:18:10"]);
    v["units"][0]["mission"] = json!("Move");
    v["units"][0]["moving"] = json!(true);
    v["units"][0]["destinationX"] = json!(18);
    v["units"][0]["destinationY"] = json!(10);
    assert!(orders(&v, false).is_empty());
    v["units"][0]["moving"] = json!(false);
    assert_eq!(orders(&v, false), path);
}

#[test]
fn an_empty_ferry_searches_behind_an_empty_visible_shore() {
    let mut v = scene();
    v["frame"] = json!(18_000);
    v["units"] = json!([vessel("d", "DRED", 37), vessel("f", "SAPC", 44)]);
    v["units"][1]["occupants"] = json!(0);
    let spots = |v: &Value| {
        check(v, &[], |t| {
            let mut activity = Activity::default();
            let mut out = vec![];
            AirSea::default().plan(t, &mut activity, &mut out);
            if !activity.events.contains(&"fleet_spotter") {
                return false;
            }
            let orders = execute::resolve(t.w, out);
            assert_eq!(orders.iter().filter(|o| o.contains("march:f:")).count(), 1);
            true
        })
    };
    assert!(!spots(&v), "an unseen start has its own scout");
    v["exploredTerrain"] = json!([{"x":9,"y":10,"cells":"i".repeat(52)}]);
    assert!(spots(&v), "no target left in view");
    v["exploredTerrain"] = json!([{"x":9,"y":10,"cells":"2".repeat(52)}]);
    assert!(spots(&v), "the scout can revisit a charted seat");
    v["units"][1]["occupants"] = json!(1);
    assert!(!spots(&v), "the ferry still has a passenger");
    v["units"][1]["occupants"] = json!(0);
    v["known"] = json!(true);
    assert!(!spots(&v), "a confirmed target releases the scout");
}

#[test]
fn an_exploding_derrick_releases_the_landing_party_before_the_last_shot() {
    let mut v = scene();
    v["frame"] = json!(9_000);
    v["local"] = json!(true);
    v["exploredTerrain"] = json!([{"x":48,"y":10,"cells":"000000000000000"}]);
    v["units"] = json!(
        [("lead", 58), ("left", 57), ("rear", 56)].map(|(id, x)| json!({
            "id":id,"type":"E2","category":"infantry","x":x,"y":10,
            "health":100,"capabilities":["march","attack_march"]
        }))
    );
    v["enemies"] =
        json!([{"id":"well","type":"CAOILD","category":"building","x":60,"y":10,"health":100}]);
    v["actions"] = json!(["lead", "left", "rear"].map(|unit| json!({
        "kind":"attack","unit":unit,"id":format!("fire-{unit}"),"target":"well"
    })));
    let fire = orders(&v, false);
    assert_eq!(fire.len(), 3, "{fire:?}");
    assert!(fire.iter().all(|o| o.starts_with("fire-")), "{fire:?}");
    v["enemies"][0]["health"] = json!(10);
    let retreat = orders(&v, false);
    assert_eq!(retreat.len(), 2, "{retreat:?}");
    assert!(
        retreat
            .iter()
            .all(|o| o.contains(":march:") && o.ends_with(":53:10")),
        "{retreat:?}"
    );
    v["units"].as_array_mut().unwrap().truncate(1);
    assert_eq!(orders(&v, false), ["fire-lead"]);
}

#[test]
fn an_uncharted_flank_needs_a_submarine_only_when_no_ferry_is_free() {
    let mut v = scene();
    v["frame"] = json!(18_000);
    v["units"] = json!([vessel("d", "DRED", 37), vessel("s", "SUB", 25)]);
    v["exploredTerrain"] = json!([
        {"x":9,"y":10,"cells":"2".repeat(40)},
        {"x":49,"y":10,"cells":"0".repeat(12)},
        {"x":60,"y":15,"cells":"2"}
    ]);
    let route = |v: &Value| {
        orders(v, false)
            .into_iter()
            .find(|o| o.contains(":march:s:"))
    };
    assert_eq!(route(&v).as_deref(), Some("r:300:march:s:60:15"));
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(vessel("f", "SAPC", 31));
    v["units"][2]["occupants"] = json!(0);
    assert_eq!(route(&v).as_deref(), Some("r:300:march:s:48:10"));
    v["units"][2]["occupants"] = json!(1);
    assert_eq!(route(&v).as_deref(), Some("r:300:march:s:60:15"));
    v["enemies"] = json!([vessel("sub", "SUB", 31)]);
    v["actions"] = json!([{"id":"cover","kind":"attack","unit":"s","target":"sub"}]);
    assert!(orders(&v, false).iter().any(|o| o == "cover"));
    assert!(route(&v).is_none());
}

#[test]
fn surviving_soldiers_search_only_their_own_walkable_shore() {
    let mut v = scene();
    v["frame"] = json!(16_000);
    v["local"] = json!(true);
    v["units"] = json!([("a", 48), ("b", 49), ("c", 60)].map(|(id, x)| json!({
        "id":id,"type":"E2","category":"infantry","x":x,"y":10,
        "health":100,"capabilities":["march","attack_march"]
    })));
    v["exploredTerrain"] = json!([{"x":48,"y":10,"cells":"0000002222000"}]);
    let search = orders(&v, false);
    assert_eq!(search.len(), 2, "{search:?}");
    assert!(search.iter().all(|o| o.ends_with(":53:10")), "{search:?}");
    assert!(orders(&v, true).is_empty());
    v["units"].as_array_mut().unwrap().truncate(1);
    v["units"][0]["moving"] = json!(true);
    assert!(orders(&v, false).is_empty());
    v["known"] = json!(true);
    // A remembered building does not license overriding an unknown march.
    assert!(orders(&v, false).is_empty());
    v["units"][0]["moving"] = json!(false);
    v["exploredTerrain"][0]["cells"] = json!("0000000000000");
    assert!(orders(&v, false).iter().any(|o| o.ends_with(":60:10")));
}

#[test]
fn fresh_targets_outrank_stale_foundations_and_old_salvos_end() {
    let mut v = scene();
    v["units"] = json!([vessel("d", "DRED", 38)]);
    v["known"] = json!(true);
    v["age"] = json!(1_584);
    assert_eq!(orders(&v, false), ["r:300:fire_ground:d:62:12"]);
    v["age"] = json!(1_600);
    assert!(!orders(&v, false).iter().any(|o| o.contains("fire_ground")));
    v["age"] = json!(32);
    v["dock"] = json!(true);
    v["enemies"] = json!([{"id":"port","type":"NAYARD","category":"building",
        "x":60,"y":10,"health":100}]);
    v["actions"] = json!([{"id":"hit","kind":"attack","unit":"d","target":"port"}]);
    assert_eq!(orders(&v, false), ["hit"]);
}

#[test]
fn robot_pressure_keeps_a_pair_of_torpedoes_by_the_launch_slip() {
    let mut v = scene();
    v["players"][1]["country"] = json!("French");
    v["robot"] = json!(true);
    v["units"] = json!([
        vessel("a", "SUB", 17),
        vessel("b", "SUB", 18),
        vessel("c", "SUB", 24),
        vessel("d", "SUB", 25)
    ]);
    let covered = orders(&v, false);
    assert_eq!(covered.len(), 2, "{covered:?}");
    assert!(
        covered
            .iter()
            .all(|o| o.contains("march:c:") || o.contains("march:d:"))
    );
    v["robot"] = json!(false);
    assert_eq!(orders(&v, false).len(), 4);
}

#[test]
fn a_patrol_uses_the_other_live_offer_when_the_closest_swimmer_is_not_targetable() {
    let mut v = scene();
    v["units"] = json!([vessel("h", "HYD", 10)]);
    v["enemies"] = json!([
        {"id":"a","type":"GHOST","category":"infantry","x":12,"y":10,"health":100},
        {"id":"b","type":"GHOST","category":"infantry","x":14,"y":10,"health":100}
    ]);
    let attack =
        |id: &str| json!({"kind":"attack","unit":"h","target":id,"id":format!("hit-{id}")});
    v["actions"] = json!([attack("b")]);
    assert_eq!(orders(&v, false), ["hit-b"]);
    assert!(orders(&v, true).is_empty());
    v["actions"] = json!([attack("b"), attack("a")]);
    assert_eq!(orders(&v, false), ["hit-a"]);
    v["enemies"][0]["health"] = json!(0);
    assert_eq!(orders(&v, false), ["hit-b"]);
    v["enemies"][1]["x"] = json!(45);
    assert!(orders(&v, false).iter().all(|o| !o.starts_with("hit-")));
}

#[test]
fn a_home_submarine_can_fire_at_a_ferry_when_its_first_choice_is_unavailable() {
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 11)]);
    v["enemies"] = json!([vessel("first", "SUB", 14), vessel("boat", "SAPC", 15)]);
    let shot = |id: &str| json!({"id":format!("fire-{id}"),"kind":"attack","unit":"s","target":id});
    v["actions"] = json!([shot("boat")]);
    assert_eq!(orders(&v, false), ["fire-boat"]);
    v["actions"] = json!([shot("boat"), shot("first")]);
    assert_eq!(orders(&v, false), ["fire-first"]);
    v["actions"] = json!([shot("boat")]);
    for (x, occupants) in [(15, 0), (19, 2)] {
        v["enemies"][1]["x"] = json!(x);
        v["enemies"][1]["occupants"] = json!(occupants);
        assert!(!orders(&v, false).iter().any(|o| o == "fire-boat"), "x={x}");
    }
}

#[test]
fn a_missing_sentry_offer_does_not_silence_the_home_barracks_during_a_landing() {
    let mut v = scene();
    v["players"][1]["country"] = json!("French");
    v["enemies"] =
        json!([{"id":"invader","type":"E2","category":"infantry","x":7,"y":9,"health":100}]);
    let status = |v: &Value| {
        check(v, &[], |t| {
            let m = Investment::default();
            let report = Assessment::default();
            let jobs = report.requests(t, &m);
            let n = jobs.iter().filter(|(_, code)| code == "E2").count();
            (n, harbour::keeps(t, &m, &report, "E2"))
        })
    };
    assert_eq!(status(&v), (0, false), "no offer");
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"train","kind":"produce","category":"infantry","type":"E2"}));
    assert_eq!(status(&v), (1, true), "the naval patrol has no land shot");
    assert!(!check(&v, &["--ablate", "beach-watch"], |t| {
        super::procurement(t, 0, &Assessment::default()).keeps("E2")
    }));
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"laser","kind":"produce","category":"defense","type":"NALASR"}));
    assert_eq!(
        status(&v),
        (0, false),
        "a working sentry request still has precedence"
    );
    v["actions"].as_array_mut().unwrap().pop();
    v["production"] = json!([{"category":"infantry","state":"queued","type":"E2","queued":1}]);
    assert_eq!(status(&v), (0, true), "the next man is already in line");
    v["production"] = json!([]);
    v["buildings"][3]["x"] = json!(70);
    assert_eq!(status(&v), (0, false), "only an overseas exit");
    v["buildings"][3]["x"] = json!(8);
    v["enemies"][0]["x"] = json!(65);
    assert_eq!(status(&v), (0, false), "the invader is gone");
    v["enemies"][0]["x"] = json!(7);
    assert_eq!(status(&v), (1, true), "another landing");
}

#[test]
fn a_ship_reserved_before_the_patrol_cannot_be_taken_by_the_pack() {
    use crate::fronts::{Assignment, Role};
    let mut v = scene();
    v["units"] = json!([vessel("s", "SUB", 12)]);
    v["units"][0]["category"] = json!("naval");
    v["enemies"] = json!([vessel("boat", "SAPC", 15)]);
    v["actions"] = json!([{"id":"fire","kind":"attack","unit":"s","target":"boat"}]);
    let run = |taken| {
        check(&v, &[], |t| {
            let mut a = Activity::default();
            let id = t.ids.id(t.w.units[0]);
            if taken {
                a.assignments
                    .insert(id, Assignment::new(Role::Intercept, Cell(10, 10), 0, 0));
            }
            let mut out = vec![];
            AirSea::default().plan(t, &mut a, &mut out);
            assert_eq!(a.occupied.contains(&id), !taken);
            execute::resolve(t.w, out)
        })
    };
    assert_eq!(run(false), ["fire"]);
    assert!(run(true).is_empty());
    assert_eq!(run(false), ["fire"]);
}
