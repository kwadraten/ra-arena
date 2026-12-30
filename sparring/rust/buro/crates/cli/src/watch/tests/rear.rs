use super::*;

fn add(v: &mut Value, name: &str, o: Value) {
    v[name].as_array_mut().unwrap().push(o);
}
fn contact(i: u32, code: &str, x: i32) -> Value {
    let mut v = view(i, None, 150);
    let category = match code {
        "SHAD" | "HTK" | "FV" | "DRON" | "APOC" => "vehicle",
        "ORCA" | "PDPLANE" => "aircraft",
        _ => "infantry",
    };
    v["enemies"] = json!([{"id":format!("e{i}"),"x":x,"y":10,"owner":"red","type":code,"category":category,"health":100}]);
    v
}
fn unit(v: &mut Value, i: u32, code: &str, x: i32) {
    let actor = format!("u{code}");
    add(
        v,
        "units",
        json!({"id":actor,"type":code,"x":x,"y":10,"category":"infantry","health":100}),
    );
    add(
        v,
        "actions",
        json!({"id":format!("hit{i}{code}"),"kind":"attack","unit":actor,"target":format!("e{i}")}),
    );
}
fn site(v: &mut Value, code: &str, x: i32) {
    add(
        v,
        "buildings",
        json!({"id":code,"x":x,"y":10,"category":"building","type":code,"health":100}),
    );
}

#[test]
fn only_real_air_transports_and_current_aa() {
    for code in ["SHAD", "PDPLANE", "HTK", "ORCA"] {
        let mut s = Scene::new();
        let mut v = contact(0, code, 14);
        unit(&mut v, 0, "FLAKT", 12);
        let (o, a, ..) = s.run(v, "");
        let valid = matches!(code, "SHAD" | "PDPLANE");
        assert_eq!(o == ["hit0FLAKT"], valid, "{code}: {:?}", a.events);
        assert_eq!(a.rear_alarm.is_some(), valid);
        assert_eq!(a.events.contains(&"rear_air_intercept"), valid);
    }
    let mut v = contact(0, "SHAD", 15);
    unit(&mut v, 0, "FLAKT", 12);
    assert!(Scene::new().run(v, "busy").0.is_empty());
}
#[test]
fn third_local_aa_and_zero_bucket_are_not_a_kill() {
    for (x, health, extra) in [(13, 100, 3), (13, 0, 3), (24, 100, 2)] {
        let mut v = contact(0, "SHAD", x);
        v["enemies"][0]["health"] = json!(health);
        for i in 0..4 {
            let id = format!("u{i}");
            add(
                &mut v,
                "units",
                json!({"id":id,"type":"FLAKT","x":x+1,"y":10,"health":100,"category":"infantry"}),
            );
            add(
                &mut v,
                "actions",
                json!({"id":format!("hit{i}"),"kind":"attack","unit":id,"target":"e0"}),
            );
        }
        let mut s = Scene::new();
        let (o, a, ..) = s.run(v, "");
        assert_eq!(o.len(), extra, "{x} {health}");
        assert_eq!(a.verified, 0);
        assert!(s.run(view(1, None, 150), "").0.is_empty());
    }
}

#[test]
fn closing_contact_and_asset_priority() {
    let mut s = Scene::new();
    assert!(s.run(contact(0, "SHAD", 32), "").1.rear_alarm.is_none());
    let (_, a, ..) = s.run(contact(1, "SHAD", 29), "");
    assert_eq!(a.rear_alarm, Some(Cell(15, 10)));
    assert!(a.events.contains(&"rear_transport_closing"));
    for code in ["CAOILD", "NATECH", "NAWEAP"] {
        let mut v = contact(0, "SHAD", 38);
        site(&mut v, code, 37);
        assert_eq!(Scene::new().run(v, "").1.rear_alarm, Some(Cell(37, 10)));
    }
}
#[test]
fn same_owner_recent_drop_is_only_a_hypothesis() {
    let mut s = Scene::new();
    s.run(contact(0, "SHAD", 12), "");
    let mut v = contact(1, "E2", 12);
    unit(&mut v, 1, "E1", 11);
    let (o, a, ..) = s.run(v.clone(), "");
    assert_eq!(o, ["hit1E1"]);
    assert!(a.events.contains(&"rear_possible_drop"));
    assert_eq!(a.verified, 0);
    let mut s = Scene::new();
    s.run(contact(0, "SHAD", 12), "");
    v["enemies"][0]["owner"] = json!("other");
    assert!(s.run(v, "").0.is_empty());
    for i in 2..=6 {
        let (o, a, ..) = s.run(view(i, None, 150), "");
        assert!(o.is_empty() && a.rear_alarm.is_none());
    }
    let mut v = contact(7, "E2", 12);
    unit(&mut v, 7, "E1", 11);
    assert!(s.run(v, "").0.is_empty());
}
#[test]
fn nearby_demolition_gets_second_local_responder_only() {
    for (code, x, backup, busy, expected) in [
        ("TANY", 11, 12, "", 2),
        ("TANY", 11, 12, "busy", 1),
        ("TANY", 11, 24, "", 1),
        ("SPY", 11, 12, "", 1),
        ("TANY", 24, 23, "", 1),
    ] {
        let mut s = Scene::new();
        let mut v = contact(0, code, x);
        unit(&mut v, 0, "E1", x);
        unit(&mut v, 0, "E2", backup);
        let (o, a, ..) = s.run(v, busy);
        assert_eq!(o.len(), expected, "{code} {x} {backup} {busy} {o:?}");
        assert_eq!(a.events.contains(&"rear_ground_backup"), expected == 2);
        assert!(s.run(view(1, None, 150), "").0.is_empty());
    }
}

#[test]
fn point_blank_c4_can_use_one_resident_dog_in_addition_to_local_fire() {
    for (code, x, expected) in [("TANY", 11, 3), ("TANY", 17, 2), ("SPY", 11, 2)] {
        let mut s = Scene::new();
        let mut v = contact(0, code, 11);
        for soldier in ["E1", "E2"] {
            unit(&mut v, 0, soldier, 11);
        }
        unit(&mut v, 0, "DOG", x);
        let (o, ..) = s.run(v, "");
        assert_eq!(o.len(), expected, "{code} {x} {o:?}");
    }
}

#[test]
fn two_detectors_leave_one_at_exposed_production_without_a_spy_contact() {
    for (frame, code, count, keep) in [
        (944, "NAWEAP", 2, false),
        (960, "NAWEAP", 2, true),
        (976, "NATECH", 2, true),
        (976, "NATECH", 1, false),
        (960, "CAOILD", 2, false),
        (3600, "NAWEAP", 2, false),
    ] {
        let mut s = Scene::new();
        let mut v = view(0, Some(11), 150);
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        site(&mut v, code, 18);
        if count == 2 {
            add(
                &mut v,
                "units",
                json!({"id":"second","type":"DOG","x":19,"y":10,"category":"infantry","health":100,"capabilities":["march","guard"]}),
            );
        }
        let (_, a, ..) = s.run(v, "reserve");
        assert_eq!(
            a.events.contains(&"rear_production_sentry"),
            keep,
            "{frame} {code} {count}"
        );
        assert!(a.rear_alarm.is_none());
        if keep {
            assert_eq!(a.occupied.len(), 1);
            assert!(!s.watch.guards.is_empty());
        }
    }
}

#[test]
fn escort_reserves_at_most_one_local_dog_until_watch_runs() {
    for (code, x, mode, keep) in [
        ("SHAD", 16, "reserve", true),
        ("SHAD", 31, "reserve", false),
        ("SPY", 14, "reserve", true),
        ("SPY", 14, "busy", false),
        ("HTK", 14, "reserve", true),
        ("HTK", 18, "reserve", false),
    ] {
        let mut s = Scene::new();
        let mut v = contact(0, code, x);
        unit(&mut v, 0, "DOG", 11);
        v["units"][0]["capabilities"] = json!(["guard", "march"]);
        let (o, a, ..) = s.run(v, mode);
        assert_eq!(
            a.events
                .iter()
                .filter(|&&e| e == "rear_keep_sentry")
                .count(),
            usize::from(keep),
            "{code} {x} {mode}"
        );
        if code == "SPY" {
            assert_eq!(o.contains(&"hit0DOG".to_owned()), keep);
        }
        let (_, a, ..) = s.run(view(1, None, 150), "reserve");
        assert!(!a.events.contains(&"rear_keep_sentry"));
    }
}

#[test]
fn visible_commando_and_static_response() {
    let mut s = Scene::new();
    s.run(contact(0, "SHAD", 12), "");
    let mut v = contact(1, "TANY", 11);
    unit(&mut v, 1, "E1", 12);
    site(&mut v, "NALASR", 13);
    add(
        &mut v,
        "actions",
        json!({"id":"pill","unit":"NALASR","kind":"attack","target":"e1"}),
    );
    let (o, a, ..) = s.run(v, "");
    assert!(o.contains(&"pill".to_string()));
    assert!(o.contains(&"hit1E1".to_string()));
    assert!(a.events.contains(&"demolition_intercept"));
    assert!(a.events.contains(&"rear_possible_drop"));
    assert_eq!(a.verified, 0);
}
#[test]
fn spy_uses_production_and_barracks_not_oil() {
    for code in ["NAWEAP", "NAHAND", "NATECH", "CAOILD"] {
        let mut v = contact(0, "SPY", 40);
        site(&mut v, code, 39);
        v["buildings"][4]["id"] = json!("remote");
        unit(&mut v, 0, "DOG", 38);
        let (o, a, ..) = Scene::new().run(v, "");
        assert_eq!(
            a.events.contains(&"spy_intercept"),
            code != "CAOILD",
            "{code}"
        );
        assert_eq!(o == ["hit0DOG"], code != "CAOILD");
    }
}
#[test]
fn mobile_aa_request_without_duplicate_and_low_power_tower() {
    let mut s = Scene::new();
    let mut v = contact(0, "SHAD", 14);
    add(
        &mut v,
        "actions",
        json!({"id":"flak","kind":"produce","type":"FLAKT","category":"infantry"}),
    );
    s.run(v.clone(), "");
    assert_eq!(s.needs, [(240, "FLAKT")]);
    v["production"] = json!([{"type":"FLAKT"}]);
    s.run(v, "");
    assert!(s.needs.is_empty());
    let mut v = contact(0, "SHAD", 14);
    site(&mut v, "NAFLAK", 11);
    add(
        &mut v,
        "actions",
        json!({"id":"aa","unit":"NAFLAK","kind":"attack","target":"e0"}),
    );
    assert_eq!(Scene::new().run(v.clone(), "").0, ["aa"]);
    v["economy"]["powerOutput"] = json!(0);
    assert!(Scene::new().run(v, "").0.is_empty());
}
#[test]
fn replace_second_guard_when_factory_is_isolated() {
    let mut v = view(70, Some(15), 150);
    site(&mut v, "NAWEAP", 31);
    assert_eq!(Scene::new().run(v.clone(), "").3, Some(222));
    v["economy"]["credits"] = json!(500);
    assert_eq!(Scene::new().run(v, "").3, None);
}
#[test]
fn second_sentry_covers_the_production_site() {
    let mut s = Scene::new();
    let mut v = view(0, Some(7), 150);
    site(&mut v, "NAWEAP", 22);
    add(
        &mut v,
        "units",
        json!({"id":"spare","type":"DOG","category":"infantry","x":8,"y":10,"health":100,"capabilities":["march","guard"]}),
    );
    let (o, ..) = s.run(v, "");
    assert_eq!(o.len(), 2);
    let assets = s
        .watch
        .guards
        .values()
        .map(|p| p.code.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(assets, BTreeSet::from(["NAPOWR", "NAWEAP"]));
}
#[test]
fn disappearing_transport_never_proves_a_landing() {
    let mut s = Scene::new();
    let v = contact(0, "SHAD", 14);
    let (o, a, ..) = s.run(v, "");
    assert!(o.is_empty());
    assert!(a.rear_alarm.is_some());
    for i in 1..=9 {
        let (o, a, ..) = s.run(view(i, None, 150), "");
        assert!(o.is_empty());
        assert!(!a.events.contains(&"rear_possible_drop"));
        assert!(a.rear_alarm.is_none());
        assert_eq!(a.verified, 0);
    }
}
#[test]
#[ignore = "set BURO_RULES_INI"]
fn retail_transport_roles_and_aa_gate() {
    let real = Book::load(
        &Sources {
            base: Some(std::env::var_os("BURO_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let transport = real.get("SHAD", "vehicle", 0, None);
    assert_eq!((transport.seats, transport.size_limit), (5, 2));
    let mut s = Scene {
        book: real,
        ..Default::default()
    };
    compound_intercept(&mut s);
    for (i, code) in ["SHAD", "PDPLANE"].into_iter().enumerate() {
        let mut v = contact(i as u32, code, 13);
        unit(&mut v, i as u32, "FLAKT", 12);
        let (o, a, ..) = s.run(v, "");
        assert_eq!(o.len(), 1, "{code}: {:?}", a.events);
        assert!(a.events.contains(&"rear_air_intercept"));
    }
    for code in ["HTK", "FV"] {
        let mut v = contact(0, code, 13);
        unit(&mut v, 0, "E2", 11);
        let (o, a, ..) = s.run(v, "reserve");
        assert_eq!(o, ["hit0E2"], "{code} {:?}", a.events);
        assert!(a.events.contains(&"rear_carrier_intercept"));
        assert!(!a.events.contains(&"rear_air_intercept"));
    }
    for code in ["GHOST", "TANY"] {
        assert!(s.book.get(code, "infantry", 0, None).demolition);
    }
    for code in ["GAWEAP", "NAWEAP", "YAWEAP", "GAPILE", "NAHAND", "YABRCK"] {
        assert!(s.book.get(code, "building", 0, None).spyable, "{code}");
    }
}
#[test]
fn a_preexisting_patrol_is_not_new_cargo() {
    let mut scene = Scene::new();
    let mut v = contact(0, "SHAD", 14);
    add(
        &mut v,
        "enemies",
        json!({"id":"early","owner":"red","x":13,"y":11,"category":"infantry","type":"E2","health":100}),
    );
    scene.run(v, "");
    let mut v = contact(1, "E2", 12);
    unit(&mut v, 1, "E1", 11);
    let (orders, a, ..) = scene.run(v, "");
    assert!(!a.events.contains(&"rear_possible_drop"));
    assert!(a.rear_alarm.is_none() && orders.is_empty());
}
#[test]
fn static_fallback_for_visible_commando_is_not_a_spy_counter() {
    for (code, needed) in [("TANY", true), ("SPY", false)] {
        let mut scene = Scene::new();
        let mut v = contact(0, code, 11);
        add(
            &mut v,
            "actions",
            json!({"id":"make","kind":"produce","type":"NALASR","category":"defense"}),
        );
        scene.run(v, "");
        assert_eq!(scene.needs.contains(&(237, "NALASR")), needed);
    }
}

#[test]
fn ground_carrier_approach_uses_local_fire_then_retargets_the_engineer() {
    for code in ["FV", "HTK"] {
        let mut s = Scene::new();
        let mut v = contact(0, code, 21);
        unit(&mut v, 0, "E1", 17);
        assert!(s.run(v, "reserve").0.is_empty());
        let mut v = contact(1, code, 18);
        unit(&mut v, 1, "E1", 15);
        unit(&mut v, 1, "FLAKT", 15);
        let (o, a, ..) = s.run(v, "reserve");
        assert_eq!(o, ["hit1E1"], "{code} {:?}", a.events);
        assert!(a.events.contains(&"rear_carrier_intercept"));
        assert!(!a.events.contains(&"rear_air_intercept"));
        assert!(s.needs.is_empty() && a.rear_alarm.is_none());
        let mut v = contact(2, "ENGINEER", 13);
        unit(&mut v, 2, "E1", 15);
        add(
            &mut v,
            "enemies",
            json!({"id":"truck","x":14,"y":10,"owner":"red","type":code,"category":"vehicle","health":100}),
        );
        add(
            &mut v,
            "actions",
            json!({"id":"decoy","unit":"uE1","kind":"attack","target":"truck"}),
        );
        let (o, a, ..) = s.run(v, "reserve");
        assert_eq!(o, ["hit2E1"], "{code} {:?}", a.events);
        assert!(
            a.events.contains(&"rear_possible_drop") && a.events.contains(&"engineer_intercept")
        );
        assert_eq!(a.verified, 0);
        assert!(s.run(view(3, None, 150), "").0.is_empty());
    }
}

#[test]
fn curbside_fire_never_recruits_distant_busy_or_unoffered_units() {
    for (code, x, shooter, mode, offer, expected) in [
        ("HTK", 14, 11, "", true, 1),
        ("FV", 14, 11, "busy", true, 0),
        ("FV", 14, 11, "", false, 0),
        ("FV", 14, 24, "", true, 0),
        ("FV", 18, 15, "", true, 0),
        ("APOC", 14, 11, "", true, 0),
    ] {
        let mut s = Scene::new();
        let mut v = contact(0, code, x);
        unit(&mut v, 0, "E1", shooter);
        if !offer {
            v["actions"] = json!([]);
        }
        let (o, a, ..) = s.run(v, mode);
        assert_eq!(
            o.len(),
            expected,
            "{code} {x} {shooter} {mode} {offer} {:?}",
            a.events
        );
        assert!(a.rear_alarm.is_none());
        let mut v = contact(1, "ENGINEER", 11);
        v["enemies"][0]["owner"] = json!("third");
        assert!(!s.run(v, "").1.events.contains(&"rear_possible_drop"));
    }
}

#[test]
fn engineer_and_parasite_get_independent_fire_without_a_chase() {
    for (x, expected) in [(12, 2), (24, 1)] {
        let mut v = contact(0, "ENGINEER", 12);
        unit(&mut v, 0, "DOG", 11);
        unit(&mut v, 0, "E1", x);
        add(
            &mut v,
            "enemies",
            json!({"id":"blocker","x":13,"y":10,"owner":"blue","type":"DRON","category":"vehicle","health":100}),
        );
        add(
            &mut v,
            "actions",
            json!({"id":"screen","unit":"uE1","kind":"attack","target":"blocker"}),
        );
        let mut s = Scene::new();
        let (o, a, ..) = s.run(v, "reserve");
        assert!(o.contains(&"hit0DOG".into()), "{o:?} {:?}", a.events);
        assert_eq!(o.len(), expected, "{x} {o:?} {:?}", a.events);
        assert_eq!(o.contains(&"screen".into()), expected == 2);
        assert!(
            !s.run(view(1, None, 150), "")
                .1
                .events
                .contains(&"rear_parasite_intercept")
        );
    }
}

#[test]
fn escort_cannot_take_the_last_local_shot_before_watch() {
    for code in ["FV", "HTK", "ENGINEER"] {
        let mut s = Scene::new();
        let mut v = contact(0, code, 14);
        unit(&mut v, 0, "E1", 13);
        let (o, a, ..) = s.run(v, "relay");
        assert_eq!(o, ["hit0E1"], "{code} {:?}", a.events);
        let mut v = view(1, None, 150);
        unit(&mut v, 1, "E1", 13);
        let (_, a, ..) = s.run(v, "reserve");
        assert!(a.occupied.is_empty());
    }
}

#[test]
fn parked_carriers_cannot_crowd_out_an_airlift() {
    let mut v = contact(0, "SHAD", 23);
    unit(&mut v, 0, "FLAKT", 19);
    for (i, x) in [17, 18, 17].into_iter().enumerate() {
        add(
            &mut v,
            "enemies",
            json!({"id":format!("truck{i}"),"x":x,"y":10+i,"type":"HTK","owner":"red","category":"vehicle","health":100}),
        );
    }
    let (o, a, ..) = Scene::new().run(v, "reserve");
    assert_eq!(o, ["hit0FLAKT"], "{:?}", a.events);
    assert!(a.events.contains(&"rear_air_intercept"));
}

#[test]
fn blocker_at_drop_site_does_not_require_a_visible_passenger() {
    for (x, warn) in [(14, true), (18, false)] {
        let mut v = contact(0, "HTK", x);
        unit(&mut v, 0, "E1", 12);
        unit(&mut v, 0, "E2", 13);
        add(
            &mut v,
            "enemies",
            json!({"id":"drone","x":14,"y":10,"type":"DRON","owner":"red","category":"vehicle","health":100}),
        );
        for code in ["E1", "E2"] {
            add(
                &mut v,
                "actions",
                json!({"id":format!("block{code}"),"unit":format!("u{code}"),"kind":"attack","target":"drone"}),
            );
        }
        let (o, a, ..) = Scene::new().run(v, "relay");
        assert_eq!(
            o.len(),
            if warn { 2 } else { 0 },
            "{x} {o:?} {:?}",
            a.events
        );
        assert_eq!(a.events.contains(&"rear_parasite_intercept"), warn);
        assert!(a.rear_alarm.is_none());
    }
}

#[test]
fn two_infiltrators_and_both_screens_need_four_distinct_shots() {
    compound_intercept(&mut Scene::new());
}

fn compound_intercept(s: &mut Scene) {
    for (budget, mode) in [(6, ""), (6, "relay"), (2, "relay")] {
        let mut v = contact(0, "ENGINEER", 11);
        v["maxOrdersPerStep"] = json!(budget);
        for (id, code, kind) in [
            ("spy", "SPY", "infantry"),
            ("hound", "DOG", "infantry"),
            ("spider", "DRON", "vehicle"),
        ] {
            add(
                &mut v,
                "enemies",
                json!({"id":id,"x":11,"y":11,"type":code,"category":kind,"owner":"red","health":100}),
            );
        }
        // The sentry can kill either intruder, but is the only unit able to engage the spy.
        for (id, code) in [
            ("guard", "DOG"),
            ("gun", "E1"),
            ("cover", "E2"),
            ("rear", "E2"),
        ] {
            add(
                &mut v,
                "units",
                json!({"id":id,"x":11,"y":10,"type":code,"category":"infantry","capabilities":["march","guard"],"health":100}),
            );
        }
        for (id, actor, target) in [
            ("bite", "guard", "e0"),
            ("detect", "guard", "spy"),
            ("stop", "gun", "e0"),
            ("clear", "cover", "hound"),
            ("free", "rear", "spider"),
        ] {
            add(
                &mut v,
                "actions",
                json!({"id":id,"kind":"attack","unit":actor,"target":target}),
            );
        }
        let (o, a, ..) = s.run(v, mode);
        let want = if budget == 2 {
            vec!["detect", "stop"]
        } else {
            vec!["clear", "detect", "free", "stop"]
        };
        let mut got = o.iter().map(String::as_str).collect::<Vec<_>>();
        got.sort();
        assert_eq!(got, want, "{budget} {mode} {:?}", a.events);
        assert_eq!(s.watch.attempts.len(), 2);
        let (o, a, ..) = s.run(view(1, None, 150), "");
        assert!(o.is_empty() && a.rear_alarm.is_none());
    }
}

#[test]
fn a_spy_cannot_take_the_last_engineer_shooter_as_backup() {
    let mut v = contact(0, "SPY", 15);
    add(
        &mut v,
        "enemies",
        json!({"id":"eng","x":19,"y":10,"type":"ENGINEER","category":"infantry","owner":"green","health":100}),
    );
    unit(&mut v, 0, "DOG", 15);
    unit(&mut v, 0, "E1", 15);
    add(
        &mut v,
        "actions",
        json!({"id":"cover","kind":"attack","unit":"uE1","target":"eng"}),
    );
    let (o, a, ..) = Scene::new().run(v, "");
    assert!(
        o.contains(&"hit0DOG".into()) && o.contains(&"cover".into()),
        "{o:?} {:?}",
        a.events
    );
}

#[test]
fn point_blank_engineer_gets_a_free_second_shooter() {
    for (x, near, expected) in [(11, 12, 2), (11, 24, 1), (24, 23, 1)] {
        let mut v = contact(0, "ENGINEER", x);
        unit(&mut v, 0, "E1", x);
        unit(&mut v, 0, "E2", near);
        let mut s = Scene::new();
        let (o, a, ..) = s.run(v, "");
        assert_eq!(o.len(), expected, "{x} {near} {o:?} {:?}", a.events);
        assert!(s.run(view(1, None, 150), "").0.is_empty());
    }
}
