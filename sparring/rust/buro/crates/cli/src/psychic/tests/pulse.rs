use super::*;

const BLAST: &str = "[YURI]\nSecondary=Wave\nDeployer=yes\nDeployFire=yes\n\
    [Wave]\nDamage=250\nRange=1\nROF=50\nWarhead=Blast\nProjectile=P\n\
    [Blast]\nPsychicDamage=yes\nAffectsAllies=no\nCellSpread=3\nPercentAtMax=.85\n\
    Verses=100%,100%,100%,0%,0%,0%,0%,0%,0%,0%,0%\n\
    [I]\nSpeed=4\nArmor=flak\nStrength=125\nCost=100\nPrimary=Gun\n";

fn beach(n: u32, count: usize) -> Value {
    let mut v = scene(n, "YURI", &vec![("I", 12); count], &[]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"pulse","kind":"deploy","unit":format!("new{n}")}));
    for (i, e) in v["enemies"].as_array_mut().unwrap().iter_mut().enumerate() {
        e["category"] = json!("infantry");
        e["y"] = json!(5 + i);
    }
    v
}

#[test]
fn a_pulse_measures_area_and_retries_only_after_a_lost_bid_or_reload() {
    let mut game = Sim::new(BLAST);
    for n in 0..=5 {
        let (orders, a, _) = game.run(beach(n, 5), n != 0);
        let use_wave = matches!(n, 0 | 1 | 5);
        assert_eq!(orders.contains(&"pulse".to_owned()), use_wave, "tick {n}");
        assert_eq!(a.events.contains(&"mind_pulse"), use_wave);
        if use_wave {
            assert_eq!(orders, ["pulse"]);
            assert!(a.psychic.is_empty());
        }
    }
}

#[test]
fn no_pulse_without_a_safe_offer_and_multiple_susceptible_victims() {
    for change in [
        "[Blast]\nAffectsAllies=yes",
        "[I]\nImmuneToPsionicWeapons=yes",
        "[I]\nStrength=300",
        "[Blast]\nCellSpread=1",
        "[Wave]\nSuicide=yes",
    ] {
        let mut game = Sim::new(&format!("{BLAST}{change}"));
        assert!(
            !game.run(beach(0, 5), true).1.events.contains(&"mind_pulse"),
            "{change}"
        );
    }
    for case in 0..4 {
        let mut v = beach(0, if case == 0 { 2 } else { 5 });
        match case {
            1 => v["units"][0]["deployed"] = json!(true),
            2 => v["actions"]
                .as_array_mut()
                .unwrap()
                .retain(|a| a["kind"] != "deploy"),
            3 => {
                for e in &mut v["enemies"].as_array_mut().unwrap()[2..] {
                    e["x"] = json!(15);
                }
            }
            _ => {}
        }
        assert!(
            !Sim::new(BLAST)
                .run(v, true)
                .1
                .events
                .contains(&"mind_pulse"),
            "case {case}"
        );
    }
}

#[test]
fn two_casters_do_not_pay_for_the_same_group_twice() {
    let mut v = beach(0, 5);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(body("b", "YURI", 11));
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"second","kind":"deploy","unit":"b"}));
    let (orders, _, _) = Sim::new(BLAST).run(v, true);
    assert_eq!(
        orders
            .iter()
            .filter(|c| matches!(c.as_str(), "pulse" | "second"))
            .count(),
        1
    );
}

const GATE: &str = "[BuildingTypes]\n5=POST\n[POST]\nPrimary=Gun\nStrength=700\nArmor=steel\n\
    [I]\nPrimary=Rifle\n[Rifle]\nProjectile=P\nDamage=10\nRange=4\nROF=20\nWarhead=WH\n";
fn rush(i: u32, x: i32) -> Value {
    let mut v = beach(i, 8);
    let u = &mut v["units"][0];
    u["x"] = json!(x);
    u["mission"] = json!("Guard");
    u["moving"] = json!(false);
    for (j, e) in v["enemies"].as_array_mut().unwrap().iter_mut().enumerate() {
        e["x"] = json!(14);
        // At (11,7) only the two on the centre row are within radius 3.
        // At (12,7) all eight can be hit.
        e["y"] = json!(6 + (j + 2) % 3);
    }
    v["buildings"] =
        json!([{"id":"gate","type":"POST","category":"building","x":11,"y":6,"health":90}]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"step","kind":"move","unit":format!("new{i}"),"x":12,"y":7}));
    v["terrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":12,"y":7,"kind":0}));
    v
}

#[test]
fn a_rifle_screen_at_a_post_can_justify_a_short_move_before_a_pulse() {
    let mut game = Sim::new(&format!("{BLAST}{GATE}"));
    for i in 0..=1 {
        let (orders, a, _) = game.run(rush(i, 10), i == 1);
        assert_eq!(orders, ["step"], "{i} {:?}", a.events);
        assert!(a.psychic.is_empty());
    }
    let mut in_flight = rush(2, 11);
    let u = &mut in_flight["units"][0];
    u["mission"] = json!("Move");
    u["moving"] = json!(true);
    u["destinationX"] = json!(12);
    u["destinationY"] = json!(7);
    let (orders, a, _) = game.run(in_flight, true);
    assert!(
        orders.is_empty() && a.psychic.is_empty() && a.events.contains(&"mind_step"),
        "{orders:?} {:?}",
        a.events
    );
    assert_eq!(game.run(rush(3, 12), true).0, ["pulse"]);
    let (orders, a, _) = game.run(rush(4, 10), true);
    assert!(
        !orders
            .iter()
            .any(|x| matches!(x.as_str(), "pulse" | "step")),
        "{orders:?} {:?}",
        a.events
    );
}

#[test]
fn a_third_target_on_the_radius_allows_an_immediate_pulse_in_transit() {
    let mut game = Sim::new(&format!("{BLAST}{GATE}"));
    assert_eq!(game.run(rush(0, 10), true).0, ["step"]);
    let mut v = rush(1, 11);
    let u = &mut v["units"][0];
    u["mission"] = json!("Move");
    u["moving"] = json!(true);
    u["destinationX"] = json!(12);
    u["destinationY"] = json!(7);
    v["enemies"][0]["y"] = json!(7);
    let (orders, a, _) = game.run(v, true);
    assert_eq!(orders, ["pulse"]);
    assert!(a.events.contains(&"mind_pulse") && a.psychic.is_empty());
}

#[test]
fn a_receding_or_unsafe_screen_does_not_keep_the_caster() {
    for case in [
        "no cover",
        "unfinished",
        "hurt",
        "scattered",
        "blocked",
        "hidden",
        "no deploy",
        "armor",
        "occupied",
        "blocked path",
        "moving away",
    ] {
        let mut game = Sim::new(&format!("{BLAST}{GATE}"));
        let mut v = rush(0, 10);
        match case {
            "no cover" => v["buildings"] = json!([]),
            "unfinished" => v["buildings"][0]["underConstruction"] = json!(true),
            "hurt" => v["units"][0]["health"] = json!(30),
            "scattered" => v["enemies"].as_array_mut().unwrap().truncate(4),
            "hidden" => v["terrain"] = json!([]),
            "blocked" => v["terrain"][3]["kind"] = json!(3),
            "no deploy" => v["actions"]
                .as_array_mut()
                .unwrap()
                .retain(|a| a["kind"] != "deploy"),
            "armor" => v["enemies"]
                .as_array_mut()
                .unwrap()
                .push(body("enemy", "APOC", 15)),
            "occupied" => v["units"]
                .as_array_mut()
                .unwrap()
                .push(body("ally", "APOC", 12)),
            "blocked path" => v["terrain"][1]["kind"] = json!(3),
            "moving away" => {
                let u = &mut v["units"][0];
                u["mission"] = json!("Move");
                u["moving"] = json!(true);
                u["destinationX"] = json!(9);
                u["destinationY"] = json!(7);
            }
            _ => unreachable!(),
        }
        let (orders, a, _) = game.run(v, true);
        assert!(
            !orders.iter().any(|o| o == "step" || o == "charge"),
            "{case} {orders:?} {:?}",
            a.events
        );
    }
}

#[test]
fn a_short_approach_must_be_abandoned_if_the_screen_breaks_up() {
    let mut game = Sim::new(&format!("{BLAST}{GATE}"));
    assert_eq!(game.run(rush(0, 10), true).0, ["step"]);
    let mut v = rush(1, 11);
    v["enemies"].as_array_mut().unwrap().truncate(2);
    let u = &mut v["units"][0];
    u["moving"] = json!(true);
    u["mission"] = json!("Move");
    u["destinationX"] = json!(12);
    u["destinationY"] = json!(7);
    let (orders, a, _) = game.run(v, true);
    assert!(!a.events.contains(&"mind_step"));
    assert_eq!(orders.len(), 1);
    assert!(orders[0].starts_with("cast"));
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn stock_pulse_can_stop_conscripts_but_never_targets_armor() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        return;
    };
    let mut game = Sim::new("");
    game.book = crate::rules::Book::load(
        &crate::rules::Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let p = game
        .book
        .get("YURI", "infantry", 0, None)
        .psychic_pulse()
        .unwrap();
    assert_eq!(p.damage(&game.book.get("HTNK", "vehicle", 0, None)), 0);
    let mut v = beach(0, 5);
    for e in v["enemies"].as_array_mut().unwrap() {
        e["type"] = json!("E2");
    }
    assert_eq!(game.run(v, true).0, ["pulse"]);

    // Mirror the short approach to a post on flat ground. Range and
    // damage come from stock rules. No move aliases or power required.
    let mut v = beach(0, 20);
    v["units"][0]["capabilities"] = json!(["march"]);
    v["buildings"] =
        json!([{"id":"gate","type":"YAGGUN","category":"building","x":11,"y":6,"health":100}]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .retain(|o| o["kind"] != "move");
    for x in 9..=12 {
        for y in 5..=9 {
            v["terrain"]
                .as_array_mut()
                .unwrap()
                .push(json!({"x":x,"y":y,"kind":0}));
        }
    }
    for (i, e) in v["enemies"].as_array_mut().unwrap().iter_mut().enumerate() {
        e["type"] = json!("E2");
        e["x"] = json!(14 + i / 8);
        e["y"] = json!([7, 6, 8, 5, 9, 4, 10, 3][i % 8]);
    }
    let mut post = Sim::new("");
    post.book = game.book;
    let (orders, a, _) = post.run(v, true);
    assert_eq!(orders, ["r:0:march:new0:12:8"], "{:?}", a.events);
}
