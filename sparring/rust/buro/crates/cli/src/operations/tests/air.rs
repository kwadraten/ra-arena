use super::*;
use crate::airsea::AirSea;

const RULES: &str = "[VehicleTypes]\n10=ZEP\n11=HTNK\n[ZEP]\nPrimary=Gun\nStrength=1800\nSpeed=5\nBalloonHover=yes\nArmor=medium\nCost=2000\n[HTNK]\nSpeed=6\nStrength=400\nArmor=heavy\nCost=900\nPrimary=Gun\n[HARV]\nHarvester=yes\nStrength=900\nArmor=heavy\n[InfantryTypes]\n2=JUMPJET\n[JUMPJET]\nSpeed=10\nArmor=none\nStrength=200\nPrimary=Gun\nBalloonHover=yes\n[BuildingTypes]\n12=GACNST\n13=NACNST\n14=NASAM\n[NASAM]\nPrimary=Flak\nStrength=500\n[GACNST]\nCost=3000\nStrength=1000\nConstructionYard=yes\nArmor=wood\n[NACNST]\nStrength=1000\nConstructionYard=yes\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1";

fn column() -> Directive {
    let mut op = Directive {
        goal: Some(OBJECTIVE),
        staging: Some(Cell(35, 20)),
        required: 3,
        available: 6,
        ready: true,
        army: 5400,
        enemy: Enemy {
            goal: Some(OBJECTIVE),
            owner: "red".to_owned(),
            input: Stronghold {
                travel: 900,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    };
    op.allocation.now.assault = true;
    op
}

fn flight(i: u32, code: &str) -> Value {
    let mut v = scenario(6, 0);
    v["tick"] = json!(i);
    v["frame"] = json!(i * 16);
    v["units"].as_array_mut().unwrap().push(json!({"id":format!("z{i}"),"type":code,"category":if code=="JUMPJET" {"infantry"} else {"vehicle"},"health":100,"x":10,"y":20,"capabilities":["march","attack_march","stop"]}));
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"bait","type":"GACNST","category":"building","owner":"other","x":18,"y":14,"health":1}));
    v["actions"] = json!([{"id":"hit","kind":"attack","unit":format!("z{i}"),"target":"redbase"},{"id":"bait","kind":"attack","unit":format!("z{i}"),"target":"bait"}]);
    v
}

#[derive(Default)]
struct Pilot {
    air: AirSea,
    ids: Registry,
}

impl Pilot {
    fn step(&mut self, v: Value, op: Directive, case: &str) -> (Vec<String>, Vec<&'static str>) {
        let book = compile(&format!(
            "{RULES}\n[VehicleTypes]\n12=DISK\n[DISK]\nPrimary=Gun\nStrength=600\nSpeed=15\nJumpjetSpeed=16\nBalloonHover=yes\nArmor=light\nCost=1750"
        ));
        let w = World::read(&v).unwrap();
        let ids = self.ids.advance(&w, &book);
        let mut map = board(false);
        map.update(&w);
        let mut intel = Intel::read(&w, &book, Default::default());
        intel.directive.phase = Phase::Advance;
        intel.directive.operation = op;
        if case == "disk" {
            intel.directive.country = crate::campaign::Country::Yuri;
        }
        let policy = if case == "off" {
            Options::parse(["--ablate", "campaign-follow"].map(Into::into))
                .unwrap()
                .policy
        } else {
            Default::default()
        };
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &book,
            map: &map,
            policy,
        };
        let mut a = Activity::default();
        if case == "busy" {
            a.occupied.insert(ids.id(*w.units.last().unwrap()));
        }
        let mut plan = vec![];
        self.air.plan(&t, &mut a, &mut plan);
        let orders = resolve(&w, plan);
        let sent = if case == "rejected" {
            &[][..]
        } else {
            orders.as_slice()
        };
        self.air
            .submitted(&t, sent, &crate::execute::dispatched(&t, sent));
        (orders, a.events)
    }
}

#[test]
fn dedicated_disks_respect_muster_authority_and_a_recall_after_joining() {
    // An independent disk has a valid shot at the near, nearly dead yard.
    // The same airframe supporting the army may hit only the distant front.
    let free = Pilot::default().step(flight(1, "DISK"), Directive::default(), "disk");
    assert_eq!(free.0, ["bait"], "{free:?}");
    let mut pilot = Pilot::default();
    let mut op = column();
    let held = pilot.step(flight(1, "DISK"), op.clone(), "disk");
    assert!(
        !held.0.iter().any(|s| s == "hit" || s == "bait"),
        "{held:?}"
    );
    assert!(
        held.1.contains(&"air_column_wait") || held.1.contains(&"air_column_stage"),
        "{held:?}"
    );
    op.advancing = true;
    op.column_eta = Some(300);
    let sent = pilot.step(flight(2, "DISK"), op.clone(), "disk");
    assert_eq!(sent.0, ["hit"], "{sent:?}");
    assert!(sent.1.contains(&"air_column_join"));
    op.recall = true;
    let back = pilot.step(flight(3, "DISK"), op, "disk");
    assert!(
        !back.0.iter().any(|s| s == "hit" || s == "bait"),
        "{back:?}"
    );
    assert!(back.1.contains(&"air_column_recalled"), "{back:?}");
    let released = pilot.step(flight(4, "DISK"), Directive::default(), "disk");
    assert_eq!(released.0, ["bait"], "{released:?}");
}

#[test]
fn a_slow_cruise_leaves_early_enough_to_join_the_verified_push() {
    // 74 cells to gun range at 16 leptons/frame plus a 144-frame window.
    // Using the ground speed would hold this aircraft another 685 frames.
    for (eta, joined) in [(1329, false), (1328, true)] {
        let mut op = column();
        op.advancing = true;
        op.column_eta = Some(eta);
        let (orders, events) = Pilot::default().step(flight(1, "DISK"), op, "disk");
        assert_eq!(
            events.contains(&"air_column_join"),
            joined,
            "{eta}: {events:?}"
        );
        assert_eq!(
            orders.iter().any(|o| o == "hit"),
            joined,
            "{eta}: {orders:?}"
        );
        assert!(!orders.iter().any(|o| o == "bait"));
    }
}

#[test]
fn an_air_reserve_waits_for_the_real_column_and_only_attacks_in_its_sector() {
    let mut pilot = Pilot::default();
    let first = pilot.step(flight(1, "ZEP"), column(), "assembling");
    assert_eq!(first.0, ["r:1:march:z1:35:20"], "{:?}", first.1);
    let mut op = column();
    op.advancing = true;
    let held = pilot.step(flight(2, "ZEP"), op.clone(), "no receipt");
    assert!(
        !held.0.iter().any(|s| s == "hit" || s == "bait"),
        "{held:?}"
    );
    op.column_eta = Some(850);
    for (i, case) in [(3, "rejected"), (4, "accepted")] {
        let (orders, events) = pilot.step(flight(i, "ZEP"), op.clone(), case);
        assert_eq!(orders, ["hit"], "{case} {events:?}");
    }
    assert!(pilot.step(flight(5, "ZEP"), op, "live").0.is_empty());
}

#[test]
fn fast_air_waits_for_the_ground_arrival_window_and_retains_the_home_veto() {
    for case in [
        "early", "due", "busy", "off", "recall", "blocked", "unfunded",
    ] {
        let mut op = column();
        op.advancing = true;
        // Speed 25 subcells per frame and 74 cells to gun range.
        op.column_eta = Some(if case == "early" { 903 } else { 902 });
        op.recall = case == "recall";
        op.blocked = case == "blocked";
        op.allocation.now.assault = case != "unfunded";
        let (orders, events) = Pilot::default().step(flight(1, "JUMPJET"), op, case);
        match case {
            "early" | "busy" => assert!(orders.is_empty(), "{case} {orders:?} {events:?}"),
            "due" => assert_eq!(orders, ["hit"], "{case} {events:?}"),
            _ => assert!(!events.contains(&"air_column_join"), "{case} {events:?}"),
        }
    }
}

#[test]
fn an_idle_column_cannot_hold_the_air_reserve_indefinitely() {
    let mut pilot = Pilot::default();
    for i in 1..=41 {
        let (orders, events) = pilot.step(flight(i, "ZEP"), column(), "idle");
        if i < 41 {
            assert!(
                !orders.iter().any(|x| x == "hit" || x == "bait"),
                "{i} {orders:?}"
            );
        } else {
            assert_eq!(orders, ["bait"], "{events:?}");
        }
    }
}

#[test]
fn a_foraging_worker_never_lures_air_away_from_the_building() {
    let mut v = flight(1, "ZEP");
    v["enemies"][1]["type"] = json!("HARV");
    v["enemies"][1]["category"] = json!("vehicle");
    let (orders, events) = Pilot::default().step(v, Directive::default(), "worker");
    assert_eq!(orders, ["hit"], "{events:?}");
}

#[test]
fn the_contact_clock_needs_dispatched_actors_on_the_same_front() {
    let book = compile(RULES);
    for case in [
        "both lanes",
        "one receipt",
        "withdrawal",
        "alias lost",
        "owner changed",
        "gap",
        "weak direct",
        "weak flank",
        "weak focus changed",
        "weak goal drift",
        "weak stopped",
        "weak no progress",
        "weak diverted",
        "weak hard trade",
        "weak shooter",
        "weak specialist",
        "weak no author",
        "weak rally",
        "weak unfunded",
        "weak recall",
        "weak gap",
    ] {
        let weak = case.starts_with("weak ");
        let mut reg = Registry::default();
        let mut c = Commander::default();
        let map = board(false);
        let view = |tick| {
            let mut v = flight(tick, "ZEP");
            v["enemies"].as_array_mut().unwrap().truncate(1);
            for (i, x) in [(0, 30), (1, 60)] {
                v["units"][i]["x"] = json!(x);
                v["units"][i]["y"] = json!(20);
                if weak && tick > 300 {
                    let u = &mut v["units"][i];
                    if i == 0 || case != "weak no progress" {
                        u["x"] = json!(x + 1);
                    }
                    u["moving"] = json!(i == 0 || case != "weak stopped");
                    u["mission"] = json!("Move");
                    u["destinationX"] = json!(if i == 1 && case == "weak diverted" {
                        32
                    } else {
                        80
                    });
                    u["destinationY"] = json!(20);
                }
            }
            v
        };
        let v = view(300);
        let w = World::read(&v).unwrap();
        let ids = reg.advance(&w, &book);
        let tank = book.profile(w.units[0]);
        let mut intel = Intel::read(&w, &book, Default::default());
        intel.directive.phase = Phase::Advance;
        intel.directive.operation = column();
        intel.directive.operation.tank = Some(tank);
        intel.directive.operation.recall = case == "weak recall";
        intel.directive.operation.allocation.now.assault = case != "weak unfunded";
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &book,
            map: &map,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        a.events.push("campaign_launch");
        let mut sent = crate::execute::Dispatch::default();
        for (lane, &u) in w.units.iter().take(3).enumerate() {
            let id = ids.id(u);
            let mut job = fronts::Assignment::new(Role::Advance, OBJECTIVE, 0, lane);
            if weak {
                job.bypass = true;
                job.focus = Some(OBJECTIVE);
                if lane == 1 {
                    match case {
                        "weak focus changed" => job.focus = Some(Cell(90, 19)),
                        "weak goal drift" => job.goal = Cell(90, 19),
                        "weak hard trade" => job.hard_trade = true,
                        "weak rally" => job.role = Role::Rally,
                        _ => {}
                    }
                }
            }
            a.assignments.insert(id, job);
            if lane < 2 {
                sent.insert(id, crate::execute::Issued::March(OBJECTIVE, false));
                a.authors.insert(id, "fronts");
            }
        }
        let id = ids.id(w.units[1]);
        match case {
            "one receipt" => {
                sent.remove(&id);
            }
            "weak flank" => {
                // The first leg gets closer, but heads across the axis.
                sent.insert(id, crate::execute::Issued::March(Cell(64, 32), true));
            }
            "weak shooter" => {
                sent.insert(id, crate::execute::Issued::Fire(Some(OBJECTIVE)));
            }
            "weak specialist" => {
                a.authors.insert(id, "evasion");
            }
            "weak no author" => {
                a.authors.remove(&id);
            }
            "withdrawal" => {
                sent.insert(id, crate::execute::Issued::Stop);
            }
            _ => {}
        }
        c.last = Some(w.frame);
        c.submitted(&t, &a, &sent);

        let mut v = view(match case {
            "gap" => 305,
            "weak gap" => 302,
            _ => 301,
        });
        v["units"][0]["id"] = json!("changed");
        if case == "alias lost" {
            v["units"].as_array_mut().unwrap().remove(1);
        }
        if case == "owner changed" {
            v["enemies"][0]["owner"] = json!("other");
        }
        let w = World::read(&v).unwrap();
        let ids = reg.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        intel.directive.phase = Phase::Advance;
        intel.directive.objective = Some(OBJECTIVE);
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            book: &book,
            map: &map,
            policy: Default::default(),
        };
        let op = c
            .assess(&t, &Investment::default(), &Activity::default())
            .facts;
        // Two authorized hulls on different lanes. The upper median must
        // include the slower lane, not the closer wing or the unsent third.
        let expected = match case {
            "both lanes" => Some(54),
            "weak direct" => Some(53),
            _ => None,
        }
        .map(|cells| (cells * SCALE + tank.speed - 1) / tank.speed);
        assert_eq!(op.column_eta, expected, "{case}: {op:?}");

        if matches!(case, "weak direct" | "weak stopped" | "weak no progress") {
            // Silence can carry a verified move. A stopped unit needs a
            // fresh dispatch and a later movement observation to rejoin.
            let mut active = Intel::read(&w, &book, Default::default());
            active.directive.operation = column();
            active.directive.operation.tank = Some(tank);
            active.directive.operation.advancing = true;
            let t = Turn {
                intel: &active,
                ..t
            };
            a.events = vec!["campaign_sustain"];
            if case == "weak stopped" {
                sent.remove(&ids.id(w.units[0]));
                a.authors.remove(&ids.id(w.units[0]));
            } else {
                sent.clear();
                a.authors.clear();
            }
            c.submitted(&t, &a, &sent);
            let mut v = view(302);
            for i in [0, 1] {
                v["units"][i]["x"] = json!(32 + 30 * i);
                v["units"][i]["moving"] = json!(true);
            }
            let w = World::read(&v).unwrap();
            let ids = reg.advance(&w, &book);
            let mut intel = Intel::read(&w, &book, Default::default());
            intel.directive.phase = Phase::Advance;
            intel.directive.objective = Some(OBJECTIVE);
            let t = Turn {
                w: &w,
                ids: &ids,
                intel: &intel,
                book: &book,
                map: &map,
                policy: Default::default(),
            };
            let op = c
                .assess(&t, &Investment::default(), &Activity::default())
                .facts;
            assert_eq!(
                op.column_eta,
                (case != "weak no progress").then_some((52 * SCALE + tank.speed - 1) / tank.speed),
                "continued {case}: {op:?}"
            );
        }
    }
}

#[test]
fn the_ground_advance_cannot_order_an_aircraft_through_a_flak_screen() {
    let mut op = column();
    op.advancing = true;
    op.column_eta = Some(800);
    let mut v = flight(1, "ZEP");
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"gun","type":"NASAM","owner":"red","category":"building","x":45,"y":20,"health":100}));
    let (orders, events) = Pilot::default().step(v, op, "flak");
    assert!(orders.is_empty(), "{orders:?} {events:?}");
    assert!(events.contains(&"air_column_blocked"), "{events:?}");
}
