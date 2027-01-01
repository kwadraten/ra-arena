//! Packet ordering is independent of player IDs and frame aliases.
use super::*;
use crate::rules::tests::compile;
use serde_json::json;

#[test]
fn two_ready_gunners_can_stop_a_parasite_before_it_boards() {
    let rules = "[APOC]\nSpeed=6\n[Gun]\nDamage=60\n[WH]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n[P]\nInviso=yes\n[DRON]\nArmor=special_1\nStrength=100\nSpeed=10\n[Jump]\nRange=1.8\nROF=60";
    let view = json!({"tick":380,"frame":6080,"maxOrdersPerStep":4,"rally":[10,10],
        "units":[
            {"id":"lead","type":"APOC","category":"vehicle","x":8,"y":8,"health":100,"weaponReady":true,"capabilities":["march"]},
            {"id":"wing","type":"APOC","category":"vehicle","x":8,"y":9,"health":100,"weaponReady":true,"capabilities":["march"]}],
        "enemies":[{"id":"jump","owner":"rival","type":"DRON","category":"vehicle","x":12,"y":8,"health":100}],
        "actions":[{"id":"left","kind":"attack","unit":"lead","target":"jump"},
                   {"id":"right","kind":"attack","unit":"wing","target":"jump"}],
        "buildings":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":[]});
    for (case, expected) in [
        ("pair", 2),
        ("shell", 2),
        ("shell late", 0),
        ("shell nearby", 0),
        ("shell ally", 0),
        ("shell wide", 0),
        ("reload", 0),
        ("disabled", 0),
        ("limit", 0),
        ("already lethal", 0),
        ("battery", 1),
        ("one firing", 2),
        ("cooling", 0),
        ("claimed", 0),
        ("missing offer", 0),
        ("withdraw", 0),
        ("far", 0),
        ("no vehicle", 0),
        ("recovered", 2),
    ] {
        let mut v = view.clone();
        let book = if case.starts_with("shell") {
            let spread = if case == "shell wide" { "2" } else { ".3" };
            v["allies"] = json!([]);
            compile(&format!(
                "{rules}\n[WH]\nCellSpread={spread}\n[P]\nInviso=no\nArcing=yes\n[AudioVisual]\nGravity=6"
            ))
        } else {
            compile(rules)
        };
        match case {
            "shell late" => v["enemies"][0]["x"] = json!(11),
            "shell nearby" => {
                v["buildings"] =
                    json!([{"id":"site","category":"building","type":"BASE","x":12,"y":9}])
            }
            "shell ally" => v["allies"] = json!(["blue"]),
            "limit" => v["maxOrdersPerStep"] = json!(1),
            "cooling" => v["units"][1]["weaponReady"] = json!(false),
            "missing offer" => {
                v["actions"].as_array_mut().unwrap().pop();
            }
            "far" => v["enemies"][0]["x"] = json!(27),
            "no vehicle" => {
                for u in v["units"].as_array_mut().unwrap() {
                    u["parasite"] = json!(true);
                }
            }
            _ => {}
        }
        let w = World::read(&v).unwrap();
        let policy = if case == "disabled" {
            crate::options::Options::parse(["--ablate".into(), "parasite-fire".into()])
                .unwrap()
                .policy
        } else {
            Policy::default()
        };
        let intel = Intel::read(&w, &book, policy);
        let ids = crate::tracking::Registry::default().advance(&w, &book);
        let map = Geography::default();
        let t = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            map: &map,
            intel: &intel,
            policy,
        };
        let mut fighters = Vec::new();
        let mut plan = BTreeMap::new();
        for &u in &w.units {
            let id = ids.id(u);
            let stats = book.profile(u);
            let targets = attack(&book, u, stats, &w, &intel, policy);
            if targets.is_empty() {
                assert_eq!(case, "missing offer");
                continue;
            }
            assert_eq!(targets.len(), 1);
            assert_eq!(targets[0].h.damage, 60);
            assert!(targets[0].t.stats.can_parasite(&stats));
            fighters.push(Fighter {
                id,
                u,
                stats,
                targets,
                ready: if case == "reload" && u.id == "wing" {
                    12
                } else {
                    0
                },
                cross: false,
            });
            plan.insert(id, Intent::Route(u, Cell(20, 12), false));
        }
        let mut activity = Activity::default();
        let lead = fighters[0].id;
        match case {
            "already lethal" => {
                activity.static_damage.insert("jump".into(), 100);
            }
            "battery" => {
                activity.static_damage.insert("jump".into(), 50);
            }
            "claimed" => {
                activity.occupied.insert(lead);
            }
            "withdraw" => {
                let order =
                    crate::fronts::Assignment::new(crate::fronts::Role::Withdraw, Cell(1, 1), 0, 0);
                activity.assignments.insert(lead, order);
            }
            "one firing" => {
                plan.insert(lead, fighters[0].targets[0].intent);
            }
            _ => {}
        }
        allocate(
            &Combat::default(),
            &t,
            &fighters,
            &mut plan,
            &Default::default(),
            &mut activity,
            &mut Report::default(),
        );
        let fires = plan
            .values()
            .filter_map(|i| match i {
                Intent::Offered(x) if x["kind"] == "attack" => Some(text(x, "id")),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(fires.len(), expected, "{case}: {fires:?}");
        if expected == 2 {
            let orders = crate::execute::resolve(&w, plan.values().map(|&i| (171, i)).collect());
            assert_eq!(orders, ["left", "right"], "{case}");
        }
        assert_eq!(
            activity.events.contains(&"parasite_intercept"),
            expected > 0,
            "{case}"
        );
    }
}

fn exercise(override_rules: &str, test: impl FnOnce(Fighter, OptionHit)) {
    let book = compile(override_rules);
    let view = json!({"tick":0,"frame":0,"maxOrdersPerStep":4,"rally":[10,10],
        "units":[{"id":"lead","type":"APOC","category":"vehicle","x":8,"y":8,"health":100}],
        "enemies":[{"id":"target","owner":"rival","type":"APOC","category":"vehicle","x":12,"y":8,"health":40}],
        "actions":[{"id":"fire","kind":"attack","unit":"lead","target":"target"}],
        "buildings":[],"neutralBuildings":[],"production":[],"terrain":[],"exploredTerrain":[]});
    let w = World::read(&view).unwrap();
    let policy = Policy::default();
    let intel = Intel::read(&w, &book, policy);
    let u = w.units[0];
    let stats = book.profile(u);
    let targets = attack(&book, u, stats, &w, &intel, policy);
    let chosen = targets[0];
    test(
        Fighter {
            id: Actor(1),
            u,
            stats,
            targets,
            ready: 0,
            cross: false,
        },
        chosen,
    )
}

#[test]
fn a_later_impact_does_not_reserve_a_target_against_an_earlier_shot() {
    exercise("[AudioVisual]\nGravity=6\n[P]\nArcing=yes", |mut f, c| {
        let a = shot(&f, c, true).unwrap();
        assert_eq!(a.time, 14);
        f.ready = 3;
        let b = shot(&f, c, true).unwrap();
        assert_eq!(b.time, 17);
        let mut reservations = Budget::default();
        reservations.book(b);
        assert_eq!(reservations.due(a), 0);
        assert_eq!(reservations.due(b), b.amount);
        assert_eq!(shot(&f, c, false).unwrap().time, 3);
    });
}

#[test]
fn split_fire_uses_the_selected_secondary_when_the_primary_is_inaccurate() {
    exercise("[P]\nInaccurate=yes\n[AA]\nInviso=yes", |mut f, mut c| {
        f.stats.primary.inaccurate = true;
        assert!(shot(&f, c, true).is_none());
        c.t.stats.air = true;
        c.h = f.stats.hit(&c.t.stats);
        let aa = shot(&f, c, true).unwrap();
        assert_eq!(aa.time, 0);
        assert!(aa.amount > 0);
        f.stats.secondary.spawner = true;
        assert!(shot(&f, c, true).is_none());
    });
}

#[test]
fn future_rounds_are_not_a_lump_sum_on_the_first_impact() {
    for (rule, intervals, release) in [
        ("", [5, 5, 5], 52),
        (
            "[APOC]\nBurstDelay0=2\nBurstDelay1=11\nBurstDelay2=0",
            [2, 11, 1],
            54,
        ),
    ] {
        exercise(
            &format!("[Gun]\nBurst=4\n[P]\nInviso=yes\n{rule}"),
            |f, c| {
                let q = shot(&f, c, true).unwrap();
                assert_eq!(q.intervals, intervals);
                assert_eq!(cycle(f.stats, c.h), release);
                let mut budget = Budget::default();
                budget.book(q);
                assert_eq!(budget.due(q), c.h.damage);
                let mut at = q.time;
                for (k, dt) in intervals.into_iter().enumerate() {
                    at += dt;
                    assert_eq!(
                        budget.due(Shot { time: at - 1, ..q }),
                        c.h.damage * (k as i32 + 1)
                    );
                    assert_eq!(
                        budget.due(Shot { time: at, ..q }),
                        c.h.damage * (k as i32 + 2)
                    );
                }
            },
        )
    }
}
