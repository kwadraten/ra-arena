use super::*;
use buro_strategy::timing::WindowKind;

#[test]
fn nominal_strength_does_not_grant_a_shot_on_an_unseen_or_immune_site() {
    let v = scenario(2, 0);
    let w = World::read(&v).unwrap();
    let book = Bench::book();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        map: &Geography::default(),
        intel: &intel,
        policy: Default::default(),
    };
    let tank = book.get("HTNK", "vehicle", 0, None);
    let mut foes = forces::scan(&t, tank);
    let site = &foes[0];
    let e = forces::estimate(&t, &foes, tank, Some(site), 0, None, &[]);
    let quote = e.strike(2).unwrap();
    let mut army = [(w.units[0], tank), (w.units[1], tank)];
    for (u, _) in &mut army {
        u.pos = Cell(88, 20);
    }
    let predict = |foes: &[Sighting], members: &[(Object, Stats)]| {
        e.timed_strike(quote, foes, members, None, 2)
    };
    let two = predict(&foes, &army).unwrap();
    assert_eq!(two.approach_frames, 0);
    assert!((400..=464).contains(&two.effect_frames), "{two:?}");
    assert!(predict(&foes, &[]).is_none());
    let mut empty = army;
    for (_, s) in &mut empty {
        s.primary.base = 0;
    }
    assert!(predict(&foes, &empty).is_none());
    empty[1] = army[1];
    // One real gun, 20 rounds, 40 frames per cycle. One attacker
    // contributes no damage even if its nominal price is unchanged.
    let one = predict(&foes, &empty).unwrap();
    assert!(
        one.effect_frames >= 760 && one.effect_frames < 960,
        "{one:?}"
    );
    let mut distant = army;
    distant[1].0.pos = HOME;
    distant[1].1.speed = 1;
    assert_eq!(predict(&foes, &distant), Some(one));
    foes[0].seen = false;
    assert!(predict(&foes, &army).is_none());
    foes[0].seen = true;
    foes.push(foes[0].clone());
    assert!(predict(&foes, &army).is_none());
    foes.pop();
    assert_eq!(predict(&foes, &army), Some(two));
}

#[test]
fn empty_magazines_cannot_exploit_a_temporarily_absent_guard() {
    let book = compile(
        "[VehicleTypes]\n12=HTNK\n[HTNK]\nSpeed=6\nAmmo=8\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[BuildingTypes]\n10=NACNST\n11=GACNST\n[NACNST]\nConstructionYard=yes\nArmor=wood\nStrength=1000\nCost=3000\n[GACNST]\nConstructionYard=yes\nArmor=wood\nStrength=1000\nCost=3000\n[WH]\nVerses=1,1,1,1,1,1,1,1,1,1,1",
    );
    let mut v = scenario(10, 6);
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["x"] = json!(72 + i % 4);
    }
    for i in 0..6 {
        v["enemies"][i + 1]["x"] = json!(18 + i);
    }
    let mut map = board(false);
    let mut commander = Commander::default();
    let mut registry = Registry::default();
    for (step, ammo, opens) in [(0, 8, true), (1, 0, false), (2, 1, false), (3, 8, true)] {
        v["tick"] = json!(300 + step);
        v["frame"] = json!(4800 + step * 16);
        for u in v["units"].as_array_mut().unwrap() {
            u["ammo"] = ammo.into();
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = registry.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        intel.directive.objective = Some(OBJECTIVE);
        intel.directive.phase = Phase::Advance;
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy: Default::default(),
        };
        let op = commander
            .assess(&t, &Investment::default(), &Activity::default())
            .facts;
        // Ten 50-point shots cannot destroy a 1000 HP building, even
        // before subtracting the home guard. Do not assume a future refill.
        assert_eq!(op.available, 10);
        assert_eq!(
            op.timing
                .windows
                .iter()
                .any(|w| w.kind == WindowKind::PositionalMisalignment),
            opens,
            "step {step} ammo {ammo}: {:?}",
            op.timing
        );
    }
}

#[test]
fn relocation_requires_motion_of_the_right_owners_mcv_in_the_same_district() {
    let book = Bench::book();
    let tank = book.get("HTNK", "vehicle", 0, None);
    assert!(book.base_unit("RIG") && book.yard_for("RIG").is_some());
    let mut v = scenario(0, 0);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"mcv","owner":"red","category":"vehicle","type":"RIG","x":78,"y":21,"health":90
    }));
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let policy = Default::default();
    let mut intel = Intel::read(&w, &book, policy);
    let map = board(false);
    crate::memory::Memory::default().observe(&w, &map, &book, &mut intel, policy);
    for c in intel.knowledge.contacts.iter_mut().filter(|c| !c.fixed) {
        c.previous = Some(Cell(76, 21));
    }
    let t = Turn {
        w: &w,
        ids: &ids,
        map: &map,
        book: &book,
        intel: &intel,
        policy,
    };
    let e = Enemy {
        goal: Some(OBJECTIVE),
        owner: "red".into(),
        ..Default::default()
    };
    let foes = forces::scan(&t, tank);
    assert!(!e.relocating(&t, &foes), "yard still functioning");
    let mcv = foes.iter().find(|f| f.name == "RIG").unwrap();
    let moving = |x: &Sighting| e.relocating(&t, std::slice::from_ref(x));
    assert!(moving(mcv));
    let mut stale = mcv.clone();
    stale.seen = false;
    assert!(!moving(&stale));
    let mut rival = mcv.clone();
    rival.owner = "other";
    assert!(!moving(&rival));
    let mut distant = mcv.clone();
    distant.pos = Cell(14, 20);
    assert!(!moving(&distant));
    assert!(moving(mcv), "current local observation recovers");
}

#[test]
fn only_spare_columns_can_fund_a_temporary_strike() {
    let mut e = Enemy {
        goal: Some(OBJECTIVE),
        owner: "red".into(),
        open: true,
        objective_work: 901,
        input: Stronghold {
            travel: 337,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(e.strike(1).is_none());
    let strike = e.strike(3).unwrap();
    assert_eq!((strike.approach_frames, strike.effect_frames), (337, 301));
    assert_eq!(e.strike(100).unwrap().effect_frames, 19);
    e.input.travel = -1;
    assert!(e.strike(6).is_none());
    e.input.travel = 0;
    assert_eq!(e.strike(2).unwrap().effect_frames, 451);
    e.open = false;
    assert!(e.strike(6).is_none());
    e.open = true;
    e.objective_work = 0;
    assert!(e.strike(6).is_none());
}

#[test]
fn the_target_grid_and_an_observed_disabled_gun_are_different_events() {
    let book = compile(
        "[BuildingTypes]\n20=GEN\n21=GUNPOST\n[GEN]\nPower=100\nStrength=500\nCost=600\n[GUNPOST]\nPowered=yes\nPower=-50\nPrimary=Gun\nStrength=400\nCost=500",
    );
    let mut v = scenario(0, 0);
    v["enemies"] = json!([
        {"type":"GEN","id":"s","category":"building","owner":"red","x":90,"y":20,"health":100},
        {"type":"GUNPOST","id":"t","category":"building","owner":"red","x":92,"y":22,"health":100},
    ]);
    let e = Enemy {
        goal: Some(OBJECTIVE),
        owner: "red".into(),
        ..Default::default()
    };
    let read = |v: &Value| {
        let w = World::read(v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let policy = Default::default();
        let intel = Intel::read(&w, &book, policy);
        let map = board(false);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy,
        };
        (
            intel.by_id("s").unwrap().would_cut_power,
            e.guns_offline(&t),
        )
    };
    assert_eq!(read(&v), (true, false), "the supplied grid is vulnerable");
    v["enemies"][1]["online"] = json!(false);
    assert!(!read(&v).1, "unfinished state unknown");
    v["enemies"][1]["underConstruction"] = json!(false);
    assert!(read(&v).1, "observed local gun disabled");
    for (field, value) in [
        ("online", json!(true)),
        ("underConstruction", json!(true)),
        ("owner", json!("blue")),
        ("x", json!(12)),
        ("health", json!(0)),
    ] {
        let mut variant = v.clone();
        variant["enemies"][1][field] = value;
        assert!(!read(&variant).1, "{field}");
    }
    let mut second = v["enemies"][1].clone();
    second["id"] = json!("t2");
    second["y"] = json!(25);
    second["online"] = json!(true);
    v["enemies"].as_array_mut().unwrap().push(second);
    assert!(!read(&v).1, "second gun still operating");
    v["enemies"][2]["online"] = json!(false);
    assert!(read(&v).1, "all known local guns offline");
}

#[test]
fn another_house_packing_a_yard_cannot_discount_the_current_assault() {
    let mut v = scenario(10, 1);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "type":"RIG", "category":"vehicle", "owner":"blue", "id":"mcv",
        "health":100, "x":77, "y":23
    }));
    let mut b = Bench::default();
    let mut g = board(false);
    for (frame, country) in [(4800, "blue"), (4816, "red"), (4832, "")] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        v["enemies"][2]["owner"] = json!(country);
        let op = b.step(&mut g, &v).op;
        assert_eq!(op.enemy.owner, "red");
        assert!(
            !op.timing
                .windows
                .iter()
                .any(|w| w.kind == WindowKind::PowerOrRelocation),
            "{frame}, owner {country:?}, yard still deployed: {:?}",
            op.timing
        );
    }
}

#[test]
fn a_distant_worker_cannot_hold_a_window_open_when_the_guard_rejoins() {
    let mut b = Bench::default();
    let mut g = board(false);
    let mut v = scenario(10, 6);
    for (i, u) in v["units"].as_array_mut().unwrap().iter_mut().enumerate() {
        u["x"] = json!(72 + i % 4);
    }
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"worker","owner":"red","type":"HARV","category":"vehicle",
        "health":100,"x":4,"y":26
    }));
    let opened = |op: &Directive| {
        op.timing
            .windows
            .iter()
            .any(|w| w.kind == WindowKind::PositionalMisalignment)
    };
    for (frame, away, expected) in [
        (4800, 0, false),
        (4816, 6, true),
        (4832, 3, false),
        (4848, 6, true),
    ] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        for i in 0..6 {
            v["enemies"][i + 1]["x"] = json!(if i < away { 18 + i } else { 86 + i });
        }
        let op = b.step(&mut g, &v).op;
        assert_eq!(opened(&op), expected, "{frame}: {:?}", op.timing);
    }
    b.opt = vec!["--ablate", "timing-windows"];
    v["frame"] = json!(4864);
    v["tick"] = json!(304);
    assert!(!opened(&b.step(&mut g, &v).op));
}

#[test]
fn only_visible_reachable_combat_power_can_prove_absence() {
    let book = compile(
        "[VehicleTypes]\n12=HTNK\n13=CMIN\n[HTNK]\nSpeed=6\nCost=900\nStrength=400\nArmor=heavy\nPrimary=Gun\n[CMIN]\nSpeed=1\nStrength=800\nArmor=heavy\nCost=1400\nHarvester=yes",
    );
    let tank = book.get("HTNK", "vehicle", 0, None);
    let mut v = scenario(4, 2);
    v["enemies"][2]["type"] = json!("CMIN");
    v["enemies"][2]["x"] = json!(5);
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let policy = Default::default();
    let intel = Intel::read(&w, &book, policy);
    for island in [false, true] {
        let mut map = board(island);
        map.update(&w);
        let t = Turn {
            w: &w,
            ids: &ids,
            map: &map,
            book: &book,
            intel: &intel,
            policy,
        };
        let foes = forces::scan(&t, tank);
        let survey = Board::default().survey(&t, &foes, tank);
        let mut e = Enemy {
            goal: Some(OBJECTIVE),
            owner: "red".into(),
            ..Default::default()
        };
        let eta = |e: &Enemy, units: &[Sighting]| e.return_time(&t, units, tank, survey.as_ref());
        let worker = foes.iter().find(|f| f.name == "CMIN").unwrap();
        assert!(worker.stats.speed > 0 && worker.stats.speed < tank.speed);
        assert_eq!(worker.force(), 0);
        assert_eq!(eta(&e, &foes), 0);
        let guard = foes.iter().find(|f| f.name == "HTNK").unwrap();
        let mut far = guard.clone();
        far.pos = Cell(20, 20);
        let delay = eta(&e, std::slice::from_ref(&far));
        if island {
            assert_eq!(delay, 0);
            continue;
        }
        assert_eq!(delay, ((70 - far.radius - 5) * SCALE / tank.speed) as u32);
        assert!(delay > 0);
        assert_eq!(eta(&e, &[guard.clone(), far.clone()]), 0, "tied");
        let mut stale = far.clone();
        stale.seen = false;
        assert_eq!(eta(&e, std::slice::from_ref(&stale)), 0);
        let mut third = far.clone();
        third.owner = "other";
        assert_eq!(eta(&e, &[third]), 0);
        // A generic reserve and the old guard can be the same tank.
        e.input.hidden = tank.price;
        assert_eq!(eta(&e, &[far.clone(), far.clone(), stale]), delay);
        e.input.hidden = tank.price * 2;
        assert_eq!(eta(&e, &[far.clone(), far]), 0);
    }
}
