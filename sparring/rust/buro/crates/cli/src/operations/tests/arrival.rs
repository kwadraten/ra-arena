use super::*;

#[test]
fn the_frontier_needs_the_column_instead_of_a_fast_scout() {
    let v = scenario(4, 0);
    let w = World::read(&v).unwrap();
    let book = Bench::book();
    let tank = book.get("HTNK", "vehicle", 0, None);
    let mut army = w
        .units
        .iter()
        .copied()
        .map(|u| (u, tank))
        .collect::<Vec<_>>();
    let post = Cell(40, 20);
    // An advance vehicle already occupies the point. The rest are 3, 8
    // and 14 cells away, at exactly 16 frames per cell. At least three
    // of four have to be there. A weapon's range cannot occupy a mine.
    for ((u, s), gap) in army.iter_mut().zip([0, 3, 8, 14]) {
        u.pos = Cell(post.0 - gap, post.1);
        s.speed = SCALE / 16;
    }
    assert_eq!(approach::post_time(&army, None, post), Some(128));
    assert_eq!(approach::post_time(&army[..3], None, post), Some(48));
    assert_eq!(approach::post_time(&army[..1], None, post), Some(0));
    assert_eq!(approach::post_time(&[], None, post), None);
    army[0].1.speed = 0;
    army[1].1.speed = 0;
    assert_eq!(approach::post_time(&army, None, post), Some(224));
    army[3].1.speed = 0;
    assert_eq!(approach::post_time(&army, None, post), None);
}

#[test]
fn an_earlier_assignment_cannot_shorten_the_economic_front_or_the_attack() {
    let mut v = scenario(6, 0);
    let post = Cell(40, 20);
    for (u, x) in v["units"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .zip([40, 40, 40, 22, 21, 20])
    {
        u["x"] = x.into();
        u["y"] = 20.into();
    }
    let w = World::read(&v).unwrap();
    let b = Bench::book();
    let mut g = board(false);
    g.update(&w);
    let ids = Registry::default().advance(&w, &b);
    let mut intel = Intel::read(&w, &b, Default::default());
    intel.directive.phase = Phase::Advance;
    intel.directive.objective = Some(OBJECTIVE);
    let t = Turn {
        w: &w,
        book: &b,
        ids: &ids,
        intel: &intel,
        map: &g,
        policy: Default::default(),
    };
    let mut a = Activity::default();
    a.outlook.frontier = Some(post);
    a.occupied
        .extend(w.units.iter().take(3).map(|&u| ids.id(u)));
    let mut c = Commander::default();
    let mut op = c.assess(&t, &Investment::default(), &a).facts;
    let s = b.profile(w.units[4]);
    assert_eq!(op.available, 3);
    let frames = (19 * SCALE + s.speed - 1) / s.speed;
    assert_eq!(op.post_time(post), Some(frames));
    assert_eq!(op.post_time(SITE), None, "new site has no prior quote");
    let goal = op.goal.unwrap();
    let expected = (Some(contact_time(w.units[4].pos, goal, &s)), Some(frames));
    assert_eq!(op.arrivals(&t, Some(goal), Some(post)), expected);
    assert_eq!(
        op.contact_at(SITE),
        None,
        "do not reuse a different objective"
    );
    op.guard_count = 2;
    op.escort_count = 1;
    op.committed = 1;
    assert_eq!(op.post_time(post), None, "all committed");
    op.guard_count = 1;
    assert_eq!(op.post_time(post), Some(frames), "one escort only");
    op.committed = 2;
    assert_eq!(op.post_time(post), None, "excess commitment");
    op.committed = 0;
    op.recall = true;
    assert_eq!(op.post_time(post), None, "recall");
    let mut closed = board(true);
    closed.update(&w);
    let island = Turn { map: &closed, ..t };
    a.outlook.frontier = Some(Cell(76, 20));
    let unavailable = Commander::default().assess(&island, &Investment::default(), &a);
    assert!(unavailable.facts.post_quote.is_none(), "another island");
}

#[test]
fn contact_and_reserve_delays_use_frames_from_the_same_battle() {
    let v = scenario(3, 0);
    let w = World::read(&v).unwrap();
    let book = Bench::book();
    let mut tank = book.get("HTNK", "vehicle", 0, None);
    tank.primary.range = 6 * SCALE;
    tank.speed = SCALE / 16;
    let mut force = w
        .units
        .iter()
        .copied()
        .map(|u| (u, tank))
        .collect::<Vec<_>>();
    // 6 cells of reach, 16 frames per cell. One unit already in range,
    // one at 16 cells and a reserve at 26. Contact starts at frame 160.
    for ((u, _), distance) in force.iter_mut().zip([6, 16, 26]) {
        u.pos = Cell(OBJECTIVE.0 - distance, OBJECTIVE.1);
    }
    let arrivals = |start| {
        forces::attackers(force.iter().map(|(u, s)| (*u, s)), OBJECTIVE, start, 1800)
            .iter()
            .map(|e| e.arrival_frame)
            .collect::<Vec<_>>()
    };
    assert_eq!(arrivals(0), [0, 160, 320]);
    assert_eq!(arrivals(160), [0, 0, 160]);
    assert_eq!(arrivals(320), [0, 0, 0]);
}

#[test]
fn only_the_chosen_site_prices_the_first_demolition() {
    let mut v = scenario(1, 0);
    v["enemies"][0]["health"] = json!(50);
    v["enemies"].as_array_mut().unwrap().push(json!({
        "id":"second","owner":"red","type":"NACNST","category":"building",
        "x":85,"y":20,"health":100
    }));
    let w = World::read(&v).unwrap();
    let book = Bench::book();
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, Default::default());
    intel.directive.objective = Some(OBJECTIVE);
    let t = Turn {
        w: &w,
        book: &book,
        ids: &ids,
        intel: &intel,
        map: &Geography::default(),
        policy: Default::default(),
    };
    let tank = book.get("HTNK", "vehicle", 0, None);
    let foes = forces::scan(&t, tank);
    let site = foes.iter().find(|e| e.name == "GACNST").unwrap();
    let second = foes.iter().find(|e| e.name == "NACNST").unwrap();
    // At 50 damage per 40 frames the two buildings take 400 and 800.
    for (target, expected) in [(site, 400), (second, 800)] {
        let e = forces::estimate(&t, &foes, tank, Some(target), 0, None, &[]);
        assert_eq!(e.input.work, 1200, "{}", target.name);
        assert_eq!(e.objective_work, expected, "{}", target.name);
    }
    // This fixture omits the factory's Armor. Its fallback defense may
    // contribute to aggregate resistance but cannot price a deadline.
    let mut factory = (*second).clone();
    factory.name = "NAWEAP";
    factory.stats = book.get(factory.name, "building", 0, None);
    assert!(!factory.stats.body_known);
    let unknown = [factory];
    let e = forces::estimate(&t, &unknown, tank, Some(&unknown[0]), 0, None, &[]);
    assert_eq!(e.input.work, 800);
    assert_eq!(e.objective_work, 0);
    let other = (*site).clone();
    for target in [None, Some(&other)] {
        assert_eq!(
            forces::estimate(&t, &foes, tank, target, 0, None, &[]).objective_work,
            0
        );
    }
    let mut harmless = tank;
    harmless.primary.base = 0;
    assert_eq!(
        forces::estimate(&t, &foes, harmless, Some(site), 0, None, &[]).objective_work,
        0
    );
}

#[test]
fn a_campaign_forecast_loses_and_recovers_only_its_available_tanks() {
    let mut state = scenario(4, 1);
    let mut g = board(false);
    let mut b = Bench::default();
    for (frame, reserved) in [(4800, 0), (4816, 4), (4832, 0)] {
        state["frame"] = json!(frame);
        state["tick"] = json!(frame / 16);
        b.preassigned = reserved;
        let row = b.step(&mut g, &state);
        assert_eq!(row.op.available, 4 - reserved, "frame={frame}");
        let prediction = row.op.prediction;
        assert_eq!(
            prediction.duration_frames > 0,
            reserved == 0,
            "frame={frame} {prediction:?}"
        );
        if reserved > 0 {
            assert_eq!(prediction.own_remaining_value, 0, "frame={frame}");
            assert!(!row.op.allocation.now.assault);
        }
    }
}

#[test]
fn repairs_and_remote_sightings_do_not_fill_the_local_battle() {
    let mut state = scenario(1, 1);
    let expected = Bench::default().step(&mut board(false), &state).op;
    assert!(expected.prediction.duration_frames > 0);
    for i in 0..48 {
        let mut u = state["units"][0].clone();
        u["id"] = json!(format!("repair{i:02}"));
        u["mode"] = json!("repair");
        state["units"].as_array_mut().unwrap().insert(0, u);
    }
    let forecast = |state: &serde_json::Value| Bench::default().step(&mut board(false), state).op;
    let repairing = forecast(&state);
    assert_eq!(repairing.available, 1);
    assert_eq!(repairing.prediction, expected.prediction, "repair queue");
    for i in 0..48 {
        let mut u = state["enemies"][1].clone();
        u["id"] = json!(format!("distant{i:02}"));
        u["x"] = json!(20 + i % 5);
        u["y"] = json!(20 + i / 5);
        state["enemies"].as_array_mut().unwrap().push(u);
    }
    assert_eq!(
        forecast(&state).prediction,
        expected.prediction,
        "remote contacts"
    );
}

#[test]
fn a_shot_across_the_channel_does_not_occupy_the_post() {
    let v = scenario(1, 0);
    let w = World::read(&v).unwrap();
    let b = Bench::book();
    let ids = Registry::default().advance(&w, &b);
    let intel = Intel::read(&w, &b, Default::default());
    let mut g = board(true);
    g.update(&w);
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &b,
        map: &g,
        intel: &intel,
        policy: Default::default(),
    };
    let tank = b.profile(w.units[0]);
    let map = Board::default().survey(&t, &[], tank).unwrap();
    let survey = Some(&map);
    let mut u = w.units[0];
    let at = Cell(51, 20);
    u.pos = Cell(45, 20);
    assert!(map.separated(u.pos, at));
    assert!(approach::can_engage(&t, survey, u.pos, &tank, at));
    assert_eq!(approach::post_time(&[(u, tank)], survey, at), None);
    let mut aa = tank;
    aa.primary.ground = false;
    aa.primary.air = true;
    aa.secondary.ground = false;
    assert!(!approach::can_engage(&t, survey, u.pos, &aa, at));
    let mut mortar = tank;
    mortar.primary.min = 6 * SCALE;
    assert!(!approach::can_engage(&t, survey, Cell(46, 20), &mortar, at));

    u.pos = Cell(44, 20);
    assert!(!approach::can_engage(&t, survey, u.pos, &tank, at));
    assert!(approach::can_engage(&t, None, u.pos, &tank, at));
    let unknown = Cell(120, 20);
    assert!(map.view.id(unknown).is_none());
    assert!(approach::can_engage(&t, survey, u.pos, &tank, unknown));
    let mut variants = [tank; 3];
    variants[0].air = true;
    variants[1].aircraft = true;
    variants[2].amphibious = true;
    for s in variants {
        assert!(approach::can_engage(&t, survey, u.pos, &s, at));
        assert!(approach::post_time(&[(u, s)], survey, at).is_some());
    }
    let partial = Turn {
        map: &Geography::default(),
        ..t
    };
    assert!(approach::can_engage(&partial, survey, u.pos, &tank, at));
}

#[test]
fn an_isolated_rank_does_not_price_or_displace_local_attackers() {
    let mut state = scenario(1, 1);
    state["enemies"][0]["x"] = json!(34);
    state["enemies"][1]["x"] = json!(32);
    let forecast = |state: &serde_json::Value| Bench::default().step(&mut board(true), state).op;
    let local = forecast(&state);
    let goal = local.goal.unwrap();
    assert!(!local.blocked && local.prediction.duration_frames > 0);
    assert!(local.contact_at(goal).is_some());
    // The cut-off rank is closer in a straight line, comes first in the
    // observation and would fill all 48 simulation slots.
    for i in 0..48 {
        let mut u = state["units"][0].clone();
        u["id"] = json!(format!("island{i}"));
        u["x"] = json!(52 + i % 4);
        u["y"] = json!(14 + i / 4);
        state["units"].as_array_mut().unwrap().insert(0, u);
    }
    let mixed = forecast(&state);
    assert_eq!(mixed.enemy.stranded_power, 48 * local.army);
    assert_eq!((mixed.available, mixed.projectable()), (49, 1));
    assert!(!mixed.has_column(), "one tank cannot launch for 49");
    assert!(
        mixed.after_reserves() > 1,
        "remaining funds can cover other sites"
    );
    assert_eq!(mixed.contact_at(goal), local.contact_at(goal));
    assert_eq!(mixed.nearest, local.nearest);
    assert_eq!(mixed.prediction, local.prediction);

    state["units"].as_array_mut().unwrap().pop();
    let cut = forecast(&state);
    assert!(!cut.blocked, "home can still reinforce");
    assert_eq!(cut.projectable(), 0);
    assert!(cut.enemy.stranded_power > 0 && !cut.enemy.open);
    assert_eq!(cut.contact_at(goal), None);
    assert_eq!(cut.prediction.duration_frames, 0);
    let restored = Bench::default().step(&mut board(false), &state).op;
    assert_eq!(restored.enemy.stranded_power, 0);
    assert_eq!(restored.projectable(), 48);
    assert!(restored.enemy.open && restored.contact_at(goal).is_some());
    state["units"] = json!([]);
    let empty = forecast(&state);
    assert!(empty.enemy.open && !empty.blocked);
    assert_eq!(empty.contact_at(goal), None);
}

#[test]
fn fractional_remote_power_cannot_complete_a_local_column() {
    let book = Bench::book();
    let tank = book.get("HTNK", "vehicle", 0, None);
    assert_eq!(tank.price, 900);
    let mut d = Directive {
        available: 4,
        army: 3700,
        tank: Some(tank),
        ready: true,
        required: 3,
        stageable: true,
        guard_count: 1,
        ..Default::default()
    };
    d.allocation.now.assault = true;
    d.goal = Some(OBJECTIVE);
    d.enemy.goal = d.goal;
    for (island, local, paid) in [
        (0, 4, true),
        (1000, 3, true),
        (1001, 2, false),
        (3700, 0, false),
        (900, 3, true),
    ] {
        d.enemy.stranded_power = island;
        assert_eq!(d.projectable(), local, "cut={island}");
        assert_eq!(d.can_spare_column(), paid, "cut={island}");
        assert_eq!(d.attack_feasible(), paid, "cut={island}");
        assert_eq!(d.funded_goal(), paid.then_some(OBJECTIVE), "cut={island}");
        assert_eq!(d.after_reserves(), 3);
    }
    d.escort_count = 1;
    assert!(!d.can_spare_column());
    d.recall = true;
    assert!(d.contact_at(OBJECTIVE).is_none());
}

#[test]
fn the_simulator_uses_the_same_cut_off_as_the_relief_estimate() {
    let mut v = scenario(4, 1);
    v["enemies"][0]["x"] = json!(34);
    v["enemies"][1]["x"] = json!(53);
    let w = World::read(&v).unwrap();
    let b = Bench::book();
    let ids = Registry::default().advance(&w, &b);
    let intel = Intel::read(&w, &b, Default::default());
    let mut g = board(true);
    g.update(&w);
    let t = Turn {
        w: &w,
        ids: &ids,
        book: &b,
        map: &g,
        intel: &intel,
        policy: Default::default(),
    };
    let tank = b.profile(w.units[0]);
    let army = w.units.iter().map(|&u| (u, tank)).collect::<Vec<_>>();
    let foes = forces::scan(&t, tank);
    let map = Board::default().survey(&t, &foes, tank).unwrap();
    let base = foes.iter().find(|e| e.fixed).unwrap();
    let mut defender = foes.iter().find(|e| !e.fixed).unwrap().clone();
    let forecast =
        |f: &[Sighting]| forces::estimate(&t, f, tank, Some(&f[0]), 360, Some(&map), &army);
    let empty = forecast(std::slice::from_ref(base));
    assert!(empty.prediction.duration_frames > 0);
    for seen in [true, false] {
        defender.seen = seen;
        let cut = forecast(&[base.clone(), defender.clone()]);
        assert!(cut.relief.cut_off > 0);
        assert_eq!(cut.input.mobile, 0);
        assert_eq!(cut.prediction, empty.prediction);
    }
    defender.pos = Cell(39, 20);
    let local = forecast(&[base.clone(), defender]);
    assert!(local.input.mobile > 0);
    assert_ne!(local.prediction, empty.prediction);
}

#[test]
fn a_small_column_cannot_override_admission_or_cancel_defence() {
    // The public parser rejects a cap below two or below the field
    // minimum. Exercise both ways of asking for a two-unit column with
    // valid settings. Scaling the column never scales its admission test.
    for (cap, minimum, scale, allowed) in [
        (
            "operations.gate_max=2",
            "operations.minimum_units=0",
            "operations.requirement_pct=100",
            true,
        ),
        (
            "operations.gate_max=8",
            "operations.minimum_units=8",
            "operations.requirement_pct=25",
            false,
        ),
        (
            "operations.gate_max=8",
            "operations.minimum_units=7",
            "operations.requirement_pct=25",
            true,
        ),
    ] {
        let mut bench = Bench {
            allow: true,
            opt: vec!["--tune", cap, "--tune", minimum, "--tune", scale],
            ..Default::default()
        };
        let op = bench.step(&mut board(false), &scenario(7, 3)).op;
        assert_eq!(op.projectable(), 7);
        assert_eq!(op.gate_final, 2);
        assert_eq!(op.stageable, allowed, "{cap} {minimum}");
        assert_eq!(op.allocation.now.assault, allowed, "{cap} {minimum}");
        assert!(op.guard_count > 0 && op.allocation.now.home >= op.guard_count);
        if !allowed {
            assert!(!op.attack_feasible() && !op.has_column());
        }
    }
}

#[test]
fn the_field_minimum_reopens_when_local_strength_recovers() {
    let mut bench = Bench {
        allow: true,
        opt: vec![
            "--tune",
            "operations.gate_max=8",
            "--tune",
            "operations.requirement_pct=25",
            "--tune",
            "operations.minimum_units=8",
        ],
        ..Default::default()
    };
    let mut g = board(false);
    for (f, n, allowed) in [(4800, 7, false), (4816, 8, true), (4832, 7, false)] {
        let mut state = scenario(n, 3);
        state["frame"] = json!(f);
        state["tick"] = json!(f / 16);
        let op = bench.step(&mut g, &state).op;
        assert_eq!(op.stageable, allowed, "frame={f}");
        assert_eq!(op.allocation.now.assault, allowed, "frame={f}");
        assert!(op.allocation.now.home >= op.guard_count);
    }
}
