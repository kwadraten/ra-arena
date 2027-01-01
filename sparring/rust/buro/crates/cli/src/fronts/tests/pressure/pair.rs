use super::*;

// Synthetic direct guns. An isolated tank has less reach, and at 80%
// health loses on output too. Each needs its own margin to get out.
const PAIRED_GUNS: &str = "
[MTNK]
Armor=heavy
[LTNK]
Armor=heavy
[Gun]
Damage=65
Range=5
ROF=60
[Light]
Damage=30
Range=5.5
ROF=20
Warhead=Worker
[Worker]
Verses=100%,100%,100%,100%,100%,20%
";

fn pair_field(code: &str) -> Value {
    let mut v = field(code, 8);
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        // Keep the rest of the core beyond the departure horizon.
        u["x"] = json!(if i < 2 { 22 } else { 1 });
        u["y"] = json!(if i < 2 { 17 + 2 * i } else { i });
        u["health"] = json!(80);
    }
    v
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn stock_worker_needs_both_shorter_ranged_guns() {
    let Some(path) = std::env::var_os("BURO_RULES_INI") else {
        return;
    };
    let book = crate::rules::Book::load(
        &crate::rules::Sources {
            base: Some(path.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    for code in ["MTNK", "LTNK"] {
        for limit in [1, 2] {
            let v = pair_field(code);
            with_map(&v, &[], |source| {
                with_book(source, &book, |source, intel| {
                    intel.directive.development.goal = Some(Goal::Attack);
                    intel.directive.raids = limit;
                    let t = Turn { intel, ..*source };
                    let mut a = Activity::default();
                    let mut free: Vec<_> = Member::ground(&t, &a).collect();
                    let tank = book.profile(t.w.units[0]);
                    let worker = book.get("HARV", "vehicle", 0, None);
                    assert!(tank.hit(&worker).range < worker.hit(&tank).range);
                    assert_eq!(
                        Commander::default().press_supply(&t, &mut a, &mut free, TARGET),
                        limit == 2,
                        "{code} {limit}"
                    );
                    assert_eq!(raiders(&a).len(), if limit == 2 { 2 } else { 0 });
                })
            });
        }
    }
}

#[test]
fn worker_pair_needs_both_slots_and_rechecks_both_routes() {
    let commander = Commander::default();
    for (step, case) in [
        "clear", "guard", "held", "contain", "short", "alarm", "lost", "again",
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = pair_field("MTNK");
        v["frame"] = json!(4800 + 16 * step);
        v["tick"] = json!(300 + step);
        v["enemies"][0]["id"] = json!(format!("worker{step}"));
        if case == "guard" {
            // Outside gun range now. A mobile guard can beat the return.
            v["enemies"].as_array_mut().unwrap().push(enemy(7, 43, 18));
        } else if case == "lost" {
            v["enemies"] = json!([]);
        }
        with_weapons(&v, &[], PAIRED_GUNS, |source, intel| {
            let d = &mut intel.directive;
            d.development.goal = Some(if case == "contain" {
                Goal::Contain
            } else {
                Goal::Attack
            });
            if case == "short" {
                d.raids = 1;
            }
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            let held = t.ids.id(t.w.units[1]);
            if case == "held" {
                a.assignments
                    .insert(held, Assignment::new(Role::Cover, HOME, 0, 0));
            }
            if case == "alarm" {
                a.rear_alarm = Some(HOME);
            }
            let mut free: Vec<_> = Member::ground(&t, &a).collect();
            let expected = matches!(case, "clear" | "again");
            assert_eq!(
                commander.press_supply(&t, &mut a, &mut free, TARGET),
                expected,
                "{case}"
            );
            assert_eq!(raiders(&a).len(), if expected { 2 } else { 0 }, "{case}");
            if expected {
                assert_eq!(free.len(), 6);
                for &u in &t.w.units[..2] {
                    assert_eq!(a.assignments[&t.ids.id(u)].focus, Some(ORE), "{case}");
                }
            } else if case == "held" {
                assert_eq!(a.assignments[&held].role, Role::Cover);
            }
        });
    }
}

#[test]
fn worker_pair_requires_overlapping_fire_and_an_individual_escape() {
    for case in [
        "together",
        "late",
        "reloading",
        "pursued",
        "fragile",
        "trade",
        "equal",
    ] {
        let mut v = pair_field("LTNK");
        match case {
            "late" => v["units"][1]["x"] = json!(19),
            "reloading" => {
                for u in &mut v["units"].as_array_mut().unwrap()[..2] {
                    u["x"] = json!(26);
                }
                v["units"][1]["weaponReady"] = json!(false);
            }
            "fragile" => v["units"][1]["health"] = json!(60),
            _ => {}
        }
        with_weapons(&v, &[], PAIRED_GUNS, |source, intel| {
            intel.directive.development.goal = Some(Goal::Attack);
            let worker = &mut intel.targets[0].stats;
            match case {
                "pursued" => worker.speed = 16,
                "equal" => worker.speed = 17,
                "fragile" => worker.primary.base = 40,
                // Equal reach still loses the single-gun exchange.
                "trade" => worker.primary.range = 5 * SCALE,
                _ => {}
            }
            let t = Turn { intel, ..*source };
            let mut a = Activity::default();
            let mut free: Vec<_> = Member::ground(&t, &a).collect();
            let worker = intel.targets[0];
            assert!(
                free.iter().all(|m| !can_press(&t, m, worker, ORE)),
                "{case}"
            );
            let expected = matches!(case, "together" | "trade");
            assert_eq!(
                Commander::default().press_supply(&t, &mut a, &mut free, TARGET),
                expected,
                "{case}"
            );
            assert_eq!(raiders(&a).len(), if expected { 2 } else { 0 }, "{case}");
        });
    }
}

fn finish(case: &str, steps: usize) -> Vec<usize> {
    let mut c = Commander::default();
    let mut registry = Registry::default();
    let mut counts = Vec::new();
    for step in 0..steps {
        let mut v = pair_field("MTNK");
        let tick = step + usize::from(step != 0 && case == "gap");
        v["frame"] = json!(4800 + 16 * tick);
        v["tick"] = json!(300 + tick);
        let target = format!("worker{step}");
        v["enemies"][0]["id"] = json!(target);
        if step != 0 {
            v["enemies"][0]["health"] = json!(if case == "edge" { 35 } else { 12 });
            if case == "guard" {
                v["enemies"].as_array_mut().unwrap().push(enemy(7, 43, 18));
            }
        }
        if case == "overlap" && step == 0 {
            v["enemies"].as_array_mut().unwrap().push(json!({
                "id":"bystander","type":"I","category":"infantry","x":ORE.0,"y":ORE.1,
                "owner":"P2","health":100
            }));
        }
        if case != "march" {
            v["actions"] = json!([]);
            for i in 0..2 {
                let unit = format!("tank{step}_{i}");
                v["units"][i]["id"] = json!(unit);
                v["units"][i]["x"] = json!(26);
                v["actions"].as_array_mut().unwrap().push(json!({
                    "id":format!("shot{step}_{i}"), "kind":"attack", "unit":unit, "target":target
                }));
            }
        }
        with_weapons(&v, &[], PAIRED_GUNS, |source, intel| {
            intel.directive.development.goal = Some(Goal::Attack);
            watch_mine(intel, source.w.frame, Cell(0, 0), 1);
            intel.knowledge.contacts.truncate(1);
            intel.knowledge.contacts[0].health = intel
                .targets
                .iter()
                .find(|e| e.miner)
                .unwrap()
                .object
                .hp
                .unwrap();
            let mut ids = registry.advance(source.w, source.book);
            let right = ids.id(source.w.units[1]);
            if step != 0 {
                match case {
                    "short" => intel.directive.raids = 1,
                    "new" => intel.knowledge.contacts[0].first = source.w.frame,
                    "slot" => {
                        ids.previous.remove(&right);
                    }
                    _ => {}
                }
            }
            let t = Turn {
                intel,
                ids: &ids,
                ..*source
            };
            let mut a = Activity::default();
            let mut free: Vec<_> = Member::ground(&t, &a).collect();
            if step != 0 && case == "solo" {
                free.iter_mut()
                    .find(|m| m.id == right)
                    .unwrap()
                    .s
                    .primary
                    .range = 6 * SCALE;
            }
            c.next.clear();
            c.press_supply(&t, &mut a, &mut free, TARGET);
            let guns = raiders(&a);
            if case == "solo" && step != 0 {
                assert_eq!(guns, [right]);
            }
            counts.push(guns.len());
            let mut plan = Vec::new();
            if case == "march" {
                c.march(&t, &a, &mut Default::default(), &mut plan);
            } else {
                for id in guns {
                    let u = ids.get(id).unwrap();
                    plan.push((200, Intent::Offered(t.w.actions(u).next().unwrap())));
                }
            }
            if step == 0 {
                match case {
                    "proposal" => plan.clear(),
                    "one" => plan.truncate(1),
                    _ => {}
                }
            }
            let dispatched = crate::execute::dispatched(&t, &resolve(t.w, plan));
            if step == 0 {
                let expected = match case {
                    "proposal" => 0,
                    "one" => 1,
                    _ => 2,
                };
                assert_eq!(dispatched.len(), expected, "{case}");
            }
            c.submitted(&t, &a, &dispatched);
        });
    }
    counts
}

#[test]
fn worker_pair_finishes_only_for_the_confirmed_guns_and_current_track() {
    for (case, count) in [
        ("fire", 2),
        ("march", 2),
        ("one", 0),
        ("proposal", 0),
        ("short", 0),
        ("new", 0),
        ("slot", 0),
        ("overlap", 0),
        ("gap", 0),
        ("guard", 0),
        ("solo", 1),
    ] {
        assert_eq!(finish(case, 2), [2, count], "{case}");
    }
}

#[test]
fn worker_pair_cannot_renew_the_clock_by_reissuing_fire_below_the_threshold() {
    // At exactly 350 HP, three joint volleys need the 176-frame boundary.
    assert_eq!(finish("edge", 3), [2, 2, 0]);
    // Two 65-damage rounds remove the remaining 120 HP. At four cells,
    // 32 frames to aim and 18 to fly require the 64-frame boundary.
    // F128 leaves exactly 64 of 192 frames. F144 leaves only 48.
    assert_eq!(finish("fire", 13), [2, 2, 2, 2, 2, 2, 2, 2, 2, 0, 0, 0, 0]);
}
