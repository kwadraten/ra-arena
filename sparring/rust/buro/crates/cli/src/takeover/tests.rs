use super::*;
use crate::{
    execute::resolve, geography::Geography, options::Options, rules::tests::compile_art,
    strategic::Intel, tracking::Registry,
};

const AT: Cell = Cell(40, 10);
fn scene(tick: u32) -> Value {
    json!({"tick":tick,"frame":tick*16,"rally":[3,3],"maxOrdersPerStep":4,
        "economy":{"credits":3000,"powerOutput":250,"powerDrain":100},
        "units":[],"terrain":[],"neutralBuildings":[],
        "buildings":[{"id":"home","category":"building","type":"GACNST","x":3,"y":3,"health":100},
            {"id":"mine","category":"building","type":"NAPOWR","x":40,"y":10,"health":100}],
        "enemies":[{"id":"factory","type":"NAWEAP","category":"building","x":47,"y":11,"health":100,"owner":"red"}],
        "production":[{"category":"defense","type":"GTGCAN","state":"ready"}],
        "actions":[{"id":"put","kind":"place","category":"defense","type":"GTGCAN","x":42,"y":10}]})
}

fn step(m: &mut Manager, v: &Value, flags: &[&str], mut a: Activity) -> (Vec<String>, Activity) {
    // The synthetic $3600 generator has a $1800 refund and $1700 hold value.
    let book = compile_art(
        "[BuildingTypes]\n3=GACNST\n4=NAPOWR\n5=GTGCAN\n6=NAWEAP\n\
        [GACNST]\nConstructionYard=yes\nStrength=1000\nFactory=BuildingType\n\
        [NAPOWR]\nStrength=1000\nCost=3600\nPower=100\nBaseNormal=yes\n\
        [GTGCAN]\nStrength=1000\nCost=2000\nPower=-50\nPowered=yes\nPrimary=Gun\n\
        [Gun]\nRange=8\nMinimumRange=3\n[NAWEAP]\nFactory=UnitType\nArmor=wood\nStrength=1000\nCost=2000",
        "[GTGCAN]\nFoundation=3x3",
    );
    let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    policy.record_economy = true;
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let map = Geography::default();
    let intel = Intel::read(&w, &book, policy);
    let t = Turn {
        w: &w,
        ids: &ids,
        map: &map,
        intel: &intel,
        book: &book,
        policy,
    };
    let mut plan = list(v, "actions")
        .iter()
        .filter(|x| matches!(text(x, "id"), "take" | "raid"))
        .map(|o| (254, Intent::Offered(o)))
        .collect();
    m.plan(&t, &mut a, &mut plan);
    let orders = resolve(&w, plan);
    m.submitted(&t, &orders, &mut a);
    (orders, a)
}

fn attempt(limit: u32) -> Manager {
    let mut m = Manager::default();
    let mut v = scene(0);
    let mut b = v["buildings"].as_array_mut().unwrap().pop().unwrap();
    b["id"] = "rival".into();
    v["enemies"] = json!([b]);
    v["units"] = json!([{"id":"eng","category":"infantry","type":"I","x":39,"y":10}]);
    v["actions"] = json!([{"id":"take","kind":"capture","unit":"eng","target":"rival"}]);
    v["maxOrdersPerStep"] = limit.into();
    let (orders, a) = step(&mut m, &v, &[], Activity::default());
    assert_eq!(orders.len(), usize::from(limit > 0));
    assert!(m.sites.is_empty() && !a.events.contains(&"acquired_site_observed"));
    m
}

#[test]
fn immediate_forward_offer_needs_a_real_capture_and_later_placement_confirmation() {
    for (case, limit, tick) in [("dropped", 0, 1), ("expired", 1, 163)] {
        let mut m = attempt(limit);
        let (orders, a) = step(&mut m, &scene(tick), &[], Activity::default());
        assert!(
            orders.is_empty() && !a.events.contains(&"acquired_site_observed"),
            "{case}"
        );
    }
    let mut m = attempt(1);
    let mut v = scene(1);
    v["maxOrdersPerStep"] = 0.into();
    let (orders, a) = step(&mut m, &v, &[], Activity::default());
    assert!(a.events.contains(&"acquired_site_observed"));
    assert_eq!(m.records[0]["use"], "Extend");
    assert!(orders.is_empty() && m.placing.is_none());
    let mut v = scene(2);
    v["actions"][0]["id"] = "new".into();
    let (orders, a) = step(&mut m, &v, &[], Activity::default());
    assert_eq!(orders, ["new"]);
    assert_eq!(a.reserve, Reserve::Intercept(Cell(42, 10)));
    assert!(a.events.contains(&"reserve_placed_order") && !a.events.contains(&"reserve_observed"));
    let mut v = scene(3);
    v["actions"] = json!([]);
    v["production"] = json!([]);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"gun","category":"defense","type":"GTGCAN","x":42,"y":10}));
    assert!(
        step(&mut m, &v, &[], Activity::default())
            .1
            .events
            .contains(&"reserve_observed")
    );
}

#[test]
fn forward_offer_needs_the_ready_type_live_anchor_and_a_reachable_target() {
    for case in [
        "queue",
        "blind",
        "far",
        "short",
        "unknown",
        "retiring",
        "unfinished",
        "dead",
        "disabled",
        "missing",
    ] {
        let mut m = attempt(1);
        let mut v = scene(1);
        let mut a = Activity::default();
        let mut flags: &[&str] = &[];
        match case {
            "queue" => v["production"][0]["type"] = "OTHER".into(),
            "blind" => v["actions"][0]["x"] = 44.into(),
            "far" => v["actions"][0]["x"] = 37.into(),
            "short" => v["economy"]["powerOutput"] = 149.into(),
            "unknown" => v["economy"]["powerDrain"] = Value::Null,
            "retiring" => {
                a.retiring.insert(AT);
            }
            "unfinished" => v["buildings"][1]["underConstruction"] = true.into(),
            "dead" => v["buildings"][1]["health"] = 0.into(),
            "disabled" => flags = &["--ablate", "captured"],
            "missing" => v["actions"] = json!([]),
            _ => unreachable!(),
        }
        let (orders, a) = step(&mut m, &v, flags, a);
        assert!(
            orders.is_empty() && !a.events.contains(&"reserve_intercept"),
            "{case} {v}"
        );
        let mut v = scene(2);
        v["economy"]["powerOutput"] = 150.into();
        // The centre of the 3x3 foundation is exactly three cells from the target.
        v["actions"][0]["x"] = 43.into();
        assert_eq!(
            step(&mut m, &v, &[], Activity::default()).0,
            ["put"],
            "{case} {v}"
        );
    }
}

#[test]
fn a_ready_gun_uses_its_range_advantage_without_forfeiting_a_lone_offer() {
    let book = compile_art(
        "[BuildingTypes]\n4=GACNST\n5=POST\n\
         [GACNST]\nConstructionYard=yes\nStrength=1000\nFactory=BuildingType\n\
         [POST]\nCost=500\nArmor=steel\nStrength=400\nPrimary=PostGun\nIsBaseDefense=yes\n\
         [PostGun]\nRange=5.5\nDamage=50\nROF=26\nWarhead=Full\nProjectile=P\n\
         [InfantryTypes]\n3=FOOT\n4=SCOUT\n5=LIGHT\n6=ARC\n7=MORTAR\n\
         [VehicleTypes]\n6=CAR\n\
         [FOOT]\nSpeed=4\nStrength=100\nPrimary=Rifle\n\
         [CAR]\nSpeed=7\nStrength=240\nPrimary=Rifle\n\
         [SCOUT]\nStrength=100\n\
         [LIGHT]\nStrength=100\nSpeed=4\nPrimary=Small\n\
         [ARC]\nStrength=100\nSpeed=4\nPrimary=Lob\n\
         [MORTAR]\nStrength=100\nSpeed=4\nPrimary=Long\n\
         [Rifle]\nRange=4\nROF=25\nDamage=15\nWarhead=Full\nProjectile=P\n\
         [Small]\nRange=4\nROF=25\nDamage=15\nWarhead=Soft\nProjectile=P\n\
         [Lob]\nRange=4\nROF=25\nDamage=15\nWarhead=Full\nProjectile=ArcShot\n\
         [Long]\nRange=4\nMinimumRange=3\nROF=25\nDamage=15\nWarhead=Full\nProjectile=P\n\
         [ArcShot]\nArcing=yes\nAG=yes\n\
         [Full]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
         [Soft]\nVerses=100%,100%,100%,100%,100%,100%,100%,0%,100%,100%,100%\n",
        "[POST]\nFoundation=1x1",
    );
    let mut manager = Manager::default();
    for (i, (case, code, want)) in [
        ("assault", "FOOT", "edge"),
        ("vehicles", "CAR", "edge"),
        ("unarmed", "SCOUT", "front"),
        ("immune", "LIGHT", "front"),
        ("minimum", "MORTAR", "front"),
        ("offline", "FOOT", "front"),
        ("foundation", "FOOT", "edge"),
        ("arc", "ARC", "front"),
        ("lone", "FOOT", "front"),
        ("closing", "FOOT", "approach"),
        ("ready shot", "FOOT", "front"),
        ("fog", "FOOT", ""),
        ("back", "FOOT", "edge"),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = scene(10 + i as u32);
        v["buildings"].as_array_mut().unwrap().truncate(1);
        v["production"][0]["type"] = json!("POST");
        let soldier = |id: &str, x| {
            json!({"id":id,"x":x,"y":8,"type":code,"owner":"red",
            "category":if code == "CAR" { "vehicle" } else { "infantry" },
            "health":100,"online":case != "offline"})
        };
        v["enemies"] = match case {
            "fog" => json!([]),
            "ready shot" => json!([soldier("a", 8), soldier("b", 8), soldier("c", 8)]),
            _ => json!([soldier("a", 8), soldier("b", 7)]),
        };
        let place = |id: &str, x, y| {
            json!({"id":id,"kind":"place","category":"defense",
            "type":"POST","x":x,"y":y})
        };
        // From the edge the nearest man is five cells away. The second
        // can enter range in one step. The diagonal is sqrt(20) cells,
        // inside a rifle's 4 + 0.5, but outside an arcing weapon's 4.
        let edge = place("edge", 13, 8);
        let front = place("front", 9, 8);
        let approach = place("approach", 14, 8);
        v["actions"] = match case {
            "foundation" | "arc" => json!([place("front", 12, 10), edge]),
            "lone" => json!([front]),
            "closing" => json!([approach]),
            "ready shot" => json!([front, approach]),
            _ => json!([front, edge]),
        };
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let policy = crate::options::Policy::default();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            map: &map,
            intel: &intel,
            policy,
        };
        let mut plan = vec![];
        manager.plan(&t, &mut Activity::default(), &mut plan);
        let orders = resolve(&w, plan);
        assert_eq!(orders.join(","), want, "{case}: {v}");
    }
}

#[test]
fn a_prior_sale_or_site_loss_revokes_the_anchor_without_a_new_capture() {
    let mut m = attempt(1);
    let mut v = scene(1);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"raid","kind":"sell","unit":"mine"}));
    let (orders, a) = step(&mut m, &v, &[], Activity::default());
    assert_eq!(orders, ["raid"]);
    assert!(!a.events.contains(&"sale_preferred"));
    assert!(
        step(&mut m, &scene(2), &[], Activity::default())
            .0
            .is_empty()
    );
    let mut v = scene(3);
    v["buildings"].as_array_mut().unwrap().pop();
    let (orders, a) = step(&mut m, &v, &[], Activity::default());
    assert!(orders.is_empty() && a.events.contains(&"sale_site_vacated"));
    assert!(
        step(&mut m, &scene(4), &[], Activity::default())
            .0
            .is_empty()
    );
}

fn home_intercept(surplus: i32, place: bool, sale_id: &str) -> Value {
    // A home interception doesn't need, or extend from, the acquired generator.
    let mut v = scene(1);
    v["enemies"] =
        json!([{"id":"hostile","type":"I","category":"infantry","x":13,"y":11,"health":100}]);
    v["actions"][0]["x"] = 8.into();
    if !place {
        v["actions"] = json!([]);
    }
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":sale_id,"kind":"sell","unit":"mine"}));
    v["economy"]["powerOutput"] = (surplus + 100).into();
    v
}

#[test]
fn an_earlier_generator_sale_reduces_power_before_a_home_interception() {
    for (surplus, can_place) in [(149, false), (150, true)] {
        let mut m = attempt(1);
        let v = home_intercept(surplus, true, "raid");
        let (orders, _) = step(&mut m, &v, &[], Activity::default());
        assert!(orders.iter().any(|s| s == "raid"), "{v}");
        assert_eq!(orders.iter().any(|s| s == "put"), can_place, "{v}");
    }
}

#[test]
fn an_independent_intercept_and_a_sale_share_the_same_power_supply() {
    for (surplus, place, sell) in [
        (149, true, false),
        (150, true, true),
        (100, false, true),
        (99, false, false),
    ] {
        let mut m = attempt(1);
        let v = home_intercept(surplus, place, "sell");
        let (orders, a) = step(&mut m, &v, &[], Activity::default());
        assert_eq!(orders.iter().any(|s| s == "put"), place, "{v}");
        assert_eq!(
            orders.iter().any(|s| s == "sell"),
            sell,
            "{v} {:?}",
            m.records
        );
        assert_eq!(a.retiring.contains(&AT), sell, "{v}");
    }
}

#[test]
fn plot_guard_an_exposed_yard_even_with_a_remote_post() {
    let book = compile_art(
        "[BuildingTypes]\n4=GACNST\n5=GAPILL\n6=GAPILE\n\
         [GACNST]\nConstructionYard=yes\nCapturable=yes\nFactory=BuildingType\n\
         [GAPILE]\nFactory=InfantryType\n\
         [GAPILL]\nCost=500\nStrength=400\nPrimary=PostGun\nIsBaseDefense=yes\n\
         [PostGun]\nRange=5.5\nDamage=50\nROF=26\nWarhead=Full\nProjectile=P\n\
         [InfantryTypes]\n5=ENGINEER\n[ENGINEER]\nCost=500\nStrength=75\nEngineer=yes\n\
         [Full]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        "[GACNST]\nFoundation=4x4\n[GAPILL]\nFoundation=1x1",
    );
    for (case, x, post, cash, expected) in [
        ("approach", 14, 40, 500, true),
        ("covered", 14, 9, 500, false),
        ("remote", 32, 40, 500, false),
        ("short", 14, 40, 499, false),
        ("restored", 14, 40, 700, true),
    ] {
        let mut v = scene(20);
        v["economy"]["credits"] = cash.into();
        v["buildings"] = json!([
            {"id":"base","category":"building","type":"GACNST","x":3,"y":3,"health":100},
            {"id":"b","category":"building","type":"GAPILE","x":3,"y":9,"health":100},
            {"id":"gun","category":"building","type":"GAPILL","x":post,"y":4,"health":100}]);
        v["enemies"] = json!([{"id":"intruder","category":"infantry","type":"ENGINEER","x":x,"y":4,"owner":"red","health":100}]);
        v["production"] = json!([]);
        v["actions"] =
            json!([{"id":"order","category":"defense","type":"GAPILL","kind":"produce"}]);
        let w = World::read(&v).unwrap();
        let policy = crate::options::Policy::default();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &book,
            intel: &intel,
            policy,
            map: &Geography::default(),
        };
        assert_eq!(
            buy(&t, false),
            expected.then_some("GAPILL"),
            "{case} x={x} post={post} cash={cash}"
        );
        if case == "approach" {
            // The intruder is eight cells off the wall, outside either
            // gun's range. Only the second site covers the entry.
            let mut v = v.clone();
            v["production"] = json!([{"category":"defense","type":"GAPILL","state":"ready"}]);
            for limit in [0, 1] {
                v["maxOrdersPerStep"] = limit.into();
                v["actions"] = json!([
                    {"id":"far","kind":"place","category":"defense","type":"GAPILL","x":38,"y":4},
                    {"id":"door","kind":"place","category":"defense","type":"GAPILL","x":7,"y":4}]);
                let w = World::read(&v).unwrap();
                let intel = Intel::read(&w, &book, policy);
                let t = Turn {
                    w: &w,
                    intel: &intel,
                    ..t
                };
                assert_eq!(buy(&t, false), None);
                let mut plan = Vec::new();
                Manager::default().plan(&t, &mut Activity::default(), &mut plan);
                let sent = resolve(&w, plan);
                assert_eq!(sent == ["door"], limit == 1, "budget {limit} {sent:?}");
            }
        }
    }
}

#[test]
fn a_home_gun_covers_a_column_without_giving_up_its_range_advantage() {
    let book = compile_art(
        "[BuildingTypes]\n4=GACNST\n5=NALASR\n6=GAPILL\n7=NAHAND\n\
         [GACNST]\nConstructionYard=yes\nStrength=1000\nFactory=BuildingType\n\
         [NAHAND]\nFactory=InfantryType\nCost=500\nStrength=500\n\
         [NALASR]\nCost=500\nStrength=400\nPrimary=PostGun\nIsBaseDefense=yes\n\
         [GAPILL]\nCost=500\nStrength=400\nPrimary=PostGun\nIsBaseDefense=yes\n\
         [PostGun]\nRange=5.5\nDamage=50\nROF=26\nWarhead=Full\nProjectile=P\n\
         [InfantryTypes]\n3=E2\n4=E1\n5=ENGINEER\n\
         [E2]\nCost=100\nSpeed=4\nStrength=125\nPrimary=Rifle\n\
         [E1]\nCost=100\nSpeed=4\nStrength=125\nPrimary=Rifle\n\
         [ENGINEER]\nCost=500\nStrength=75\nEngineer=yes\n\
         [Rifle]\nRange=4\nROF=25\nDamage=15\nWarhead=Full\nProjectile=P\n\
         [Full]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
        "[NALASR]\nFoundation=1x1\n[GAPILL]\nFoundation=1x1",
    );
    // Two ranks at 13 and 14. From 8 only the first is in range and
    // none can reply. From 9 both are in range but only the first can
    // reply. At 10 every soldier can return fire.
    for (case, near, far, want) in [
        ("column", 4, 8, "line"),
        ("exposed", 9, 3, "edge"),
        ("clear", 6, 6, "line"),
        ("door", 6, 6, "edge"),
        ("small", 2, 2, "edge"),
        ("contact", 4, 8, "edge"),
        ("forecast", 12, 0, "edge"),
        ("alone", 4, 8, "rear"),
        ("lost", 0, 0, ""),
        ("again", 4, 8, "line"),
    ] {
        for (gun, rifle, reverse) in [("NALASR", "E2", false), ("GAPILL", "E1", true)] {
            let mut v = scene(20);
            v["buildings"] = json!([{"id":"base","category":"building","type":"GACNST","x":4,"y":10,"health":100}]);
            if case == "door" {
                v["buildings"].as_array_mut().unwrap().push(json!({
                    "id":"door","category":"building","type":"NAHAND","x":11,"y":10,"health":100
                }));
            }
            v["production"][0]["type"] = gun.into();
            let mut foes: Vec<_> = (0..near + far)
                .map(|i| {
                    json!({
                        "id":format!("f{i}"),"category":"infantry","type":rifle,
                        "x":if i < near {13} else {14},"y":10,"owner":"red","health":100
                    })
                })
                .collect();
            if case == "contact" {
                foes.push(
                    json!({"id":"special","category":"infantry","type":"ENGINEER",
                    "x":3,"y":10,"owner":"red","health":100}),
                );
            }
            v["enemies"] = foes.into();
            let place = |id: &str, x| json!({"id":id,"kind":"place","category":"defense","type":gun,"x":x,"y":10});
            let mut sites = match case {
                "alone" => vec![place("rear", 18)],
                "forecast" => vec![place("rear", 18), place("edge", 8)],
                _ => vec![place("edge", 8), place("front", 10), place("line", 9)],
            };
            if reverse {
                sites.reverse();
            }
            v["actions"] = sites.into();
            let w = World::read(&v).unwrap();
            let mut map = Geography::default();
            map.update(&w);
            let policy = crate::options::Policy::default();
            let ids = Registry::default().advance(&w, &book);
            let intel = Intel::read(&w, &book, policy);
            let t = Turn {
                w: &w,
                ids: &ids,
                book: &book,
                map: &map,
                intel: &intel,
                policy,
            };
            let mut a = Activity::default();
            assert_eq!(
                a.assessment.home_post(&t, gun),
                near + far >= 10,
                "{case} {gun}"
            );
            let mut plan = Vec::new();
            Manager::default().plan(&t, &mut a, &mut plan);
            let orders = resolve(&w, plan);
            assert_eq!(orders.join(","), want, "{case} {gun}");
        }
    }
}
