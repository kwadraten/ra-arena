use super::*;
use crate::{
    geography::Geography, options::Options, rules::tests::compile_art, strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

const RULES: &str = "
[BuildingTypes]
901=NACNST
902=NAREFN
903=GAREFN
904=YAREFN
905=CIV
[VehicleTypes]
4=CMIN
[CIV]
Strength=300
[NACNST]
ConstructionYard=yes
[NAREFN]
DockUnload=yes
NumberOfDocks=1
FreeUnit=HARV
[GAREFN]
DockUnload=yes
NumberOfDocks=1
FreeUnit=CMIN
[YAREFN]
DockUnload=yes
NumberOfDocks=1
FreeUnit=HARV
[HARV]
Armor=heavy
Strength=600
Speed=4
Storage=20
Harvester=yes
Dock=NAREFN,GAREFN,YAREFN
[CMIN]
Armor=medium
Strength=600
Speed=4
Storage=20
Harvester=yes
Dock=GAREFN,NAREFN
Teleporter=yes
[APOC]
Speed=8
[Riparius]
Value=25
[Cruentus]
Value=50
";

const ART: &str = "
[NACNST]
Foundation=4x4
[NAREFN]
Foundation=4x3
[GAREFN]
Foundation=4x3
[YAREFN]
Foundation=2x2
[CIV]
Foundation=1x3
";

fn scene(code: &str, sites: &[Cell], terrain: Value) -> Value {
    let offers = sites.iter().enumerate().map(|(i, p)| json!({
        "kind":"place", "type":code, "category":"building", "x":p.0,"y":p.1,"id":format!("spot{i}")
    })).collect::<Vec<_>>();
    let rows = (0..48)
        .map(|y| json!({"x":0,"y":y,"cells":"g".repeat(48)}))
        .collect::<Vec<_>>();
    json!({"tick":64,"frame":1024,"rally":[5,5],"units":[],
        "buildings":[{"id":"yard","type":"NACNST","category":"building","x":4,"y":4}],
        "enemies":[],"terrain":terrain,"exploredTerrain":rows,"production":[],
        "neutralBuildings":[],"actions":offers,
        "economy":{"credits":2400,"powerOutput":400,"powerDrain":100}})
}

fn draw<T>(v: &Value, active: bool, inspect: impl FnOnce(&Turn, &Plan) -> T) -> T {
    using_rules(v, active, RULES, inspect)
}

fn using_rules<T>(
    v: &Value,
    active: bool,
    rules: &str,
    inspect: impl FnOnce(&Turn, &Plan) -> T,
) -> T {
    let book = compile_art(rules, ART);
    let w = World::read(v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let policy = if active {
        Default::default()
    } else {
        Options::parse(["--ablate".into(), "dock-lane".into()])
            .unwrap()
            .policy
    };
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        intel: &intel,
        map: &map,
        policy,
    };
    inspect(&t, &Plan::draw(&t, &Investment::default()))
}

fn cost(v: &Value, code: &str, at: Cell) -> i32 {
    draw(v, true, |_, plan| plan.freight.cost(code, at).unwrap())
}

const WEST: Cell = Cell(14, 19);
const EAST: Cell = Cell(24, 19);

#[test]
fn a_rearward_load_must_go_round_the_foundation_without_cutting_a_corner() {
    let v = scene(
        "NAREFN",
        &[WEST, EAST],
        json!([{"x":22,"y":20,"kind":5,"ore":1000,"gems":true}]),
    );
    draw(&v, true, |t, plan| {
        // Both pads are five cells from ore. Outward is four plain steps
        // then one ore step. Returning west uses the diagonal shoulder,
        // six plain steps, another diagonal and an ore step.
        let quote = |p| plan.freight.cost("NAREFN", p).unwrap();
        assert_eq!(quote(WEST), (4 * 10 + 15) * 9);
        assert_eq!(quote(EAST), (6 * 10 + 2 * 14 + 15) * 9);
        assert!(plan.cost(t, "NAREFN", WEST) < plan.cost(t, "NAREFN", EAST));
        let d = Dock::new(t, "NAREFN", EAST).unwrap();
        let grid = Tracks::draw(t, d.exit, &plan.taken, BTreeMap::from([(Cell(22, 20), 0)]));
        assert!(matches!(grid.route(d, &mut 1), Route::Unknown));
        let Route::Arrived(trip) = grid.route(d, &mut 128) else {
            panic!("route lost")
        };
        assert!(!trip.lane.iter().any(|p| d.covers(*p)));
    });
    draw(&v, false, |_, plan| assert!(plan.freight.prices.is_empty()));
}

#[test]
fn occupancy_and_missing_evidence_recover_on_the_next_survey() {
    let ore = json!([{"x":22,"y":20,"kind":5,"ore":1000,"gems":true}]);
    let v = scene("NAREFN", &[WEST], ore.clone());
    let open = cost(&v, "NAREFN", WEST);
    let mut shut = v.clone();
    shut["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":18,"y":20,"kind":3}));
    let sides = cost(&shut, "NAREFN", WEST);
    assert_eq!(sides, 63 * 9 + 45);
    assert!(sides > open);
    shut["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":18,"y":19,"kind":3}));
    let single = cost(&shut, "NAREFN", WEST);
    assert_eq!(single, 63 * 9 + 90);
    shut["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":18,"y":21,"kind":3}));
    assert!(cost(&shut, "NAREFN", WEST) > open + 3000);
    let mut blind = v.clone();
    blind["exploredTerrain"] = json!([]);
    for case in [
        blind,
        scene("YAREFN", &[WEST], ore),
        scene("NAREFN", &[WEST], json!([])),
    ] {
        draw(&case, true, |_, plan| {
            assert!(plan.freight.prices.is_empty(), "{:?}", case["actions"])
        });
    }
    assert_eq!(cost(&v, "NAREFN", WEST), open);
}

#[test]
fn the_reserved_lane_bends_around_a_neutral_building_and_reopens() {
    let mut v = scene(
        "NAREFN",
        &[],
        json!([{"x":24,"y":20,"kind":5,"ore":1000,"gems":true}]),
    );
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"old","type":"NAREFN","category":"building","x":14,"y":19}));
    for blocked in [false, true, false] {
        v["neutralBuildings"] = if blocked {
            json!([{"id":"house","type":"CIV","category":"building","x":20,"y":19}])
        } else {
            json!([])
        };
        draw(&v, true, |t, plan| {
            if blocked {
                let house = t.w.targets["house"];
                assert_eq!(t.book.profile(house).footprint, (1, 3));
            }
            let lane = &plan.freight.lanes[&WEST];
            assert_eq!(lane[0].0, 18);
            assert_eq!((lane[0].1 - 20).abs(), i32::from(blocked));
            assert_eq!(lane.contains(&Cell(20, 20)), !blocked, "{blocked} {lane:?}");
            if blocked {
                let detour = lane.iter().find(|p| p.0 == 20).unwrap();
                assert!((detour.1 - 20).abs() >= 2, "{lane:?}");
                assert_eq!(plan.traffic.get(detour), Some(&220));
            }
        });
    }
}

#[test]
fn a_passing_bay_matters_more_with_loaded_trucks_and_two_way_traffic() {
    let mut pressure = vec![];
    for code in ["NAREFN", "GAREFN"] {
        let mut v = scene(
            code,
            &[WEST],
            json!([
                {"x":22,"y":20,"kind":5,"ore":1000,"gems":true},
                {"x":18,"y":19,"kind":3},{"x":18,"y":21,"kind":3}
            ]),
        );
        let clear = cost(&v, code, WEST);
        v["units"] = json!([
            {"id":"one","category":"vehicle","type":"HARV","x":19,"y":19,"cargo":20},
            {"id":"two","category":"vehicle","type":"HARV","x":19,"y":21,"cargo":0}
        ]);
        let busy = cost(&v, code, WEST);
        assert!(busy > clear, "{code} {busy} {clear}");
        pressure.push(busy - clear);
        v["units"][0]["x"] = 18.into();
        v["units"][0]["y"] = 20.into();
        assert!(cost(&v, code, WEST) > busy, "{code} occupied throat");
        v["units"] = json!([]);
        assert_eq!(cost(&v, code, WEST), clear, "{code} cleared");
    }
    assert!(pressure[0] > pressure[1], "{pressure:?}");
}

#[test]
fn a_thin_gem_fringe_or_an_early_interceptor_can_reverse_the_preference() {
    let sites = [Cell(14, 11), Cell(14, 31)];
    let mut v = scene(
        "NAREFN",
        &sites,
        json!([
            {"x":22,"y":12,"kind":5,"ore":1000,"gems":true},
            {"x":22,"y":32,"kind":5,"ore":500,"gems":false}
        ]),
    );
    for (gems, attacker, prefer) in [
        (1000, false, 0),
        (50, false, 1),
        (1000, true, 1),
        (1000, false, 0),
    ] {
        v["terrain"][0]["ore"] = gems.into();
        v["enemies"] = if attacker {
            json!([{"id":"foe","type":"APOC","category":"vehicle","owner":"other","health":100,"x":31,"y":12}])
        } else {
            json!([])
        };
        draw(&v, true, |_, plan| {
            let costs = sites.map(|p| plan.freight.cost("NAREFN", p).unwrap());
            assert!(
                costs[prefer] < costs[1 - prefer],
                "{gems} {attacker} {costs:?}"
            );
        });
    }
}

#[test]
fn only_observed_depletion_removes_a_listed_target_and_a_live_sample_restores_it() {
    let mut market = Investment::default();
    let mut map = Geography::default();
    let pos = Cell(22, 20);
    map.atlas.deposits.push(pos);
    map.atlas.fields.push(crate::atlas::Field {
        pos,
        cells: 4,
        gems: 2,
    });
    let empty = Value::Array(
        (18..=26)
            .flat_map(|x| (16..=24).map(move |y| json!({"x":x,"y":y,"kind":0})))
            .collect(),
    );
    let restored = json!([{"x":23,"y":20,"kind":5,"ore":1000,"gems":true}]);
    for (frame, terrain, expected) in [
        (1024, json!([]), true),
        (1152, empty.clone(), true),
        (1280, empty, false),
        (1408, json!([]), false),
        // A new direct sample arrives before the next reserve update.
        (1424, restored, true),
    ] {
        let mut v = scene("NAREFN", &[WEST], terrain);
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        draw(&v, true, |turn, _| {
            map.update(turn.w);
            let t = Turn { map: &map, ..*turn };
            market.observe(&t, &mut crate::combat::Activity::default());
            let plan = Plan::draw(&t, &market);
            assert_eq!(plan.haul.at(pos).is_some(), expected, "f{frame}");
            // One empty scan isn't proof the field is exhausted, but its
            // bare centre no longer supports a measured truck route.
            assert_eq!(
                plan.freight.cost("NAREFN", WEST).is_some(),
                expected && frame != 1152,
                "f{frame}"
            );
        });
    }
}

fn opening(code: &str) -> Value {
    let mut v = scene(
        code,
        &[WEST],
        json!([{"x":22,"y":20,"kind":5,"ore":1000,"gems":true}]),
    );
    for (x, y) in [(13, 18), (13, 20), (14, 18), (15, 18), (13, 19)] {
        v["terrain"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":x,"y":y,"kind":0,"ore":0}));
    }
    v
}

const PRICES: &str = "
[NAREFN]
Cost=2000
[GAREFN]
Cost=2000
[HARV]
Cost=1400
[CMIN]
Cost=1400
";

fn priced(v: &Value, code: &str, prices: &str) -> i32 {
    using_rules(v, true, &format!("{RULES}{prices}"), |_, plan| {
        plan.freight.cost(code, WEST).unwrap()
    })
}

#[test]
fn first_trip_counts_once_without_booking_the_new_worker() {
    // The cheapest first-ring approach starts just above the foundation:
    // four plain steps, two diagonals and ore (83). The recurring trip
    // costs 55. Only the first of two or four driven legs bears this gap.
    for (code, worker, legs) in [("GAREFN", "CMIN", 2), ("NAREFN", "HARV", 4)] {
        let mut v = opening(code);
        assert_eq!(cost(&v, code, WEST), 55 * 9, "unknown costs");
        let first = (55 + (83 - 55) / legs) * 9;
        assert_eq!(priced(&v, code, PRICES), first);
        let discounted = format!("{PRICES}\n[NACNST]\nUnitsCostBonus=50%");
        assert_eq!(priced(&v, code, &discounted), 55 * 9);
        v["units"] =
            json!([{"id":"live","x":41,"y":41,"type":worker,"category":"vehicle","cargo":0}]);
        assert_eq!(priced(&v, code, PRICES), 55 * 9, "existing truck");
        v["units"] = json!([{"id":"passing","x":15,"y":18,"type":"APOC","category":"vehicle"}]);
        assert_eq!(priced(&v, code, PRICES), 55 * 9, "moving origin");
        v["units"] = json!([]);
        let sample = v["terrain"].as_array_mut().unwrap().pop().unwrap();
        assert_eq!(priced(&v, code, PRICES), 55 * 9, "missing sample");
        v["terrain"].as_array_mut().unwrap().push(sample);
        assert_eq!(priced(&v, code, PRICES), first, "recovered");
    }
}

#[test]
fn a_short_first_route_cannot_fund_a_discount_or_take_another_search_budget() {
    let v = opening("NAREFN");
    draw(&v, true, |t, plan| {
        let d = Dock::new(t, "NAREFN", WEST).unwrap();
        let mut grid = Tracks::draw(t, d.exit, &plan.taken, BTreeMap::from([(Cell(22, 20), 0)]));
        grid.inspect_launch(t);
        let mut budget = 5;
        let Route::Arrived(trip) = grid.route(d, &mut budget) else {
            panic!("no recurring path");
        };
        assert_eq!(budget, 0);
        assert_eq!(grid.launch(d, &trip, &mut budget), None);
        assert_eq!(budget, 0);
        assert_eq!(grid.launch(d, &trip, &mut 128), Some(28));
    });
    let mut rear = opening("GAREFN");
    rear["terrain"][0]["x"] = 11.into();
    assert_eq!(priced(&rear, "GAREFN", PRICES), cost(&rear, "GAREFN", WEST));
}

#[test]
fn deployed_and_queued_crew_mines_keep_their_existing_fallback() {
    let mut v = opening("YAREFN");
    v["production"] =
        json!([{"category":"building","type":"YAREFN","state":"ready","progress":100}]);
    v["buildings"].as_array_mut().unwrap().push(json!(
        {"id":"crew","type":"YAREFN","category":"building","x":28,"y":24}));
    let rate = |active| {
        draw(&v, active, |t, plan| {
            assert!(plan.freight.prices.is_empty() && plan.freight.lanes.is_empty());
            (plan.cost(t, "YAREFN", WEST), plan.traffic.clone())
        })
    };
    assert_eq!(rate(true), rate(false));
}
