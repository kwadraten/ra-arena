//! A single scout, a boarding offer and an imminent landing in the same view.
use super::*;
use crate::options::MatchMode;
use serde_json::Value;
mod passengers;
mod unload;

const GUARD_RULES: &str = "[VehicleTypes]\n1=ROBO\n2=SAPC\n3=LCRF\n[InfantryTypes]\n1=GHOST\n2=E2\n\
         [BuildingTypes]\n1=GACNST\n2=NAWEAP\n[ROBO]\nStrength=180\nCost=600\nPrimary=Gun\nSpeed=10\nSpeedType=Hover\n\
         [SAPC]\nSpeed=8\nStrength=300\nNaval=yes\nPassengers=12\n\
         [LCRF]\nStrength=300\nNaval=yes\nPassengers=12\nSpeedType=Hover\nMovementZone=Amphibious\nSizeLimit=6\nSpeed=6\n\
         [GHOST]\nStrength=125\nCost=1000\nSpeed=5\nPrimary=Gun\n[E2]\nStrength=125\nPrimary=Gun\n\
         [Gun]\nDamage=65\nROF=60\nRange=5\nWarhead=AP\nProjectile=Shell\n\
         [AP]\nVerses=25%,25%,15%,75%,100%,100%,65%,45%,60%,60%,100%\n[Shell]\nAG=yes\n\
         [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n[NAWEAP]\nStrength=1000\nFactory=UnitType\n";

fn guard_book() -> Book {
    compile(GUARD_RULES)
}

fn scene(units: Value) -> Value {
    json!({"tick":125,"frame":2000,"rally":[5,5],"units":units,"actions":[],"terrain":[],
        "neutralBuildings":[],"production":[],"maxOrdersPerStep":10,
        "players":[{"own":true,"name":"me","human":true},{"own":false,"name":"foe","country":"Arabs","human":true}],
        "enemies":[{"id":"a","type":"SAPC","category":"vehicle","owner":"foe","x":18,"y":5,"health":100},
            {"id":"b","type":"SAPC","category":"vehicle","owner":"foe","x":19,"y":5,"health":100}],
        "buildings":[{"id":"h","type":"GACNST","category":"building","x":5,"y":5,"health":100}],
        "exploredTerrain":(0..12).map(|y| json!({"x":0,"y":y,
            "cells":format!("{}{}{}", "0".repeat(12), "2".repeat(43), "0".repeat(15))}))
            .collect::<Vec<_>>()})
}

fn observe(book: &Book, reg: &mut Registry, v: &Value, check: impl FnOnce(&Turn)) {
    tracked(book, reg, v, None, check);
}

fn tracked(
    book: &Book,
    reg: &mut Registry,
    v: &Value,
    history: Option<&mut crate::memory::Memory>,
    check: impl FnOnce(&Turn),
) {
    let w = World::read(v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    map.atlas.opposite = Some(Cell(66, 5));
    let ids = reg.advance(&w, book);
    let policy = crate::options::Policy {
        sealed: true,
        mode: MatchMode::NavalWar,
        ..Default::default()
    };
    let mut intel = Intel::read(&w, book, policy);
    if let Some(history) = history {
        history.observe(&w, &map, book, &mut intel, policy);
    }
    intel.directive.opening = Opening::Island;
    check(&Turn {
        w: &w,
        map: &map,
        book,
        ids: &ids,
        intel: &intel,
        policy,
    });
}

#[test]
fn the_only_robot_intercepts_before_scouting_but_two_idle_hulls_do_not_pin_it() {
    let mut v = scene(
        json!([{"id":"r","type":"ROBO","category":"vehicle","x":7,"y":5,
        "health":100,"capabilities":["march","attack_march"]}]),
    );
    let book = guard_book();
    let mut reg = Registry::default();
    let mut air = AirSea::default();
    for i in 0..=24 {
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        // A change in public alias is not another arrival.
        v["enemies"][0]["id"] = json!(format!("a-{i}"));
        observe(&book, &mut reg, &v, |t| {
            assert!(crate::economy::harbour::rush(t) && crate::economy::harbour::probes(t));
            let mut a = Activity::default();
            let mut out = vec![];
            air.plan(t, &mut a, &mut out);
            let issued = dispatched(t, &resolve(t.w, out));
            let id = t.ids.id(t.w.units[0]);
            let guard = i < 20;
            assert_eq!(a.events.contains(&"landing_scout"), !guard, "step {i}");
            assert!(a.occupied.contains(&id));
            assert!(
                matches!(issued.get(&id), Some(crate::execute::Issued::March(Cell(x, _), _))
                if (*x < 30) == guard),
                "step {i} {issued:?}"
            );
        });
    }
}

fn seal(i: i32) -> Value {
    json!({"id":format!("s{i}"),"type":"GHOST","category":"infantry","x":7+i,"y":5,
        "health":100,"capabilities":["march"]})
}

#[test]
fn soldiers_at_a_distant_boat_keep_one_swimmer_until_they_disperse() {
    let book = compile(&GUARD_RULES.replace("[E2]\n", "[E2]\nArmor=flak\n"));
    let mut reg = Registry::default();
    let mut beach = beach::Beach::default();
    let mut v = scene(json!([seal(0), seal(1)]));
    v["economy"] = json!({"credits":1000,"powerOutput":300,"powerDrain":100});
    for (i, (count, expected)) in [(7, 0), (9, 1), (0, 0), (10, 1)].into_iter().enumerate() {
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        v["enemies"] = json!([{"id":"ship","type":"SAPC","category":"naval","owner":"foe","x":50,"y":5,"health":100}]);
        for j in 0..count {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":format!("e{j}"),
                "owner":"foe","category":"infantry","type":"E2","x":56+j%3,"y":3+j/3,"health":100}));
        }
        observe(&book, &mut reg, &v, |t| {
            let a = Activity::default();
            let screen = beach.screen(t, &a, &vec![]);
            assert!(screen.boat.is_none());
            assert_eq!(
                t.ids
                    .units
                    .keys()
                    .filter(|&&id| screen.sentry(id).is_some())
                    .count(),
                expected,
                "step {i}"
            );
        });
    }
}

#[test]
fn a_stationary_hover_tank_cannot_run_over_its_own_cell_twice() {
    let book = compile(&GUARD_RULES.replace("[ROBO]\n", "[ROBO]\nCrusher=yes\n"));
    let mut reg = Registry::default();
    let mut landing = landing::Landing::default();
    for (i, (case, want)) in [
        ("underfoot", "shot"),
        ("stack", "cross"),
        ("firing", "hold"),
        ("blocked aim", "cross"),
        ("old aim", "cross"),
        ("in transit", "hold"),
        ("arriving", "hold"),
        ("last stride", "hold"),
        ("stopped", "cross"),
        ("blocked", "shot"),
        ("damaged", "shot"),
        ("no capability", "shot"),
        ("committed", "busy"),
        ("no budget", "budget"),
        ("next alias", "cross"),
    ]
    .into_iter()
    .enumerate()
    {
        let tick = 1500 + i;
        let next = format!("next{i}");
        let mut v = scene(json!([{"id":"r","type":"ROBO","category":"vehicle",
            "x":7,"y":5,"health":100,"capabilities":["move_target","march"]}]));
        v["frame"] = json!(tick * 16);
        v["tick"] = json!(tick);
        v["enemies"] = json!([{"id":"foot","type":"E2","category":"infantry","owner":"foe",
            "x":7,"y":5,"health":100}]);
        if case != "underfoot" {
            v["enemies"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":next,"type":"E2",
                "category":"infantry","owner":"foe","x":9,"y":5,"health":100}));
        }
        v["actions"] = json!([{"id":"shot","kind":"attack","unit":"r","target":"foot"}]);
        v["exploredTerrain"][5]["cells"] = json!(if case == "blocked" {
            "gggggggggigg"
        } else {
            "gggggggggggg"
        });
        let r = &mut v["units"][0];
        match case {
            "firing" | "blocked aim" | "old aim" => {
                r["target"] = json!(if case == "old aim" { "gone" } else { "foot" });
                r["targetInRange"] = json!(true);
                r["weaponReady"] = json!(true);
                r["canFireAtTarget"] = json!(case != "blocked aim");
            }
            "in transit" | "arriving" | "last stride" | "stopped" => {
                r["mission"] = json!("Move");
                r["moving"] = json!(case != "stopped");
                if case != "last stride" {
                    r["destinationX"] = json!(if case == "arriving" { 7 } else { 9 });
                    r["destinationY"] = json!(5);
                }
            }
            "damaged" => r["health"] = json!(25),
            "no capability" => r["capabilities"] = json!(["march"]),
            "no budget" => v["maxOrdersPerStep"] = json!(0),
            _ => {}
        }
        observe(&book, &mut reg, &v, |t| {
            let mut tasks = Activity::default();
            let id = t.ids.id(t.w.units[0]);
            if case == "committed" {
                tasks.breaking.insert(id);
            }
            let mut out = vec![];
            landing.plan(t, &mut tasks, &mut out, &Default::default(), 0);
            let orders = resolve(t.w, out);
            let expected = match want {
                "cross" => vec![format!("r:{tick}:move_target:r:{next}")],
                "shot" => vec!["shot".to_owned()],
                _ => vec![],
            };
            assert_eq!(orders, expected, "{case}");
            assert_eq!(tasks.occupied.contains(&id), want != "busy", "{case}");
            assert_eq!(
                tasks.events.contains(&"landing_crush"),
                matches!(want, "cross" | "budget"),
                "{case}"
            );
        });
    }
}

#[test]
fn two_sentries_stay_for_the_landing_and_fire_then_rejoin_the_crossing() {
    let book = guard_book();
    let mut reg = Registry::default();
    let mut beach = beach::Beach::default();
    let mut men = swimmers::Swimmers::default();
    for i in 0..4 {
        let mut v = scene(json!([seal(0), seal(1), seal(2)]));
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        if i == 1 {
            v["enemies"] = json!([{"id":"e","type":"E2","owner":"foe","category":"infantry","x":11,"y":5,"health":100}]);
            v["actions"] = json!([{"id":"shot","kind":"attack","unit":"s2","target":"e"}]);
        }
        if i == 2 {
            for boat in v["enemies"].as_array_mut().unwrap() {
                boat["occupants"] = json!(0);
            }
        }
        observe(&book, &mut reg, &v, |t| {
            let mut a = Activity::default();
            let mut out = vec![];
            if i == 3 {
                a.breaking.insert(t.ids.id(t.w.units[2]));
            }
            let screen = beach.screen(t, &a, &out);
            let escorts = men.plan(t, true, Some(Cell(66, 5)), &mut a, &mut out, &screen);
            assert_eq!(escorts, [1, 1, 3, 0][i]);
            assert_eq!(
                a.events.iter().filter(|&&e| e == "swim_go").count(),
                [1, 1, 3, 0][i]
            );
            assert_eq!(resolve(t.w, out).iter().any(|o| o == "shot"), i == 1);
            assert_eq!(a.occupied.len(), if i == 3 { 2 } else { 3 });
        });
    }
}

#[test]
fn both_outstanding_and_new_boarding_offers_yield_to_the_current_controller() {
    let book = guard_book();
    let mut reg = Registry::default();
    let mut air = AirSea::default();
    let hull = json!({"id":"h1","type":"LCRF","category":"naval","x":12,"y":5,
        "health":100,"capabilities":["march","stop"]});
    for i in 0..=7 {
        let mut v = scene(json!([hull, seal(2)]));
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        if i != 2 {
            v["enemies"] = json!([]);
        } else {
            v["units"][1]["mission"] = json!("Enter");
            v["units"][1]["target"] = json!("h1");
            v["units"][1]["capabilities"] = json!(["march", "stop"]);
        }
        v["enemies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"f","type":"NAWEAP",
            "category":"building","owner":"foe","x":62,"y":5,"health":100}));
        v["actions"] = json!([{"id":"board","kind":"board","unit":"s2","target":"h1"}]);
        if i == 7 {
            v["units"] = json!([hull]);
            v["actions"] = json!([]);
        }
        observe(&book, &mut reg, &v, |t| {
            let mut a = Activity::default();
            let mut out = vec![];
            if i == 4 {
                a.occupied.insert(t.ids.id(t.w.units[1]));
            }
            if i == 5 {
                out.push((206, Intent::Route(t.w.units[1], Cell(6, 5), false)));
            }
            air.plan(t, &mut a, &mut out);
            let sent = resolve(t.w, out);
            assert_eq!(
                sent.iter().any(|o| o == "board"),
                matches!(i, 1 | 3 | 6),
                "step {i} {sent:?} {:?}",
                a.events
            );
            assert_eq!(
                a.events.contains(&"ferry_rider_released"),
                matches!(i, 2 | 4)
            );
            if i == 2 {
                assert_eq!(
                    dispatched(t, &sent).get(&t.ids.id(t.w.units[1])),
                    Some(&crate::execute::Issued::Stop)
                );
            }
            if i == 1 || i == 6 {
                air.submitted(t, &sent, &dispatched(t, &sent));
            }
            assert_eq!(a.events.contains(&"ferry_boarded"), i == 7);
        });
    }
}

#[test]
fn own_orders_continue_but_a_handoff_blocks_both_renewal_and_reassignment() {
    for full_plan in [false, true] {
        flight_handoff(full_plan);
    }
}

fn flight_handoff(full_plan: bool) {
    use crate::fronts::{Assignment, Role};
    let mut s = Scene::default();
    for i in 0..=4 {
        let v = base(i, 2);
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        let ids = s.reg.advance(&w, &s.book);
        let intel = Intel::read(&w, &s.book, Default::default());
        let t = Turn {
            w: &w,
            map: &s.map,
            ids: &ids,
            book: &s.book,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let first = ids.id(w.units[0]);
        let second = ids.id(w.units[1]);
        if i == 2 {
            a.assignments
                .insert(first, Assignment::new(Role::Intercept, Cell(10, 10), 0, 0));
            a.breaking.insert(second);
        } else if i == 3 {
            a.psychic.insert(first, "controller".into());
            a.occupied.insert(second);
        }
        let mut plan = vec![];
        if full_plan {
            s.state.plan(&t, &mut a, &mut plan);
            // Air cover bars both planes from generic fire even when
            // the sortie has yielded command to another controller.
            assert!(a.occupied.contains(&first) && a.occupied.contains(&second));
        } else {
            s.state.assign(&t, &mut a, &mut plan, false);
            if matches!(i, 2 | 3) {
                assert!(!a.occupied.contains(&first));
                assert_eq!(a.occupied.contains(&second), i == 3);
            }
        }
        if matches!(i, 2 | 3) {
            assert!(plan.is_empty() && s.state.requests.is_empty());
            if i == 2 {
                assert_eq!(a.assignments[&first].role, Role::Intercept);
                assert!(a.breaking.contains(&second));
            } else {
                assert_eq!(a.psychic[&first], "controller");
            }
        }
        let sent = resolve(&w, plan);
        s.state.submitted(&t, &sent, &dispatched(&t, &sent));
        match i {
            0 | 4 => {
                assert_eq!(sent.len(), 2, "step {i} fresh aliases {sent:?}");
                assert_eq!(s.state.live.len(), 2);
            }
            1 => {
                assert!(sent.is_empty());
                assert_eq!(s.state.live.len(), 2, "the accepted pair keeps flying");
            }
            _ => {
                assert!(
                    sent.is_empty() && s.state.live.is_empty(),
                    "step {i} {sent:?}"
                );
            }
        }
    }
}

fn crossing() -> Value {
    let mut v = scene(json!([
        {"id":"ready","type":"ROBO","category":"vehicle","x":13,"y":5,"health":75,
        "mission":"Move","moving":true,"destinationX":66,"destinationY":5,"capabilities":["march","attack_march","stop"]},
        {"id":"hurt","type":"ROBO","category":"vehicle","x":21,"y":6,"health":25,"capabilities":["march"]},
        {"id":"away","type":"ROBO","category":"vehicle","x":64,"y":6,"health":100,"capabilities":["march"]}
    ]));
    v["enemies"].as_array_mut().unwrap().truncate(1);
    v["enemies"][0]["x"] = json!(50);
    v
}

#[test]
fn a_ferry_seen_at_sea_holds_one_local_gun_only_on_a_verified_inbound_leg() {
    let book = guard_book();
    for case in [
        "closing",
        "outbound",
        "crossing",
        "too late",
        "empty",
        "hurt",
        "engaged",
        "busy",
        "no wave",
        "unknown",
        "off",
        "no route",
        "too far",
        "missing hp",
    ] {
        let mut v = crossing();
        let mut reg = Registry::default();
        let mut history = crate::memory::Memory::default();
        let mut beach = beach::Beach::default();
        for i in 0..2 {
            v["frame"] = json!(2000 + i * 16);
            v["tick"] = json!(125 + i);
            v["enemies"][0]["id"] = json!(format!("hull-{i}"));
            v["enemies"][0]["x"] = json!(match case {
                "outbound" => 48 + i,
                "too late" => 31 - i,
                "too far" => 65 - i,
                _ => 50 - i,
            });
            match case {
                "crossing" => v["enemies"][0]["y"] = json!(5 + i),
                "empty" => v["enemies"][0]["occupants"] = json!(0),
                "hurt" => v["units"][0]["health"] = json!(25),
                "engaged" => v["units"][0]["mission"] = json!("Attack"),
                "no route" => v["units"][0]["capabilities"] = json!(["stop"]),
                "missing hp" => v["units"][0]["health"] = Value::Null,
                "no wave" => v["units"].as_array_mut().unwrap().truncate(2),
                "unknown" => v["exploredTerrain"] = json!([]),
                _ => {}
            }
            tracked(&book, &mut reg, &v, Some(&mut history), |t| {
                let mut turn = Turn { ..*t };
                if case == "off" {
                    turn.policy.knobs = crate::options::Options::parse(
                        ["--ablate", "robot-guard"].into_iter().map(Into::into),
                    )
                    .unwrap()
                    .policy
                    .knobs;
                }
                let t = &turn;
                let mut tasks = Activity::default();
                let mut out = vec![];
                let me = t.ids.id(t.w.units[0]);
                if case == "busy" {
                    tasks.breaking.insert(me);
                }
                let screen = beach.screen(t, &tasks, &out);
                assert_eq!(screen.boat, None, "no wave alarm for {case} {i}");
                let active = i == 1 && case == "closing";
                assert_eq!(screen.held(me), active, "{case} {i}");
                assert!(
                    t.w.units[1..].iter().all(|&u| !screen.held(t.ids.id(u))),
                    "{case} {i}"
                );
                if active {
                    landing::Landing::default().plan(t, &mut tasks, &mut out, &screen, 0);
                    let issued = dispatched(t, &resolve(t.w, out));
                    assert!(tasks.occupied.contains(&me));
                    assert!(
                        matches!(
                            issued.get(&me),
                            Some(crate::execute::Issued::March(Cell(22..=26, 5), _))
                        ),
                        "{issued:?}"
                    );
                    // A later owner got there between screening and dispatch.
                    let mut next = Activity::default();
                    next.breaking.insert(me);
                    let mut other = vec![];
                    landing::Landing::default().plan(t, &mut next, &mut other, &screen, 0);
                    assert!(!dispatched(t, &resolve(t.w, other)).contains_key(&me));
                }
            });
        }
    }
}

#[test]
fn an_unseen_ferry_cannot_start_an_order_or_keep_an_unconfirmed_or_expired_one() {
    let book = guard_book();
    for case in [
        "confirmed",
        "arrived",
        "rejected",
        "turn away",
        "empty",
        "assigned",
        "lost",
        "clock",
    ] {
        let mut reg = Registry::default();
        let mut history = crate::memory::Memory::default();
        let mut beach = beach::Beach::default();
        let mut v = crossing();
        let mut post = Cell(66, 5);
        for i in 0..=21 {
            v["frame"] = json!(if case == "clock" && i == 2 {
                16
            } else {
                2000 + i * 16
            });
            v["tick"] = json!(v["frame"].as_i64().unwrap() / 16);
            v["units"][0]["id"] = json!(format!("new-{i}"));
            v["units"][0]["destinationX"] = json!(post.0);
            v["units"][0]["destinationY"] = json!(post.1);
            if i == 1 {
                v["enemies"][0]["x"] = json!(49);
            }
            if i >= 2 {
                match case {
                    "turn away" => v["enemies"][0]["x"] = json!(50),
                    "empty" => {
                        v["enemies"][0]["x"] = json!(48);
                        v["enemies"][0]["occupants"] = json!(0);
                    }
                    _ => v["enemies"] = json!([]),
                }
                if case == "arrived" {
                    let x = (13 + i - 1).min(post.0);
                    v["units"][0]["x"] = json!(x);
                    v["units"][0]["moving"] = json!(x != post.0);
                }
                if case == "lost" {
                    v["units"][0]["x"] = json!(6);
                }
                if case == "rejected" {
                    v["units"][0]["destinationX"] = json!(66);
                }
            }
            tracked(&book, &mut reg, &v, Some(&mut history), |t| {
                let mut a = Activity::default();
                let me = t.ids.id(t.w.units[0]);
                if case == "assigned" && i == 2 {
                    a.occupied.insert(me);
                }
                let screen = beach.screen(t, &a, &vec![]);
                let held =
                    i == 1 || matches!(case, "confirmed" | "arrived") && (2..21).contains(&i);
                assert_eq!(screen.held(me), held, "{case} {i}");
                if i == 1 {
                    post = screen.picket.unwrap().1;
                }
            });
            if i >= 3 && !matches!(case, "confirmed" | "arrived") {
                break;
            }
        }
    }
}

#[test]
fn a_second_boat_protects_the_second_fit_guard_before_scouting() {
    let book = guard_book();
    let mut reg = Registry::default();
    let mut history = crate::memory::Memory::default();
    let mut beach = beach::Beach::default();
    for i in 0..4 {
        let mut v = scene(crossing()["units"].clone());
        v["units"][2]["x"] = json!(7);
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        v["enemies"][0]["x"] = json!(25 - i);
        if i != 2 {
            v["enemies"].as_array_mut().unwrap().truncate(1);
        }
        tracked(&book, &mut reg, &v, Some(&mut history), |t| {
            let screen = beach.screen(t, &Activity::default(), &vec![]);
            let held: Vec<_> =
                t.w.units
                    .iter()
                    .map(|&u| screen.held(t.ids.id(u)))
                    .collect();
            assert_eq!(held, [i > 0, false, i == 2], "step {i}");
            assert!(screen.picket.is_none());
        });
    }
}

fn coast_book() -> Book {
    compile(&format!(
        "{GUARD_RULES}\n[BuildingTypes]\n3=GAYARD\n[GAYARD]\nFactory=UnitType\nNaval=yes\nStrength=1500\n\
        [VehicleTypes]\n4=HYD\n5=ZEP\n[ZEP]\nStrength=2000\nSpeed=5\nBalloonHover=yes\n[HYD]\nSpeed=8\nStrength=250\nNaval=yes\nPrimary=Gun\nSecondary=Flak\n[Flak]\nDamage=60\nROF=20\nRange=7\nWarhead=AP\nProjectile=Air\n[Air]\nAA=yes\nAG=no\n\
        [InfantryTypes]\n3=VIRUS\n4=ENGINEER\n[VIRUS]\nSpeed=4\nStrength=100\nPrimary=Gun\n[ENGINEER]\nStrength=75\nEngineer=yes\nSpeed=4"
    ))
}

fn port(v: &mut Value) {
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"port","type":"GAYARD","category":"building","x":12,"y":7,"health":100
    }));
}

fn shore_turn(book: &Book, reg: &mut Registry, v: &Value, wealth: bool, check: impl FnOnce(&Turn)) {
    observe(book, reg, v, |t| {
        let mut policy = t.policy;
        policy.mode = if wealth {
            MatchMode::Megawealth
        } else {
            MatchMode::Standard
        };
        policy.sealed = false;
        let mut intel = Intel::read(t.w, t.book, policy);
        intel.directive.opening = if wealth {
            Opening::Island
        } else {
            Opening::Factory
        };
        check(&Turn {
            policy,
            intel: &intel,
            ..*t
        })
    });
}

#[test]
fn shore_duty_without_a_crossing_neither_launches_a_wave_nor_spends_the_oil_party() {
    use crate::fronts::{Assignment, Role};
    let book = coast_book();
    for case in [
        "wealth",
        "port",
        "no port",
        "broken",
        "dry",
        "empty",
        "hold",
        "no orders",
        "disabled",
        "no permission",
        "shoot only",
        "one wet",
        "boarding",
        "rear",
        "route",
    ] {
        let mut v = scene(json!([
            {"id":"r","type":"ROBO","category":"vehicle","x":7,"y":5,
              "health":100,"capabilities":["march","attack_march"]},
            {"id":"row","type":"ROBO","category":"vehicle","x":61,"y":5,
              "health":100,"capabilities":["march"]},
            {"id":"eng","type":"ENGINEER","category":"infantry","x":10,"y":5,
              "health":100,"capabilities":["march"]},
            {"id":"lift","type":"LCRF","category":"naval","x":12,"y":5,"occupants":0,
              "health":100,"capabilities":["march"]}
        ]));
        if !matches!(case, "wealth" | "no port") {
            port(&mut v);
        }
        match case {
            "dry" => {
                for row in v["exploredTerrain"].as_array_mut().unwrap() {
                    row["cells"] = json!("0".repeat(70));
                }
            }
            "broken" => v["buildings"][1]["underConstruction"] = json!(true),
            "empty" => v["enemies"][0]["occupants"] = json!(0),
            "one wet" => {
                for row in v["exploredTerrain"].as_array_mut().unwrap() {
                    row["cells"] = json!(format!("{}2{}", "0".repeat(18), "0".repeat(51)));
                }
            }
            "shoot only" => {
                v["units"][0]["x"] = json!(14);
                v["units"][0]["capabilities"] = json!([]);
                v["actions"] = json!([{"id":"shot","kind":"attack","unit":"r","target":"a"}]);
            }
            "boarding" => {
                v["units"][0]["mission"] = json!("Enter");
                v["units"][0]["target"] = json!("lift");
            }
            "no orders" => v["maxOrdersPerStep"] = json!(0),
            "no permission" => v["units"][0]["capabilities"] = json!([]),
            _ => {}
        }
        shore_turn(
            &book,
            &mut Registry::default(),
            &v,
            case == "wealth",
            |input| {
                let mut t = Turn { ..*input };
                let flag = if case == "disabled" {
                    "beach-watch"
                } else {
                    "sea-landing"
                };
                t.policy.knobs = crate::options::Options::parse(["--ablate", flag].map(Into::into))
                    .unwrap()
                    .policy
                    .knobs;
                assert!(!crate::campaign::island::active(&t));
                let mut tasks = Activity::default();
                let mut out = vec![];
                let [r, away, eng, boat] = [0, 1, 2, 3].map(|i| t.ids.id(t.w.units[i]));
                tasks.occupied.extend([eng, boat]);
                match case {
                    "hold" => {
                        tasks
                            .assignments
                            .insert(r, Assignment::new(Role::Cover, Cell(10, 5), 0, 0));
                    }
                    "rear" => {
                        tasks.occupied.insert(r);
                    }
                    "route" => out.push((220, Intent::Route(t.w.units[0], Cell(3, 5), false))),
                    _ => {}
                }
                let mut air = AirSea::default();
                air.plan(&t, &mut tasks, &mut out);
                let orders = resolve(t.w, out);
                assert_eq!(
                    orders.iter().any(|q| q == "shot"),
                    case == "shoot only",
                    "{case} {orders:?}"
                );
                let issued = dispatched(&t, &orders);
                assert!(
                    !issued.contains_key(&away)
                        && !issued.contains_key(&eng)
                        && !issued.contains_key(&boat),
                    "{case} {issued:?}"
                );
                assert!(air.landing.shore().is_none());
                assert!(
                    !tasks.events.contains(&"landing_scout")
                        && !tasks.events.contains(&"landing_sail")
                );
                assert_eq!(
                    tasks.events.contains(&"shore_intercept"),
                    matches!(case, "wealth" | "port"),
                    "{case} {issued:?}"
                );
                match case {
                    "wealth" | "port" => assert!(
                        matches!(
                            issued.get(&r),
                            Some(crate::execute::Issued::March(Cell(15..=20, _), _))
                        ),
                        "{case} {issued:?}"
                    ),
                    "shoot only" => assert!(tasks.events.contains(&"shore_fire")),
                    "route" => {
                        assert_eq!(issued[&r], crate::execute::Issued::March(Cell(3, 5), false))
                    }
                    _ => assert!(!issued.contains_key(&r), "{case} {issued:?}"),
                }
                assert_eq!(
                    tasks.occupied.contains(&r),
                    matches!(case, "wealth" | "port" | "rear" | "shoot only"),
                    "{case}"
                );
            },
        );
    }
}

#[test]
fn after_the_boats_leave_only_a_recent_landing_justifies_guarding_the_bank() {
    let book = coast_book();
    let mut reg = Registry::default();
    let mut air = AirSea::default();
    for i in [0, 1, 2, 3, 7] {
        let mut v = scene(json!([seal(0), seal(1), seal(2)]));
        v["frame"] = json!(2000 + 16 * i);
        v["tick"] = json!(125 + i);
        if i != 1 {
            v["enemies"] = json!([{"id":"ashore","type":"E2","owner":"foe","category":"infantry","x":11,"y":5,"health":100}]);
            v["actions"] = json!([{"id":"fire","kind":"attack","unit":"s2","target":"ashore"}]);
        }
        shore_turn(&book, &mut reg, &v, true, |t| {
            let mut tasks = Activity::default();
            let mut out = vec![];
            air.plan(t, &mut tasks, &mut out);
            let issued = resolve(t.w, out);
            assert_eq!(
                issued.contains(&"fire".to_owned()),
                matches!(i, 2 | 3),
                "step {i} {issued:?}"
            );
            assert_eq!(
                tasks.occupied.len(),
                if (1..=3).contains(&i) { 2 } else { 0 },
                "step {i} {:?}",
                tasks.events
            );
            assert!(!tasks.events.contains(&"swim_go"));
        });
    }
}

#[test]
fn guards_at_a_working_dock_shoot_a_swimmer_without_borrowing_a_patrol() {
    let book = coast_book();
    for case in [
        "shot",
        "occupied",
        "patrol",
        "moving",
        "out of range",
        "no offer",
        "blind",
        "already firing",
        "air alarm",
    ] {
        let mut v = scene(json!([
            {"id":"s","type":"VIRUS","category":"infantry","x":10,"y":5,"health":100},
            {"id":"escort","type":"HYD","category":"naval","x":13,"y":5,"health":100}
        ]));
        port(&mut v);
        v["enemies"] = json!([{"id":"swimmer","type":"GHOST","owner":"foe","category":"infantry","x":14,"y":5,"health":100}]);
        v["actions"] = json!([
            {"id":"fire","kind":"attack","unit":"s","target":"swimmer"},
            {"id":"hit","kind":"attack","unit":"escort","target":"swimmer"}
        ]);
        match case {
            "moving" => v["units"][1]["moving"] = json!(true),
            "out of range" => v["enemies"][0]["x"] = json!(20),
            "no offer" => v["actions"] = json!([]),
            "blind" => v["enemies"] = json!([]),
            "air alarm" => v["enemies"].as_array_mut().unwrap().push(json!({"id":"air","type":"ZEP","category":"vehicle","owner":"foe","x":16,"y":6,"health":100})),
            "already firing" => {
                v["units"][1]["targetInRange"] = json!(true);
                v["units"][1]["target"] = json!("air");
            }
            _ => {}
        }
        shore_turn(&book, &mut Registry::default(), &v, false, |t| {
            let mut tasks = Activity::default();
            let mut out = vec![];
            let escort = t.ids.id(t.w.units[1]);
            if case == "occupied" {
                tasks.breaking.insert(escort);
            }
            let mut beach = beach::Beach::default();
            if case == "air alarm" {
                let air = t.intel.by_id("air").unwrap();
                assert!(air.stats.air && t.book.profile(t.w.units[1]).hit(&air.stats).damage > 0);
            }
            let screen = beach
                .screen(t, &tasks, &out)
                .local(t, &mut tasks, &mut out, |id| {
                    id == escort && case == "patrol"
                });
            assert_eq!(
                screen.passenger(escort, t.w.units[1], &tasks, &out),
                !matches!(case, "shot" | "occupied")
            );
            let sent = resolve(t.w, out);
            assert!(screen.passenger(
                t.ids.id(t.w.units[0]),
                t.w.units[0],
                &Activity::default(),
                &vec![]
            ));
            assert_eq!(
                sent.iter().any(|o| o == "fire"),
                !matches!(case, "blind" | "out of range" | "no offer"),
                "{case} {sent:?}"
            );
            assert_eq!(
                sent.iter().any(|o| o == "hit"),
                case == "shot",
                "{case} {sent:?}"
            );
            assert_eq!(tasks.occupied.contains(&escort), case == "shot", "{case}");
        });
    }
}

#[test]
fn the_ferry_respects_confirmed_local_fire_only_until_that_exact_target_leaves() {
    use crate::fronts::{Assignment, Role};
    let book = coast_book();
    let mut beach = beach::Beach::default();
    let mut reg = Registry::default();
    for (i, case) in [
        "locked",
        "moved",
        "other",
        "assignment",
        "alias gone",
        "denied",
        "blocked",
        "reloading",
        "recovered",
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = scene(json!([
            {"id":"v","type":"VIRUS","category":"infantry","x":10,"y":5,"health":100},
            {"id":"s","type":"GHOST","category":"infantry","x":9,"y":5,"health":100},
            {"id":"r","type":"ROBO","category":"vehicle","x":14,"y":5,"health":100}
        ]));
        port(&mut v);
        v["frame"] = json!(2000 + i * 16);
        v["tick"] = json!(125 + i);
        let swimmer = format!("swimmer-{i}");
        v["enemies"].as_array_mut().unwrap().extend([
            json!({"id":swimmer,"type":"GHOST","owner":"foe","category":"infantry","x":13,"y":5,"health":100}),
            json!({"id":"gun","type":"NAWEAP","owner":"foe","category":"building","x":11,"y":7,"health":100})
        ]);
        if case == "moved" {
            v["enemies"][0]["x"] = json!(26);
            v["enemies"][2]["x"] = json!(20);
        }
        for (j, r) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
            r["mission"] = json!("Attack");
            r["targetInRange"] = json!(case != "denied");
            r["canFireAtTarget"] = json!(!matches!(case, "denied" | "blocked" | "reloading"));
            r["weaponReady"] = json!(case != "reloading");
            r["target"] = json!(match case {
                "other" => "gun",
                "alias gone" => "old",
                _ if j == 2 => "a",
                _ => swimmer.as_str(),
            });
        }
        shore_turn(&book, &mut reg, &v, false, |t| {
            let mut a = Activity::default();
            let mut out = vec![];
            if case == "assignment" {
                for &id in t.ids.units.keys() {
                    a.assignments
                        .insert(id, Assignment::new(Role::Cover, Cell(7, 5), 0, 0));
                }
            }
            let screen = beach
                .screen(t, &a, &out)
                .local(t, &mut a, &mut out, |_| false);
            assert!(out.is_empty(), "no repeat on {case}");
            let locked = matches!(case, "locked" | "recovered" | "reloading");
            for (&id, &u) in &t.ids.units {
                assert_eq!(a.occupied.contains(&id), locked, "{case} {}", u.code);
                assert_eq!(
                    screen.passenger(id, u, &a, &out),
                    !locked && case != "assignment",
                    "{case} {}",
                    u.code
                );
            }
        });
    }
}

fn boarding_view(i: i32, route: bool, count: i32, guard: bool) -> Value {
    let mut v = scene(json!([{"id":"hull","type":"LCRF","category":"naval",
       "x":11,"y":5,"occupants":count,"health":100,"capabilities":["march","stop"]}]));
    v["tick"] = json!(125 + i);
    v["frame"] = json!(2000 + i * 16);
    v["enemies"] = if route {
        json!([{"id":"base","type":"NAWEAP","category":"building","owner":"foe","x":62,"y":5,"health":100}])
    } else {
        json!([])
    };
    if guard {
        v["units"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"guard","type":"GHOST",
            "category":"infantry","x":9,"y":5,"health":100,"capabilities":["march"]}));
        v["actions"] = json!([{"id":"join","kind":"board","unit":"guard","target":"hull"}]);
    } else if count > 0 {
        v["actions"] = json!([{"id":"release","kind":"unload","unit":"hull"}]);
    }
    v
}

#[test]
fn the_home_beach_is_not_a_destination_for_a_troop_convoy() {
    let book = coast_book();
    let mut reg = Registry::default();
    let mut ferry = ferry::Ferry::default();
    for i in 0..=5 {
        let mut v = boarding_view(i, i >= 3, 0, true);
        if i == 2 {
            v["enemies"] = json!([{"id":"ashore","type":"E2","category":"infantry","owner":"foe","x":9,"y":4,"health":100}]);
        }
        shore_turn(&book, &mut reg, &v, true, |t| {
            let mut a = Activity::default();
            // The oil pilot has first refusal even when a hostile beach opens.
            if i == 3 {
                a.occupied.insert(t.ids.id(t.w.units[0]));
            }
            let mut out = vec![];
            ferry.plan(
                t,
                &mut a,
                &mut out,
                true,
                &Default::default(),
                &Default::default(),
            );
            let orders = resolve(t.w, out);
            assert_eq!(a.events.contains(&"ferry_claim"), i == 4, "step {i}");
            assert_eq!(
                a.occupied.contains(&t.ids.id(t.w.units[1])),
                i == 5,
                "step {i}"
            );
            assert_eq!(
                orders.iter().any(|o| o == "join"),
                i == 5,
                "step {i} {orders:?}"
            );
            ferry.submitted(t, &orders);
        });
    }
}

#[test]
fn a_lost_beach_releases_only_our_own_confirmed_passengers_at_home() {
    let book = coast_book();
    for case in [
        "return",
        "fog",
        "handoff",
        "different load",
        "not sent",
        "empty",
    ] {
        let mut reg = Registry::default();
        let mut ferry = ferry::Ferry::default();
        for i in 0..=9 {
            let loaded = i >= 2 && case != "empty" && !(i == 9 && case == "return");
            let count = if loaded && case == "different load" {
                2
            } else {
                i32::from(loaded)
            };
            let route = i < 2 || matches!(case, "fog" | "handoff") && i >= 4;
            let mut v = boarding_view(i, route, count, i < 2);
            if i == 5 {
                v["actions"] = json!([]);
            }
            shore_turn(&book, &mut reg, &v, true, |t| {
                let mut a = Activity::default();
                if case == "handoff" && i == 4 {
                    a.occupied.insert(t.ids.id(t.w.units[0]));
                }
                let mut out = vec![];
                ferry.plan(
                    t,
                    &mut a,
                    &mut out,
                    true,
                    &Default::default(),
                    &Default::default(),
                );
                let orders = resolve(t.w, out);
                assert_eq!(
                    orders.iter().any(|o| o == "join"),
                    i == 1,
                    "{case} step {i}"
                );
                assert_eq!(
                    a.events.contains(&"ferry_boarded"),
                    i == 2 && !matches!(case, "empty" | "not sent" | "different load"),
                    "{case} step {i} {:?}",
                    a.events
                );
                assert_eq!(
                    a.events.contains(&"ferry_unloaded"),
                    case == "return" && i == 9,
                    "{case} step {i}"
                );
                assert_eq!(
                    a.events.contains(&"ferry_launch"),
                    case == "fog" && i == 5,
                    "{case} step {i} {:?}",
                    a.events
                );
                assert_eq!(a.events.contains(&"ferry_claim"), i == 0, "{case} step {i}");
                assert_eq!(
                    orders.iter().any(|o| o == "release"),
                    case == "return" && matches!(i, 6 | 7),
                    "{case} step {i} {orders:?}"
                );
                // The first unload loses arbitration. The next one is sent,
                // and the manifest goes empty two turns later.
                if !(i == 1 && case == "not sent" || i == 6) {
                    ferry.submitted(t, &orders);
                }
            });
        }
    }
}

#[test]
fn a_home_scout_fights_disembarked_troops_after_the_boats_leave_then_resumes() {
    let book = compile(&format!(
        "{}\n[VehicleTypes]\n5=MTNK\n[MTNK]\nStrength=400\nSpeed=8\nPrimary=Gun\n",
        GUARD_RULES.replace("[ROBO]\n", "[ROBO]\nCrusher=yes\n")
    ));
    let mut reg = Registry::default();
    let mut beach = beach::Beach::default();
    let mut landing = landing::Landing::default();
    for (i, case) in [
        "boats",
        "rifle",
        "tank",
        "no offer",
        "gone",
        "cross",
        "busy",
        "again",
        "out of range",
        "budget",
        "blocked",
        "wounded",
        "gone",
    ]
    .into_iter()
    .enumerate()
    {
        let tick = 125 + i;
        let mut v = scene(
            json!([{"id":"r","type":"ROBO","category":"vehicle","x":7,"y":5,
            "health":100,"capabilities":["march","attack_march"]}]),
        );
        v["tick"] = json!(tick);
        v["frame"] = json!(tick * 16);
        let target = format!("landed{i}");
        if case == "gone" {
            v["enemies"] = json!([]);
        } else if case != "boats" {
            let (unit, category) = if case == "tank" {
                ("MTNK", "vehicle")
            } else {
                ("E2", "infantry")
            };
            v["enemies"] = json!([{"id":target,"owner":"foe","type":unit,"category":category,
                "x":if case=="out of range" {15} else {9},"y":5,"health":100}]);
            if case == "cross" {
                v["units"][0]["capabilities"] = json!(["march", "move_target"]);
                v["exploredTerrain"][5]["cells"] = json!("gggggggggggg");
            } else if case != "no offer" {
                v["actions"] = json!([{"id":"fire","kind":"attack","unit":"r","target":target}]);
            }
            if case == "blocked" {
                v["units"][0]["target"] = json!(target);
                v["units"][0]["canFireAtTarget"] = json!(false);
            }
            if case == "wounded" {
                v["units"][0]["health"] = json!(25);
            }
            if case == "budget" {
                v["maxOrdersPerStep"] = json!(0);
            }
        }
        observe(&book, &mut reg, &v, |t| {
            assert!(
                crate::economy::harbour::probes(t) && crate::economy::harbour::rush(t),
                "{case}"
            );
            let mut a = Activity::default();
            let mut out = vec![];
            let id = t.ids.id(t.w.units[0]);
            if case == "busy" {
                a.breaking.insert(id);
            }
            let screen = beach.screen(t, &a, &out);
            assert_eq!(screen.held(id), case == "boats", "{case}");
            landing.plan(t, &mut a, &mut out, &screen, 0);
            let sent = resolve(t.w, out);
            let fire = matches!(case, "rifle" | "tank" | "again");
            let scout = !fire && !matches!(case, "boats" | "busy" | "cross");
            assert_eq!(
                a.events.contains(&"landing_scout"),
                scout,
                "{case} {sent:?} {:?}",
                a.events
            );
            assert_eq!(a.events.contains(&"landing_fire"), fire, "{case}");
            assert_eq!(
                a.events.contains(&"landing_crush"),
                case == "cross",
                "{case}"
            );
            if fire {
                assert_eq!(sent, ["fire"], "{case}");
            } else if case == "cross" {
                assert_eq!(sent, [format!("r:{tick}:move_target:r:{target}")]);
            } else if case == "budget" {
                assert!(sent.is_empty());
            } else if case == "busy" {
                assert!(sent.is_empty() && !a.occupied.contains(&id));
            } else if case == "gone" {
                assert!(
                    matches!(dispatched(t,&sent).get(&id),Some(crate::execute::Issued::March(Cell(x,_),_)) if *x>30)
                );
            }
        });
    }
}
