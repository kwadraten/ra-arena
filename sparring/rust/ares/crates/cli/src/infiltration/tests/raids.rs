use super::*;
mod continuity;

fn distant(i: u32) -> Value {
    let mut v = view(i);
    v["units"].as_array_mut().unwrap().truncate(1);
    v["enemies"][0]["x"] = json!(106);
    v["enemies"][1]["x"] = json!(100);
    v["actions"].as_array_mut().unwrap().truncate(1);
    for k in v["exploredTerrain"].as_array_mut().unwrap() {
        k["cells"] = json!("g".repeat(124));
    }
    v
}

#[test]
fn lone_agent_leaves_home_before_a_screen_is_available() {
    let mut s = Scene::new();
    let (o, a) = s.run(distant(0), "shared");
    assert!(a.events.contains(&"raid_cash"), "{:?}", a.events);
    assert_eq!(o.len(), 1);
    assert!(o[0].starts_with("r:0:march:s0:"));
    assert!(s.run(distant(1), "shared").0.is_empty());
    let mut v = distant(2);
    v["units"][0]["x"] = json!(11);
    assert!(s.run(v, "shared").0.is_empty());
}

#[test]
fn mask_and_route_receipts_survive_aliases_and_budget_drops() {
    let masked = |i| {
        let mut v = distant(i);
        v["actions"].as_array_mut().unwrap().push(
            json!({"id":"mask","kind":"disguise","unit":format!("s{i}"),"target":format!("m{i}")}),
        );
        v
    };
    let mut s = Scene::new();
    s.run(masked(0), "drop");
    assert_eq!(s.run(masked(1), "").0, ["mask"]);
    s.run(distant(2), "drop");
    let o = s.run(distant(3), "").0;
    assert!(o.first().is_some_and(|q| q.starts_with("r:3:march:s3:")));
    assert!(s.run(distant(4), "").0.is_empty());
}

#[test]
fn enemy_detector_at_site_excludes_target_even_from_fallback() {
    let mut s = Scene::new();
    assert_eq!(s.run(distant(0), "").0.len(), 1);
    let mut v = distant(1);
    v["enemies"][1]["type"] = json!("DOG");
    v["enemies"][1]["x"] = json!(105);
    let (o, a) = s.run(v, "shared");
    assert_eq!(o, ["r:1:stop:s1"], "{:?}", a.events);
    assert_eq!(a.verified, 0);
}

#[test]
fn route_around_a_detector_on_the_direct_line() {
    let mut v = distant(0);
    v["enemies"][1]["type"] = json!("DOG");
    v["enemies"][1]["x"] = json!(42);
    v["exploredTerrain"] = Value::Array(
        (1..40)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(124)}))
            .collect(),
    );
    let o = Scene::new().run(v, "").0;
    assert_eq!(o.len(), 1);
    let p: Vec<_> = o[0]
        .split(':')
        .skip(4)
        .map(|s| s.parse::<i32>().unwrap())
        .collect();
    assert_eq!(p.len(), 2);
    assert!(
        !Hazard {
            center: Cell(42, 10),
            reach: 6,
            age: 0,
            visible: true
        }
        .blocks(Cell(10, 10), Cell(p[0], p[1]))
    );
}

#[test]
fn no_team_needed_for_viable_long_range_job_but_respect_cash_reserve() {
    let mut s = Scene::new();
    let mut v = distant(0);
    v["units"] = json!([]);
    v["actions"] = json!([{"id":"make","kind":"produce","type":"SPY","category":"infantry"}]);
    v["economy"]["credits"] = json!(1800);
    s.run(v.clone(), "");
    assert!(s.want.iter().any(|(_, k)| *k == "SPY"));
    v["economy"]["credits"] = json!(1100);
    s.run(v, "");
    assert!(s.want.is_empty());
}
