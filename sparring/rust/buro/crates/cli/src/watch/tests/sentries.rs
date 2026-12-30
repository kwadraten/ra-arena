use super::*;

#[test]
fn area_guard_gets_a_short_uninterrupted_sortie_and_releases_a_straggler() {
    for back in [true, false] {
        let mut s = Scene::new();
        let mut v = view(0, Some(16), 150);
        v["frame"] = json!(4800);
        v["tick"] = json!(300);
        let (o, a, ..) = s.run(v.clone(), "");
        let post = s.watch.guards.values().next().expect("post").clone();
        assert!(post.guard_sent, "{o:?} {:?}", a.events);
        for i in 1..=19 {
            let distance = if back && i >= 8 {
                (12 - i).max(0)
            } else {
                i.min(5)
            };
            v["units"][0]["id"] = json!(format!("dog{i}"));
            v["units"][0]["x"] = json!(post.goal.0 + distance);
            v["units"][0]["y"] = json!(post.goal.1);
            v["frame"] = json!(4800 + 16 * i);
            v["tick"] = json!(300 + i);
            let (o, a, ..) = s.run(v.clone(), "reserve");
            if !back && a.events.contains(&"guard_released") {
                assert!(i > 8 && i < 19, "early or late lease {i}");
                break;
            }
            assert!(back || i < 19, "a stale patrol retained forever");
            assert!(o.is_empty(), "{i}, {back}, {o:?} {:?}", a.events);
            assert_eq!(
                s.watch.guards.values().next().map(|p| p.since),
                Some(post.since),
                "{i} {back} {:?}",
                a.events
            );
            if (4..8).contains(&i) {
                assert!(a.events.contains(&"guard_sortie"));
            }
        }
    }
}

#[test]
fn one_patrol_covers_two_exposed_approaches_only_with_a_usable_scanner() {
    for (reach, y, joint) in [
        (5, 16, true),
        (2, 16, false),
        (0, 16, false),
        (5, 20, false),
    ] {
        let mut s = Scene::new();
        s.book = compile(&format!(
            r#"
[General]
SpyPowerBlackout=1000
SpyMoneyStealPercent=.5
[InfantryTypes]
0=DOG
[DOG]
Secondary=Watch
DetectDisguise=yes
Cost=200
Speed=8
Strength=100
[Watch]
Range={reach}
NeverUse=yes
[BuildingTypes]
0=NAPOWR
1=NAREFN
[NAPOWR]
Power=150
Cost=600
Spyable=yes
Strength=750
[NAREFN]
Spyable=yes
Storage=1000
Cost=2000
Strength=1000
"#
        ));
        let mut v = view(0, Some(6), 150);
        v["frame"] = json!(4800);
        v["tick"] = json!(300);
        v["buildings"] = json!([
            {"type":"NAPOWR","id":"p","x":14,"y":10,"category":"building","health":100},
            {"type":"NAREFN","id":"r","x":14,"y":y,"category":"building","health":100}]);
        let (_, a, ..) = s.run(v, "");
        let post = s.watch.guards.values().next().expect("sentry");
        assert_eq!(post.asset, Cell(14, 10));
        assert_eq!(
            post.goal.d(Cell(14, y)) <= 25,
            joint,
            "{reach}, {y}, {:?}, {:?}",
            post.goal,
            a.events
        );
        assert!(post.goal.d(post.asset) <= 9);
    }
}

#[test]
fn guard_network_protects_both_exits_and_yields_to_a_live_alarm() {
    let book = compile(
        r#"
[General]
SpyPowerBlackout=1200
PrerequisiteTech=NATECH
[InfantryTypes]
0=DOG
[DOG]
Secondary=Watch
DetectDisguise=yes
Cost=200
Speed=8
Strength=100
[Watch]
Range=5
NeverUse=yes
[BuildingTypes]
0=NAPOWR
1=NAWEAP
2=NATECH
3=TOWER
[NAPOWR]
Power=150
Cost=600
Spyable=yes
Strength=750
[NAWEAP]
Factory=UnitType
Spyable=yes
Cost=2000
Strength=1000
[NATECH]
Spyable=yes
Cost=2000
Strength=600
[TOWER]
Powered=yes
DetectDisguise=yes
DetectDisguiseRange=5
Strength=800
"#,
    );
    for (key, power, hp, alarm, enabled, joint) in [
        ("powered", 150, 100, false, true, false),
        ("blackout", 0, 100, false, true, true),
        ("destroyed", 150, 0, false, true, true),
        ("alarm", 150, 0, true, true, false),
        ("off", 150, 0, false, false, false),
        ("restored", 150, 100, false, true, false),
    ] {
        let mut v = view(0, Some(12), power);
        v["frame"] = 9600.into();
        v["tick"] = 600.into();
        v["buildings"] = json!([
            {"id":"power","type":"NAPOWR","x":6,"y":10,"category":"building","health":100},
            {"id":"factory","type":"NAWEAP","x":19,"y":10,"category":"building","health":100},
            {"id":"lab","type":"NATECH","x":19,"y":14,"category":"building","health":100},
            {"id":"scanner","type":"TOWER","x":18,"y":12,"category":"building","health":hp}
        ]);
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = Registry::default().advance(&w, &book);
        let policy = if enabled {
            Default::default()
        } else {
            crate::options::Options::parse(
                ["--ablate", "guard-network"]
                    .into_iter()
                    .map(std::ffi::OsString::from),
            )
            .unwrap()
            .policy
        };
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy,
        };
        let network = network::Network::read(&t, &BTreeMap::new(), alarm);
        let (b, p, r) = network
            .select(
                &t,
                w.units[0],
                w.bases.iter().copied().take(3).collect(),
                &BTreeSet::new(),
                alarm,
            )
            .unwrap();
        assert_eq!(r, joint, "{key} {:?} {:?}", b.pos, p);
        if joint {
            assert!(
                p.d(Cell(19, 10)) <= 25 && p.d(Cell(19, 14)) <= 25,
                "{key} {p:?}"
            );
        } else {
            assert_eq!(b.pos, Cell(6, 10), "{key}");
        }
        if !alarm {
            let mut activity = Activity::default();
            let mut plan = vec![];
            let mut watch = Watch::default();
            watch.plan(&t, &mut activity, &mut plan);
            assert_eq!(
                activity.events.contains(&"guard_network"),
                joint,
                "{key} {:?}",
                activity.events
            );
            let orders = resolve(&w, plan);
            assert!(!orders.is_empty(), "{key}");
            watch.submitted(&w, &orders);
            assert_eq!(
                watch.guards.values().next().map(|q| q.asset),
                Some(b.pos),
                "{key}"
            );
        }
    }
}

fn late(i: u32) -> Value {
    let mut v = view(i, Some(15), 150);
    v["frame"] = json!(9600 + i * 16);
    v["tick"] = json!(600 + i);
    v["economy"]["credits"] = json!(5800);
    v["buildings"].as_array_mut().unwrap().push(json!(
        {"id":"war","type":"NAWEAP","category":"building","health":100,"x":21,"y":10}
    ));
    v["units"].as_array_mut().unwrap().push(json!(
        {"id":format!("r{i}"),"type":"DOG","category":"infantry","health":100,"x":19,"y":10,"capabilities":["march","guard"]}
    ));
    v
}

#[test]
fn distant_scout_does_not_fill_a_home_vacancy() {
    let mut v = late(0);
    v["units"][1]["x"] = json!(120);
    assert!(Scene::new().run(v.clone(), "").3.is_some());
    v["production"] = json!([{"type":"DOG"}]);
    assert_eq!(Scene::new().run(v, "").3, None);
}

#[test]
fn a_spy_at_the_door_gets_a_second_local_responder() {
    let mut v = late(0);
    v["enemies"] = json!([{"id":"agent","type":"SPY","category":"infantry","owner":"enemy","x":17,"y":10,"health":100}]);
    v["units"][1]["type"] = json!("E2");
    v["actions"] = json!([{"id":"bite","kind":"force_attack","unit":"d0","target":"agent"},{"id":"cover","kind":"force_attack","unit":"r0","target":"agent"}]);
    let (mut orders, a, ..) = Scene::new().run(v, "");
    orders.sort();
    assert_eq!(orders, ["bite", "cover"], "{:?}", a.events);
    assert_eq!(a.verified, 0);
}

#[test]
fn late_guards_survive_other_task_reservation_pass() {
    let mut s = Scene::new();
    let (_, a, ..) = s.run(late(0), "reserve");
    assert!(a.events.contains(&"rear_production_sentry") || a.events.contains(&"rear_hold_posts"));
    assert!(!s.watch.guards.is_empty());
    let (_, a, ..) = s.run(late(1), "reserve");
    assert!(a.events.contains(&"rear_hold_posts"));
    assert!(!a.events.contains(&"guard_missing"));
    assert_eq!(a.interrupted, 0);
}

#[test]
fn guard_at_arrival_retries_only_when_dropped() {
    let mut s = Scene::new();
    let (o, ..) = s.run(view(0, Some(9), 150), "");
    assert!(o[0].contains(":march:"));
    let dest = s.watch.guards.values().next().unwrap().goal;
    let mut first = false;
    for i in 1..=8 {
        let mut v = view(i, Some((9 + i as i32).min(dest.0)), 150);
        v["units"][0]["y"] = json!(dest.1);
        let (o, a, ..) = s.run(v, if first { "" } else { "drop" });
        if !first && a.events.contains(&"guard_arrived") {
            assert!(a.events.contains(&"guard_stance"));
            assert!(o.is_empty());
            first = true;
        } else if first && !o.is_empty() {
            assert_eq!(o, [format!("r:{}:guard:d{i}", 192 + i)]);
            let mut v = view(i + 1, Some(dest.0), 150);
            v["units"][0]["y"] = json!(dest.1);
            assert!(s.run(v, "").0.is_empty());
            return;
        }
    }
    panic!("arrival did not produce a guard request");
}

#[test]
fn liquid_reserve_at_a_live_refinery_keeps_one_local_guard() {
    for (cash, near, enabled, expect) in [
        (10000, true, true, true),
        (500, true, true, false),
        (10000, false, true, false),
        (10000, true, false, false),
    ] {
        let mut s = Scene::new();
        s.book = compile(&format!(
            r#"
[General]
SpyMoneyStealPercent={}
[InfantryTypes]
0=DOG
[DOG]
DetectDisguise=yes
Cost=200
Speed=8
Strength=100
[BuildingTypes]
0=NAREFN
[NAREFN]
Spyable=yes
Storage=1000
Strength=1000
"#,
            if enabled { ".5" } else { "0" }
        ));
        let mut v = view(0, Some(if near { 10 } else { 55 }), 150);
        v["frame"] = json!(16);
        v["tick"] = json!(1);
        v["economy"]["credits"] = json!(cash);
        v["buildings"] =
            json!([{"id":"r","type":"NAREFN","category":"building","x":12,"y":10,"health":100}]);
        let (o, a, ..) = s.run(v, "reserve");
        assert_eq!(
            !s.watch.guards.is_empty(),
            expect,
            "{cash} {near} {enabled} {o:?} {:?}",
            a.events
        );
        if expect {
            assert_eq!(o.len(), 1);
        }
    }
}
