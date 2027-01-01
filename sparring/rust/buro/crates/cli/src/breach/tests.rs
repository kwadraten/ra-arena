use super::*;

fn unit() -> Unit {
    Unit {
        hp: 100,
        value: 900,
        speed: 16,
    }
}
fn fire(damage: i32, ready: i32) -> Fire {
    Fire {
        damage,
        ready,
        reload: 60,
        range: 5 * 256,
    }
}
fn site(kind: Kind, hp: i32, value: i32) -> Site {
    Site {
        pos: Cell(20, 20),
        hp,
        full: hp,
        value,
        kind,
        ..Site::default()
    }
}
fn guard(damage: i32, ready: i32) -> Guard {
    Guard {
        fire: fire(damage, ready),
        ..Guard::default()
    }
}

#[test]
fn delayed_arrival_and_independent_cooldowns() {
    let s = site(Kind::Factory, 250, 2000);
    let hit = [fire(60, 15), fire(70, 72)];
    // 15, 72, 75, 132 are the first four contributions.
    let a = plan(&[unit(); 2], &[s], &hit, &[]);
    assert_eq!((a.first, a.next, a.eta, a.loss), (Some(0), None, 132, 0));
    assert_eq!(a.risk, 0);
    assert_eq!(a.survivors, 2);
    assert_eq!(plan(&[unit(); 2], &[s], &hit, &[guard(100, 0)]).eta, 252);
}

#[test]
fn small_group_prefers_an_affordable_kill_and_keeps_moving() {
    let mut s = [
        site(Kind::Yard, 1000, 3000),
        site(Kind::Barracks, 60, 500),
        site(Kind::Oil, 100, 400),
    ];
    s[0].last = true;
    s[1].last = true;
    let a = plan(&[unit()], &s, &[fire(50, 0); 3], &[]);
    assert_eq!((a.first, a.next, a.eta), (Some(1), Some(2), 60));
    // Critical damage can make exactly that previously unreachable yard decisive.
    s[0].hp = 50;
    let b = plan(&[unit()], &s, &[fire(50, 0); 3], &[]);
    assert_eq!(b.first, Some(0));
}

#[test]
fn terminal_only_when_kill_is_feasible() {
    let mut s = [site(Kind::Factory, 300, 2000), site(Kind::Other, 50, 1)];
    s[1].terminal = true;
    let mut f = [fire(100, 16), fire(50, 16)];
    let a = plan(&[unit()], &s, &f, &[]);
    assert_eq!((a.first, a.next), (Some(1), None));
    f[1] = Fire::default();
    assert_eq!(plan(&[unit()], &s, &f, &[]).first, Some(0));
    assert_eq!(
        plan(&[unit()], &s[1..], &[fire(50, 48)], &[guard(100, 16)]).first,
        None
    );
}

#[test]
fn withdrawing_and_guard_reinforcement_window() {
    let s = site(Kind::Factory, 100, 2000);
    for (t, expected) in [(59, None), (60, None), (61, Some(0)), (720, Some(0))] {
        let a = plan(&[unit()], &[s], &[fire(50, 0)], &[guard(100, t)]);
        assert_eq!(a.first, expected, "reinforcement {t} {a:?}");
    }
    let a = plan(&[unit()], &[s], &[fire(50, 0)], &[guard(40, 10)]);
    assert_eq!(a.loss, 144); // 40% of 900 x 40% damage
    assert_eq!(a.survivors, 1);
}

#[test]
fn remove_defense_before_entering_the_factory_zone() {
    let sites = [site(Kind::Factory, 150, 2000), site(Kind::Defense, 50, 500)];
    let mut g = guard(100, 30);
    g.source = Some(1);
    let a = plan(&[unit()], &sites, &[fire(50, 0); 2], &[g]);
    assert_eq!((a.first, a.next, a.loss), (Some(1), Some(0), 0));
    g.source = None;
    let b = plan(&[unit()], &sites, &[fire(50, 0); 2], &[g]);
    assert_eq!((b.first, b.next), (Some(1), None));
}

#[test]
fn guard_shares_one_volley_between_victims_and_across_sites() {
    let units = [unit(); 2];
    let s = [site(Kind::Power, 50, 500), site(Kind::Oil, 50, 500)];
    let g = guard(30, 0);
    let rows = [
        g,
        Guard { unit: 1, ..g },
        Guard { site: 1, ..g },
        Guard {
            site: 1,
            unit: 1,
            ..g
        },
    ];
    // The attacking members' second salvo also waits the full reload.
    let mut guards = rows;
    for a in &mut guards {
        a.fire.reload = 100
    }
    let a = plan(&units, &s, &[fire(50, 0); 4], &guards);
    assert_eq!((a.first, a.next, a.loss), (Some(1), Some(0), 108));
    guards.reverse();
    assert_eq!(plan(&units, &s, &[fire(50, 0); 4], &guards), a);
    guards[0].id = 1;
    assert!(plan(&units, &s, &[fire(50, 0); 4], &guards).loss > a.loss);
}

#[test]
fn repair_engineer_and_reserved_bunker_are_hypotheses() {
    let mut target = site(Kind::Barracks, 100, 500);
    let evaluate = |target| plan(&[unit()], &[target], &[fire(50, 0)], &[]);
    let base = evaluate(target);
    target.repair = 10;
    let repaired = evaluate(target);
    assert!(repaired.score < base.score && repaired.score_by_case[0] == base.score);
    target.engineer = Some(90);
    let engineer = evaluate(target);
    assert!(engineer.score_by_case[1] < repaired.score_by_case[1]);
    target.bunker = Some(fire(100, 30));
    let reserve = evaluate(target);
    assert!(reserve.score_by_case[2] < 0 && reserve.risk > 0 && reserve.score < engineer.score);
    // A late reserve never fires on this short first objective.
    target.bunker = Some(fire(100, 719));
    assert_eq!(evaluate(target), engineer);
}

#[test]
fn denied_output_is_not_added_twice() {
    let mut plant = site(Kind::Factory, 100, 2000);
    let ordinary = reward(plant, 0, true);
    plant.last = true;
    assert!(reward(plant, 0, true) > ordinary);
    plant.denial = 1600;
    assert_eq!(reward(plant, 0, true), 3600);
    plant.last = false;
    assert_eq!(reward(plant, 0, true), 3600);
}

#[test]
fn malformed_and_zero_fire_fail_closed() {
    let s = site(Kind::Factory, 100, 2000);
    let hit = fire(50, 0);
    for bad in [
        Fire::default(),
        fire(0, 0),
        fire(500, 721),
        Fire { reload: 0, ..hit },
        fire(i32::MAX, 0),
    ] {
        assert_eq!(plan(&[unit()], &[s], &[bad], &[]).first, None, "{bad:?}");
    }
    assert!(plan(&[unit()], &[s], &[], &[]).first.is_none());
    assert!(
        plan(&[unit()], &[s], &[hit], &[guard(1, 0); 129])
            .first
            .is_none()
    );
    assert!(
        plan(
            &[unit()],
            &[s],
            &[hit],
            &[Guard {
                site: 1,
                ..guard(1, 0)
            }]
        )
        .first
        .is_none()
    );
    assert!(
        plan(&[unit()], &[s], &[hit], &[guard(1, 0), guard(2, 0)])
            .first
            .is_none()
    );
    assert!(plan(&[unit(); 9], &[s], &[hit; 9], &[]).first.is_none());
    assert!(plan(&[unit()], &[s; 9], &[hit; 9], &[]).first.is_none());
    assert_eq!(plan(&[unit()], &[s], &[hit], &[]).first, Some(0));
}

#[test]
fn travel_can_remove_a_second_kill() {
    let mut s = [site(Kind::Factory, 200, 2000), site(Kind::Oil, 100, 800)];
    let go = |sites: &[Site]| plan(&[unit()], sites, &[fire(50, 0); 2], &[]);
    assert_eq!(go(&s).next, Some(1));
    s[1].pos = Cell(120, 20);
    assert_eq!(go(&s).next, None);
}

#[test]
fn reinforcement_cases_do_not_depend_on_repair_or_bunker() {
    let s = site(Kind::Factory, 100, 2000);
    let evaluate = |min_case| {
        plan(
            &[unit()],
            &[s],
            &[fire(50, 0)],
            &[Guard {
                min_case,
                ..guard(40, 30)
            }],
        )
    };
    let full = evaluate(0);
    let both = evaluate(1);
    let last = evaluate(2);
    assert_eq!((full.loss, both.loss, last.loss), (144, 0, 0));
    assert_eq!(
        both.score_by_case,
        [full.score + 144, full.score, full.score]
    );
    assert_eq!(
        last.score_by_case,
        [full.score + 144, full.score + 144, full.score]
    );
    assert!(evaluate(3).first.is_none());
}

#[test]
fn projected_reinforcement_can_leave_before_its_factory_is_destroyed() {
    let s = [site(Kind::Factory, 100, 2000), site(Kind::Oil, 50, 800)];
    let evaluate = |guards: &[Guard]| plan(&[unit()], &s, &[fire(50, 0); 2], guards);
    let g = Guard {
        site: 1,
        min_case: 1,
        source: Some(0),
        ..guard(20, 61)
    };
    let baseline = evaluate(&[]);
    assert_eq!(
        (baseline.first, baseline.next, baseline.eta),
        (Some(0), Some(1), 60)
    );
    assert_eq!(evaluate(&[g]), baseline);
    let arrived = evaluate(&[Guard {
        fire: fire(20, 60),
        ..g
    }]);
    assert_eq!(arrived.risk, 144);
    assert_eq!(evaluate(&[Guard { source: None, ..g }]).risk, 72);
    let early = Guard {
        site: 0,
        fire: fire(20, 59),
        ..g
    };
    assert_eq!(evaluate(&[g, early]).risk, 144);
    for other in [
        Guard {
            min_case: 2,
            ..early
        },
        Guard {
            source: None,
            ..early
        },
    ] {
        assert!(evaluate(&[g, other]).first.is_none());
    }
}

#[test]
fn defense_unlock_is_priced_only_without_a_modeled_second_target() {
    let plain = site(Kind::Defense, 50, 500);
    let mut unlocked = plain;
    unlocked.unlock = 900;
    let base = plan(&[unit()], &[plain], &[fire(50, 0)], &[]);
    let alone = plan(&[unit()], &[unlocked], &[fire(50, 0)], &[]);
    assert_eq!(alone.first, Some(0));
    assert!(alone.score > base.score);
    assert_eq!(reward(unlocked, 0, true), reward(plain, 0, true) + 900);
    assert_eq!(reward(unlocked, 0, false), reward(plain, 0, true));
    assert_eq!(potential(unlocked), potential(plain));

    let factory = site(Kind::Factory, 100, 2000);
    let m = Model {
        units: &[unit()],
        sites: &[unlocked, factory],
        fire: &[fire(50, 0), fire(50, 0)],
        replies: std::array::from_fn(|_| Vec::new()),
    };
    let mut init = State {
        time: 0,
        hp: [0; MAX_UNITS],
        next: [0; MAX_UNITS],
        replies: [0; MAX_GUARDS],
        success: true,
        score: 0,
    };
    init.hp[0] = 100;
    let locked = m.scenarios(&[init; 3], 0, None, true)[0];
    let free = m.scenarios(&[init; 3], 0, None, false)[0];
    assert_eq!(locked.score - free.score, 900);
    let pair = m.scenarios(&[free; 3], 1, Some(0), true)[0];
    assert!(pair.success && pair.score > free.score);

    let plain_pair = plan(&[unit()], &[plain, factory], &[fire(50, 0); 2], &[]);
    let unlocked_pair = plan(&[unit()], &[unlocked, factory], &[fire(50, 0); 2], &[]);
    assert!(plain_pair.next.is_some());
    assert!(unlocked_pair.next.is_some());
    assert!(unlocked_pair.score > plain_pair.score);
}

#[test]
#[ignore = "manual timing only"]
fn full_budget() {
    let units = [Unit { hp: 600, ..unit() }; 8];
    let sites = [Site {
        repair: 25,
        engineer: Some(165),
        bunker: Some(fire(20, 50)),
        ..site(Kind::Factory, 1550, 2000)
    }; 8];
    let hits = std::array::from_fn::<_, 64, _>(|i| fire(65, (i * 19 % 100) as i32));
    let guards = std::array::from_fn::<_, 128, _>(|i| Guard {
        min_case: 0,
        site: i / 16,
        unit: i % 8,
        id: i % 16,
        fire: fire(5, (i % 16 * 5) as i32),
        source: None,
    });
    let start = std::time::Instant::now();
    for _ in 0..50 {
        std::hint::black_box(plan(&units, &sites, &hits, &guards));
    }
    eprintln!("8x8 128 defense rows: {:?}/plan", start.elapsed() / 50);
}
