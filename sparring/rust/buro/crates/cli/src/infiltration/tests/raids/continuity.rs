use super::*;

#[test]
fn remembered_objective_requires_reobservation_and_a_fresh_offer() {
    let mut s = Scene::new();
    let mut v = distant(0);
    v["units"] = json!([]);
    v["actions"] = json!([]);
    s.run(v, "remember");
    let visit = |i: u32| {
        let mut v = distant(i);
        v["units"][0]["x"] = json!(9 + i);
        v["enemies"] = json!([]);
        v["actions"] = json!([]);
        v
    };
    let (o, a) = s.run(visit(1), "remember");
    assert!(a.events.contains(&"raid_revisit"), "{:?}", a.events);
    assert_eq!(o.len(), 1);
    for i in 2..=90 {
        let (o, a) = s.run(visit(i), "remember");
        assert!(!o.contains(&"in".to_owned()));
        assert!(!a.events.contains(&"raid_infiltrate"));
    }
    let mut v = visit(91);
    v["enemies"] = json!([{"id":"visible-now","owner":"red","type":"NAREFN","category":"building","x":106,"y":10,"health":100}]);
    v["actions"] =
        json!([{"id":"present","unit":"s91","kind":"infiltrate","target":"visible-now"}]);
    assert_eq!(s.run(v, "remember").0, ["present"]);
    let mut v = visit(92);
    v["units"] = json!([]);
    v["economy"]["credits"] = json!(4500);
    let (_, a) = s.run(v, "remember");
    assert_eq!(a.verified, 0);
    assert!(a.events.contains(&"raid_missing") || a.events.contains(&"raid_entry_unconfirmed"));
}

#[test]
fn switching_owner_ends_old_trip() {
    let mut s = Scene::new();
    let _ = s.run(distant(0), "remember");
    let mut v = distant(1);
    v["enemies"][0]["owner"] = json!("third");
    let (o, a) = s.run(v, "remember");
    assert!(a.events.contains(&"raid_target_lost"), "{:?}", a.events);
    assert_eq!(o, ["r:1:stop:s1"]);
}

#[test]
fn waypoint_keeps_original_flank_even_if_detector_moves() {
    let mut s = Scene::new();
    let mut v = distant(0);
    v["enemies"][1]["type"] = json!("DOG");
    v["enemies"][1]["x"] = json!(42);
    v["exploredTerrain"] = Value::Array(
        (1..40)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(124)}))
            .collect(),
    );
    let (o, a) = s.run(v, "");
    assert!(a.events.contains(&"raid_detour"));
    let flank = s.cell.diagnostic().unwrap()["flank"].clone();
    assert!(flank.is_array());
    assert_eq!(o.len(), 1);
    let mut v = distant(1);
    v["units"][0]["x"] = json!(11);
    let (o, _) = s.run(v, "");
    assert!(o.is_empty());
    assert_eq!(s.cell.diagnostic().unwrap()["flank"], flank);
}

fn patrolled(i: u32) -> Value {
    let mut v = distant(i);
    v["enemies"][1]["type"] = json!("DOG");
    v["enemies"][1]["x"] = json!(105);
    v
}

#[test]
fn patrol_closes_the_door_without_forgetting_the_target() {
    let mut s = Scene::new();
    s.run(distant(0), "");
    s.run(patrolled(1), "drop");
    let (o, a) = s.run(patrolled(2), "");
    assert_eq!(o, ["r:2:stop:s2"], "{:?}", a.events);
    let (o, a) = s.run(patrolled(3), "");
    assert!(a.events.contains(&"raid_stage"), "{:?}", a.events);
    let p: Vec<_> = o[0]
        .split(':')
        .skip(4)
        .map(|x| x.parse::<i32>().unwrap())
        .collect();
    assert!(Cell(p[0], p[1]).d(Cell(106, 10)) >= 144);
    let (_, a) = s.run(distant(4), "");
    assert!(a.events.contains(&"raid_window"));
    assert!(!a.events.contains(&"raid_abort"));
    assert_eq!(s.cell.diagnostic().unwrap()["started"], 0);
}

#[test]
fn permanent_blockade_releases_the_spy_back_to_cover() {
    let mut s = Scene::new();
    let spy = |mut v: Value| {
        v["units"][0]["x"] = json!(70);
        v
    };
    let mut start = distant(0);
    start["units"][0]["x"] = json!(60);
    s.run(start, "");
    for i in 1..=31 {
        let mut v = patrolled(i);
        v["units"][0]["x"] = json!((60 + i).min(70));
        let (o, a) = s.run(v, "");
        assert!(!o.iter().any(|x| x == "in"));
        if i == 31 {
            assert!(a.events.contains(&"raid_guarded"), "{:?}", a.events);
        }
    }
    let (o, a) = s.run(spy(patrolled(32)), "");
    assert!(a.events.contains(&"raid_return"), "{:?}", a.events);
    assert!(o[0].starts_with("r:32:march:s32:"));
    assert!(o[0].split(':').nth(4).unwrap().parse::<i32>().unwrap() < 20);
    assert!(s.run(spy(patrolled(33)), "").0.is_empty());
}

#[test]
fn faster_pursuer_does_not_cancel_a_moving_entry_at_the_door() {
    let mut s = Scene::new();
    s.run(distant(0), "");
    for i in 1..=88 {
        let mut v = distant(i);
        v["units"][0]["x"] = json!(10 + i);
        s.run(v, "");
    }
    for i in 89..=93 {
        let mut v = if i >= 92 { patrolled(i) } else { distant(i) };
        v["units"][0]["x"] = json!(10 + i);
        let (o, a) = s.run(v, "");
        assert!(o.is_empty(), "{o:?} {:?}", a.events);
        assert_eq!(a.events.contains(&"raid_finish_entry"), i >= 92);
        assert_eq!(a.verified, 0);
    }
    let mut held = false;
    for i in 94..=104 {
        let mut v = patrolled(i);
        v["units"][0]["x"] = json!(103);
        let (o, _) = s.run(v, "");
        held |= o.iter().any(|x| x.contains(":stop:"));
    }
    assert!(held, "a blocked entry should not pin a spy forever");
}
