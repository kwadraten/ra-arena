use super::*;
#[test]
fn crossing_one_foot_target_keeps_the_other_two_on_the_structure() {
    let mut b = duel(3);
    let p = Point(3160, 2560);
    b.actors[3].pos = Point(3800, 2560);
    b.actors[3].full = 1000;
    b.actors[3].hp = 1000;
    b.actors[3].value = 2000;
    b.actors[4].pos = Point(2800, 2560);
    b.actors[4].value = 500;
    for i in 0..3 {
        b.hits[5 * i + 4].damage = 1;
        b.menus[i].legal.push(Act::Cross(4, p));
    }
    let chosen = search(&b, Budget::default()).unwrap();
    assert!(chosen.score > chosen.script_score);
    assert_eq!(
        chosen
            .plan
            .iter()
            .filter(|&&a| a == Act::Cross(4, p))
            .count(),
        1
    );
    assert_eq!(
        chosen.plan.iter().filter(|&&a| a == Act::Pursue(3)).count(),
        2
    );
    let zero = search(
        &b,
        Budget {
            free: 0,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(zero.plan, [Act::Pursue(3); 3]);
    b.actors[4].pos = Point(2800, 2800);
    assert!(
        !search(&b, Budget::default())
            .unwrap()
            .plan
            .contains(&Act::Cross(4, p))
    );
    b.menus[0].legal.push(Act::Cross(1, p));
    assert_eq!(b.validate(), Err("target"));
}

#[test]
fn burst_uses_a_phase_and_full_reload_after_the_last_round() {
    let mut b = duel(1);
    b.hits[1].damage = 25;
    b.hits[1].burst = 3;
    // Each shot does 6250 nominal value, shots at 0,4,8. Last two
    // recognized by the 16-frame tick with discount 97/100.
    assert_eq!(evaluate(&b, &[Act::Pursue(1)]), Ok(6250 + 12125));
    b.actors[0].ready = 112;
    assert_eq!(evaluate(&b, &[Act::Pursue(1)]), Ok(4937));
    b.hits[1].burst = 65;
    assert_eq!(b.validate(), Err("hit"));
}
fn duel(n: usize) -> Battle {
    let friend = Body {
        hp: 100,
        full: 100,
        value: 500,
        mobile: true,
        speed: 12,
        pos: Point(2560, 2560),
        ..Body::default()
    };
    let mut actors = vec![friend; n + 2];
    actors[n].pos = Point(3000, 2560);
    actors[n].value = 250;
    actors[n + 1].pos = Point(3000, 2660);
    actors[n + 1].value = 1500;
    let menus = vec![
        Menu {
            scripts: [Act::Pursue(n); 5],
            legal: vec![Act::Pursue(n), Act::Pursue(n + 1), Act::Guard]
        };
        n
    ];
    let mut b = Battle {
        actors,
        friendly: n,
        menus,
        hits: vec![Hit::default(); (n + 2).pow(2)],
        blasts: vec![Blast::default(); (n + 2).pow(2)],
        ..Battle::default()
    };
    for i in 0..n {
        for j in n..n + 2 {
            b.hits[i * (n + 2) + j] = Hit {
                damage: 100,
                reload: 200,
                range: 1300,
                ..Hit::default()
            };
        }
    }
    b
}
#[test]
fn extra_action_can_beat_every_script() {
    let b = duel(1);
    let out = search(&b, Budget::default()).unwrap();
    assert_eq!(out.plan, [Act::Pursue(2)]);
    assert!(out.score > out.script_score);
    assert_eq!(out.score, Some(195000));
    for mode in [
        Algorithm::Script,
        Algorithm::Sss,
        Algorithm::Pgs,
        Algorithm::Uniform,
    ] {
        let d = search(
            &b,
            Budget {
                algorithm: mode,
                ..Budget::default()
            },
        )
        .unwrap();
        assert_eq!(d.plan, [Act::Pursue(1)], "{mode:?}");
    }
}
#[test]
fn joint_damage_is_not_paid_twice_and_unfriendly_deaths_chain() {
    let mut b = duel(2);
    let plan = [Act::Pursue(2); 2];
    assert_eq!(evaluate(&b, &plan), Ok(32500));
    b.blasts[2 * 4 + 3] = Blast {
        damage: 120,
        radius: 512,
        edge: 100,
    };
    assert_eq!(evaluate(&b, &plan), Ok(227500));
    b.blasts[3 * 4] = Blast {
        damage: 120,
        radius: 512,
        edge: 100,
    };
    b.blasts[2] = Blast {
        damage: 120,
        radius: 512,
        edge: 100,
    };
    assert_eq!(evaluate(&b, &plan), Ok(162500));
}
#[test]
fn simultaneous_fire_and_cooldown_boundary() {
    let mut b = duel(1);
    b.hits[3] = b.hits[1];
    let plan = [Act::Pursue(1)];
    assert_eq!(evaluate(&b, &plan), Ok(-32500));
    b.actors[1].ready = 1;
    assert_eq!(evaluate(&b, &plan), Ok(32500));
    b.actors[0].ready = 128;
    b.actors[1].ready = 128;
    assert_eq!(evaluate(&b, &plan), Ok(0));
}
#[test]
fn fire_on_the_move_is_a_pair_property() {
    let mut b = duel(1);
    let mv = Act::Move(Point(6000, 2560));
    b.menus[0].legal.push(mv);
    assert_eq!(evaluate(&b, &[mv]), Ok(0));
    b.hits[1].moving = true;
    assert_eq!(evaluate(&b, &[mv]), Ok(32500));
}
#[test]
fn budget_replay_and_frozen_actors() {
    let mut b = duel(10);
    b.actors[8].urgency = 1000;
    for free in [0, 1, 2, 4, 8] {
        for nodes in [0, 1, 2, 8, 36, 100] {
            let cfg = Budget {
                free,
                nodes,
                ..Budget::default()
            };
            let d = search(&b, cfg).unwrap();
            assert_eq!(d, search(&b, cfg).unwrap());
            assert!(d.nodes <= nodes && d.responses <= 2 * nodes);
            assert_eq!(
                d.nodes,
                d.seed_nodes + d.group_nodes + d.individual_nodes + d.expanded_nodes
            );
            assert!(d.free.len() <= free);
            assert!(d.score >= d.script_score);
            if let Some(v) = d.score {
                assert_eq!(evaluate(&b, &d.plan), Ok(v));
            }
            if !d.free.is_empty() {
                assert_eq!(d.free[0], 8);
            }
            for (i, a) in d.plan.iter().enumerate() {
                if !d.free.contains(&i) {
                    assert_eq!(a, &Act::Pursue(10));
                }
            }
        }
    }
}
#[test]
fn pgs_can_split_shared_group_fire() {
    let mut b = duel(2);
    for m in &mut b.menus {
        m.scripts[1] = Act::Pursue(3);
    }
    let run = |algorithm| {
        search(
            &b,
            Budget {
                algorithm,
                ..Budget::default()
            },
        )
        .unwrap()
    };
    assert_eq!(run(Algorithm::Sss).score, Some(195000));
    assert_eq!(run(Algorithm::Pgs).score, Some(227500));
    assert_eq!(run(Algorithm::Uniform).score, Some(227500));
}
#[test]
fn rejects_bad_or_unmodeled_inputs() {
    let mut b = duel(1);
    assert!(evaluate(&b, &[Act::Pursue(10)]).is_err());
    b.hits[1].reload = 0;
    assert!(search(&b, Budget::default()).is_err());
    b.hits.pop();
    assert!(search(&b, Budget::default()).is_err());
    assert!(
        search(
            &duel(1),
            Budget {
                free: 9,
                ..Budget::default()
            }
        )
        .is_err()
    );
}
#[test]
fn power_threshold_changes_response_and_own_losses() {
    let mut b = duel(1);
    b.actors[1].power = 100;
    b.actors[2].powered = true;
    b.hits[6] = b.hits[1];
    b.actors[2].ready = 16;
    assert_eq!(evaluate(&b, &[Act::Pursue(1)]), Ok(68500));
    b.margins[1] = 100;
    assert!(evaluate(&b, &[Act::Pursue(1)]).unwrap() < 0);
}
