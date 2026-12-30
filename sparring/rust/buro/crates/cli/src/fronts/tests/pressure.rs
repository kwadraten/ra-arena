use super::*;
use buro_strategy::outlook::Goal;

const ORE: Cell = Cell(30, 18);

fn field(code: &str, n: usize) -> Value {
    let mut v = troops(n);
    for u in v["units"].as_array_mut().unwrap() {
        u["type"] = json!(code);
    }
    v["enemies"] = json!([{"id":"ore", "type":"HARV", "category":"vehicle",
        "x":ORE.0, "y":ORE.1, "owner":"P2", "health":100}]);
    v
}

fn fixture(v: &Value, options: &[&str], run: impl FnOnce(&Turn, &mut Intel)) {
    with_map(v, options, |source| {
        let book = compile(
            "
[VehicleTypes]
4=HTNK
5=MTNK
6=LTNK
7=CMIN
8=SMIN
[CMIN]
Cost=1400
Strength=1000
Speed=5
Harvester=yes
[SMIN]
Strength=1500
Speed=3
Enslaves=SLAV
SlavesNumber=5
SlaveReloadRate=24
DeploysInto=YAREFN
[YAREFN]
UndeploysInto=SMIN
Enslaves=SLAV
SlavesNumber=5
[InfantryTypes]
4=SLAV
[SLAV]
Slaved=yes
Speed=4
[BuildingTypes]
9=YAREFN
4=NACNST
5=NAWEAP
[NACNST]
ConstructionYard=yes
[NAWEAP]
Factory=UnitType
Cost=2000
Strength=1000
Armor=none
[HTNK]
Cost=900
Armor=heavy
Strength=400
Speed=6
Primary=Gun
[MTNK]
Cost=700
Armor=medium
Strength=300
Speed=7
Primary=Gun
[LTNK]
Cost=700
Armor=medium
Strength=300
Speed=7
Primary=Gun
[APOC]
Speed=8
[HARV]
Cost=1400
Harvester=yes
Strength=1000
Armor=medium
Speed=4
Primary=Light
[Light]
Range=5
Damage=5
ROF=30
Warhead=WH
Projectile=P
",
        );
        let ids = Registry::default().advance(source.w, &book);
        let mut intel = Intel::read(source.w, &book, source.policy);
        let d = &mut intel.directive;
        *d = source.intel.directive.clone();
        d.core = source.w.units.len();
        d.raids = d.core / 4;
        d.phase = Phase::Secure;
        d.development.goal = Some(Goal::Contain);
        let op = &mut d.operation;
        op.tank = Some(book.profile(source.w.units[0]));
        op.required = 5;
        op.available = d.core;
        op.allocation.now.primary = d.core;
        op.goal = Some(TARGET);
        op.staging = Some(HOME);
        let t = Turn {
            book: &book,
            ids: &ids,
            ..*source
        };
        run(&t, &mut intel);
    });
}

fn raiders(a: &Activity) -> Vec<Actor> {
    a.assignments
        .iter()
        .filter_map(|(&id, o)| (o.role == Role::Raid).then_some(id))
        .collect()
}

#[test]
fn one_patrol_tank_can_disrupt_its_own_sector_during_an_assault() {
    for case in [
        "open", "alarm", "halt", "spent", "hidden", "hurt", "guard", "left", "owned", "off",
    ] {
        let mut v = field("HTNK", 12);
        for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            u["x"] = json!(22 + i % 3);
            if case == "hurt" {
                u["health"] = json!(59);
            }
        }
        match case {
            "hidden" => v["enemies"] = json!([]),
            "guard" => v["enemies"].as_array_mut().unwrap().push(enemy(0, 27, 18)),
            "left" => v["enemies"][0]["x"] = json!(38),
            _ => {}
        }
        let options = if case == "off" {
            &["--ablate", "scouting", "--ablate", "campaign-pressure"][..]
        } else {
            &["--ablate", "scouting"][..]
        };
        fixture(&v, options, |source, intel| {
            let d = &mut intel.directive;
            d.development.goal = Some(Goal::Attack);
            d.phase = Phase::Advance;
            d.raids = 1;
            d.local_pressure = i64::from(case == "alarm");
            let op = &mut d.operation;
            op.allocation.now.primary = 10;
            op.allocation.now.capture = 2;
            op.allocation.now.assault = true;
            op.sector = Some(ORE);
            op.clear = case == "owned";
            op.pause = case == "halt";
            let t = Turn { intel, ..*source };
            let mut c = Commander::default();
            let mut a = Activity::default();
            let mut squad = Member::ground(&t, &a).collect::<Vec<_>>();
            if case == "spent" {
                let m = squad.pop().unwrap();
                a.assignments
                    .insert(m.id, Detachment::Flank.order(TARGET, 0));
            }
            let focus = c.patrol_focus(&t, &a, &squad, ORE);
            assert_eq!(
                focus.map(|(_, p)| p),
                (case == "open").then_some(ORE),
                "{case}"
            );
            if case == "open" {
                c.plan(&t, &mut a);
                let pressure = a
                    .assignments
                    .values()
                    .filter(|o| o.focus == Some(ORE))
                    .collect::<Vec<_>>();
                assert_eq!(pressure.len(), 1, "{:?}", a.assignments);
                let o = pressure[0];
                assert_eq!(o.role, Role::Patrol);
                assert_eq!(o.lane, expedition::CONTROL);
                assert!(raiders(&a).is_empty());
                let e = t.intel.targets[0];
                assert_eq!(o.priority(e, 6 * SCALE, 5 * SCALE), Some(4200));
                assert_eq!(o.priority(e, 12 * SCALE, 5 * SCALE), None);
            }
        });
    }
}

#[test]
fn workers_are_intercepted_by_arrival_time_without_moving_the_firing_target() {
    for (tank, code) in [("HTNK", "HARV"), ("MTNK", "CMIN"), ("LTNK", "SMIN")] {
        let mut v = field(tank, 3);
        v["enemies"][0]["type"] = json!(code);
        fixture(&v, &["--ablate", "scouting"], |source, intel| {
            let mut c = crate::memory::Contact::house(code, ORE);
            c.owner = "P2".into();
            c.category = "vehicle".into();
            c.fixed = false;
            c.seen = source.w.frame;
            c.trail.samples = 3;
            c.trail.gap = 16;
            c.trail.velocity = Some(Cell(0, 1));
            c.previous = Some(Cell(ORE.0, ORE.1 - 1));
            intel.knowledge.contacts = vec![c.clone()];
            let t = Turn { intel, ..*source };
            let e = t
                .intel
                .targets
                .iter()
                .copied()
                .find(|e| e.enemy && e.miner)
                .unwrap();
            let advance = e.stats.speed * 96 / SCALE;
            assert!(advance >= 2, "{code}");
            let ahead = Cell(ORE.0, ORE.1 + advance);
            assert_eq!(intercept_worker(&t, e, &c, 0), ORE);
            assert_eq!(intercept_worker(&t, e, &c, 32), Cell(ORE.0, ORE.1 + 1));
            assert_eq!(intercept_worker(&t, e, &c, 300), ahead);
            let mut a = Activity::default();
            Commander::default().plan(&t, &mut a);
            let ids = raiders(&a);
            assert_eq!(ids.len(), 1, "{code}: {:?}", a.assignments);
            assert_eq!(a.assignments[&ids[0]].goal, ahead);
            assert_eq!(a.assignments[&ids[0]].focus, Some(ORE));
        });
    }
}

#[test]
fn an_ambiguous_lost_or_obstructed_track_cannot_steer_a_raid() {
    let v = field("HTNK", 3);
    for case in [
        "stacked",
        "wrong owner",
        "old",
        "stopped",
        "hazard",
        "uncertain",
    ] {
        fixture(&v, &[], |source, intel| {
            let mut c = crate::memory::Contact::house("HARV", ORE);
            c.owner = if case == "wrong owner" { "P3" } else { "P2" }.into();
            c.fixed = false;
            c.category = "vehicle".into();
            c.seen = source.w.frame;
            c.trail.samples = 2;
            c.trail.gap = 16;
            c.trail.velocity = Some(Cell(0, 1));
            c.previous = Some(Cell(ORE.0, ORE.1 - 1));
            match case {
                "stacked" => intel.knowledge.contacts.push(c.clone()),
                "old" => c.seen -= 16,
                "stopped" => c.trail.velocity = Some(Cell(0, 0)),
                "uncertain" => c.quality = 70,
                "hazard" => intel.knowledge.hazards.push(crate::memory::Hazard {
                    center: Cell(ORE.0, ORE.1 + 1),
                    reach: 0,
                    age: 0,
                    visible: true,
                }),
                _ => {}
            }
            intel.knowledge.contacts.push(c);
            let t = Turn { intel, ..*source };
            let e = t
                .intel
                .targets
                .iter()
                .copied()
                .find(|e| e.enemy && e.miner)
                .unwrap();
            let next = t
                .intel
                .knowledge
                .current_track(e, t.w.frame)
                .map_or(ORE, |c| intercept_worker(&t, e, c, 96));
            assert_eq!(next, ORE, "{case}");
        });
    }
}

#[test]
fn a_visible_worker_can_be_pressed_before_the_army_departs() {
    for code in ["HTNK", "MTNK", "LTNK"] {
        let v = field(code, 3);
        // Scouts are selected first and may otherwise take a medium tank.
        fixture(&v, &["--ablate", "scouting"], |source, intel| {
            let t = Turn { intel, ..*source };
            assert_eq!(intel.directive.raid_limit(), 0);
            let mut c = Commander::default();
            let mut a = Activity::default();
            c.plan(&t, &mut a);
            let ids = raiders(&a);
            assert_eq!(ids.len(), 1, "{code}: {:?}", a.assignments);
            let id = ids[0];
            assert_eq!(a.assignments[&id].focus, Some(ORE));
            assert_eq!(a.assignments.len(), 3);
            assert_eq!(c.stats.strength, 2 * intel.directive.operation.unit_price());
            assert!(!c.stats.advance);
            let mut plan = Vec::new();
            c.march(&t, &a, &mut Default::default(), &mut plan);
            let orders = resolve(t.w, plan);
            let dispatch = crate::execute::dispatched(&t, &orders);
            assert_eq!(
                dispatch.get(&id),
                Some(&crate::execute::Issued::March(ORE, true)),
                "{code} {orders:?}"
            );
            c.submitted(&t, &a, &Default::default());
            assert!(!c.routes.contains_key(&id));
            c.march(&t, &a, &mut Default::default(), &mut Vec::new());
            c.submitted(&t, &a, &dispatch);
            assert_eq!(c.routes[&id].mission.role, Role::Raid);
        });
    }
}

#[test]
fn a_worker_does_not_release_guards_or_an_allocated_column() {
    for case in [
        "small",
        "home",
        "alarm",
        "recall",
        "busy",
        "escort",
        "assault",
        "advancing",
        "blocked",
        "secure",
        "injury",
        "not-a-worker",
        "air",
        "no-share",
        "reserved",
        "guard",
        "far",
        "lost",
        "off",
    ] {
        let mut v = field("HTNK", if case == "small" { 2 } else { 3 });
        match case {
            "injury" => v["units"][0]["health"] = json!(25),
            "not-a-worker" => v["enemies"][0]["type"] = json!("APOC"),
            "air" => v["units"][2]["category"] = json!("aircraft"),
            "guard" => v["enemies"].as_array_mut().unwrap().push(enemy(1, 29, 18)),
            "far" => v["enemies"][0]["x"] = json!(81),
            "lost" => v["enemies"] = json!([]),
            _ => {}
        }
        let options: &[&str] = match case {
            "off" => &["--ablate", "campaign-pressure"],
            "no-share" => &[
                "--tune",
                "campaign.raid_share_pct=0",
                "--tune",
                "campaign.raid_share_control_pct=0",
            ],
            _ => &[],
        };
        fixture(&v, options, |source, intel| {
            let mut a = Activity::default();
            let d = &mut intel.directive;
            let id = source
                .ids
                .id(source.w.units[2.min(source.w.units.len() - 1)]);
            match case {
                "home" => d.phase = Phase::Contain,
                "alarm" => a.rear_alarm = Some(HOME),
                "recall" => d.operation.recall = true,
                "busy" => {
                    a.occupied.insert(id);
                }
                "escort" => {
                    a.assignments
                        .insert(id, Assignment::new(Role::Cover, HOME, 0, 0));
                }
                "assault" => d.operation.allocation.now.assault = true,
                "reserved" => d.operation.allocation.now.home = 1,
                "advancing" => d.operation.advancing = true,
                "blocked" => d.operation.blocked = true,
                "secure" => d.development.goal = Some(Goal::Secure),
                _ => {}
            }
            let t = Turn { intel, ..*source };
            Commander::default().plan(&t, &mut a);
            assert!(raiders(&a).is_empty(), "{case}: {:?}", a.assignments);
            if case == "escort" {
                assert_eq!(a.assignments[&id].role, Role::Cover);
            }
        });
    }
}

#[test]
fn pressing_breaks_for_an_intervening_guard_and_rechecks_on_recovery() {
    let mut c = Commander::default();
    for (step, present, guard, expected) in [
        (0, true, false, true),
        (1, true, true, false),
        (2, false, false, false),
        (40, true, false, true),
    ] {
        let mut v = field("HTNK", 3);
        v["tick"] = json!(300 + step);
        v["frame"] = json!(4800 + step * 16);
        v["enemies"][0]["id"] = json!(format!("e{step}"));
        if guard {
            v["enemies"].as_array_mut().unwrap().push(enemy(7, 19, 18));
        }
        if !present {
            v["enemies"] = json!([]);
        }
        fixture(&v, &[], |source, intel| {
            intel.directive.development.goal = Some(Goal::Attack);
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            c.plan(&t, &mut a);
            assert_eq!(
                raiders(&a).len(),
                usize::from(expected),
                "step {step}: {:?}",
                a.assignments
            );
            let mut plan = vec![];
            c.march(&t, &a, &mut Default::default(), &mut plan);
            let issued = crate::execute::dispatched(&t, &resolve(t.w, plan));
            c.submitted(&t, &a, &issued);
        });
    }
}

#[test]
fn a_quick_production_kill_requires_general_raid_authority() {
    for (goal, hp, denial, expected) in [
        (Goal::Contain, 1, 900, ORE),
        (Goal::Attack, 1, 900, Cell(23, 31)),
        (Goal::Attack, 100, 900, ORE),
        (Goal::Attack, 1, 0, ORE),
    ] {
        let mut v = field("HTNK", 4);
        // A short shot at either site beats a half-built reinforcement.
        v["units"][2]["x"] = json!(25);
        v["units"][2]["y"] = json!(18);
        v["units"][3]["x"] = json!(18);
        v["units"][3]["y"] = json!(30);
        v["enemies"].as_array_mut().unwrap().push(json!({
            "id":"factory","owner":"P2","type":"NAWEAP","category":"building",
            "x":23,"y":31,"health":hp
        }));
        fixture(&v, &[], |source, intel| {
            intel.directive.development.goal = Some(goal);
            let factory = intel
                .targets
                .iter_mut()
                .find(|e| e.object.id == "factory")
                .unwrap();
            factory.disruption.denial = denial;
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            Commander::default().plan(&t, &mut a);
            let ids = raiders(&a);
            assert_eq!(ids.len(), 1, "{goal:?} {hp} {denial} {:?}", a.assignments);
            assert_eq!(
                a.assignments[&ids[0]].focus,
                Some(expected),
                "{goal:?} {hp} {denial}"
            );
        });
    }
}

#[test]
fn a_fast_denial_does_not_require_a_worker_or_spend_the_worker_only_allowance() {
    for (count, goal, hp, gain, expected) in [
        (4, Goal::Attack, 1, 900, true),
        (4, Goal::Contain, 1, 900, false),
        (3, Goal::Attack, 1, 900, false),
        (4, Goal::Attack, 100, 900, false),
        (4, Goal::Attack, 1, 0, false),
    ] {
        let mut v = field("HTNK", count);
        v["units"][2]["x"] = json!(18);
        v["units"][2]["y"] = json!(30);
        v["enemies"] = json!([{
            "id":"factory","owner":"P2","type":"NAWEAP","category":"building",
            "x":23,"y":31,"health":hp
        }]);
        fixture(&v, &[], |source, intel| {
            intel.directive.development.goal = Some(goal);
            let factory = intel
                .targets
                .iter_mut()
                .find(|e| e.object.id == "factory")
                .unwrap();
            factory.technology = gain;
            factory.disruption.denial = gain;
            assert_eq!(factory.denial_value(source.book), gain);
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            Commander::default().plan(&t, &mut a);
            assert_eq!(
                a.events.contains(&"raid_industry"),
                expected,
                "{count} {goal:?} {hp} {gain} {:?}",
                a.events
            );
            if expected {
                let ids = raiders(&a);
                assert_eq!(ids.len(), 1);
                assert_eq!(a.assignments[&ids[0]].focus, Some(Cell(23, 31)));
            }
        });
    }
}

#[test]
fn a_mobile_guard_outside_current_range_can_beat_the_exit() {
    // The firing post is near (24,18). From x43 a six-cell gun moving
    // 20/256 cells per frame can arrive in 154 frames, well before our
    // 14-cell approach at 15/256 plus its return. From x89 it cannot.
    for (guard, expected) in [(43, false), (89, true)] {
        let mut v = field("HTNK", 3);
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(enemy(1, guard, 18));
        fixture(&v, &[], |source, intel| {
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            Commander::default().plan(&t, &mut a);
            assert_eq!(
                raiders(&a).len(),
                usize::from(expected),
                "x={guard}: {:?}",
                a.assignments
            );
        });
    }
}

#[test]
fn a_raider_in_range_uses_the_current_offer_and_releases_a_lost_worker() {
    let mut commander = Commander::default();
    let mut combat = crate::combat::Combat::default();
    for (step, visible) in [(0, true), (1, false), (9, true)] {
        let mut v = field("HTNK", 3);
        v["frame"] = json!(4800 + step * 16);
        v["tick"] = json!(300 + step);
        v["units"][2]["x"] = json!(24);
        v["units"][2]["y"] = json!(18);
        let target = format!("worker_{step}");
        let shot = format!("shot_{step}");
        if visible {
            v["enemies"][0]["health"] = json!(1);
            v["enemies"][0]["id"] = json!(target);
            v["actions"] = json!([{"id":shot,"kind":"attack","unit":"u2","target":target}]);
        } else {
            v["enemies"] = json!([]);
        }
        fixture(&v, &[], |source, intel| {
            let t = Turn { intel, ..*source };
            let id = t.ids.id(t.w.units[2]);
            let mut a = Activity::default();
            commander.plan(&t, &mut a);
            assert_eq!(
                raiders(&a).contains(&id),
                visible,
                "{step} {:?}",
                a.assignments
            );
            let mut plan = Vec::new();
            let mut report = combat.plan(&t, &mut a, &mut plan);
            commander.march(&t, &a, &mut Default::default(), &mut plan);
            let orders = report.resolve(t.w, plan);
            let sent = crate::execute::dispatched(&t, &orders);
            assert_eq!(orders.contains(&shot), visible, "{step} {orders:?}");
            assert_eq!(
                matches!(sent.get(&id), Some(crate::execute::Issued::Fire(Some(ORE)))),
                visible,
                "{step} {orders:?}"
            );
            commander.submitted(&t, &a, &sent);
            combat.submitted(&t, &orders, &mut report);
        });
    }
}
