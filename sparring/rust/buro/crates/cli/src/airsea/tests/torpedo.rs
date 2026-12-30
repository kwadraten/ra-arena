//! The generic ship planner also serves mixed navies outside Naval War.
use super::*;
use crate::options::{MatchMode, Policy};

fn hulls() -> Scene {
    Scene {
        book: compile(
            "[VehicleTypes]\n1=SUB\n2=BSUB\n3=DRED\n[BuildingTypes]\n1=NAYARD\n2=NACNST\n\
             [SUB]\nNaval=yes\nUnderwater=yes\nCost=900\nNavalTargeting=5\nLandTargeting=1\nSpeed=6\nStrength=600\nPrimary=Fish\n\
             [BSUB]\nNaval=yes\nUnderwater=yes\nCost=900\nNavalTargeting=5\nLandTargeting=2\nSpeed=6\nStrength=700\nPrimary=Fish\nSecondary=Rocket\n\
             [DRED]\nNaval=yes\nSpeed=4\nStrength=800\nPrimary=Rocket\n\
             [Fish]\nDamage=100\nRange=7\nROF=60\nWarhead=AP\nProjectile=Shot\n[Shot]\nAG=yes\n\
             [AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n\
             [Rocket]\nDamage=1\nSpawner=yes\nRange=20\nMinimumRange=8\nROF=80\n\
             [NAYARD]\nNaval=yes\nStrength=1000\n[NACNST]\nConstructionYard=yes\nStrength=1000",
        ),
        ..Default::default()
    }
}

fn sea(i: u32, code: &str, target: &str, range: i32) -> Value {
    let mut v = base(i, 0);
    v["buildings"] = json!([{"id":"dock","type":"NAYARD","x":6,"y":8,"category":"building"}]);
    v["units"] = json!([{"id":"u","x":18,"y":8,"type":code,"category":"naval","health":100,
        "capabilities":["march","attack_march"]}]);
    v["enemies"] = json!([{"id":format!("foe{i}"),"x":18+range,"y":8,"type":target,
        "category":"naval","owner":"red","health":100}]);
    water_rect(&mut v, 36, 4);
    v
}

fn order(s: &mut Scene, v: &Value, busy: bool) -> (Vec<String>, Activity) {
    let w = World::read(v).unwrap();
    s.map.update(&w);
    let ids = s.reg.advance(&w, &s.book);
    let policy = Policy {
        mode: MatchMode::Megawealth,
        ..Default::default()
    };
    let intel = Intel::read(&w, &s.book, policy);
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        map: &s.map,
        book: &s.book,
        policy,
    };
    let mut tasks = Activity::default();
    if busy {
        tasks.occupied.insert(ids.id(w.units[0]));
    }
    let mut out = Plan::new();
    s.state.plan(&t, &mut tasks, &mut out);
    let orders = resolve(&w, out);
    s.state.submitted(&t, &orders, &dispatched(&t, &orders));
    (orders, tasks)
}

#[test]
fn a_boomer_must_close_to_torpedo_range_even_inside_its_missile_ring() {
    for ship in ["SUB", "DRED"] {
        let v = sea(1, "BSUB", ship, 12);
        assert!(order(&mut hulls(), &v, true).0.is_empty());
        let (orders, tasks) = order(&mut hulls(), &v, false);
        assert!(tasks.events.contains(&"naval_advance"), "{ship} {orders:?}");
        assert!(orders.iter().any(|s| s.starts_with("r:1:attack_march:u:")));
    }
    let mut v = sea(1, "BSUB", "NACNST", 12);
    v["enemies"][0]["category"] = json!("building");
    v["actions"] = json!([{"id":"salvo","kind":"attack","unit":"u","target":"foe1"}]);
    assert_eq!(order(&mut hulls(), &v, false).0, ["salvo"]);
}

#[test]
fn a_moving_ship_does_not_break_a_confirmed_torpedo_lock() {
    for case in ["locked", "lost", "changed_side", "damaged", "claimed"] {
        let mut s = hulls();
        let mut v = sea(0, "SUB", "SUB", 6);
        v["actions"] = json!([{"id":"shot","kind":"attack","unit":"u","target":"foe0"}]);
        assert_eq!(order(&mut s, &v, false).0, ["shot"]);
        let mut v = sea(1, "SUB", "SUB", 5);
        v["units"][0]["mission"] = json!("Attack");
        v["units"][0]["target"] = json!("foe1");
        v["units"][0]["targetInRange"] = json!(case != "lost");
        if case == "changed_side" {
            v["enemies"][0]["owner"] = json!("green");
        }
        if case == "damaged" {
            v["units"][0]["health"] = json!(30);
        }
        v["actions"] = json!([{"id":"back","kind":"move","unit":"u","x":15,"y":8}]);
        let (orders, tasks) = order(&mut s, &v, case == "claimed");
        if case == "locked" {
            assert!(orders.is_empty(), "{orders:?}");
            assert!(!tasks.events.contains(&"sortie_target_hp_down"));
            assert_eq!(s.state.live.len(), 1);
            v["tick"] = json!(5);
            v["frame"] = json!(80);
            assert!(
                order(&mut s, &v, false)
                    .1
                    .events
                    .contains(&"sortie_expired")
            );
        } else if case == "claimed" {
            assert!(orders.is_empty() && s.state.live.is_empty());
        } else {
            assert_eq!(orders, ["back"], "{case}");
        }
    }
}

#[test]
fn the_nearest_idle_submarine_can_answer_an_unexplained_hit_on_a_yard() {
    for code in ["SUB", "BSUB"] {
        let mut s = hulls();
        let mut lurker = crate::lurker::Lurker::default();
        for (tick, case) in [
            "whole",
            "hit",
            "busy",
            "active",
            "tracking",
            "outmatched",
            "pursuit",
            "clear",
            "gone",
        ]
        .into_iter()
        .enumerate()
        {
            let mut v = sea(tick as u32, code, "DRED", 12);
            v["enemies"] = json!([]);
            v["buildings"][0]["health"] = json!(if tick == 0 { 100 } else { 80 });
            if case == "gone" {
                v["buildings"] = json!([]);
            }
            if case == "tracking" {
                v["units"][0]["target"] = json!("shot");
                v["units"][0]["targetInRange"] = json!(true);
                v["enemies"] = json!([{"id":"shot","type":"SUB","category":"naval","x":22,"y":8,"owner":"red","health":100}]);
            }
            if case == "pursuit" {
                v["enemies"] = json!([{"id":"ship","type":"DRED","category":"naval","x":7,"y":8,"owner":"red","health":100}]);
            }
            let w = World::read(&v).unwrap();
            s.map.update(&w);
            s.map.atlas.opposite = Some(Cell(40, 8));
            let ids = s.reg.advance(&w, &s.book);
            let policy = Policy {
                mode: MatchMode::Megawealth,
                ..Default::default()
            };
            let mut intel = Intel::read(&w, &s.book, policy);
            intel.lurker = lurker.observe(&w, &s.book, &intel, true);
            if matches!(case, "outmatched" | "pursuit") {
                for x in 6..11 {
                    let mut c = crate::memory::Contact::house("SUB", Cell(x, 10));
                    c.fixed = false;
                    c.category = "naval".into();
                    intel.knowledge.contacts.push(c);
                }
            }
            let t = Turn {
                w: &w,
                map: &s.map,
                book: &s.book,
                intel: &intel,
                policy,
                ids: &ids,
            };
            let mut tasks = Activity::default();
            let mut active = BTreeSet::new();
            let id = ids.id(w.units[0]);
            if case == "busy" {
                tasks.occupied.insert(id);
            }
            if case == "active" {
                active.insert(id);
            }
            let mut out = Plan::new();
            naval::maneuver(
                &t,
                &mut tasks,
                &mut out,
                &active,
                true,
                false,
                &BTreeSet::new(),
            );
            let sent = dispatched(&t, &resolve(&w, out));
            let rescue = matches!(case, "hit" | "clear");
            assert_eq!(
                tasks.events.contains(&"naval_relief"),
                rescue,
                "{code} {case}"
            );
            assert_eq!(tasks.events.contains(&"naval_hold"), case == "pursuit");
            if matches!(case, "busy" | "active" | "tracking" | "pursuit") {
                assert!(sent.is_empty(), "{code} {case} {sent:?}");
            } else {
                assert!(
                    matches!(sent.get(&id),Some(crate::execute::Issued::March(Cell(x,_),_)) if (*x < 18)==rescue),
                    "{code} {case} {sent:?}"
                );
            }
        }
    }
}
