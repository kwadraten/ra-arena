use super::*;

fn scene(i: u32, code: &str, x: i32) -> Value {
    let mut v = base(i, 1);
    let u = &mut v["units"][0];
    u["type"] = json!(code);
    u["capabilities"] = json!(["attack_move_target"]);
    if code == "JUMPJET" {
        u["category"] = json!("infantry");
    } else {
        u["maxAmmo"] = json!(1);
        u["ammo"] = json!(1);
    }
    let e = &mut v["enemies"][0];
    e["type"] = json!("DESO");
    e["category"] = json!("infantry");
    e["x"] = json!(x);
    v
}

#[test]
fn an_interceptor_needs_ammunition_an_open_corridor_and_an_unclaimed_actor() {
    for code in ["ORCA", "BEAG", "JUMPJET"] {
        let v = scene(1, code, 10);
        let mut s = Scene::default();
        assert!(
            s.step(v.clone(), false, true, true).orders.is_empty(),
            "{code}"
        );
        assert_eq!(
            s.advance(scene(2, code, 10)).orders,
            ["strike2_0"],
            "{code}"
        );
        let mut covered = v.clone();
        add(
            &mut covered,
            "enemies",
            json!({"id":"aa","type":"NASAM","category":"building","x":13,"y":7}),
        );
        assert!(
            Scene::default().advance(covered).orders.is_empty(),
            "{code}"
        );
        if code != "JUMPJET" {
            let mut s = Scene::default();
            for (i, ammo, max, reload) in [(1, 0, 1, false), (2, 0, 1, true), (3, 1, 2, true)] {
                let mut empty = scene(i, code, 10);
                let plane = &mut empty["units"][0];
                plane["ammo"] = json!(ammo);
                plane["maxAmmo"] = json!(max);
                plane["reloading"] = json!(reload);
                assert!(s.advance(empty).orders.is_empty(), "{code} step {i}");
                assert!(s.state.live.is_empty());
            }
            assert_eq!(
                s.advance(scene(4, code, 10)).orders,
                ["strike4_0"],
                "{code}"
            );
        }
    }
}

#[test]
fn a_ready_plane_covers_a_remote_post_before_waiting_for_a_new_wing() {
    let patrol = |i| scene(i, "BEAG", 23);
    let waiting = || Scene {
        trophy: true,
        ..Default::default()
    };
    let mut s = waiting();
    assert_eq!(s.advance(patrol(1)).orders, ["strike1_0"]);
    assert_eq!(s.state.live.len(), 1);
    let next = s.advance(patrol(2));
    assert!(next.orders.is_empty() && !next.tasks.events.contains(&"wing_waits"));
    assert_eq!(s.state.live.len(), 1);
    let mut vanished = patrol(3);
    vanished["actions"] = json!([]);
    vanished["enemies"] = json!([]);
    assert!(
        s.advance(vanished)
            .tasks
            .events
            .contains(&"sortie_interrupted")
    );
    assert!(s.state.live.is_empty());
    assert!(s.advance(patrol(4)).orders.is_empty());
    assert_eq!(s.advance(patrol(5)).orders, ["strike5_0"]);
    for (case, x, off, offered) in [
        ("outside", 25, false, true),
        ("disabled", 23, true, true),
        ("no attack", 23, false, false),
    ] {
        let mut s = waiting();
        s.no_intercept = off;
        let mut v = scene(1, "BEAG", x);
        if !offered {
            v["actions"] = json!([]);
        }
        assert!(s.advance(v).tasks.events.contains(&"wing_waits"), "{case}");
    }
}

#[test]
fn only_a_full_menu_allows_a_capable_plane_to_use_the_visible_contact() {
    let crowded = |i, n| {
        let mut v = scene(i, "ORCA", 10);
        let offer = |j| json!({"kind":"attack","id":format!("a{j}"),"unit":"other","target":format!("e{i}")});
        v["actions"] = Value::Array((0..n).map(offer).collect());
        v
    };
    let mut missing = crowded(1, 380);
    missing["units"][0]["ammo"] = Value::Null;
    assert!(Scene::default().advance(missing).orders.is_empty());
    let mut protected = crowded(1, 380);
    add(
        &mut protected,
        "enemies",
        json!({"id":"aa","type":"NASAM","category":"building","x":13,"y":7}),
    );
    assert!(Scene::default().advance(protected).orders.is_empty());
    let mut shared = crowded(1, 380);
    add(
        &mut shared,
        "enemies",
        json!({"id":"other","type":"I","category":"infantry","x":10,"y":7}),
    );
    let mut pair = Scene::default();
    assert_eq!(pair.advance(shared).orders.len(), 1);
    assert!(
        pair.state.live.is_empty(),
        "a cell receipt cannot identify one of two infantry"
    );
    let mut s = Scene::default();
    assert!(s.advance(crowded(1, 379)).orders.is_empty());
    let mut no = crowded(2, 380);
    no["units"][0]["capabilities"] = json!([]);
    assert!(s.advance(no).orders.is_empty());
    let rejected = s.step(crowded(3, 384), false, false, false);
    assert_eq!(rejected.orders, ["r:3:attack_move_target:a3_0:e3"]);
    assert!(s.state.live.is_empty());
    assert_eq!(
        s.advance(crowded(4, 384)).orders,
        ["r:4:attack_move_target:a4_0:e4"]
    );
    assert_eq!(s.state.live.len(), 1);
    assert!(s.advance(crowded(5, 384)).orders.is_empty());
}

#[test]
fn declining_a_covered_shot_does_not_send_a_rocketeer_through_the_same_guns() {
    let raid = |i| {
        let mut v = scene(i, "JUMPJET", 10);
        v["units"][0]["capabilities"] = json!(["march", "attack_march"]);
        add(
            &mut v,
            "enemies",
            json!({"id":"factory","type":"GAWEAP","category":"building","x":30,"y":7}),
        );
        v
    };
    let mut s = Scene::default();
    let mut with_gun = raid(1);
    add(
        &mut with_gun,
        "enemies",
        json!({"id":"aa","type":"NASAM","category":"building","x":13,"y":7}),
    );
    assert!(s.advance(with_gun).orders.is_empty());
    assert!(s.advance(raid(2)).orders.is_empty(), "recently lost gun");
    assert_eq!(Scene::default().advance(raid(1)).orders, ["strike1_0"]);
}

#[test]
fn only_the_planes_actually_sent_on_a_bombing_run_are_unavailable_for_interception() {
    for (case, send, limit, intercept) in [
        ("dropped", false, 2, Some("strike2_0")),
        ("one slot", true, 1, Some("strike2_1")),
        ("both away", true, 2, None),
    ] {
        let mut s = Scene {
            trophy: true,
            ..Default::default()
        };
        let view = |i| {
            let mut v = base(i, 2);
            for u in v["units"].as_array_mut().unwrap() {
                u["capabilities"] = json!(["fire_ground"]);
                u["ammo"] = json!(1);
                u["maxAmmo"] = json!(1);
            }
            v
        };
        let mut launch = view(1);
        launch["maxOrdersPerStep"] = json!(limit);
        launch["actions"] = json!([]);
        launch["enemies"] = json!([]);
        let attempt = s.step(launch, false, false, send);
        assert_eq!(attempt.orders.len(), limit, "{case}");
        assert!(attempt.tasks.events.contains(&"wing_leaves"), "{case}");
        let mut alarm = view(2);
        alarm["enemies"] = scene(2, "BEAG", 10)["enemies"].clone();
        let local = s.advance(alarm);
        assert_eq!(
            local.orders,
            intercept.into_iter().collect::<Vec<_>>(),
            "{case}"
        );
        assert_eq!(local.tasks.verified, 0, "{case}");
    }
}
