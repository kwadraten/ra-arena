use super::*;
#[test]
fn a_sparse_column_needs_ammunition_and_time_to_join() {
    let lead = Salvo {
        arrive: 8,
        damage: 40,
        reload: 32,
    };
    let late = Salvo {
        arrive: 85,
        damage: 70,
        reload: 64,
    };
    // The leader can hit at 8 and 40, and only two additional gun cycles or
    // the other tank arriving at 85 could finish 150 HP.
    let short = [(lead, 2), (late, 1)];
    assert_eq!(first_breach(&short, 150, 0, 96), Some(96));
    assert_eq!(first_breach(&short, 150, 0, 95), None);
    assert_eq!(first_breach(&short, 151, 0, 2400), None);
    assert_eq!(first_breach(&short, 150, 80, 128), Some(112));
    assert_eq!(first_breach(&[(lead, 4)], 150, 0, 112), Some(112));
    assert_eq!(first_breach(&[(lead, 0)], 1, 0, 2400), None);
    assert_eq!(first_breach(&[], 1, 0, 2400), None);
    assert_eq!(first_breach(&[(lead, 1); 49], 1, 0, 2400), None);
    assert_eq!(first_breach(&[(lead, 1); 48], 1, 0, 16), Some(16));
    assert_eq!(first_breach(&short, 0, 0, 2400), None);
    assert_eq!(first_breach(&short, 1, 2400, 800), None);
    assert_eq!(
        first_breach(&[(Salvo { reload: 0, ..lead }, 10)], 1, 0, 32),
        None
    );
    assert_eq!(first_breach(&short, 150, 0, 96), Some(96));
}
fn one(hp: u32, damage: u32) -> Site {
    Site {
        hp,
        value: 1000,
        disruption: 0,
        reserve_hp: 0,
        threat: 0,
        mobile: false,
        required: true,
        fire: vec![Salvo {
            arrive: 0,
            damage,
            reload: 32,
        }],
    }
}
fn trial(sites: Vec<Site>) -> Siege {
    Siege {
        hit_points: 800,
        guards: 0,
        moves: vec![0; sites.len() * sites.len()],
        sites,
        incomplete: false,
    }
}
#[test]
fn sharp_clock_honors_late_arrivals_extra_site_and_repair() {
    let mut s = trial(vec![one(300, 100)]);
    assert_eq!(s.estimate(false).clear, Some(80));
    s.sites[0].reserve_hp = 25;
    assert_eq!(s.estimate(true).clear, Some(128));
    s.sites[0].fire.push(Salvo {
        arrive: 63,
        damage: 125,
        reload: 60,
    });
    assert_eq!(s.estimate(true).clear, Some(64));
    s.incomplete = true;
    assert_eq!(s.estimate(false).clear, None);
    let mut s = trial(vec![one(100, 100), one(100, 100)]);
    s.moves[1] = 240;
    s.moves[2] = 16;
    let x = s.estimate(false);
    assert_eq!((x.first, x.clear), (Some(1), Some(48)));
}
#[test]
fn an_unreachable_mcv_and_real_defenses_change_the_window() {
    let mut s = trial(vec![one(200, 100), one(200, 100)]);
    s.sites[1].mobile = true;
    s.sites[1].fire[0].arrive = 96;
    assert!(s.estimate(false).clear.is_some());
    assert_eq!(s.estimate(true).clear, None);
    s.guards = 5000;
    assert_eq!(s.estimate(true).first, None);
    s.guards = 0;
    s.sites[0].fire[0].damage = 0;
    assert_eq!(s.estimate(false).clear, None);
}
#[test]
fn economic_site_outranks_a_yard_that_cannot_be_finished() {
    let mut s = trial(vec![one(10000, 32), one(240, 120), one(240, 120)]);
    s.sites[2].disruption = 2500;
    let x = s.estimate(true);
    assert_eq!((x.first, x.removed, x.clear), (Some(2), 2, None));
}
fn balance() -> Balance {
    Balance {
        attack: Estimate {
            clear: Some(160),
            first_at: Some(96),
            value: 4100,
            ..Default::default()
        },
        threat: Estimate {
            clear: Some(400),
            first_at: Some(144),
            value: 2500,
            ..Default::default()
        },
        relief: Some(640),
        short_game: Some(true),
        rivals: 1,
        uncertainty: 64,
        surviving_field: 2400,
        ..Default::default()
    }
}
#[test]
fn terminal_race_only_uses_short_game_fresh_and_unique_opponent() {
    let x = balance();
    assert_eq!(x.choice(), Choice::Race);
    for case in [
        Balance { rivals: 2, ..x },
        Balance {
            short_game: None,
            ..x
        },
        Balance {
            rebuilding: true,
            ..x
        },
        Balance {
            uncertainty: 240,
            ..x
        },
        Balance {
            surviving_field: 0,
            ..x
        },
        Balance {
            threat: Estimate {
                clear: Some(224),
                ..x.threat
            },
            ..x
        },
    ] {
        assert_eq!(case.choice(), Choice::Defend, "{case:?}");
    }
}
#[test]
fn multiplayer_trade_preserves_an_anchor_and_costs_the_next_fight() {
    let x = Balance {
        rivals: 2,
        fallback: true,
        ..balance()
    };
    assert_eq!(x.choice(), Choice::Exchange);
    assert_eq!(
        Balance {
            third_party: 2600,
            ..x
        }
        .choice(),
        Choice::Defend
    );
    assert_eq!(
        Balance {
            relief: Some(64),
            ..x
        }
        .choice(),
        Choice::Defend
    );
    assert_eq!(
        Balance {
            short_game: Some(false),
            rivals: 1,
            fallback: false,
            ..x
        }
        .choice(),
        Choice::Exchange
    );
    assert_eq!(
        Balance {
            short_game: Some(false),
            rivals: 1,
            fallback: false,
            attack: Estimate {
                value: 3000,
                ..x.attack
            },
            ..x
        }
        .choice(),
        Choice::Defend
    );
}
#[test]
fn unknown_or_invalid_input_never_manufactures_a_win() {
    for s in [
        trial(vec![]),
        trial(vec![one(100, 0)]),
        trial(vec![one(0, 25)]),
        trial(vec![one(80, 60); LIMIT + 1]),
    ] {
        assert_eq!(s.estimate(false).clear, None);
    }
    let full = trial(vec![one(80, 60); LIMIT]).estimate(true);
    assert!(full.nodes <= BEAM * LIMIT * (LIMIT + 1) / 2);
    assert_eq!(full.removed, LIMIT);
}
