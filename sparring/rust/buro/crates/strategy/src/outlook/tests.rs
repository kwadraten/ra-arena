use super::*;
fn economy() -> Input {
    Input {
        cash: 2600,
        stock: 60000,
        mining: 600,
        capacity: 2500,
        field: 3600,
        enemy_field: 1700,
        enemy_income: 1200,
        enemy_capacity: 1800,
        target_value: 3200,
        weights: [4, 3, 3],
        ..Default::default()
    }
}
fn mine() -> Project {
    Project {
        cost: 1400,
        build: 700,
        extra_income: 2100,
        extra_stock: 10000,
        queue_cost: 600,
        ..Default::default()
    }
}
#[test]
fn upstream_investment_needs_the_revenue_and_is_not_repeated() {
    let mut p = economy();
    p.projects[0] = Some(mine());
    let x = plan(&p).unwrap();
    assert_eq!(x.best.path[0], Goal::Expand, "{x:?}");
    assert_eq!(
        x.best.path.iter().filter(|&&g| g == Goal::Expand).count(),
        1
    );
    p.projects[0] = Some(Project {
        extra_stock: 0,
        extra_income: 0,
        ..mine()
    });
    assert_eq!(plan(&p).unwrap().best.path[0], Goal::Secure);
    p.cash = 0;
    assert_eq!(plan(&p).unwrap().roots.len(), 1);
    p.cash = 1400;
    p.projects[0] = Some(mine());
    assert_eq!(plan(&p).unwrap().best.path[0], Goal::Expand);
}
#[test]
fn do_not_buy_another_factory_without_the_cash_to_use_it() {
    let mut p = economy();
    p.projects[1] = Some(Project {
        cost: 2000,
        build: 780,
        extra_capacity: 1350,
        ..Default::default()
    });
    assert_eq!(plan(&p).unwrap().best.path[0], Goal::Secure);
    p.cash = 20000;
    p.enemy_field = 6000;
    p.enemy_income = 3500;
    p.weights = [0, 7, 0];
    let rich = plan(&p).unwrap();
    assert_eq!(rich.best.path[0], Goal::Industry, "{rich:?}");
}
#[test]
fn visible_weak_point_and_unknown_reserve_change_the_choice() {
    let mut p = Input {
        can_attack: true,
        can_contain: true,
        field: 7200,
        contest: 3000,
        protected: 800,
        target_value: 6500,
        enemy_field: 800,
        enemy_income: 200,
        enemy_capacity: 1500,
        travel: 112,
        weights: [4, 3, 3],
        ..Default::default()
    };
    let a = plan(&p).unwrap();
    assert_eq!(a.best.path[0], Goal::Attack, "{a:?}");
    p.enemy_reserve = 18000;
    p.pressure = 7500;
    p.third_party = 2500;
    let b = plan(&p).unwrap();
    assert_eq!(b.best.path[0], Goal::Secure, "{b:?}");
    p.enemy_reserve = 0;
    p.pressure = 0;
    p.third_party = 0;
    p.enemy_guard = 20000;
    p.enemy_income = 4500;
    p.enemy_capacity = 2100;
    p.contest = 8400;
    let c = plan(&p).unwrap();
    assert_eq!(c.best.path[0], Goal::Contain, "{c:?}");
}
#[test]
fn no_attack_or_income_without_permission_and_no_borrowing_from_future_mines() {
    let p = Input {
        cash: 0,
        mining: 45000,
        stock: 0,
        projects: [Some(mine()), None, None],
        ..economy()
    };
    let s = plan(&p).unwrap();
    assert_eq!(s.roots.len(), 1);
    assert_eq!(s.best.path, [Goal::Secure; 3]);
    assert_eq!(
        plan(&Input {
            weights: [0; 3],
            ..p
        }),
        None
    );
    assert_eq!(plan(&Input { mining: -1, ..p }), None);
}
#[test]
fn all_live_paths_obey_a_deterministic_budget() {
    let p = Input {
        can_attack: true,
        can_contain: true,
        cash: 15000,
        projects: [Some(mine()); 3],
        ..economy()
    };
    let s = plan(&p).unwrap();
    assert_eq!(s.roots.len(), 6);
    assert_eq!(plan(&p).unwrap(), s);
    // At most 12 roots, 12 choices per continuation, then four retained
    // continuations for each of six categories.
    assert!(s.nodes <= 12 + 12 * 12 + 6 * WIDTH * 12 && s.pruned > 0);
    for r in &s.roots {
        let weighted = r.outcomes[0] * 4 + r.outcomes[1] * 3 + r.outcomes[2] * 3;
        assert_eq!(r.value, (weighted / 10 * 3 + r.low) / 4);
        assert!(r.value >= r.low);
    }
}

#[test]
fn control_and_mining_can_start_together_and_escort_cannot_be_double_counted() {
    let mut p = Input {
        cash: 2600,
        stock: 80_000,
        mining: 400,
        capacity: 2600,
        field: 8200,
        enemy_field: 650,
        enemy_income: 2700,
        enemy_capacity: 300,
        contest: 11000,
        control_travel: Some(64),
        can_contain: true,
        projects: [Some(mine()), None, None],
        weights: [4, 3, 3],
        ..Default::default()
    };
    let report = plan(&p).unwrap();
    assert_eq!(
        (report.best.path[0], report.best.maneuvers[0]),
        (Goal::Expand, Goal::Contain),
        "{report:?}"
    );
    p.escort = 8000;
    let limited = plan(&p).unwrap();
    assert_eq!(limited.best.maneuvers[0], Goal::Secure);
    assert!(
        !limited
            .roots
            .iter()
            .any(|r| r.maneuvers[0] == Goal::Contain)
    );
}

#[test]
fn switching_from_an_outpost_to_a_far_base_does_not_teleport_the_army() {
    let p = Input {
        travel: 2100,
        control_travel: Some(120),
        field: 6000,
        target_value: 6000,
        contest: 3000,
        ..Default::default()
    };
    let mut s = State::start(&p, 0);
    s.advance(&p, Goal::Contain, Goal::Contain, 0, 0);
    assert!(s.control > 0);
    s.advance(&p, Goal::Attack, Goal::Attack, 1, 0);
    assert_eq!((s.damage, s.remaining), (0, 900));
    s.advance(&p, Goal::Attack, Goal::Attack, 2, 0);
    assert!(s.damage > 0 && s.damage < 1500);
}

#[test]
fn equal_terminal_payoffs_cannot_defer_the_same_open_attack_forever() {
    let mut p = Input {
        can_attack: true,
        field: 10000,
        target_value: 2800,
        travel: 160,
        weights: [3, 4, 3],
        ..Default::default()
    };
    let r = plan(&p).unwrap();
    assert_eq!(r.best.maneuvers[0], Goal::Attack, "{r:?}");
    p.can_attack = false;
    assert_eq!(plan(&p).unwrap().best.maneuvers, [Goal::Secure; 3]);
}
