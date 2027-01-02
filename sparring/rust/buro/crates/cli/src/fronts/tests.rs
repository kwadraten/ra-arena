use super::*;
mod air_scouts;
mod miners;
mod pacing;
mod paths;
mod pressure;
mod quiet;
mod slopes;
mod squads;
mod withdraw;
use crate::{
    campaign::Directive, execute::resolve, geography::Geography, options::Options,
    rules::tests::compile, strategic::Intel, tracking::Registry,
};
use std::collections::BTreeSet;
const HOME: Cell = Cell(5, 19);
const TARGET: Cell = Cell(91, 19);

#[test]
fn armed_fortresses_remain_main_line_members_even_after_boarding() {
    let book = compile(
        r#"
[VehicleTypes]
1=BFRT
2=BUS
[InfantryTypes]
1=GGI
[BFRT]
OpenTopped=yes
Passengers=5
SizeLimit=2
Speed=4
OmniCrusher=yes
Armor=heavy
Strength=600
Cost=2000
Primary=Gun
[BUS]
Passengers=5
SizeLimit=2
Speed=8
Armor=heavy
Strength=250
Primary=Gun
[GGI]
Strength=100
Size=1
Primary=Gun
[Gun]
Damage=20
ROF=16
Range=6
"#,
    );
    let mut v = base();
    v["units"] = json!([unit(0, "BFRT", 7, 20), unit(1, "BUS", 7, 21)]);
    let w = World::read(&v).unwrap();
    let map = Geography::default();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        map: &map,
        ids: &ids,
        book: &book,
        intel: &intel,
        policy: Default::default(),
    };
    let fort = t.ids.id(w.units[0]);
    let bus = t.ids.id(w.units[1]);
    let mut a = Activity::default();
    let line = |a: &Activity| {
        Member::ground(&t, a)
            .filter(Member::core)
            .map(|m| m.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(line(&a), [fort]);
    a.riders.insert(fort, "GGI".into());
    a.mounted.insert(fort);
    a.riders.insert(bus, "ENGINEER".into());
    assert!(a.passenger_duty(bus) && !a.passenger_duty(fort));
    assert_eq!(line(&a), [fort]);
    a.occupied.insert(fort);
    assert!(line(&a).is_empty());
}
pub(super) fn unit(i: usize, code: &str, x: i32, y: i32) -> Value {
    json!({"id":format!("u{i}"),"type":code,"category":if matches!(code,"DOG"|"E2"){"infantry"}else{"vehicle"},"x":x,"y":y,"health":100,"capabilities":["march","guard","attack_march"]})
}
pub(super) fn base() -> Value {
    json!({"tick":300,"frame":4800,"rally":[50,19],"units":[],"buildings":[{"id":"yard","type":"NACNST","category":"building","x":5,"y":19,"health":100}],"actions":[],"production":[],"terrain":[],"enemies":[],"neutralBuildings":[],"maxOrdersPerStep":64,"exploredTerrain":[],"economy":{"credits":5000,"powerOutput":200,"powerDrain":30}})
}
fn troops(n: usize) -> Value {
    let mut v = base();
    v["units"] = json!(
        (0..n)
            .map(|i| unit(i, "APOC", 8 + (i % 3) as i32, 17 + (i / 3) as i32))
            .collect::<Vec<_>>()
    );
    v
}
fn enemy(i: usize, x: i32, y: i32) -> Value {
    json!({"id":format!("e{i}"),"type":"APOC","category":"vehicle","x":x,"y":y,"owner":"P2","health":100})
}
pub(super) fn with_map(v: &Value, options: &[&str], test: impl FnOnce(&Turn)) {
    let book = compile(
        "[BuildingTypes]\n4=NACNST\n5=NAWEAP\n6=NAREFN\n7=NALASR\n8=NADEPT\n[NADEPT]\nCost=800\nStrength=500\nUnitRepair=yes\n[NACNST]\nArmor=none\nCost=3000\nStrength=1000\nConstructionYard=yes\n[NALASR]\nCost=500\nPrimary=Gun\nStrength=400\n[NAWEAP]\nCost=2000\nFactory=UnitType\n[NAREFN]\nCost=2000\nDockUnload=yes\nNumberOfDocks=1\n[APOC]\nSpeed=8\n[InfantryTypes]\n4=DOG\n5=E2\n[DOG]\nSpeed=10\nSight=9\nCost=200\n[E2]\nCost=100\nSpeed=4\nPrimary=Gun",
    );
    let w = World::read(v).unwrap();
    let mut g = Geography::default();
    g.atlas.map_hash = "m".repeat(64);
    g.atlas.rules_hash = "b".repeat(64);
    g.atlas.opposite = Some(TARGET);
    let rows = (1..46).map(|y| [y, 1, 102, 65, 0]).collect::<Vec<_>>();
    g.import(&json!({"schema":1,"source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    g.update(&w);
    let frame = Registry::default().advance(&w, &book);
    let policy = Options::parse(options.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let mut intel = Intel::read(&w, &book, policy);
    intel.directive = Directive {
        phase: Phase::Advance,
        push: 4,
        objective: Some(TARGET),
        home: Some(HOME),
        field: 12000,
        ..Default::default()
    };
    let t = Turn {
        w: &w,
        map: &g,
        ids: &frame,
        book: &book,
        intel: &intel,
        policy,
    };
    test(&t)
}

/// Exercise the observation, battle model, route choice and strike together.
#[derive(Default)]
struct RaidFixture {
    budget: Option<usize>,
    commander: Commander,
    alarm: bool,
    memory: crate::memory::Memory,
    registry: Registry,
}

impl RaidFixture {
    fn step(&mut self, frame: u32, yard: Option<i32>, options: &[&str]) -> Activity {
        let mut v = troops(10);
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            u["id"] = json!(format!("u{frame}_{i}"));
        }
        if let Some(hp) = yard {
            v["enemies"] = json!([{"id":"hq","owner":"P2","type":"NACNST","category":"building","x":TARGET.0,"y":TARGET.1,"health":hp}]);
        }
        if self.alarm {
            v["buildings"][0]["health"] = json!(60);
            v["enemies"]
                .as_array_mut()
                .unwrap()
                .extend((0..4).map(|i| enemy(i, 9, 20 + i as i32)));
        }
        let mut a = Activity::default();
        with_map(&v, options, |t| {
            let mut intel = Intel::read(t.w, t.book, t.policy);
            intel.directive = t.intel.directive.clone();
            intel.directive.raids = self.budget.unwrap_or(9);
            self.memory
                .observe(t.w, t.map, t.book, &mut intel, t.policy);
            let ids = self.registry.advance(t.w, t.book);
            let observed = Turn {
                ids: &ids,
                intel: &intel,
                ..*t
            };
            let reserved = ids.id(t.w.units[9]);
            a.occupied.insert(reserved);
            self.commander.plan(&observed, &mut a);
            assert!(
                !a.assignments.contains_key(&reserved),
                "reserved tank at {frame}"
            );
        });
        a
    }
}

#[test]
fn raid_size_tracks_the_observed_yard_health() {
    // Synthetic Gun deals floor(50 * 25%) = 12 every 40 frames, including
    // the opening volley. Each tank can deal 144 damage in 450 frames.
    for (hp, need) in [(10, 1), (25, 2), (50, 4), (100, 7)] {
        let mut game = RaidFixture::default();
        let a = game.step(8000, Some(hp), &[]);
        assert!(
            a.events.contains(&"second_line_departs"),
            "hp={hp} {:?}",
            a.events
        );
        assert_eq!(
            game.commander.stats.second,
            Some((9 - need, need, 10000, 100)),
            "hp={hp}"
        );
        assert!(a.events.contains(&"second_line"), "hp={hp} {:?}", a.events);
        assert!(!a.events.contains(&"second_line_spent"), "hp={hp}");
    }
}

#[test]
fn raid_waits_for_a_building_and_keeps_the_small_team_on_the_next_step() {
    let mut game = RaidFixture::default();
    let blind = game.step(8000, None, &[]);
    assert!(!blind.events.contains(&"second_line_departs"));
    let seen = game.step(8128, Some(25), &[]);
    assert!(seen.events.contains(&"second_line_departs"));
    let next = game.step(8144, Some(25), &[]);
    assert!(next.events.contains(&"second_line"));
    assert!(!next.events.contains(&"second_line_departs"));
    let off = RaidFixture::default().step(8128, Some(25), &["--ablate", "two-lines"]);
    assert!(!off.events.contains(&"second_line_departs"));
}

#[test]
fn a_home_call_recovers_the_raid_before_issuing_orders() {
    let mut game = RaidFixture::default();
    assert!(
        game.step(8000, Some(50), &[])
            .events
            .contains(&"second_line_departs")
    );
    game.alarm = true;
    let a = game.step(8016, Some(50), &[]);
    assert!(a.events.contains(&"second_line_released"), "{:?}", a.events);
    assert_eq!(
        a.assignments
            .values()
            .filter(|o| o.role == Role::Intercept)
            .count(),
        9
    );
    game.alarm = false;
    let next = game.step(8032, Some(50), &[]);
    assert!(!next.events.contains(&"second_line"));
}

#[test]
fn forgotten_target_releases_the_team_until_a_new_sighting() {
    let mut game = RaidFixture::default();
    assert!(
        game.step(8000, Some(10), &[])
            .events
            .contains(&"second_line_departs")
    );
    // Lose the building while the same actors are still tracked.
    let stale = game.step(8016, None, &["--ablate", "memory"]);
    assert!(
        stale.events.contains(&"second_line_target_lost"),
        "{:?}",
        stale.events
    );
    assert!(
        !game
            .step(8032, Some(10), &[])
            .events
            .contains(&"second_line")
    );
    assert!(
        game.step(10_560, Some(10), &[])
            .events
            .contains(&"second_line_departs")
    );
}

#[test]
fn expired_actors_cannot_reclaim_new_units_after_a_time_jump() {
    let mut game = RaidFixture::default();
    assert!(
        game.step(8000, Some(10), &[])
            .events
            .contains(&"second_line_departs")
    );
    let stale = game.step(16_000, Some(10), &[]);
    assert!(
        stale.events.contains(&"second_line_spent"),
        "{:?}",
        stale.events
    );
    assert!(!stale.events.contains(&"second_line"));
}

#[test]
fn cleared_seat_releases_the_opening_wave() {
    let mut v = base();
    v["terrain"] = json!([{"x":TARGET.0,"y":TARGET.1,"kind":0}]);
    v["units"] = json!((0..12).map(|i| unit(i, "E2", 89, 20)).collect::<Vec<_>>());
    with_map(&v, &[], |t| {
        let mut c = Commander {
            last_contact: Some(4000),
            wave: wave::Wave::March,
            ..Default::default()
        };
        let mut a = Activity::default();
        c.plan(t, &mut a);
        assert_eq!(c.wave, wave::Wave::Over, "{:?}", a.events);
    });
}

#[test]
fn cleared_seat_pursues_a_visible_survivor_even_without_shroud() {
    let mut v = troops(12);
    v["exploredTerrain"] = json!(
        (1..46)
            .map(|y| json!({"x":1,"y":y,"cells":"g".repeat(102)}))
            .collect::<Vec<_>>()
    );
    for u in v["units"].as_array_mut().unwrap() {
        u["x"] = json!(TARGET.0 - 70);
    }
    let mut c = Commander {
        last_contact: Some(4000),
        ..Default::default()
    };
    for (step, seen, alarm) in [(0, true, true), (1, true, false), (2, false, false)] {
        v["frame"] = json!(4800 + step * 16);
        v["tick"] = json!(300 + step);
        v["enemies"] = if seen {
            json!([{"id":"last","owner":"P2","type":"HARV","category":"vehicle","x":91,"y":32,"health":100}])
        } else {
            json!([])
        };
        with_map(&v, &["--ablate", "two-lines"], |initial| {
            let mut intel = Intel::read(initial.w, initial.book, initial.policy);
            intel.directive = initial.intel.directive.clone();
            let op = &mut intel.directive.operation;
            op.required = 4;
            op.goal = Some(TARGET);
            op.tank = Some(initial.book.profile(initial.w.units[0]));
            op.allocation.now.assault = true;
            op.advancing = true;
            let t = Turn {
                intel: &intel,
                ..*initial
            };
            let mut a = Activity {
                rear_alarm: alarm.then_some(HOME),
                ..Default::default()
            };
            c.plan(&t, &mut a);
            assert!(c.surveys.is_empty());
            let raiders: Vec<_> = a
                .assignments
                .values()
                .filter(|o| o.role == Role::Raid)
                .collect();
            if seen && !alarm {
                assert!((1..=2).contains(&raiders.len()), "step {step} {raiders:?}");
                assert!(raiders.iter().all(|o| o.focus == Some(Cell(91, 32))));
            } else {
                assert!(raiders.is_empty(), "step {step} {raiders:?}");
            }
        });
    }
}

#[test]
fn cleared_seat_sweeps_only_after_losing_building_contact() {
    let now = 26_000;
    for (case, age, visible, yard, alarm, expected) in [
        ("boundary", Some(448), true, false, None, Role::Advance),
        ("unconfirmed seat", None, true, false, None, Role::Advance),
        ("yard rebuilt", Some(464), true, true, None, Role::Advance),
        ("out of sight", Some(464), false, false, None, Role::Advance),
        (
            "rear alarm",
            Some(464),
            true,
            false,
            Some(HOME),
            Role::Advance,
        ),
        ("cleared seat", Some(464), true, false, None, Role::Sweep),
    ] {
        let mut v = troops(12);
        v["frame"] = json!(now);
        v["tick"] = json!(now / 16);
        if visible {
            v["terrain"] = json!([{"x":TARGET.0,"y":TARGET.1,"kind":0}]);
        }
        for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            u["x"] = json!(TARGET.0 - 3 - (i % 3) as i32);
        }
        if yard {
            v["enemies"] = json!([{"id":"hq","owner":"P2","type":"NACNST","category":"building","x":TARGET.0,"y":TARGET.1,"health":100}]);
        }
        with_map(&v, &["--ablate", "two-lines"], |initial| {
            let mut intel = Intel::read(initial.w, initial.book, initial.policy);
            intel.directive = initial.intel.directive.clone();
            crate::memory::Memory::default().observe(
                initial.w,
                initial.map,
                initial.book,
                &mut intel,
                initial.policy,
            );
            let op = &mut intel.directive.operation;
            op.required = 4;
            op.goal = Some(TARGET);
            op.tank = Some(initial.book.profile(initial.w.units[0]));
            op.allocation.now.assault = true;
            op.advancing = true;
            let t = Turn {
                intel: &intel,
                ..*initial
            };
            let mut c = Commander {
                last_contact: age.map(|n| now - n),
                surveys: vec![Cell(36, 28), Cell(48, 11), Cell(66, 28)],
                next_survey: now + 64,
                ..Default::default()
            };
            let mut a = Activity {
                rear_alarm: alarm,
                ..Default::default()
            };
            c.plan(&t, &mut a);
            assert_eq!(t.map.visible(TARGET), visible, "{case}");
            assert!(!c.surveys.is_empty() && c.stats.threats == 0, "{case}");
            assert_eq!(a.rear_alarm, alarm, "{case}");
            if expected == Role::Sweep {
                let mut assigned = BTreeMap::new();
                for o in a.assignments.values().filter(|o| o.role == Role::Sweep) {
                    *assigned.entry(o.goal).or_insert(0) += 1;
                }
                assert_eq!(assigned.len(), 3, "{case} {assigned:?}");
                assert!(assigned.values().all(|&n| n <= 2), "{case} {assigned:?}");
            }
            let has = |role| a.assignments.values().any(|o| o.role == role);
            assert_eq!(
                has(Role::Sweep),
                expected == Role::Sweep,
                "{case}: {:?}",
                a.events
            );
            assert_eq!(
                has(Role::Advance),
                expected == Role::Advance,
                "{case}: {:?}",
                a.events
            );
        });
    }
}

#[test]
fn several_ready_columns_advance_on_distinct_legs_and_exclude_reserved_actors() {
    let v = troops(31);
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        let reserved = t.ids.id(t.w.units[1]);
        a.occupied.insert(reserved);
        c.plan(t, &mut a);
        assert!(!a.assignments.contains_key(&reserved));
        let adv = a
            .assignments
            .values()
            .filter(|x| x.role == Role::Advance)
            .map(|x| x.lane)
            .collect::<BTreeSet<_>>();
        assert_eq!(adv.len(), 3);
        let mut out = vec![];
        c.march(t, &a, &mut Default::default(), &mut out);
        let orders = resolve(t.w, out);
        c.submitted(t, &a, &crate::execute::dispatched(t, &orders));
        let destinations = orders
            .iter()
            .filter(|o| o.contains("attack_march"))
            .map(|s| s.split(':').skip(4).collect::<Vec<_>>())
            .collect::<BTreeSet<_>>();
        assert!(destinations.len() >= 3);
        assert!(c.stats.sent >= 9);
        assert!(c.routes.values().all(|r| r.next.is_some()));
    });
    with_map(&v, &["--ablate", "lanes"], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        c.plan(t, &mut a);
        assert!(a.assignments.values().all(|x| x.lane == 0));
    });
}

#[test]
fn distant_slow_foot_are_not_a_quorum_for_the_armored_column() {
    let mut v = troops(8);
    for m in v["units"].as_array_mut().unwrap() {
        m["x"] = json!(m["x"].as_i64().unwrap() + 46);
    }
    for j in 0..12 {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(unit(8 + j, "E2", 5 + (j as i32) / 3, 20))
    }
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        c.plan(t, &mut a);
        let moving = a
            .assignments
            .iter()
            .filter(|(id, o)| o.role == Role::Advance && t.ids.get(**id).unwrap().code == "APOC")
            .count();
        assert!(moving >= 6, "{moving}");
        assert!(
            !a.assignments
                .iter()
                .any(|(id, o)| o.role == Role::Advance && t.ids.get(*id).unwrap().code == "E2")
        );
    })
}

#[test]
fn reserve_for_separated_production_clusters_without_recalling_the_whole_column() {
    let mut v = troops(14);
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"prod","type":"NAWEAP","category":"building","x":55,"y":17,"health":100}),
    );
    v["units"][3] = unit(3, "APOC", 54, 20);
    v["units"][4] = unit(4, "APOC", 56, 20);
    v["enemies"] = json!([enemy(1, 9, 19), enemy(2, 59, 21)]);
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        c.plan(t, &mut a);
        assert_eq!(c.stats.threats, 2);
        assert_eq!(c.stats.hubs.len(), 2);
        let focus = a
            .assignments
            .values()
            .filter(|o| o.role == Role::Intercept)
            .filter_map(|o| o.focus)
            .collect::<BTreeSet<_>>();
        assert_eq!(focus, BTreeSet::from([Cell(9, 19), Cell(59, 21)]));
        assert!(
            a.assignments
                .values()
                .any(|o| matches!(o.role, Role::Advance | Role::Blockade))
        );
    });
}

fn called(foes: Vec<Value>, options: &[&str], hp: i32) -> (usize, bool) {
    let mut v = troops(12);
    v["buildings"][0]["health"] = json!(hp);
    v["enemies"] = json!(foes);
    let mut out = (0, false);
    with_map(&v, options, |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        c.plan(t, &mut a);
        out = (
            a.assignments
                .values()
                .filter(|o| o.role == Role::Intercept)
                .count(),
            a.events.iter().any(|e| e.starts_with("home_call")),
        );
    });
    out
}

#[test]
fn a_body_at_the_yard_brings_the_whole_army_and_a_single_tank_does_not() {
    let body = || (0..4).map(|i| enemy(i, 9, 20 + i as i32)).collect();
    assert_eq!(called(body(), &[], 60), (12, true));
    assert!(!called(body(), &[], 100).1, "the squad there is enough");
    assert!(!called(body(), &["--ablate", "home-call"], 60).1);
    assert!(!called(vec![enemy(0, 9, 20)], &[], 60).1);
    let far = (0..4).map(|i| enemy(i, 45, 18 + i as i32)).collect();
    assert!(!called(far, &[], 60).1, "they only pass by");
}

#[test]
fn rich_long_map_keeps_a_small_opening_force_in_supporting_range() {
    let v = troops(4);
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        a.outlook.rich = true;
        a.outlook.army_target = 7;
        c.plan(t, &mut a);
        assert!(!c.stats.advance);
        assert!(
            a.assignments.values().all(|o| o.goal.d(HOME) < 576
                && matches!(o.role, Role::Cover | Role::Rally | Role::Guard))
        );
    });
    with_map(
        &v,
        &[
            "--tune",
            "fronts.push_rich_min=2",
            "--tune",
            "fronts.push_rich_max=2",
        ],
        |t| {
            let mut c = Commander::default();
            let mut a = Activity::default();
            a.outlook.rich = true;
            a.outlook.army_target = 7;
            c.plan(t, &mut a);
            assert!(c.stats.advance);
        },
    );
}
#[test]
fn a_dog_claims_a_survey_before_a_tank() {
    let mut v = troops(2);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(unit(2, "DOG", 7, 14));
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        c.plan(t, &mut a);
        assert_eq!(a.assignments[&t.ids.id(t.w.units[2])].role, Role::Scout);
        assert!(
            a.assignments
                .values()
                .filter(|o| o.role == Role::Scout)
                .count()
                == 1
        );
    });
}

#[test]
fn arrival_at_a_router_corner_reopens_an_order_before_the_cooldown() {
    let v = troops(1);
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        let u = t.w.units[0];
        let id = t.ids.id(u);
        let role = Assignment::new(Role::Advance, TARGET, 0, 0);
        a.assignments.insert(id, role);
        c.routes.insert(
            id,
            Route {
                mission: role,
                next: Some(Cell(15, 19)),
                sent: 4784,
                progress: 4768,
                closest: 10000,
            },
        );
        let mut out = vec![];
        c.march(t, &a, &mut Default::default(), &mut out);
        assert!(out.is_empty());
        c.routes.get_mut(&id).unwrap().next = Some(u.pos);
        c.march(t, &a, &mut Default::default(), &mut out);
        assert!(!out.is_empty());
    });
}

#[test]
fn formation_uses_distinct_walkable_cells_away_from_factory_exits_and_protects_damage() {
    let mut v = troops(6);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"maker","type":"NAWEAP","category":"building","x":14,"y":17}));
    v["units"][2]["health"] = json!(40);
    with_map(&v, &[], |t| {
        let group = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: t.book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut orders = group
            .iter()
            .enumerate()
            .map(|(i, m)| (m.id, Assignment::new(Role::Rally, Cell(17, 19), i, 0)))
            .collect::<BTreeMap<_, _>>();
        formation::place(&mut Commander::default(), t, &group, &mut orders, TARGET);
        let spots = orders
            .values()
            .filter_map(|o| o.station)
            .collect::<BTreeSet<_>>();
        assert_eq!(spots.len(), 6);
        let (width, height) = t.book.profile(t.w.bases[1]).footprint;
        for p in spots {
            assert!(t.map.walk(p));
            assert!(
                !((13..=14 + width).contains(&p.0) && (17 + height..20 + height).contains(&p.1))
            );
        }
        let rear = orders[&t.ids.id(t.w.units[2])].station.unwrap();
        let lead = orders[&t.ids.id(t.w.units[0])].station.unwrap();
        assert!(rear.0 <= lead.0);
    });
}

#[test]
fn a_hold_order_allows_an_immediate_shot_but_does_not_chase_a_fog_contact() {
    let mut v = troops(1);
    v["enemies"] = json!([enemy(1, 28, 19)]);
    with_map(&v, &[], |t| {
        let a = Assignment::new(Role::Blockade, Cell(18, 19), 0, 1);
        let e = t.intel.targets[0];
        assert_eq!(a.priority(e, 4 * SCALE, 5 * SCALE), Some(0));
        assert!(a.priority(e, 12 * SCALE, 5 * SCALE).is_none());
    })
}

#[test]
fn settled_and_progressing_slots_remain_only_for_the_same_quiet_assignment() {
    for (position, previous, age, alarm, disabled, reason) in [
        (18, 18, 16, false, false, Some(0)),
        (11, 18, 48, false, false, Some(1)),
        (11, 18, 80, false, false, None),
        (18, 18, 16, true, false, None),
        (18, 18, 16, false, true, None),
        (11, 27, 16, false, false, None),
    ] {
        let mut v = troops(1);
        v["units"][0] = unit(0, "APOC", position, 19);
        if alarm {
            v["enemies"] = json!([enemy(1, 24, 19)]);
        }
        let opts = if disabled {
            &["--ablate", "steady-posts"][..]
        } else {
            &[]
        };
        with_map(&v, opts, |initial| {
            let mut intel = Intel::read(initial.w, initial.book, initial.policy);
            intel.directive.operation.required = 7;
            let t = Turn {
                intel: &intel,
                ..*initial
            };
            let u = t.w.units[0];
            let id = t.ids.id(u);
            let mut c = Commander::default();
            let mut job = Assignment::new(Role::Rally, Cell(20, 19), 0, 5);
            let mut orders = BTreeMap::from([(id, job)]);
            c.stable.insert(id, (job.role, job.lane, job.goal, 4500));
            job.station = Some(Cell(previous, 19));
            c.routes.insert(
                id,
                Route {
                    mission: job,
                    next: job.station,
                    sent: 4600,
                    progress: 4800 - age,
                    closest: 4,
                },
            );
            let group = [Member {
                id,
                u,
                s: t.book.profile(u),
            }];
            formation::place(&mut c, &t, &group, &mut orders, TARGET);
            let mut expected = [0, 0];
            if let Some(i) = reason {
                expected[i] = 1;
            }
            assert_eq!(
                c.stats.kept, expected,
                "{position} {previous} {age} {alarm} {disabled}"
            );
            if reason.is_some() {
                assert_eq!(orders[&id].station, Some(Cell(previous, 19)));
            }
        });
    }
}

#[test]
fn a_straggler_needs_two_actual_leaders_in_reach_to_continue() {
    let mut state = troops(3);
    for (i, (x, y)) in [(72, 19), (72, 20), (63, 19)].into_iter().enumerate() {
        state["units"][i] = unit(i, "APOC", x, y);
    }
    with_map(&state, &[], |t| {
        let team =
            t.w.units
                .iter()
                .map(|&u| {
                    let mut s = t.book.profile(u);
                    s.speed = 14;
                    s.primary.range = 5 * SCALE;
                    Member {
                        id: t.ids.id(u),
                        u,
                        s,
                    }
                })
                .collect::<Vec<_>>();
        let front = &team[..2];
        let mut rear = team[2];
        let close = |m: &Member, leaders: &[Member], prior| {
            expedition::can_follow(t, m, leaders, TARGET, prior)
        };
        assert!(close(&rear, front, true));
        assert!(!close(&rear, front, false));
        assert!(!close(&rear, &front[..1], true));
        rear.u.pos = Cell(68, 19);
        assert!(close(&rear, front, false));
        rear.u.hp = Some(40);
        assert!(!close(&rear, front, true));
        rear.u.hp = Some(100);
        rear.u.pos = Cell(50, 19);
        assert!(!close(&rear, front, true));
        rear.u.pos = Cell(77, 19);
        assert!(!close(&rear, front, true));
    });
}

#[test]
fn field_scout_score_prioritizes_speed_over_price() {
    let v = troops(0);
    with_map(&v, &[], |t| {
        let book = compile(
            "[InfantryTypes]\n0=DOG\n1=E2\n2=JUMPJET\n[VehicleTypes]\n0=DRON\n1=HTK\n2=FV\n3=YTNK\n4=FAST\n[DOG]\nSpeed=8\nSight=9\nCost=200\n[E2]\nSpeed=4\nSight=5\nCost=100\n[DRON]\nSpeed=10\nSight=4\nCost=500\n[HTK]\nSpeed=8\nSight=8\nCost=500\n[FV]\nSpeed=10\nSight=8\nCost=600\n[YTNK]\nSpeed=6\nSight=10\nCost=600\n[JUMPJET]\nSpeed=9\nSight=8\nCost=600\n[FAST]\nSpeed=15\nSight=9\nCost=1750",
        );
        let t = Turn { book: &book, ..*t };
        let rank = |code: &str, category: &str| {
            super::scouting::score(&t, code, category).unwrap_or_else(|| panic!("{code}"))
        };
        let order = [
            ("FAST", "vehicle"),
            ("FV", "vehicle"),
            ("DRON", "vehicle"),
            ("JUMPJET", "infantry"),
            ("DOG", "infantry"),
            ("HTK", "vehicle"),
            ("YTNK", "vehicle"),
            ("E2", "infantry"),
        ];
        for pair in order.windows(2) {
            let left = rank(pair[0].0, pair[0].1);
            let right = rank(pair[1].0, pair[1].1);
            assert!(
                left > right,
                "{}: {left} <= {}: {right}",
                pair[0].0,
                pair[1].0
            );
        }
    });
}

#[test]
fn field_scout_assignment_takes_the_fastest_unit() {
    let mut v = troops(0);
    for (i, code) in ["E2", "DOG", "HTK", "YTNK", "FV", "DRON", "JUMPJET", "FAST"]
        .into_iter()
        .enumerate()
    {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(unit(i, code, 9, 20));
    }
    with_map(&v, &[], |t| {
        let book = compile(
            "[InfantryTypes]\n0=DOG\n1=E2\n2=JUMPJET\n[VehicleTypes]\n0=DRON\n1=HTK\n2=FV\n3=YTNK\n4=FAST\n[DOG]\nSpeed=8\nSight=9\nCost=200\n[E2]\nSpeed=4\nSight=5\nCost=100\n[DRON]\nSpeed=10\nSight=4\nCost=500\n[HTK]\nSpeed=8\nSight=8\nCost=500\n[FV]\nSpeed=10\nSight=8\nCost=600\n[YTNK]\nSpeed=6\nSight=10\nCost=600\n[JUMPJET]\nSpeed=9\nSight=8\nCost=600\n[FAST]\nSpeed=15\nSight=9\nCost=1750",
        );
        let t = Turn { book: &book, ..*t };
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: book.profile(u),
            })
            .collect::<Vec<_>>();
        let c = Commander::default();
        let mut a = Activity::default();
        c.scout(&t, &members, &mut a);
        let picked = a
            .assignments
            .iter()
            .filter(|(_, o)| o.role == Role::Scout)
            .filter_map(|(id, _)| t.ids.get(*id).map(|u| u.code))
            .collect::<Vec<_>>();
        assert_eq!(picked, vec!["FAST"]);
    });
}

#[test]
fn scout_unused_fast_units_through_distinct_stale_entries() {
    use crate::navigation::corridors::Lane;
    let mut v = troops(12);
    for (i, code) in ["DOG", "DRON", "FV"].into_iter().enumerate() {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(unit(12 + i, code, 9, 20));
    }
    with_map(&v, &[], |t| {
        let book = compile(
            "[InfantryTypes]\n0=DOG\n[VehicleTypes]\n0=DRON\n1=FV\n2=APOC\n[DOG]\nSpeed=10\nCost=200\n[DRON]\nSpeed=16\nCost=500\n[FV]\nSpeed=15\nCost=600\n[APOC]\nCost=1750\nSpeed=4",
        );
        let t = Turn { book: &book, ..*t };
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut c = Commander::default();
        for y in [4, 14, 24, 34] {
            let p = Cell(64, y);
            c.network.lanes.push(Lane {
                entry: Some(p),
                cells: vec![HOME, p, TARGET],
                length: 860,
                bridges: 0,
            });
        }
        c.retry.insert(Cell(64, 4), 5100);
        let mut a = Activity::default();
        c.scout(&t, &members, &mut a);
        let goals = a
            .assignments
            .values()
            .map(|x| x.goal)
            .collect::<BTreeSet<_>>();
        assert_eq!(
            goals,
            BTreeSet::from([Cell(64, 14), Cell(64, 24), Cell(64, 34)])
        );
        for m in &members {
            assert_eq!(
                a.assignments.contains_key(&m.id),
                matches!(m.u.code, "DOG" | "DRON" | "FV"),
                "{}",
                m.u.code
            );
        }
        assert_eq!(wings::count_for(16, 6), 4);
        assert_eq!(wings::count_for(26, 6), 6);
    });
}

#[test]
fn a_superior_line_in_the_open_attacks_instead_of_waiting() {
    let events = |own: usize, foes: usize, options: &[&str]| {
        let mut v = troops(own);
        for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            u["x"] = json!(41 + (i % 2) as i32);
            u["y"] = json!(16 + (i / 2) as i32);
        }
        v["enemies"] = json!(
            (0..foes)
                .map(|i| enemy(i, 51 + (i % 2) as i32, 17 + (i / 2) as i32))
                .collect::<Vec<_>>()
        );
        let mut seen = (false, false);
        with_map(&v, options, |t| {
            let mut a = Activity::default();
            Commander::default().plan(t, &mut a);
            seen = (
                a.events.contains(&"armor_line"),
                a.events.contains(&"armor_line_opens"),
            );
        });
        seen
    };
    assert_eq!(events(12, 4, &[]), (false, true));
    assert_eq!(events(4, 8, &[]), (true, false), "the weaker side waits");
    assert_eq!(events(12, 4, &["--ablate", "line-assault"]), (true, false));
    assert_eq!(events(12, 2, &[]), (false, false), "two are no pack");
}

#[test]
fn compact_push_draws_local_reserves_and_infantry_to_a_supported_line() {
    let mut v = troops(6);
    v["units"]
        .as_array_mut()
        .unwrap()
        .extend((6..10).map(|i| unit(i, "E2", 8, 16 + i as i32)));
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"gun","type":"NALASR","category":"building","health":100,"x":14,"y":19}));
    for (spacing, expected) in [(1, true), (6, false)] {
        v["enemies"] = json!(
            (0..4)
                .map(|i| enemy(i, 31, 17 + spacing * i as i32))
                .collect::<Vec<_>>()
        );
        with_map(&v, &[], |t| {
            let mut a = Activity::default();
            let reserved = t.ids.id(t.w.units[0]);
            a.occupied.insert(reserved);
            Commander::default().plan(t, &mut a);
            assert!(!a.assignments.contains_key(&reserved));
            assert_eq!(a.events.contains(&"armor_line"), expected);
            if expected {
                let line = a
                    .assignments
                    .values()
                    .filter(|o| o.lane == line::LINE && o.goal.d(Cell(14, 19)) <= 9)
                    .collect::<Vec<_>>();
                assert!(line.len() >= 4);
                assert_eq!(
                    line.iter()
                        .filter_map(|o| o.station)
                        .collect::<BTreeSet<_>>()
                        .len(),
                    line.len()
                );
                assert!(line.iter().all(|o| o.station.unwrap().d(o.goal) <= 25));
                assert!(
                    t.w.units[6..]
                        .iter()
                        .any(|u| a.braced.contains(&t.ids.id(*u)))
                );
            }
        })
    }
}

#[test]
fn a_second_line_cannot_redirect_a_group_already_responding_across_the_base() {
    let mut v = troops(4);
    let east = Cell(9, 31);
    let mut enemies = (0..6)
        .map(|i| enemy(i, 24, 14 + i as i32))
        .collect::<Vec<_>>();
    enemies.push(enemy(6, east.0, east.1));
    v["enemies"] = json!(enemies);
    with_map(&v, &[], |t| {
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: t.book.profile(u),
            })
            .collect::<Vec<_>>();
        let m = members[0];
        assert!(m.u.pos.d(east) > 100);
        for (case, group, focus, role, keep) in [
            ("responding", Some(7), Some(east), Role::Intercept, true),
            (
                "same contact",
                Some(7),
                Some(Cell(24, 15)),
                Role::Intercept,
                false,
            ),
            ("reserve released", Some(7), None, Role::Cover, false),
            (
                "unassigned straggler",
                None,
                Some(east),
                Role::Intercept,
                false,
            ),
        ] {
            let mut order = Assignment::new(role, east, 0, 0);
            order.group = group;
            order.focus = focus;
            let mut a = Activity::default();
            a.assignments.insert(m.id, order);
            line::assign(t, &members, &mut a, &mut line::Standoff::default(), None);
            assert!(a.events.contains(&"armor_line"), "{case}");
            let got = a.assignments[&m.id];
            assert_eq!(got.group, group, "{case}");
            assert_eq!(got.lane == line::LINE, !keep, "{case}");
            assert_eq!(a.braced.contains(&m.id), !keep, "{case}");
            if keep {
                assert_eq!((got.goal, got.focus), (east, Some(east)), "{case}");
            }
        }
    });
}

#[test]
fn closed_ranks_do_not_form_another_line_at_the_next_house() {
    let mut v = troops(4);
    v["enemies"] = json!(
        (0..8)
            .map(|i| enemy(i, 24, 14 + i as i32))
            .collect::<Vec<_>>()
    );
    let events = |options: &[&str], front: Option<Cell>| {
        let mut seen = Vec::new();
        with_map(&v, options, |t| {
            let members = (t.ids.units.iter())
                .map(|(&id, &u)| Member {
                    id,
                    u,
                    s: t.book.profile(u),
                })
                .collect::<Vec<_>>();
            let mut a = Activity::default();
            line::assign(t, &members, &mut a, &mut line::Standoff::default(), front);
            seen = a.events.clone();
        });
        seen
    };
    let yard = Some(Cell(5, 19));
    assert_eq!(events(&[], None), ["armor_line"]);
    assert_eq!(events(&[], yard), ["one_line"]);
    assert_eq!(events(&[], Some(Cell(80, 19))), ["armor_line"], "far away");
    assert_eq!(events(&["--ablate", "one-line"], yard), ["armor_line"]);
}

#[test]
fn fixed_chokepoints_persist_for_the_objective_and_prefer_lane_cells() {
    use crate::navigation::corridors::Lane;
    let v = troops(4);
    with_map(&v, &[], |t| {
        let lane = Lane {
            entry: None,
            cells: (10..=90).map(|x| Cell(x, 19)).collect(),
            length: 800,
            bridges: 0,
        };
        let mut chokes = choke::Chokes::default();
        let lanes = std::slice::from_ref(&lane);
        let first = chokes.list(t, TARGET, lanes, HOME, 2, 22);
        assert_eq!(first, vec![Cell(69, 19)]);
        let again = chokes.list(t, TARGET, lanes, HOME, 2, 22);
        assert_eq!(first, again);
        let moved = chokes.list(t, Cell(80, 19), lanes, HOME, 2, 22);
        assert_eq!(moved, vec![Cell(58, 19)]);
    });
}

#[test]
fn formation_slot_prefers_reachable_higher_ground_only_when_weight_is_enabled() {
    let book = compile(
        "[BuildingTypes]\n4=NACNST\n[NACNST]\nCost=3000\nStrength=1000\nConstructionYard=yes\n[VehicleTypes]\n10=APOC\n[APOC]\nSpeed=8",
    );
    let mut v = troops(1);
    v["units"][0]["x"] = json!(11);
    v["units"][0]["y"] = json!(10);
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let mut g = Geography::default();
    g.atlas.map_hash = "m".repeat(64);
    g.atlas.rules_hash = "b".repeat(64);
    g.atlas.opposite = Some(TARGET);
    let rows = (1..21)
        .flat_map(|y| {
            let z = if y <= 10 { (10 - y).clamp(0, 2) } else { 0 };
            vec![[y, 1, 30, 65, z]]
        })
        .collect::<Vec<_>>();
    g.import(&json!({"schema":1,"source":g.atlas.map_hash,"rules":g.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    g.update(&w);
    let mut chosen = Vec::new();
    for weight in [128, 0] {
        let policy = Options::parse(
            ["--tune", &format!("formation.high_ground_weight={weight}")]
                .map(std::ffi::OsString::from),
        )
        .unwrap()
        .policy;
        let mut intel = Intel::read(&w, &book, policy);
        intel.directive = Directive {
            phase: Phase::Advance,
            push: 4,
            objective: Some(TARGET),
            home: Some(HOME),
            field: 12000,
            ..Default::default()
        };
        let t = Turn {
            w: &w,
            map: &g,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let u = w.units[0];
        let id = ids.id(u);
        let group = [Member {
            id,
            u,
            s: book.profile(u),
        }];
        let mut orders = BTreeMap::from([(id, Assignment::new(Role::Rally, Cell(11, 10), 0, 0))]);
        formation::place(&mut Commander::default(), &t, &group, &mut orders, TARGET);
        chosen.push(orders[&id].station.unwrap());
    }
    let (high, flat) = (chosen[0], chosen[1]);
    assert!(g.elevation(high) > g.elevation(flat), "{high:?} {flat:?}");
    assert_eq!(g.elevation(flat), Some(0));
}

#[test]
fn group_count_requires_twenty_units_and_six_armor_per_group() {
    assert_eq!(wings::group_count(19, 19, 6), 1);
    assert_eq!(wings::group_count(20, 12, 6), 2);
    assert_eq!(wings::group_count(25, 10, 6), 1);
    assert_eq!(wings::group_count(30, 18, 6), 3);
    assert_eq!(wings::group_count(30, 18, 2), 2);
}

#[test]
fn lanchester_and_merge_centroid_avoid_losing_engagements() {
    let mut v = troops(2);
    v["enemies"] = json!([
        enemy(0, 30, 19),
        enemy(1, 31, 19),
        enemy(2, 32, 19),
        enemy(3, 33, 19),
        enemy(4, 34, 19)
    ]);
    with_map(&v, &[], |t| {
        let members =
            t.w.units
                .iter()
                .map(|&u| Member {
                    id: t.ids.id(u),
                    u,
                    s: t.book.profile(u),
                })
                .collect::<Vec<_>>();
        assert!(!wings::lanchester_can_win(t, &members, Cell(31, 19), 24));
        let center = wings::merge_centroid(t, &members).unwrap();
        assert!(center.0 < 30);
        let step = wings::avoid_enemy_step(t, Cell(25, 19), Cell(35, 19), members[0].s);
        assert!(step != Cell(35, 19));
    });
}

#[test]
fn scouting_skips_a_visible_lead_and_keeps_the_other_seat() {
    let mut v = base();
    v["units"] = json!([unit(1, "DOG", 12, 18)]);
    v["terrain"] = json!([{"x":36,"y":18,"kind":0}]);
    with_map(&v, &[], |original| {
        let mut g = Geography::default();
        g.update(original.w);
        g.atlas.unsettled = true;
        g.atlas.leads = vec![(Cell(36, 18), 900), (Cell(64, 24), 150)];
        let t = Turn {
            map: &g,
            ..*original
        };
        let members = t
            .ids
            .units
            .iter()
            .map(|(&id, &u)| Member {
                id,
                u,
                s: t.book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut activity = Activity::default();
        Commander::default().scout(&t, &members, &mut activity);
        let task = activity
            .assignments
            .get(&members[0].id)
            .expect("a lead remains");
        assert_eq!(task.goal, Cell(64, 24));
    });
}

#[test]
fn scouting_examines_interior_gaps_without_targeting_the_outer_void() {
    // An already lit ring. The only unobserved part inside the map is west
    // of its eastern edge, toward home rather than farther away.
    let mut v = base();
    let mut rows = Vec::new();
    for y in 0i32..64 {
        let mut cells = String::new();
        for x in 0i32..64 {
            let inside = x + y > 36 && x + y <= 92 && (x - y).abs() < 28;
            cells.push(
                if inside && !((25..=35).contains(&x) && (27..=37).contains(&y)) {
                    'g'
                } else {
                    'f'
                },
            );
        }
        rows.push(json!({"x":0,"y":y,"cells":cells}));
    }
    v["exploredTerrain"] = json!(rows);
    v["buildings"][0]["x"] = json!(19);
    v["buildings"][0]["y"] = json!(32);
    with_map(&v, &[], |original| {
        let mut g = Geography::default();
        g.atlas.rim = Some((32, 32));
        g.update(original.w);
        let t = Turn {
            map: &g,
            ..*original
        };
        let mut c = Commander::default();
        c.survey(&t);
        assert!(!c.surveys.is_empty());
        for p in &c.surveys {
            assert!(
                (25..=35).contains(&p.0) && (27..=37).contains(&p.1),
                "outside gap {p:?}"
            );
        }
    });
}

#[test]
fn opening_column_takes_the_exposed_neighbour_then_releases_on_lost_sight() {
    let mut v = base();
    v["players"] = json!([{"name":"me","own":true},{"name":"P2","own":false,"defeated":false},{"name":"P3","own":false,"defeated":false}]);
    v["allies"] = json!([]);
    v["units"] = json!(
        (0..14)
            .map(|i| unit(i, "E2", 7 + i as i32 % 3, 18 + i as i32 % 3))
            .collect::<Vec<_>>()
    );
    let yard = |id: &str, owner: &str, x: i32| json!({"id":id,"type":"NACNST","owner":owner,"x":x,"y":19,"category":"building","health":100});
    let test = |c: &mut Commander, memory: &mut crate::memory::Memory, v: &Value| {
        let mut a = Activity::default();
        with_map(v, &[], |t| {
            let mut intel = Intel::read(t.w, t.book, t.policy);
            intel.directive = t.intel.directive.clone();
            memory.observe(t.w, t.map, t.book, &mut intel, t.policy);
            let mut body =
                t.w.units
                    .iter()
                    .map(|&u| Member {
                        id: t.ids.id(u),
                        u,
                        s: t.book.profile(u),
                    })
                    .collect();
            c.wave(
                &Turn {
                    intel: &intel,
                    ..*t
                },
                &mut a,
                &mut body,
            );
        });
        a
    };
    let mut enemies = vec![yard("east", "P2", 85), yard("adjacent", "P3", 24)];
    enemies.extend((0..16).map(|i| enemy(i, 80 + i as i32 % 4, 18 + i as i32 / 4)));
    v["enemies"] = json!(enemies);
    let mut c = Commander::default();
    let mut mem = crate::memory::Memory::default();
    let a = test(&mut c, &mut mem, &v);
    assert!(a.events.contains(&"first_wave_departs"), "{:?}", a.events);
    assert_eq!(a.assignments.len(), 14);
    assert!(a.assignments.values().all(|q| q.goal == Cell(24, 19)));
    let advance = |v: &mut Value| {
        v["frame"] = json!(v["frame"].as_u64().unwrap() + 16);
        v["tick"] = json!(v["tick"].as_u64().unwrap() + 1);
    };
    let mut split = v.clone();
    for (i, u) in split["units"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
        .skip(6)
    {
        u["x"] = json!(if i % 2 == 0 { 1 } else { 40 });
        u["y"] = json!(if i % 2 == 0 { 2 } else { 38 });
    }
    let fresh = crate::memory::Memory::default;
    let scattered = test(&mut Commander::default(), &mut fresh(), &split);
    let mut after = Commander::default();
    let mut battle = fresh();
    test(&mut after, &mut battle, &v);
    let mut duel = v.clone();
    advance(&mut duel);
    duel["players"][2]["defeated"] = json!(true);
    duel["enemies"] = json!([yard("east", "P2", 85)]);
    assert!(
        test(&mut after, &mut battle, &duel).assignments.is_empty(),
        "do not chase the distant survivor"
    );
    assert!(
        scattered.assignments.is_empty(),
        "stragglers cannot start a local fight"
    );
    let mut gather = Commander::default();
    let mut early = v.clone();
    early["frame"] = json!(2384);
    early["tick"] = json!(149);
    let mut m = fresh();
    test(&mut gather, &mut m, &early);
    advance(&mut early);
    early["enemies"].as_array_mut().unwrap().push(json!({"id":"unguarded","owner":"P2","type":"NAWEAP","category":"building","x":8,"y":36,"health":100}));
    early["enemies"]
        .as_array_mut()
        .unwrap()
        .extend((30..46).map(|i| enemy(i, 22 + i as i32 % 3, 17 + i as i32 % 3)));
    let switched = test(&mut gather, &mut m, &early);
    assert!(
        switched.assignments.values().any(|q| q.goal == Cell(8, 36)),
        "reconsider a reinforced site before departure"
    );
    advance(&mut v);
    v["enemies"][1] = yard("new", "P3", 27);
    let moved = test(&mut c, &mut mem, &v);
    assert_eq!(moved.assignments.len(), 14);
    assert!(moved.assignments.values().all(|q| q.goal == Cell(27, 19)));
    advance(&mut v);
    v["enemies"] = json!([yard("east", "P2", 85)]);
    assert!(test(&mut c, &mut mem, &v).assignments.is_empty());
    assert_eq!(c.wave, wave::Wave::Over);
    advance(&mut v);
    v["enemies"] = json!([yard("next", "P2", 24)]);
    assert!(
        test(&mut c, &mut mem, &v).assignments.is_empty(),
        "a spent wave does not restart"
    );
    for (name, roster, guards, frame) in [
        ("garrison", true, 16, 4800),
        ("before window", true, 0, 1200),
        ("duel", false, 0, 4800),
        ("expired", true, 0, 7100),
    ] {
        let mut vv = v.clone();
        if !roster {
            vv["players"][2]["defeated"] = json!(true);
        }
        vv["frame"] = json!(frame);
        vv["tick"] = json!(frame / 16);
        let mut enemies = vec![yard("next", "P2", 24)];
        enemies.extend((0..guards).map(|i| enemy(i, 21 + i as i32 % 4, 17 + i as i32 / 4)));
        vv["enemies"] = json!(enemies);
        assert!(
            test(&mut Commander::default(), &mut fresh(), &vv)
                .assignments
                .is_empty(),
            "{name}"
        );
    }
}

#[test]
fn field_detail_shares_one_force_budget_with_the_main_front() {
    let v = troops(8);
    with_map(&v, &[], |t| {
        let goal = Cell(42, 19);
        let mut a = Activity {
            race: Some(crate::investment::RaceOrders {
                goal,
                focus: None,
                escort: None,
                scout: false,
                demand: 2,
                pad: Cell(38, 19),
            }),
            ..Default::default()
        };
        let reserved = t.ids.id(t.w.units[0]);
        a.occupied.insert(reserved);
        let mut intel = Intel::read(t.w, t.book, t.policy);
        intel.directive = t.intel.directive.clone();
        intel.directive.operation =
            crate::operations::Commander::default().plan(t, &Default::default(), &a);
        let t = Turn {
            intel: &intel,
            ..*t
        };
        let mut c = Commander::default();
        c.plan(&t, &mut a);
        let op = &intel.directive.operation;
        assert_eq!(op.escort, Some(goal), "{:?}", a.events);
        assert_eq!(op.available, 7);
        assert!(!a.assignments.contains_key(&reserved));
        let guards = a.assignments.values().filter(|o| o.escort()).count();
        assert!(guards > 0 && guards < v["units"].as_array().unwrap().len());
        assert_eq!(guards, op.allocation.now.escort);

        // Firing suppresses another march, but the gun still protects the
        // column. Actual disengagement ends that commitment.
        let (&id, _) = a.assignments.iter().find(|(_, j)| j.escort()).unwrap();
        let tank = op.tank.unwrap();
        a.occupied.insert(id);
        assert!(!a.free_for_front(id));
        assert!(crate::operations::assigned_power(&t, &a, id, tank).is_some());
        a.breaking.insert(id);
        assert!(crate::operations::assigned_power(&t, &a, id, tank).is_none());
    });
}

#[test]
fn recall_releases_a_field_request_without_falling_back_to_a_convoy() {
    with_map(&troops(8), &[], |t| {
        let mut a = Activity {
            race: Some(crate::investment::RaceOrders {
                goal: Cell(42, 19),
                focus: None,
                escort: Some(HOME),
                scout: false,
                demand: 2,
                pad: Cell(38, 19),
            }),
            ..Default::default()
        };
        let mut intel = Intel::read(t.w, t.book, t.policy);
        intel.directive = t.intel.directive.clone();
        intel.directive.local_pressure = 12000;
        let mut market = crate::investment::Investment::default();
        market.destination = Some(Cell(42, 19));
        intel.directive.operation = crate::operations::Commander::default().plan(
            &Turn {
                intel: &intel,
                ..*t
            },
            &market,
            &a,
        );
        let op = &intel.directive.operation;
        assert!(op.recall && op.escort.is_none() && op.allocation.now.escort == 0);
        a.race = None;
        Commander::default().plan(
            &Turn {
                intel: &intel,
                ..*t
            },
            &mut a,
        );
        assert!(a.assignments.values().all(|job| !job.escort()));
    });
}

#[test]
fn deployment_reports_actual_commands_separately_from_arrival() {
    use crate::execute::{Dispatch, Issued};
    with_map(&troops(3), &[], |t| {
        let mut a = Activity::default();
        let [one, two, three] = [0, 1, 2].map(|i| t.ids.id(t.w.units[i]));
        a.assignments.insert(one, Detachment::Wave.order(TARGET, 0));
        a.assignments.insert(two, Detachment::Wave.order(TARGET, 1));
        a.assignments
            .insert(three, Detachment::Flank.order(HOME, 0));
        assert!(!a.assignments[&one].main_advance());
        let sent = Dispatch::from([(one, Issued::March(TARGET, true)), (two, Issued::Other)]);
        let report = Commander::deployment(t, &a, &sent, &Default::default());
        let tasks = &report["tasks"];
        assert_eq!(
            tasks["wave"],
            json!({"assigned":2,"moveOrders":1,"otherOrders":1,"within10":0,
                "continuing":0,"posted":0,"noAction":2,"rejected":0})
        );
        assert_eq!(
            tasks["flank"],
            json!({"assigned":1,"moveOrders":0,"otherOrders":0,"within10":1,
                "continuing":0,"posted":1,"noAction":0,"rejected":0})
        );
    });
}

#[test]
fn escort_uses_the_confirmed_gunner_instead_of_the_empty_ifv() {
    let mut v = base();
    v["units"] = json!([unit(0, "FV", 8, 19)]);
    with_map(&v, &[], |t| {
        // Mode 1 has only an AA weapon. The empty turret can hit ground.
        let book = compile("[FV]\nArmor=light\nStrength=200\nSpeed=8\nCost=600\nWeapon2=Flak");
        let t = Turn { book: &book, ..*t };
        let u = t.w.units[0];
        let id = t.ids.id(u);
        let tank = t.book.get("APOC", "vehicle", 0, None);
        let mut a = Activity::default();
        assert!(crate::operations::assigned_power(&t, &a, id, tank).is_some());
        a.riders.insert(id, "I".into());
        assert!(crate::operations::assigned_power(&t, &a, id, tank).is_none());
        a.riders.remove(&id);
        assert!(crate::operations::assigned_power(&t, &a, id, tank).is_some());
    });
}

#[test]
fn firing_line_paces_the_point_vehicle_without_swapping_flanks() {
    use buro_search::planning::Orders;
    for dx in [-1, 1] {
        let mut v = base();
        v["units"] = json!([
            unit(0, "APOC", 20, 18),
            unit(1, "APOC", 20 + 3 * dx, 19),
            unit(2, "APOC", 20, 20)
        ]);
        with_map(&v, &[], |t| {
            let make = |aim| {
                t.w.units
                    .iter()
                    .enumerate()
                    .map(|(i, &u)| (i, t.ids.id(u), u, t.book.profile(u), aim))
                    .collect::<Vec<_>>()
            };
            let mut orders = [Orders::default(); 3];
            firing_line(&make(Cell(20, 19)), &mut orders);
            assert!(orders.iter().all(|o| o.line.is_none()));
            let mut slots = make(Cell(20 + 12 * dx, 19));
            slots.reverse();
            firing_line(&slots, &mut orders);
            let [top, tip, bottom] = orders.map(|o| o.line.unwrap());
            assert!(tip.lead && !top.lead && !bottom.lead);
            assert_eq!(tip.step, point(Cell(20 + 3 * dx, 19)));
            assert!(top.spread.1 < 18 * SCALE && bottom.spread.1 > 20 * SCALE);
            assert!((top.step.0 - 20 * SCALE) * dx > 0 && top.step.0 == bottom.step.0);
        });
    }
}

#[test]
fn no_advance_script_can_take_a_withdrawal_escort_or_hard_trade() {
    for role in [
        Role::Withdraw,
        Role::Scout,
        Role::Guard,
        Role::Rally,
        Role::Cover,
        Role::Raid,
        Role::Blockade,
    ] {
        assert!(!Assignment::new(role, TARGET, 0, 0).advancing());
    }
    let mut job = Assignment::new(Role::Intercept, TARGET, 0, 0);
    job.focus = Some(TARGET);
    job.station = Some(HOME);
    assert!(job.advancing());
    assert_eq!(job.combat_post(), None);
    job.gather = true;
    assert_eq!(job.combat_post(), Some(HOME));
    assert!(!job.advancing());
    job.gather = false;
    job.hard_trade = true;
    assert!(!job.advancing());
    job.hard_trade = false;
    assert!(job.advancing());
}

#[test]
fn one_response_owns_each_free_unit_and_releases_it_after_the_alarm() {
    let mut roster = super::squads::Roster::default();
    let mut v = troops(5);
    for (frame, active) in [(4800, true), (4816, true), (5088, false)] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        v["enemies"] = if active {
            json!([enemy(1, 9, 19), enemy(2, 10, 19)])
        } else {
            json!([])
        };
        with_map(&v, &[], |t| {
            let members = t
                .ids
                .units
                .iter()
                .map(|(&id, &u)| Member {
                    id,
                    u,
                    s: t.book.profile(u),
                })
                .collect::<Vec<_>>();
            let locked = members[0].id;
            let mut a = Activity::default();
            a.assignments
                .insert(locked, Assignment::new(Role::Scout, TARGET, 0, 0));
            let call = active.then_some(crate::operations::RushDefense {
                anchor: Cell(8, 19),
                toward: Cell(9, 19),
                focus: Some(Cell(9, 19)),
            });
            assert_eq!(
                roster.reserve(t, &members, &mut a, call.map(alarm::Home::Mobilize)),
                usize::from(active),
                "frame={frame}"
            );
            assert_eq!(a.assignments[&locked].goal, TARGET);
            assert_eq!(a.assignments[&locked].role, Role::Scout);
            let orders = a
                .assignments
                .values()
                .filter(|o| o.role == Role::Intercept)
                .collect::<Vec<_>>();
            assert_eq!(orders.len(), if active { 4 } else { 0 }, "frame={frame}");
            if active {
                assert!(
                    orders
                        .iter()
                        .all(|o| o.group.is_some() && o.group == orders[0].group)
                );
                assert_eq!(
                    orders.iter().map(|o| o.column).collect::<BTreeSet<_>>(),
                    BTreeSet::from([0, 1, 2, 3])
                );
            }
        });
    }
}

#[test]
fn changing_deployment_recovers_only_within_the_legal_terrain() {
    with_map(&base(), &[], |t| {
        let here = Cell(24, 20);
        let choose = |here, selector| {
            let mut policy = t.policy;
            policy.algorithms.deployment = selector;
            defensive_post(&Turn { policy, ..*t }, here, TARGET, 2)
        };
        assert_eq!(
            choose(here, |sites| sites.iter().position(|s| s.at == (25, 20))),
            Cell(25, 20)
        );
        assert_eq!(choose(here, |_| Some(usize::MAX)), Cell(24, 18));
        assert_eq!(choose(here, t.policy.algorithms.deployment), here);
        // HOME is inside the construction yard and cannot be chosen again
        // simply because a replacement returned an invalid index.
        let safe = choose(HOME, |_| None);
        assert_ne!(safe, HOME);
        assert!(safe.d(HOME) <= 4);
        assert_eq!(choose(HOME, |_| Some(usize::MAX)), safe);
        assert!(!inside_base(t, safe));
    });
}

#[test]
fn hierarchy_raid_budget_caps_departure_and_releases_existing_teams() {
    let mut f = RaidFixture::default();
    for (frame, cap) in [(8000, 0), (8608, 1), (9216, 2), (9232, 0)] {
        f.budget = Some(cap);
        let a = f.step(frame, Some(25), &[]);
        assert_eq!(
            a.events.contains(&"second_line_departs"),
            cap == 2,
            "frame={frame}"
        );
        if frame == 9232 {
            assert!(a.events.contains(&"second_line_released"));
        }
    }
}

#[test]
fn hierarchy_only_the_winning_route_can_confirm_a_column() {
    with_map(&troops(1), &[], |t| {
        for guard in [false, true] {
            let mut c = Commander::default();
            let mut a = Activity::default();
            let mut intel = Intel::read(t.w, t.book, t.policy);
            intel.directive = t.intel.directive.clone();
            intel.directive.operation.goal = Some(TARGET);
            intel.directive.operation.allocation.now.assault = true;
            let t = &Turn {
                intel: &intel,
                ..*t
            };
            let u = t.w.units[0];
            let id = t.ids.id(u);
            let role = Assignment::new(Role::Advance, TARGET, 0, 0);
            a.assignments.insert(id, role);
            let mut q = vec![];
            c.march(t, &a, &mut Default::default(), &mut q);
            assert!(c.next.contains_key(&id));
            if guard {
                q.push((255, crate::execute::Intent::Stance(u, "guard")));
            }
            let orders = resolve(t.w, q);
            if guard {
                assert_eq!(orders, ["r:300:guard:u0"]);
            }
            c.submitted(t, &a, &crate::execute::dispatched(t, &orders));
            assert_eq!(c.routes.contains_key(&id), !guard, "{orders:?}");
            assert_eq!(c.launched.contains_key(&id), !guard, "{orders:?}");
        }
    });
}

#[test]
fn hierarchy_pacing_stop_revokes_the_previously_accepted_march() {
    let mut v = troops(2);
    v["units"][0]["x"] = json!(48);
    v["units"][0]["capabilities"] = json!(["march", "attack_march", "stop"]);
    v["units"][1]["x"] = json!(35);
    with_map(&v, &[], |t| {
        let mut c = Commander::default();
        let mut a = Activity::default();
        let mut intel = Intel::read(t.w, t.book, t.policy);
        intel.directive = t.intel.directive.clone();
        let op = &mut intel.directive.operation;
        op.goal = Some(TARGET);
        op.allocation.now.assault = true;
        op.advancing = true;
        let t = &Turn {
            intel: &intel,
            ..*t
        };
        for (i, &u) in t.w.units.iter().enumerate() {
            a.assignments
                .insert(t.ids.id(u), Assignment::new(Role::Advance, TARGET, i, 0));
        }
        let id = t.ids.id(t.w.units[0]);
        let mut first = vec![];
        c.march(t, &a, &mut Default::default(), &mut first);
        let commands = resolve(t.w, first);
        c.submitted(t, &a, &crate::execute::dispatched(t, &commands));
        assert!(c.launched.contains_key(&id), "{commands:?}");
        c.routes.get_mut(&id).unwrap().sent = t.w.frame - 112;
        let mut pace = vec![];
        c.march(t, &a, &mut Default::default(), &mut pace);
        let commands = resolve(t.w, pace);
        assert!(
            commands.iter().any(|s| s == "r:300:stop:u0"),
            "{commands:?}"
        );
        c.submitted(t, &a, &crate::execute::dispatched(t, &commands));
        assert!(!c.routes.contains_key(&id) && !c.launched.contains_key(&id));
    });
}
