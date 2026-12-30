use super::*;
use crate::{
    atlas::Field,
    combat::Activity,
    geography::Geography,
    options::{Options, Policy},
    rules::tests::compile_art,
    strategic::Intel,
    tracking::Registry,
};
const INI: &str = "[General]\nBuildSpeed=.7\n[VehicleTypes]\n7=SMCV\n[BuildingTypes]\n3=NAWEAP\n4=NAREFN\n5=NACNST\n6=NAPOWR\n7=NADEPT\n8=GAPILL\n[NACNST]\nCost=3000\n[NAWEAP]\nCost=2000\n[NAREFN]\nCost=2000\nPower=-10\nAdjacent=1\nFreeUnit=HARV\n[NAPOWR]\nCost=600\nAdjacent=3\nPower=150\n[SMCV]\nSpeed=4\nCost=3000\n[NADEPT]\nCost=800\n[HARV]\nSpeed=5\nStorage=40\n[GAPILL]\nBaseNormal=no\nCost=500\nAdjacent=1";
const GOAL: Cell = Cell(26, 22);
fn view() -> Value {
    let buildings=[("NACNST",10,22),("NAWEAP",6,16),("NAREFN",6,26)].iter().enumerate().map(|(i,(s,x,y))|json!({"id":format!("b{i}"),"type":s,"x":x,"y":y,"health":100,"category":"building"})).collect::<Vec<_>>();
    let units=(0..3).map(|i|json!({"id":format!("u{i}"),"type":"HARV","x":5+i,"y":9,"health":100,"category":"vehicle"})).collect::<Vec<_>>();
    let rows = (1..45)
        .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(48)}))
        .collect::<Vec<_>>();
    let ore = (24..29)
        .flat_map(|x| (20..25).map(move |y| json!({"x":x,"y":y,"kind":5})))
        .collect::<Vec<_>>();
    json!({"frame":6400,"tick":400,"rally":[10,22],"buildings":buildings,"units":units,"actions":[{"id":"r","kind":"produce","type":"NAREFN","category":"building"},{"id":"p","kind":"produce","type":"NAPOWR","category":"building"}],"exploredTerrain":rows,"terrain":ore,"enemies":[],"production":[],"neutralBuildings":[],"economy":{"credits":9000,"powerOutput":150,"powerDrain":120}})
}

fn scenario(v: Value, ini: &str, disabled: bool) -> Extension {
    scenario_with(v, ini, disabled, false)
}
fn scenario_with(v: Value, ini: &str, disabled: bool, imminent: bool) -> Extension {
    scenario_art(v, ini, "", disabled, imminent)
}
fn scenario_art(v: Value, ini: &str, art: &str, disabled: bool, imminent: bool) -> Extension {
    let mut book = compile_art(&format!("{INI}\n{ini}"), art);
    book.ore = 25;
    let mut map = Geography::default();
    map.atlas.fields.push(Field {
        pos: GOAL,
        cells: 25,
        gems: 0,
    });
    map.atlas.bales_by_region.insert(GOAL, (500, 0));
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let rows = (1..45).map(|y| [y, 1, 48, 3, 0]).collect::<Vec<_>>();
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    let w = World::read(&v).unwrap();
    map.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let policy = if disabled {
        Options::parse(
            ["--ablate", "extension"]
                .iter()
                .map(std::ffi::OsString::from),
        )
        .unwrap()
        .policy
    } else {
        Policy::default()
    };
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        book: &book,
        map: &map,
        ids: &ids,
        intel: &intel,
        policy,
    };
    let mut prod = Production::default();
    prod.observe(&t);
    let mut inv = Investment::default();
    inv.observe(&t, &mut Activity::default());
    inv.next_field = Some(GOAL);
    inv.extension_gain = 4000;
    inv.imminent = imminent;
    assess(&t, &inv, &prod)
}

#[test]
fn placed_type_adjacent_checks_inclusive_ring_not_origin() {
    let provider = Rect {
        at: Cell(8, 10),
        size: (3, 2),
    };
    let placed = |x, y| Rect {
        at: Cell(x, y),
        size: (2, 4),
    };
    assert!(provider.ring(placed(13, 14), 2));
    assert!(!provider.ring(placed(13, 14), 1));
    assert!(provider.ring(placed(6, 8), 0));
    assert!(!provider.ring(placed(7, 8), 0));
    assert!(!provider.ring(placed(6, 8), -1));
    assert!(provider.ring(placed(6, 8), 3));
}

#[test]
fn short_productive_link_vs_mcv_and_actual_refinery() {
    let x = scenario(view(), "", false);
    assert_eq!(x.request, Some((220, "NAPOWR")), "{}", x.diagnostic());
    assert!(x.prefer_chain && x.trials <= 2048);
    assert_eq!(x.path.len(), 2);
    assert!(x.gain > 0);
    let mut with = view();
    with["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","category":"building","type":"NAPOWR","x":14,"y":22,"health":100}));
    let y = scenario(with, "", false);
    assert_eq!(y.request, Some((219, "NAREFN")), "{}", y.diagnostic());
    let z = scenario(view(), "[NAREFN]\nAdjacent=7", false);
    assert_eq!(z.request, Some((219, "NAREFN")));
}

#[test]
fn a_paid_link_is_reused_before_and_during_placement_but_the_dock_is_never_invented() {
    for stage in [
        "building",
        "ready",
        "ready-only",
        "lost",
        "poor",
        "distracted",
    ] {
        let mut v = view();
        v["production"] = json!([{"category":"building","type":"NAPOWR",
                              "progress":if stage == "building" { 55 } else { 100 },
                              "state":if stage == "building" { "building" } else { "ready" }}]);
        v["actions"] = json!([]);
        if stage != "ready-only" {
            v["actions"].as_array_mut().unwrap().push(json!({
                "id":"r","kind":"produce","type":"NAREFN","category":"building"
            }));
        }
        if stage != "building" {
            for x in if stage == "lost" {
                vec![11]
            } else {
                vec![11, 14]
            } {
                v["actions"].as_array_mut().unwrap().push(json!({
                    "id":format!("p{x}"),"kind":"place","type":"NAPOWR",
                    "category":"building","x":x,"y":22
                }));
            }
        }
        if stage == "poor" {
            v["economy"]["credits"] = 500.into();
        }
        if stage == "distracted" {
            v["enemies"] = json!([{"id":"enemy","owner":"red","type":"APOC",
                                      "category":"vehicle","x":23,"y":22,"health":100}]);
        }
        let x = scenario(v, "", false);
        let detail = x.diagnostic();
        assert!(x.trials <= 2048, "{stage} {detail}");
        if matches!(stage, "lost" | "poor" | "distracted") {
            assert!(!x.prefer_chain && x.request.is_none(), "{stage} {detail}");
            continue;
        }
        assert_eq!(x.path.len(), 2, "{stage} {detail}");
        assert_eq!(x.path[0].0, "NAPOWR");
        assert_eq!(x.path[1].0, "NAREFN");
        assert_eq!(x.credit, x.spend, "{stage} {detail}");
        if stage != "building" {
            assert_eq!(x.path[0].1, Cell(14, 22), "{stage} {detail}");
            assert!(x.bias("NAPOWR", Cell(14, 22)) < 0);
        } else {
            assert_eq!(x.bias("NAPOWR", x.path[0].1), 0);
        }
        assert_eq!(x.bias("NAREFN", x.path[1].1), 0);
        assert_eq!(
            x.request,
            (stage != "ready-only").then_some((219, "NAREFN")),
            "{stage} {detail}"
        );
    }
}

#[test]
fn an_unplanned_link_cannot_displace_a_cheaper_or_faster_move() {
    for (quote, mobile) in [
        (None, false),
        (Some((150, 1000)), true),
        (Some((800, 400)), true),
        (Some((900, 1400)), false),
    ] {
        let x = Extension {
            mobile: Some((650, 1600)),
            relocation: quote,
            ..Default::default()
        };
        assert_eq!(x.beaten(150, 400), mobile, "{quote:?}");
        assert!(!x.beaten(0, 0), "{quote:?}");
    }
}

#[test]
fn a_paid_power_plant_connects_the_exact_dock_only_with_both_harvest_offers() {
    let ini = "[NAREFN]\nRefinery=yes\nNumberOfDocks=1\nDockUnload=yes\n[HARV]\nHarvester=yes\nDock=NAREFN\n";
    let art = "[NAREFN]\nFoundation=2x1\n";
    for case in ["complete", "lost", "loaded", "no dock", "threat", "clear"] {
        let mut v = view();
        v["units"][0] = json!({"id":"worker","type":"HARV","x":12,"y":18,
            "category":"vehicle","health":100,"cargo":if case == "loaded" { 40 } else { 0 }});
        v["production"] =
            json!([{"category":"building","type":"NAPOWR","state":"ready","progress":100}]);
        v["actions"] = json!([
            {"id":"here","type":"NAPOWR","category":"building","kind":"place","x":14,"y":22},
            {"id":"next","type":"NAREFN","category":"building","kind":"produce"},
            {"id":"first","unit":"worker","kind":"harvest","x":17,"y":21},
            {"id":"second","unit":"worker","kind":"harvest","x":16,"y":21}
        ]);
        for x in [16, 17] {
            for y in 20..=24 {
                if case != "clear" || y != 21 {
                    v["terrain"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"x":x,"y":y,"kind":5}));
                }
            }
        }
        if case == "lost" {
            v["actions"].as_array_mut().unwrap().pop();
        }
        if case == "no dock" {
            v["buildings"].as_array_mut().unwrap().pop();
        }
        let x = scenario_art(v, ini, art, false, case == "threat");
        assert!(x.trials <= 2048);
        if matches!(case, "complete" | "clear") {
            assert_eq!(
                x.path,
                [("NAPOWR", Cell(14, 22)), ("NAREFN", Cell(16, 21))],
                "{case} {}",
                x.diagnostic()
            );
            assert_eq!(x.request, Some((219, "NAREFN")));
            assert_eq!(x.prefer_chain, case == "clear");
            assert_eq!(x.obstacles.len(), if case == "clear" { 0 } else { 2 });
        } else {
            assert!(
                x.path.is_empty() && x.request.is_none(),
                "{case} {}",
                x.diagnostic()
            );
        }
    }
}

#[test]
fn no_unaffordable_filler_or_unseen_ore() {
    assert!(
        scenario(view(), "[NAPOWR]\nBaseNormal=no", false)
            .request
            .is_none()
    );
    assert!(scenario(view(), "", true).request.is_none());
    for (field, value) in [("credits", 800), ("powerOutput", 0)] {
        let mut v = view();
        v["economy"][field] = json!(value);
        assert!(scenario(v, "", false).request.is_none());
    }
    let mut fog = view();
    fog["terrain"] = json!([]);
    fog["exploredTerrain"] = json!([]);
    assert!(scenario(fog, "", false).request.is_none());
    let mut mcv = view();
    mcv["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"m","category":"vehicle","type":"SMCV","x":15,"y":22}));
    assert!(scenario(mcv, "", false).request.is_none());
}

#[test]
fn placements_never_create_commands_and_reject_blocked_or_nonlink() {
    let mut v = view();
    v["actions"] =
        json!([{"id":"p","kind":"place","type":"NAPOWR","category":"building","x":14,"y":22}]);
    let x = scenario(v.clone(), "", false);
    assert!(x.request.is_none());
    assert!(x.bias("NAPOWR", Cell(14, 22)) < 0, "{}", x.diagnostic());
    assert_eq!(x.bias("NAPOWR", Cell(13, 22)), 0);
    let z = scenario(v.clone(), "[NAPOWR]\nBaseNormal=no", false);
    assert!(z.picks.is_empty());
    v["units"][0]["x"] = json!(14);
    v["units"][0]["y"] = json!(22);
    assert!(scenario(v, "", false).picks.is_empty());
}

#[test]
fn guard_tower_is_an_endpoint_not_a_provider() {
    let mut v = view();
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"new","category":"building","type":"GAPILL","x":14,"y":22,"health":100}));
    let no = scenario(v.clone(), "", false);
    assert_ne!(no.reason, "direct", "{}", no.diagnostic());
    let yes = scenario(v.clone(), "[GAPILL]\nBaseNormal=yes", false);
    assert_eq!(yes.reason, "direct", "{}", yes.diagnostic());
    let negative = scenario(v.clone(), "[NAREFN]\nAdjacent=-1", false);
    assert!(negative.request.is_none());
    v["actions"] =
        json!([{"id":"q","kind":"place","type":"GAPILL","category":"defense","x":17,"y":22}]);
    let endpoint = scenario(v, "[GAPILL]\nAdjacent=6", false);
    assert!(
        endpoint.bias("GAPILL", Cell(17, 22)) < 0,
        "{}",
        endpoint.diagnostic()
    );
    assert!(!endpoint.prefer_chain);
}

#[test]
fn threat_does_not_freeze_a_surplus_forward_dock() {
    let x = scenario_with(view(), "", false, true);
    assert_eq!(x.request, Some((220, "NAPOWR")), "{}", x.diagnostic());
}

#[test]
fn guard_factory_and_predictive_economy_gates() {
    let mut v = view();
    v["actions"] =
        json!([{"id":"q","kind":"place","type":"NAPOWR","category":"building","x":12,"y":23}]);
    v["buildings"][1]["x"] = json!(12);
    v["buildings"][1]["y"] = json!(22);
    assert!(scenario(v, "", false).picks.is_empty());
    assert!(better_mobile(Some((0, 1000)), 200, 240));
    assert!(better_mobile(Some((2000, 240)), 200, 240));
    assert!(!better_mobile(Some((2000, 250)), 200, 240));
    assert!(!value::affordable(5000, 3100, 600, 2000));
}

#[test]
fn vehicles_need_the_eastern_side_of_the_factory() {
    let r = geometry::Rect {
        at: Cell(10, 10),
        size: (5, 3),
    };
    let east = r.gateway("NAWEAP", true);
    assert_eq!(east, [Cell(15, 10), Cell(15, 11), Cell(15, 12)]);
    // Barracks and the frozen layout keep the side below the footprint.
    assert!(r.gateway("NAHAND", true).iter().all(|p| p.1 == 13));
    assert!(r.gateway("NAWEAP", false).iter().all(|p| p.1 == 13));
}
