use super::*;
use crate::{
    execute::resolve,
    geography::Geography,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::json;

fn point(x: i32, y: i32) -> Sample {
    Sample {
        point: Dot(x, y, 0),
        drift: None,
    }
}

#[test]
fn quantization_and_bounds() {
    for (raw, expected) in [
        (json!({"x":0,"y":131056,"z":-16}), Some(Dot(0, 8191, -1))),
        (json!({"x":1,"y":0,"z":0}), None),
        (json!({"x":0,"y":131072,"z":0}), None),
        (json!({"x":0,"y":0,"z":i32::MIN}), None),
        (json!({"x":0,"y":0}), None),
    ] {
        assert_eq!(Dot::parse(&raw), expected, "{raw}");
    }
}

#[test]
fn multiple_samples_are_not_projectile_ids() {
    let initial = [point(30, 30), point(80, 90)];
    let mut next = [point(100, 90), point(50, 30)];
    assert!(infer(&initial, &mut next).is_empty());
    let mut last = [point(69, 30), point(122, 90)];
    let moves = infer(&next, &mut last);
    assert_eq!(moves.len(), 2);
    assert_eq!(moves[0].to, Dot(88, 30, 0));
    assert_eq!(moves[1].to, Dot(144, 90, 0));
    let mut bent = [point(52, 50)];
    assert!(infer(&next, &mut bent).is_empty());
}

#[test]
fn ambiguous_or_static_samples_reset_velocity() {
    for (old, new) in [
        (vec![point(10, 10), point(10, 10)], vec![point(30, 10)]),
        (vec![point(10, 10), point(11, 10)], vec![point(30, 10)]),
        (vec![point(10, 10)], vec![point(30, 10), point(31, 10)]),
        (vec![point(10, 10)], vec![point(10, 10)]),
        (vec![point(10, 10)], vec![point(60, 10)]),
        (
            vec![point(10, 10)],
            vec![Sample {
                point: Dot(30, 10, 4),
                drift: None,
            }],
        ),
    ] {
        let mut last = new;
        assert!(infer(&old, &mut last).is_empty());
        assert!(last.iter().all(|p| p.drift.is_none()), "{old:?}, {last:?}");
    }
}

struct Scene {
    book: Book,
    map: Geography,
    tracker: Registry,
    evasion: Evasion,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            book: compile(
                "[VehicleTypes]\n5=CART\n[CART]\nSpeed=8\nCost=700\nStrength=300\nArmor=heavy\nPrimary=Gun",
            ),
            map: Default::default(),
            tracker: Default::default(),
            evasion: Default::default(),
        }
    }
}
fn frame(t: u32) -> Value {
    json!({"tick":t,"frame":16*t,"rally":[8,7],"maxOrdersPerStep":2,
         "units":[{"id":format!("own{t}"),"x":10,"y":7,"type":"CART","category":"vehicle","health":100,"veterancy":0}],
         "buildings":[],"production":[],"neutralBuildings":[],
         "actions":[{"kind":"move","id":format!("step{t}"),"unit":format!("own{t}"),"x":10,"y":8}],
         "enemies":[{"id":"enemy","x":5,"y":7,"type":"APOC","category":"vehicle"}],
         "enemyProjectiles":[{"x":(168-60+20*t)*16,"y":120*16,"z":0}],
         "terrain":[{"x":10,"y":8,"kind":0}],"exploredTerrain":[]})
}

impl Scene {
    fn step(&mut self, v: Value, locked: bool, submit: bool) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.tracker.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let turn = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &self.book,
            map: &self.map,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        if locked {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = vec![];
        self.evasion.plan(&turn, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        self.evasion
            .submitted(&turn, if submit { &orders } else { &[] });
        (orders, tasks)
    }
    fn ready() -> Self {
        let mut s = Self::default();
        for i in 0..2 {
            assert!(s.step(frame(i), false, true).0.is_empty());
        }
        s
    }
}

#[test]
fn submitted_is_not_a_confirmed_dodge() {
    let mut s = Scene::ready();
    let (orders, tasks) = s.step(frame(2), false, true);
    assert_eq!(orders, ["step2"]);
    assert_eq!(tasks.events, ["evasion_claim"]);
    assert_eq!(tasks.verified, 0);
    assert_eq!(s.evasion.rest, Some(32));
    let mut arrived = frame(3);
    arrived["units"][0]["y"] = json!(8);
    let (orders, tasks) = s.step(arrived, false, true);
    assert!(orders.is_empty());
    assert_eq!(tasks.events, ["evasion_offset_observed"]);
    assert_eq!(tasks.verified, 0);
    assert!(s.evasion.sent.is_none());
}

#[test]
fn budget_loss_and_disappearance_release_claim() {
    let mut s = Scene::ready();
    assert_eq!(s.step(frame(2), false, false).0, ["step2"]);
    assert!(s.evasion.sent.is_none() && s.evasion.rest.is_none());
    let mut s = Scene::ready();
    s.step(frame(2), false, true);
    let mut gone = frame(3);
    gone["units"] = json!([]);
    gone["actions"] = json!([]);
    let (_, task) = s.step(gone, false, true);
    assert_eq!(task.events, ["evasion_unconfirmed"]);
    assert_eq!(task.interrupted, 1);
    assert!(s.evasion.sent.is_none());
}

#[test]
fn locked_low_value_and_bad_geometry_do_not_override_other_plans() {
    for case in [
        "locked",
        "invalid-rank",
        "unknown",
        "expensive",
        "moving",
        "no-damage",
        "at-cap",
        "blocked",
        "crowded",
        "long",
        "no-offer",
        "missing",
        "ambiguous",
        "overload",
    ] {
        let mut v = frame(2);
        match case {
            "invalid-rank" => v["units"][0]["veterancy"] = json!(2),
            "unknown" => v["units"][0]["veterancy"] = Value::Null,
            "expensive" => v["units"][0]["type"] = json!("APOC"),
            "moving" => v["units"][0]["x"] = json!(11),
            "no-damage" => v["enemies"] = json!([]),
            "at-cap" => v["maxOrdersPerStep"] = json!(0),
            "blocked" => v["terrain"][0]["kind"] = json!(3),
            "crowded" => v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"blocking","type":"I","x":10,"y":8})),
            "long" => v["actions"][0]["y"] = json!(9),
            "no-offer" => v["actions"] = json!([]),
            "missing" => v["enemyProjectiles"] = Value::Null,
            "ambiguous" => {
                v["enemyProjectiles"] = json!([v["enemyProjectiles"][0], v["enemyProjectiles"][0]])
            }
            "overload" => {
                v["enemyProjectiles"] =
                    json!(vec![v["enemyProjectiles"][0].clone(); MAX_POINTS + 1])
            }
            _ => {}
        }
        let (orders, tasks) = Scene::ready().step(v, case == "locked", true);
        assert!(orders.is_empty() && tasks.events.is_empty(), "{case}");
    }
}

#[test]
fn skip_rewind_missing_and_recovery() {
    for time in [0, 1, 3, 16] {
        let mut jumped = frame(2);
        jumped["frame"] = json!(time * 16);
        assert!(
            Scene::ready().step(jumped, false, true).0.is_empty(),
            "{time}"
        );
    }
    let mut s = Scene::ready();
    let mut empty = frame(2);
    empty["enemyProjectiles"] = json!([]);
    s.step(empty, false, true);
    for i in 0..3 {
        let mut v = frame(i);
        v["frame"] = json!((i + 3) * 16);
        assert_eq!(!s.step(v, false, true).0.is_empty(), i == 2);
    }
}

#[test]
fn bounded_prediction_for_all_headings_and_quantization() {
    for (dx, dy) in [
        (20, 0),
        (12, 12),
        (0, 20),
        (-12, 12),
        (-20, 0),
        (-12, -12),
        (0, -20),
        (12, -12),
    ] {
        for error in -1..=1 {
            let a = [point(200 - 2 * dx, 200 - 2 * dy)];
            let mut b = [point(200 - dx + error, 200 - dy - error)];
            let mut c = [point(200, 200)];
            infer(&a, &mut b);
            let m = infer(&b, &mut c);
            assert_eq!(m.len(), 1, "({dx},{dy}), {error}");
            assert!((m[0].to.0 - 200 - dx).abs() <= 1 && (m[0].to.1 - 200 - dy).abs() <= 1);
        }
    }
}

#[test]
fn approach_is_not_enough_if_extrapolated_path_misses() {
    for (start, step, y) in [
        (168, 20, 120),
        (108, 20, 128),
        (200, -20, 120),
        (108, 20, 136),
        (158, 4, 120),
    ] {
        let mut s = Scene::default();
        for i in 0..3 {
            let mut v = frame(i);
            v["enemyProjectiles"] = json!([{"x":(start+step*(i as i32))*16,"y":y*16,"z":0}]);
            assert!(
                s.step(v, false, true).0.is_empty(),
                "start={start} step={step} y={y} i={i}"
            );
        }
    }
}

#[test]
fn no_backtracking_into_another_hazard_or_existing_group() {
    for case in [
        "adjacent hazard",
        "extra crowd",
        "no cover",
        "enemy ahead",
        "immobile",
        "slow",
        "transport",
    ] {
        let mut s = Scene::default();
        let extra = match case {
            "slow" => "Speed=3",
            "immobile" => "Cost=1400\nSpeed=0",
            "transport" => "Passengers=1",
            _ => "",
        };
        s.book = compile(&format!(
            "[VehicleTypes]\n5=CART\n[CART]\nSpeed=8\nCost=700\nStrength=300\nArmor=heavy\nPrimary=Gun\n{extra}"
        ));
        for i in 0..3 {
            let mut v = frame(i);
            match case {
                "adjacent hazard" => v["enemyProjectiles"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"x":168*16,"y":136*16,"z":0})),
                "extra crowd" => v["units"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"b","type":"I","x":10,"y":9})),
                "no cover" => v["terrain"] = json!([]),
                "enemy ahead" => v["enemies"][0]["y"] = json!(9),
                _ => {}
            }
            assert!(s.step(v, false, true).0.is_empty(), "{case}: {i}");
        }
    }
}

#[test]
fn costly_and_promoted_vehicles_weigh_a_feasible_sidestep() {
    for (code, price, rank, speed, arrival, locked, expected) in [
        ("SREF", 1200, 0, 4, 20, false, true),
        ("APOC", 1750, 3, 4, 20, false, true),
        ("CART", 700, 1, 8, 20, false, true),
        ("CART", 700, 3, 8, 20, true, false),
        ("CART", 700, 2, 8, 20, false, false),
        ("SREF", 1200, 0, 4, 16, false, false),
        ("SREF", 1200, 0, 3, 20, false, false),
        ("SREF", 1200, 0, 4, 34, false, false),
    ] {
        let mut s = Scene::default();
        let hp = if code == "APOC" { 800 } else { 200 };
        s.book = compile(&format!(
            "[VehicleTypes]\n5=CART\n6=SREF\n[{code}]\nSpeed={speed}\nCost={price}\nStrength={hp}\nArmor=heavy\nPrimary=Gun\n[Gun]\nDamage=210"
        ));
        for i in 0..3 {
            let mut v = frame(i);
            v["units"][0]["type"] = json!(code);
            v["units"][0]["veterancy"] = json!(rank);
            v["enemyProjectiles"][0]["x"] = json!((168 - arrival - 40 + 20 * i as i32) * 16);
            let (orders, a) = s.step(v, locked, true);
            assert_eq!(
                orders.len() == 1,
                i == 2 && expected,
                "{code}/{rank} speed={speed} distance={arrival} tick={i} locked={locked}"
            );
            if !orders.is_empty() {
                assert_eq!(orders, ["step2"]);
                assert!(a.events.contains(&"evasion_priority"));
            }
        }
    }
}

#[test]
fn lost_step_does_not_turn_into_a_confirmed_offset() {
    let mut s = Scene::ready();
    assert_eq!(s.step(frame(2), false, true).0, ["step2"]);
    let mut later = frame(5);
    later["units"][0]["y"] = json!(8);
    let (_, activity) = s.step(later, false, true);
    assert_eq!(activity.events, ["evasion_gap"]);
    assert_eq!(activity.verified, 0);
    assert!(s.evasion.rest.is_none());
}
