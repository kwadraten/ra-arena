use super::*;
use crate::{
    Bot,
    combat::{Activity, Report},
    construction::Construction,
    execute,
    geography::Geography,
    rules::{Book, tests::compile_art},
    strategic::Intel,
    tracking::Registry,
};
use serde_json::json;

fn book() -> Book {
    compile_art(
        "[BuildingTypes]\n3=GACNST\n4=GEN\n5=CANNON\n6=HALL\n7=FENCE\n\
         [GACNST]\nFactory=BuildingType\nConstructionYard=yes\nStrength=1000\n\
         [GEN]\nPower=100\nStrength=1000\nArmor=wood\nAdjacent=0\n\
         [CANNON]\nPrimary=Gun\nPower=-50\nPowered=yes\nStrength=500\nAdjacent=2\n\
         [HALL]\nPower=-50\nStrength=1000\nAdjacent=2\n[FENCE]\nBaseNormal=no\nStrength=500",
        "[GACNST]\nFoundation=4x4\n[GEN]\nFoundation=2x2\n[HALL]\nFoundation=2x2",
    )
}

fn scene(surplus: i32) -> Value {
    json!({"tick":12,"frame":192,"rally":[3,4],"maxOrdersPerStep":4,
        "economy":{"credits":2000,"powerOutput":100+surplus,"powerDrain":100},
        "units":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],
        "buildings":[{"id":"home","category":"building","type":"GACNST","health":100,"x":2,"y":3},
            {"id":"plant","category":"building","type":"GEN","health":20,"x":9,"y":4}],
        "enemies":[{"id":"tank","category":"vehicle","type":"APOC","health":100,"x":12,"y":4,"owner":"red"}],
        "production":[{"category":"defense","type":"CANNON","state":"ready","progress":100}],
        "actions":[{"id":"gun","kind":"place","category":"defense","type":"CANNON","x":7,"y":4},
            {"id":"sell","kind":"sell","unit":"plant"}]})
}

fn hall(v: &mut Value, x: i32) {
    v["production"][0] =
        json!({"category":"building","type":"HALL","state":"ready","progress":100});
    v["actions"][0] =
        json!({"id":"new","kind":"place","category":"building","type":"HALL","x":x,"y":4});
}

#[test]
fn a_yard_sold_just_before_the_head_is_ready_cannot_deliver_it() {
    for sent in [false, true] {
        let mut bot = Bot {
            book: book(),
            ..Default::default()
        };
        let mut v = scene(100);
        v["buildings"][0]["health"] = 20.into();
        v["buildings"][1]["health"] = 100.into();
        v["production"] =
            json!([{"category":"building","type":"HALL","state":"building","progress":98}]);
        v["actions"] = json!([{"id":"retire","kind":"sell","unit":"home"}]);
        v["maxOrdersPerStep"] = u32::from(sent).into();
        let sale = bot.decide(&v).unwrap();
        assert_eq!(sale.iter().any(|id| id == "retire"), sent, "{v}");
        v["maxOrdersPerStep"] = 1.into();
        v["tick"] = 13.into();
        v["frame"] = 208.into();
        v["buildings"][0]["id"] = "newAlias".into();
        // The stock host reports these flags during reverse construction
        // and provides no mission field on the building.
        v["buildings"][0]["online"] = true.into();
        v["buildings"][0]["underConstruction"] = true.into();
        hall(&mut v, 7);
        let placed = bot.decide(&v).unwrap();
        assert_eq!(placed.is_empty(), sent, "{v}");
        if !sent {
            assert_eq!(placed, ["new"]);
        }
        // Silence in the next view cannot extend a one-decision watch.
        v["tick"] = 14.into();
        v["frame"] = 224.into();
        v["buildings"][0]["underConstruction"] = false.into();
        assert_eq!(bot.decide(&v).unwrap(), ["new"], "sent={sent}");
    }
}

#[test]
fn the_ordinary_queue_can_switch_to_a_second_yard_and_back() {
    let mut v = scene(100);
    v["enemies"] = json!([]);
    v["buildings"][1] =
        json!({"id":"second","category":"building","type":"GACNST","health":100,"x":40,"y":4});
    hall(&mut v, 7);
    v["actions"][1] =
        json!({"id":"remote","kind":"place","category":"building","type":"HALL","x":46,"y":4});
    let mut bot = Bot {
        book: book(),
        ..Default::default()
    };
    // The remote foundation starts three columns beyond the final yard
    // cell (x=43). Both GACNSTs are valid construction factories.
    for (tick, mission, expected) in [
        (12, "Guard", "new"),
        (13, "Selling", "remote"),
        (14, "Guard", "new"),
    ] {
        v["tick"] = tick.into();
        v["frame"] = (16 * tick).into();
        v["buildings"][0]["mission"] = mission.into();
        v["buildings"][0]["underConstruction"] = (mission == "Selling").into();
        assert_eq!(bot.decide(&v).unwrap(), [expected], "{mission}");
    }
}

#[test]
fn a_retiring_anchor_yields_to_an_independent_intercept_without_charging_power_again() {
    for (selling, alternative, expected) in [
        (false, true, "front"),
        (true, true, "gun"),
        (true, false, "front"),
    ] {
        let mut v = scene(50);
        v["buildings"][1]["health"] = 100.into();
        if selling {
            v["buildings"][1]["mission"] = "Selling".into();
        }
        // Both can fire. Only x=7 is also supported by the yard at x=2..5.
        v["actions"]
            .as_array_mut()
            .unwrap()
            .truncate(usize::from(alternative));
        v["actions"].as_array_mut().unwrap().insert(
            0,
            json!({"id":"front","kind":"place","category":"defense",
                "type":"CANNON","x":13,"y":4}),
        );
        let mut bot = Bot {
            book: book(),
            ..Default::default()
        };
        assert_eq!(bot.decide(&v).unwrap(), [expected], "{v}");
    }
}

#[test]
fn a_visible_sale_releases_the_slot_unless_another_yard_can_deliver() {
    for (online, expected) in [(None, "sell"), (Some(false), "sell"), (Some(true), "gun")] {
        let mut v = scene(69);
        v["maxOrdersPerStep"] = 1.into();
        v["buildings"][0]["mission"] = "Selling".into();
        if let Some(online) = online {
            v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"backup","category":"building","type":"GACNST",
                    "health":100,"online":online,"x":40,"y":40}));
        }
        let mut bot = Bot {
            book: book(),
            ..Default::default()
        };
        assert_eq!(bot.decide(&v).unwrap(), [expected], "{v}");
    }
}

#[test]
fn dying_sale_competes_with_the_real_intercept_or_the_ordinary_building() {
    // The gun and the dying sale tie at 252, with the gun listed first.
    // A normal placement at 250 follows the sale. The plant still makes 20.
    for (defense, surplus, expected) in [
        (true, 69, vec!["gun"]),
        (true, 70, vec!["gun", "sell"]),
        (false, 69, vec!["sell"]),
        (false, 70, vec!["sell", "new"]),
    ] {
        let mut v = scene(surplus);
        if !defense {
            hall(&mut v, 7);
        }
        let mut bot = Bot {
            book: book(),
            ..Default::default()
        };
        assert_eq!(bot.decide(&v).unwrap(), expected, "{v}");
    }
}

fn with_view(v: &Value, inspect: impl FnOnce(&Turn)) {
    let book = book();
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        map: &Geography::default(),
        intel: &intel,
        book: &book,
        policy: Default::default(),
    };
    inspect(&t);
}

#[test]
fn a_submitted_fold_expires_on_reoffer_replacement_or_a_clock_gap() {
    for (case, expected) in [
        ("renamed", true),
        ("reoffered", false),
        ("elsewhere", true),
        ("packing", true),
        ("unfinished", false),
        ("replaced", false),
        ("missing", false),
        ("new_site", false),
        ("stale_order", false),
        ("skipped", false),
        ("rewound", false),
        ("limit", true),
        ("expired", false),
    ] {
        let mut c = Construction::default();
        let mut v = scene(100);
        v["actions"] = json!([{"id":"pack","kind":"undeploy","unit":"home"}]);
        if case == "unfinished" {
            v["buildings"][0]["underConstruction"] = true.into();
        }
        let order = if case == "stale_order" { "old" } else { "pack" };
        with_view(&v, |t| c.submitted(t, &Default::default(), &[order.into()]));
        v["tick"] = 13.into();
        v["frame"] = 208.into();
        v["buildings"][0]["id"] = "next".into();
        v["actions"] = json!([]);
        match case {
            "reoffered" | "elsewhere" => {
                let unit = if case == "reoffered" { "next" } else { "plant" };
                v["actions"] = json!([{"id":"fold","kind":"undeploy","unit":unit}]);
            }
            "packing" => v["buildings"][0]["underConstruction"] = true.into(),
            "replaced" => v["buildings"][0]["type"] = "GEN".into(),
            "missing" => v["buildings"] = json!([]),
            "new_site" => v["buildings"][0]["x"] = 1.into(),
            "skipped" => v["tick"] = 14.into(),
            "rewound" => v["frame"] = 176.into(),
            "limit" => v["frame"] = 256.into(),
            "expired" => v["frame"] = 257.into(),
            _ => {}
        }
        with_view(&v, |t| {
            let mut a = Activity::default();
            c.observe(t, &mut a);
            assert_eq!(
                a.deploying.departures.contains(Cell(2, 3)),
                expected,
                "{case}"
            );
            assert!(!a.deploying.departures.contains(Cell(1, 3)), "{case}");
        });
    }
}

// The list order breaks equal priorities, as in the real command resolver.
fn elect(v: &Value, expected: &[&str], conflict: Option<&'static str>) {
    with_view(v, |t| {
        let plan = list(v, "actions")
            .iter()
            .map(|a| (252, Intent::Offered(a)))
            .collect();
        let mut a = Activity::default();
        Construction::default().observe(t, &mut a);
        let mut delivery = Delivery::default();
        let orders = Report::default().resolve_by(t.w, plan, |trial| {
            delivery = Delivery::begin(&a.deploying.departures);
            execute::resolve_if(t.w, trial, |i| delivery.admit(t, i))
        });
        assert_eq!(orders.as_slice(), expected, "{v}");
        assert_eq!(delivery.conflicts, conflict.into_iter().collect(), "{v}");
    });
}

#[test]
fn a_selling_yard_leaves_other_lanes_open_and_cannot_back_up_a_second_exit() {
    let mut v = scene(100);
    v["buildings"][0]["mission"] = "Selling".into();
    v["actions"][1] = json!({"id":"train","kind":"produce","category":"vehicle","type":"APOC"});
    elect(&v, &["train"], Some("placement_factory_departure"));
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"other","type":"GACNST","category":"building","x":40,"y":40,"health":100}),
    );
    v["actions"][1] = json!({"id":"pack","kind":"undeploy","unit":"other"});
    elect(&v, &["gun"], Some("placement_anchor_conflict"));
    v["actions"].as_array_mut().unwrap().swap(0, 1);
    elect(&v, &["pack"], Some("placement_anchor_conflict"));
    v["buildings"][0]["mission"] = "Guard".into();
    elect(&v, &["pack", "gun"], None);
}

#[test]
fn a_rejected_command_consumes_neither_actor_nor_lane_or_order_budget() {
    let mut v = scene(69);
    v["maxOrdersPerStep"] = 2.into();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"fix","kind":"repair","unit":"plant"}));
    let w = World::read(&v).unwrap();
    let plan = list(&v, "actions")
        .iter()
        .map(|a| (252, Intent::Offered(a)))
        .collect();
    assert_eq!(execute::resolve(&w, plan), ["gun", "sell"]);
    elect(&v, &["gun", "fix"], Some("placement_power_conflict"));
    v["actions"].as_array_mut().unwrap().swap(1, 2);
    v["maxOrdersPerStep"] = 4.into();
    elect(&v, &["gun", "fix"], None);
    v["actions"].as_array_mut().unwrap().swap(1, 2);
    v["maxOrdersPerStep"] = 1.into();
    elect(&v, &["gun"], None);
    v["maxOrdersPerStep"] = 0.into();
    elect(&v, &[], None);
    v["maxOrdersPerStep"] = 4.into();
    v["economy"]["powerOutput"] = Value::Null;
    elect(&v, &["gun", "sell"], None);
}

#[test]
fn a_different_ready_item_does_not_spend_the_lane_or_its_power() {
    let mut v = scene(69);
    v["production"][0]["type"] = "FENCE".into();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"wall","kind":"place","type":"FENCE","category":"defense","x":7,"y":4}));
    elect(&v, &["sell", "wall"], Some("placement_queue_conflict"));
    v["production"][0]["type"] = "CANNON".into();
    elect(&v, &["gun"], Some("placement_power_conflict"));
}

#[test]
fn the_pending_plant_is_not_credit_or_a_new_provider() {
    let mut v = scene(69);
    v["production"]
        .as_array_mut()
        .unwrap()
        .push(json!({"category":"building","type":"GEN","state":"ready"}));
    v["actions"].as_array_mut().unwrap().insert(
        0,
        json!({"id":"fresh","kind":"place","category":"building","type":"GEN","x":6,"y":6}),
    );
    elect(&v, &["fresh", "gun"], Some("placement_power_conflict"));
    v["actions"][1]["x"] = 13.into();
    v["actions"][0]["x"] = 10.into();
    v["economy"]["powerOutput"] = 300.into();
    elect(&v, &["fresh", "gun"], Some("placement_anchor_conflict"));
    // A public offer without a known local provider still stands on its own.
    v["actions"][0]["x"] = 30.into();
    v["actions"][1]["x"] = 32.into();
    elect(&v, &["fresh", "gun", "sell"], None);
}

#[test]
fn two_dying_plants_cannot_both_spend_the_last_spare_power() {
    let mut v = scene(39);
    v["production"] = json!([]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"other","category":"building","type":"GEN","health":20,"x":13,"y":6}));
    v["actions"][0] = json!({"id":"otherSale","kind":"sell","unit":"other"});
    elect(&v, &["otherSale"], Some("placement_power_conflict"));
    v["economy"]["powerOutput"] = 140.into();
    elect(&v, &["otherSale", "sell"], None);
    v["economy"]["powerOutput"] = 99.into();
    elect(&v, &["otherSale", "sell"], None);
}

#[test]
fn the_receiving_footprint_uses_its_own_range_and_only_needs_one_live_provider() {
    let mut v = scene(200);
    // GEN occupies x=9..10. The new building allows a gap of three, even
    // though GEN itself only allows one when it is the item being placed.
    hall(&mut v, 13);
    elect(&v, &["new"], Some("placement_anchor_conflict"));
    v["actions"].as_array_mut().unwrap().swap(0, 1);
    elect(&v, &["sell"], Some("placement_anchor_conflict"));
    let other = json!({"id":"other","category":"building","type":"GEN","x":17,"y":4,"health":100});
    v["buildings"].as_array_mut().unwrap().push(other);
    elect(&v, &["sell", "new"], None);
    v["buildings"][2]["underConstruction"] = true.into();
    elect(&v, &["sell"], Some("placement_anchor_conflict"));
    v["buildings"][2]["underConstruction"] = false.into();
    v["buildings"][2]["type"] = "FENCE".into();
    elect(&v, &["sell"], Some("placement_anchor_conflict"));
    v["buildings"][2]["type"] = "GEN".into();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"two","kind":"sell","unit":"other"}));
    elect(&v, &["sell", "new"], Some("placement_anchor_conflict"));
    // A different legal offer on that lane can still use the home yard.
    v["actions"].as_array_mut().unwrap().swap(1, 2);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"back","kind":"place","category":"building","type":"HALL","x":7,"y":4}));
    elect(
        &v,
        &["sell", "two", "back"],
        Some("placement_anchor_conflict"),
    );
}

#[test]
fn a_power_plant_offers_adjacency_but_cannot_replace_the_last_construction_yard() {
    let mut v = scene(100);
    v["actions"][1] = json!({"id":"pack","kind":"undeploy","unit":"home"});
    elect(&v, &["gun"], Some("placement_anchor_conflict"));
    v["actions"].as_array_mut().unwrap().swap(0, 1);
    elect(&v, &["pack"], Some("placement_anchor_conflict"));
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"other","category":"building","type":"GACNST","x":40,"y":40,"health":100}),
    );
    elect(&v, &["pack", "gun"], None);
}

#[test]
fn independent_queues_share_power_and_ground_but_only_the_winning_action_counts() {
    let mut v = scene(100);
    v["production"]
        .as_array_mut()
        .unwrap()
        .push(json!({"category":"building","type":"HALL","state":"ready"}));
    v["actions"][1] =
        json!({"id":"house","kind":"place","category":"building","type":"HALL","x":6,"y":4});
    elect(&v, &["gun"], Some("placement_footprint_conflict"));
    v["actions"][1]["y"] = 6.into();
    elect(&v, &["gun", "house"], None);
    v["economy"]["powerOutput"] = 199.into();
    elect(&v, &["gun"], Some("placement_power_conflict"));
    v["actions"].as_array_mut().unwrap().insert(
        0,
        json!({"id":"drop","kind":"cancel","category":"defense","type":"CANNON"}),
    );
    elect(&v, &["drop", "house"], None);
}
