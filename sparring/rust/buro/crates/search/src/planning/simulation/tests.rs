use super::*;
use crate::Budget;
use crate::planning::{
    Context, Control, Objective, ObjectiveKind, Timing, Track, plan,
    tests::{battle, cc, contact, weapon},
};

#[test]
fn focused_targets_keep_first_ties_and_recheck_range_and_visibility() {
    // At half-health damage the first target is worth 50 before approach.
    // A second target worth 51 must be less than three units out of range.
    let r = 2 * SCALE;
    let c = Context::default();
    for (case, first, second, y, threat, winner) in [
        ("fractional gain", 0, 0, 0, 1, 0),
        ("one point", 0, 0, 0, 2, 1),
        ("below cutoff", 0, 2, 32, 2, 1),
        ("exact cutoff", 0, 3, 0, 2, 0),
        ("above cutoff", 0, 2, 33, 2, 0),
        ("negative tie", 300, 300, 0, 0, 0),
        ("negative improvement", 300, 299, 0, 0, 1),
    ] {
        let mut b = battle(2, 1);
        let Point(x, z) = b.actors[2].pos;
        for (i, dx, dy, bonus) in [(0, first, 0, 0), (1, second, y, threat)] {
            b.actors[i].pos = Point(x + r + dx, z + dy);
            b.actors[i].value = 0;
            b.actors[i].threat = bonus;
            weapon(&mut b, 2, i, 50).range = r;
        }
        let e = Evidence::new(&b, &c).unwrap();
        for model in [Reply::Focus, Reply::Kite] {
            let mut s = Sim::new(&e, model);
            for (hidden, expected) in [
                (0, Some(winner)),
                (bit(winner), Some(1 - winner)),
                (bit(0) | bit(1), None),
                (0, Some(winner)),
            ] {
                s.hidden = hidden;
                assert_eq!(
                    s.choose(&e, 2, model, false, false),
                    expected,
                    "{case} {model:?} hidden={hidden}"
                );
            }
        }
    }
}

#[test]
fn crush_rows_match_the_validated_matrix_through_the_last_actor() {
    let n = MAX_ACTORS;
    let c = Context::default();
    let mut b = battle(2, n - 2);
    let mut sparse = vec![false; n * n];
    // Even true input entries on the diagonal or the same side are inert.
    for index in [0, 1, n - 1, (n - 1) * n + 1] {
        sparse[index] = true;
    }
    for table in [Vec::new(), vec![false; n * n], sparse] {
        b.crush = table;
        let e = Evidence::new(&b, &c).unwrap();
        for i in 0..n {
            for j in 0..n {
                assert_eq!(e.crush[i] & bit(j) != 0, b.can_crush(i, j));
            }
        }
    }
    b.crush.pop();
    assert!(matches!(Evidence::new(&b, &c), Err("shape")));
    assert!(matches!(Evidence::new(&battle(2, n - 1), &c), Err("shape")));
}

#[test]
fn crush_contact_keeps_ties_and_rechecks_control_and_status() {
    let mut b = battle(2, 1);
    b.actors[2].pos = Point(11 * SCALE, 10 * SCALE);
    b.actors[2].speed = 64;
    b.actors[2].mobile = true;
    b.crush = vec![true; 9];
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = Sim::new(&e, Reply::Nearest);
    assert_eq!(s.crush_contact(&e, 2), Some(0));
    s.handoff(&e, 0);
    assert_eq!(s.crush_contact(&e, 2), Some(1));
    s.aloft = bit(1);
    assert_eq!(s.crush_contact(&e, 2), None);
    s.aloft = 0;
    s.handoff(&e, 0);
    assert_eq!(s.crush_contact(&e, 2), Some(0));
}

#[test]
fn enemy_omni_crusher_contact_kills_adjacent_tank() {
    let mut b = battle(1, 1);
    b.actors[0].speed = 0;
    b.actors[0].mobile = false;
    b.actors[1].pos = Point(11 * SCALE, 10 * SCALE);
    b.actors[1].speed = 64;
    b.actors[1].mobile = true;
    b.crush = vec![false, false, true, false];
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = Sim::new(&e, Reply::Nearest);
    s.orders(&e, &[0], None);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[0].hp, 0, "BFRT should crush the adjacent tank");
}

#[test]
fn crossing_crushes_every_crushable_infantry_on_the_contact_path() {
    let mut b = battle(1, 3);
    b.actors[0].pos = Point(10 * SCALE, 10 * SCALE);
    b.actors[0].speed = 64;
    for j in 1..4 {
        b.actors[j].pos = Point(11 * SCALE, 10 * SCALE);
        b.actors[j].speed = 0;
        b.actors[j].mobile = false;
        b.actors[j].infantry = true;
    }
    b.menus[0]
        .legal
        .push(Act::Cross(1, Point(12 * SCALE, 10 * SCALE)));
    b.crush = vec![
        false, true, true, true, false, false, false, false, false, false, false, false, false,
        false, false, false,
    ];
    let slot = b.menus[0]
        .legal
        .iter()
        .position(|a| matches!(a, Act::Cross(..)))
        .unwrap() as u8;
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = Sim::new(&e, Reply::Nearest);
    s.orders(&e, &[slot], None);
    s.step(&e, Reply::Nearest, 0);
    for j in 1..4 {
        assert_eq!(
            s.pieces[j].hp, 0,
            "infantry {j} on the path should be crushed"
        );
    }
}

#[test]
fn crossing_can_fire_at_a_different_target_without_stopping_or_bypassing_reload() {
    let end = Point(13 * SCALE, 10 * SCALE);
    let c = Context::default();
    for (moving, no_auto, ready, fires) in [
        (true, false, 0, true),
        (false, false, 0, false),
        (true, true, 0, false),
        (true, false, 20, false),
    ] {
        let mut b = battle(1, 2);
        b.actors[0].speed = 48;
        b.actors[0].ready = ready;
        b.actors[1].pos = Point(12 * SCALE, 10 * SCALE);
        b.actors[1].infantry = true;
        // The nearest target is beside the path, outside contact.
        b.actors[2].pos = Point(10 * SCALE, 11 * SCALE);
        b.crush = vec![false; b.hits.len()];
        b.crush[1] = true;
        b.menus[0].legal.insert(0, Act::Cross(1, end));
        for j in 1..=2 {
            let h = weapon(&mut b, 0, j, 30);
            h.reload = 20;
            h.locked = true;
            h.moving = moving;
            h.no_auto = no_auto;
        }
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.pieces[0].at, end);
        assert_eq!(s.pieces[1].hp, 0);
        assert_eq!(s.pieces[2].hp, if fires { 70 } else { 100 });
        assert_eq!(s.pieces[0].ready, if fires { 20 } else { ready });
    }
}

fn scene(e: &Evidence, m: Reply) -> Sim {
    let mut s = Sim::new(e, m);
    s.orders(e, &[0; crate::MAX_FRIENDS], None);
    s
}

fn resolve_damage(s: &mut Sim, e: &Evidence, target: usize, damage: i32, tick: usize) {
    let mut loss = [0; MAX_ACTORS];
    loss[target] = damage;
    let next = s.pieces.map(|p| p.at);
    s.resolve(e, tick, loss, &next, 0);
    s.release(e);
}

#[test]
fn held_assets_are_worth_protecting_for_both_sides_even_at_low_health() {
    for (controller, subject, sign) in [(0, 1, 1), (2, 3, -1)] {
        let mut b = battle(2, 2);
        b.actors[subject].value = 1750;
        b.actors[subject].threat = 1200;
        let c = Context {
            links: vec![Link {
                controller,
                subject,
                limit: 0,
            }],
            ..Context::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        for tick in [0, 3] {
            let scores = [0, 50, 99, 100].map(|loss| {
                let mut s = scene(&e, Reply::Nearest);
                resolve_damage(&mut s, &e, subject, loss, tick);
                assert_eq!(s.occupied[controller], u8::from(loss < 100));
                sign * s.value(&e)
            });
            assert_eq!(scores[0], 0);
            assert!(
                scores.windows(2).all(|x| x[0] > x[1]),
                "actor={controller} tick={tick} {scores:?}"
            );
            let mut s = scene(&e, Reply::Nearest);
            resolve_damage(&mut s, &e, controller, 100, tick);
            assert_eq!(s.side(subject), usize::from(controller == 0));
            assert!(
                scores[3] > sign * (s.value(&e) - s.net),
                "release should restore the hostile asset"
            );
        }
    }
}

#[test]
fn a_safe_capture_beats_a_kill_and_a_release_cancels_only_the_transfer() {
    let mut b = battle(1, 1);
    b.actors[1].hp = 20;
    b.actors[1].threat = 1800;
    let c = Context {
        controls: vec![cc(0, 1)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.side(1), 0);
    let safe = s.value(&e);
    resolve_damage(&mut s, &e, 1, 10, 0);
    let injured = s.value(&e);
    let mut direct = scene(&e, Reply::Nearest);
    resolve_damage(&mut direct, &e, 1, 20, 0);
    assert!(
        safe > injured && injured > direct.value(&e),
        "capture={safe} damaged={injured} kill={}",
        direct.value(&e)
    );
    resolve_damage(&mut s, &e, 0, 100, 0);
    assert_eq!(s.side(1), 1);
    assert_eq!(s.value(&e), s.net);
    assert_eq!(s.pieces[1].hp, 10);
    assert_eq!(s.occupied[0], 0);
}

fn ability(kind: EffectKind) -> Effect {
    Effect {
        actor: 0,
        target: 1,
        kind,
        range: 5 * SCALE,
        reload: 200,
        delay: 16,
        duration: 48,
        damage: 30,
    }
}

#[test]
fn control_is_held_value_not_damage_and_dies_with_the_controller() {
    let mut b = battle(1, 2);
    b.actors[1].value = 1300;
    b.actors[2].ready = 16;
    weapon(&mut b, 2, 0, 100);
    let c = Context {
        controls: vec![cc(0, 1)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.side(1), 0);
    assert_eq!(s.occupied[0], 1);
    assert_eq!(s.events.controls, 1);
    assert_eq!(s.pieces[1].hp, 100);
    assert!(s.value(&e) > 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.side(1), 1);
    assert_eq!(s.pieces[1].hp, 100);
    assert_eq!(s.events.releases, 1);
    assert_eq!(s.occupied[0], 0);
    assert_eq!(s.value(&e), s.net);
    assert!(s.net < 0);
}

#[test]
fn a_power_loss_releases_a_controlled_generator_and_updates_both_grids() {
    let mut b = battle(2, 1);
    b.actors[0].powered = true;
    b.actors[1].power = 60;
    b.margins = [-1, 0];
    let c = Context {
        links: vec![Link {
            controller: 0,
            subject: 1,
            limit: 0,
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for reply in [Reply::Nearest, Reply::Focus] {
        let mut s = scene(&e, reply);
        s.step(&e, reply, 0);
        assert_eq!(s.side(1), 1);
        assert_eq!(s.grid, [-61, 60]);
        assert_eq!(s.events.releases, 1);
        assert!(s.value(&e) < 0);
    }
}

#[test]
fn suspected_control_has_a_counterfactual_and_only_positive_limits_break_a_link() {
    let mut b = battle(2, 1);
    b.actors[1].pos.0 += 7 * SCALE;
    let far = Control {
        limit: 6 * SCALE,
        ..cc(0, 1)
    };
    let c = Context {
        controls: vec![far],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus, Reply::Hold, Reply::Kite] {
        let mut s = scene(&e, m);
        s.step(&e, m, 0);
        assert_eq!(s.side(1), usize::from(m.adverse()));
        assert_eq!(s.events.releases, usize::from(m.adverse()));
    }
    let c = Context {
        controls: vec![cc(0, 1)],
        ..c
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    s.step(&e, Reply::Focus, 0);
    assert_eq!(s.side(1), 0);
    assert_eq!(s.occupied[0], 1);
    assert_eq!(s.value(&e), 0);
}

#[test]
fn no_duplicate_control_or_unsafe_overload() {
    let b = battle(2, 2);
    let c = Context {
        controls: vec![cc(0, 2), cc(0, 3), cc(1, 2)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.events.controls, 1);
    assert_eq!(s.occupied[0], 1);
    assert_eq!(s.occupied[1], 0);
    s.orders(&e, &[1, 0], Some(&[0, 0]));
    s.step(&e, Reply::Nearest, 1);
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.events.controls, 1);
    assert_eq!(s.side(3), 1);
}

#[test]
fn parasite_stops_when_repair_is_plausible_only_in_the_adverse_reply() {
    let b = battle(1, 1);
    let c = Context {
        effects: vec![Effect {
            reload: 8,
            ..ability(EffectKind::Parasite)
        }],
        repair: vec![1],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus] {
        let mut s = scene(&e, m);
        s.step(&e, m, 0);
        assert_eq!(s.hidden, bit(0));
        s.step(&e, m, 1);
        s.step(&e, m, 2);
        if m.adverse() {
            assert_eq!(s.pieces[1].hp, 100);
            assert_eq!(s.pieces[0].hp, 0);
            assert_eq!(s.hidden, 0);
        } else {
            assert_eq!(s.pieces[1].hp, 10);
            assert_eq!(s.pieces[0].hp, 100);
            assert_eq!(s.hidden, bit(0));
            s.step(&e, m, 3);
            s.step(&e, m, 4);
            assert_eq!(s.pieces[1].hp, 0);
            assert_eq!(s.hidden, 0);
        }
    }
}

#[test]
fn erase_requires_a_surviving_channel_and_skips_normal_death_blast() {
    let mut b = battle(1, 1);
    b.blasts[2] = Blast {
        damage: 100,
        radius: 8 * SCALE,
        edge: 100,
    };
    let c = Context {
        effects: vec![Effect {
            delay: 32,
            damage: 0,
            ..ability(EffectKind::Erase)
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut erased = scene(&e, Reply::Nearest);
    erased.step(&e, Reply::Nearest, 0);
    let mut broken = erased.clone();
    broken.orders(&e, &[1], Some(&[0]));
    for tick in 1..3 {
        erased.step(&e, Reply::Nearest, tick);
        broken.step(&e, Reply::Nearest, tick);
    }
    assert_eq!(erased.pieces[1].hp, 0);
    assert_eq!(erased.pieces[0].hp, 100);
    assert_eq!(broken.pieces[1].hp, 100);
}

#[test]
fn lift_prevents_an_attack_and_breaks_when_caster_changes_target() {
    let mut b = battle(1, 1);
    b.actors[1].ready = 16;
    weapon(&mut b, 1, 0, 100);
    let c = Context {
        effects: vec![ability(EffectKind::Lift)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[0].hp, 100);
    s.orders(&e, &[1], Some(&[0]));
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[0].hp, 0);
}

#[test]
fn frenzy_may_change_the_nearest_victim_but_not_their_ownership() {
    let mut b = battle(1, 2);
    b.actors[1].ready = 16;
    weapon(&mut b, 1, 0, 30).reload = 16;
    weapon(&mut b, 1, 2, 30).reload = 16;
    let c = Context {
        effects: vec![Effect {
            duration: 16,
            ..ability(EffectKind::Frenzy)
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[0].hp, 100);
    assert_eq!(s.pieces[2].hp, 70);
    assert_eq!(s.side(1), 1);
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[0].hp, 70);
    assert_eq!(s.pieces[2].hp, 70);
}

#[test]
fn observed_arrival_does_not_shorten_reload_and_loose_evidence_is_ignored() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 20).reload = 48;
    let clock = Timing {
        actor: 0,
        target: 1,
        earliest: 16,
        latest: 48,
        delay: 24,
        samples: 2,
        phase: false,
    };
    let c = Context {
        timing: vec![clock],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for reply in [Reply::Nearest, Reply::Focus] {
        let mut s = scene(&e, reply);
        s.step(&e, reply, 0);
        assert_eq!(s.pieces[0].ready, 48);
        assert_eq!(s.pieces[1].hp, 100);
        s.step(&e, reply, 1);
        s.step(&e, reply, 2);
        assert_eq!(s.pieces[1].hp, if reply.adverse() { 100 } else { 80 });
        s.step(&e, reply, 3);
        assert_eq!(s.pieces[0].ready, 96);
        assert_eq!(s.pieces[1].hp, 80);
        assert_eq!(s.events.clocks, 1);
    }
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.stats.calibrated, 1);
    for rejected in [
        Timing {
            samples: 1,
            ..clock
        },
        Timing {
            latest: 64,
            ..clock
        },
        Timing {
            delay: 100,
            ..clock
        },
    ] {
        let c = Context {
            timing: vec![rejected],
            ..Context::default()
        };
        let f = plan(&b, Budget::default(), &c).unwrap();
        assert_eq!(f.stats.calibrated, 0);
    }
    b.actors[0].ready = 16;
    let c = Context {
        timing: vec![Timing {
            phase: true,
            samples: 1,
            ..clock
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[1].hp, 100);
    assert_eq!(s.pieces[0].ready, 64);
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[1].hp, 80);
    assert_eq!(s.events.clocks, 1);
}

#[test]
fn quarry_requires_reachable_public_opportunity_and_can_be_ablated() {
    let mut b = battle(2, 1);
    b.actors[2].speed = 16;
    b.actors[2].mobile = true;
    b.actors[1].pos = Point(8 * SCALE, 10 * SCALE);
    b.actors[1].power = 100;
    b.actors[1].threat = 0;
    b.actors[1].value = 100;
    weapon(&mut b, 2, 0, 30);
    weapon(&mut b, 2, 1, 30);
    let mut c = Context {
        objectives: vec![Objective {
            actor: 1,
            kind: ObjectiveKind::Generator,
        }],
        weights: [0, 1, 0, 0],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    assert_eq!(s.opponent(&e, 2, Reply::Focus, 0), Act::Pursue(1));
    assert_eq!(s.opponent(&e, 2, Reply::Nearest, 0), Act::Pursue(0));
    assert!(plan(&b, Budget::default(), &c).unwrap().stats.quarry > 0);
    c.doctrine = false;
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    assert_eq!(s.opponent(&e, 2, Reply::Focus, 0), Act::Pursue(0));
    assert_eq!(plan(&b, Budget::default(), &c).unwrap().stats.quarry, 0);
    c.doctrine = true;
    b.hits[7] = Hit::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    assert_eq!(s.opponent(&e, 2, Reply::Focus, 0), Act::Pursue(0));
}

#[test]
fn nearby_publicly_same_owner_defender_reacts_only_after_damage() {
    let mut b = battle(1, 2);
    b.actors[2].pos.1 = 12 * SCALE;
    b.actors[2].speed = 16;
    b.actors[2].mobile = true;
    weapon(&mut b, 0, 1, 30);
    weapon(&mut b, 2, 0, 20).range = SCALE;
    let c = Context {
        tracks: vec![
            Track::Own(9),
            contact("A", "factory"),
            contact("A", "guard"),
        ],
        objectives: vec![Objective {
            actor: 1,
            kind: ObjectiveKind::Factory,
        }],
        weights: [0, 0, 1, 0],
        ..Context::default()
    };
    for other in [false, true] {
        let mut ctx = c.clone();
        if other {
            ctx.tracks[2] = contact("B", "guard");
        }
        let e = Evidence::new(&b, &ctx).unwrap();
        let mut s = scene(&e, Reply::Hold);
        let before = s.pieces[2].at;
        s.step(&e, Reply::Hold, 0);
        assert_eq!(s.events.reliefs, 0);
        assert_eq!(s.pieces[2].at, before);
        s.step(&e, Reply::Hold, 1);
        assert_eq!(s.events.reliefs, usize::from(!other));
        assert_eq!(s.pieces[2].at != before, !other);
    }
}

#[test]
fn regroup_leaders_need_mobility_and_auto_acquisition_of_this_target() {
    let mut b = battle(2, MAX_ACTORS - 2);
    let last = MAX_ACTORS - 1;
    for i in [2, 3, 4, 5, last] {
        b.actors[i].mobile = true;
        b.actors[i].speed = 16;
        weapon(&mut b, i, 0, 20).no_auto = i == 4;
    }
    b.actors[2].mobile = false;
    b.actors[3].speed = 0;
    weapon(&mut b, 4, 1, 20);
    let c = Context {
        controls: vec![cc(5, 1)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    assert_eq!(e.leaders[0], bit(last));
    assert_eq!(e.leaders[1], bit(4));
}

#[test]
fn regroup_preserves_whole_cell_ties_and_rechecks_available_leaders() {
    let mut b = battle(1, 2);
    b.actors[1].pos = Point(14 * SCALE, 10 * SCALE);
    for i in 1..=2 {
        b.actors[i].mobile = true;
        b.actors[i].speed = 16;
        weapon(&mut b, i, 0, 20).range = SCALE;
    }
    let c = Context {
        tracks: vec![Track::Own(9), contact("A", "front"), contact("A", "rear")],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Hold);
    let place = |y| Point(10 * SCALE + 1, 10 * SCALE + y);
    // A one-unit horizontal offset makes each radius slightly larger than
    // the indicated whole vertical distance. The pursuer is four cells away.
    for (y, expected) in [
        (3 * SCALE, None),
        (5 * SCALE, None),
        (5 * SCALE + 1, Some(Act::Guard)),
        (3 * SCALE - 1, Some(Act::Move(place(3 * SCALE - 1)))),
    ] {
        s.pieces[2].at = place(y);
        assert_eq!(s.behavior(&e, 1, Reply::Hold), expected, "offset={y}");
    }
    s.held[2] = Some(Held { by: 1, limit: 0 });
    assert_eq!(s.behavior(&e, 1, Reply::Hold), None);
    s.held[2] = None;
    s.hidden = bit(2);
    assert_eq!(s.behavior(&e, 1, Reply::Hold), None);
    s.hidden = 0;
    let order = Act::Move(s.pieces[2].at);
    assert_eq!(s.behavior(&e, 1, Reply::Hold), Some(order));
}

#[test]
fn vanguard_waits_while_rear_moves_but_a_close_engagement_overrides_regroup() {
    let mut b = battle(1, 2);
    b.actors[2].pos.0 = 17 * SCALE;
    for i in 1..=2 {
        b.actors[i].speed = 16;
        b.actors[i].mobile = true;
        weapon(&mut b, i, 0, 20).range = SCALE;
    }
    let c = Context {
        tracks: vec![Track::Own(9), contact("A", "front"), contact("A", "rear")],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Hold);
    s.step(&e, Reply::Hold, 0);
    assert_eq!(s.events.regroups, 2);
    assert_eq!(s.pieces[1].at, b.actors[1].pos);
    assert!(s.pieces[2].at.0 < b.actors[2].pos.0);
    b.actors[0].pos.0 = 12 * SCALE;
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Hold);
    assert_eq!(s.opponent(&e, 1, Reply::Hold, 0), Act::Pursue(0));
    assert_eq!(s.events.regroups, 0);
}

#[test]
fn badly_hurt_mobile_unit_with_stronger_opposition_can_retreat_toward_visible_cover() {
    let mut b = battle(1, 2);
    b.actors[1].mobile = true;
    b.actors[1].speed = 16;
    b.actors[1].hp = 20;
    b.actors[2].pos = Point(17 * SCALE, 11 * SCALE);
    weapon(&mut b, 0, 1, 50);
    weapon(&mut b, 1, 0, 20);
    let c = Context {
        tracks: vec![Track::Own(9), contact("A", "unit"), contact("A", "site")],
        objectives: vec![Objective {
            actor: 2,
            kind: ObjectiveKind::Defense,
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Kite);
    assert_eq!(
        s.opponent(&e, 1, Reply::Kite, 0),
        Act::Move(b.actors[2].pos)
    );
    assert_eq!(s.events.retreats, 1);
    s.pieces[1].hp = 100;
    assert_eq!(s.opponent(&e, 1, Reply::Kite, 0), Act::Pursue(0));
    s.pieces[1].hp = 20;
    s.pieces[0].hp = 10;
    assert_eq!(s.opponent(&e, 1, Reply::Kite, 0), Act::Pursue(0));
}

#[test]
fn drone_ticks_on_host_update_vehicle_keeps_firing_and_infantry_takes_a_bite() {
    let mut b = battle(2, 1);
    b.actors[2].ready = 16;
    weapon(&mut b, 2, 1, 10);
    let row = Effect {
        target: 2,
        delay: 1,
        duration: 0,
        reload: 20,
        damage: 15,
        ..ability(EffectKind::Parasite)
    };
    let c = Context {
        effects: vec![row],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[2].hp, 100);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[2].hp, 85);
    assert_eq!(s.pieces[1].hp, 90);
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[2].hp, 70);
    b.actors[2].hp = 47;
    let c = Context {
        effects: vec![Effect {
            kind: EffectKind::Bite,
            damage: 0,
            ..row
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[2].hp, 0);
    assert_eq!(s.pieces[1].hp, 100);
    assert_eq!(s.hidden, 0);
    assert!(s.affected[2].is_none());
}

#[test]
fn grapple_culls_before_an_impact_and_freezes_the_host_between_hits() {
    for (elite, hp, after_first, after_second) in [
        (false, 25, 0, 0),
        (false, 26, 11, 0),
        (false, 80, 65, 50),
        (true, 50, 0, 0),
        (true, 51, 11, 0),
        (true, 100, 60, 20),
    ] {
        let mut b = battle(2, 1);
        b.actors[2].hp = hp;
        b.actors[2].ready = 16;
        weapon(&mut b, 2, 1, 20);
        let row = Effect {
            target: 2,
            delay: 70,
            duration: 0,
            reload: 40,
            damage: if elite { 40 } else { 15 },
            ..ability(EffectKind::Grapple { elite })
        };
        let c = Context {
            effects: vec![row],
            ..Context::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        for t in 0..=4 {
            s.step(&e, Reply::Nearest, t);
        }
        assert_eq!(s.pieces[2].hp, hp);
        assert_eq!(s.pieces[1].hp, 100);
        s.step(&e, Reply::Nearest, 5);
        s.step(&e, Reply::Nearest, 6);
        assert_eq!(s.pieces[2].hp, after_first);
        s.step(&e, Reply::Nearest, 7);
        assert_eq!(s.pieces[2].hp, after_second);
        assert_eq!(s.pieces[1].hp, 100);
    }
}

#[test]
fn secondary_only_without_a_grapple_edge_is_ordinary_combat() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 25);
    weapon(&mut b, 1, 0, 20);
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[1].hp, 75);
    assert_eq!(s.pieces[0].hp, 80);
    assert_eq!(s.events.effects, 0);
}

#[test]
fn temporal_work_is_shared_blocks_guns_and_survives_one_caster_leaving() {
    let mut b = battle(3, 1);
    b.actors[3].hp = 30;
    b.actors[2].ready = 16;
    weapon(&mut b, 2, 3, 200);
    let row = Effect {
        target: 3,
        delay: 0,
        duration: 0,
        damage: 20,
        ..ability(EffectKind::Erase)
    };
    let c = Context {
        effects: vec![row, Effect { actor: 1, ..row }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.warps[3].emitters, bit(0) | bit(1));
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.warps[3].remaining, 360);
    assert_eq!(s.pieces[3].hp, 30);
    assert_eq!(s.pieces[2].ready, 16);
    let mut single = s.clone();
    let mut stopped = s.clone();
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[3].hp, 0);
    single.orders(&e, &[1, 0, 0], Some(&[0, 0, 0]));
    single.step(&e, Reply::Nearest, 2);
    assert_eq!(single.warps[3].remaining, 40);
    assert_eq!(single.pieces[3].hp, 30);
    single.step(&e, Reply::Nearest, 3);
    assert_eq!(single.pieces[3].hp, 0);
    stopped.orders(&e, &[1, 1, 0], Some(&[0, 0, 0]));
    stopped.step(&e, Reply::Nearest, 2);
    assert_eq!(stopped.warped, 0);
    assert_eq!(stopped.warps[3].remaining, 0);
    assert_eq!(stopped.pieces[3].hp, 0);
    assert!(stopped.pieces[2].ready > 32);
}

#[test]
fn raised_unit_ignores_ground_fire_and_uses_only_an_explicit_air_profile() {
    let mut b = battle(3, 1);
    b.actors[1].ready = 16;
    b.actors[2].ready = 16;
    weapon(&mut b, 1, 3, 100);
    let lift = Effect {
        target: 3,
        ..ability(EffectKind::Lift)
    };
    let air = Hit {
        damage: 25,
        reload: 32,
        range: 6 * SCALE,
        ..Hit::default()
    };
    let c = Context {
        effects: vec![lift],
        lift_hits: vec![(2, 3, air)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.aloft, bit(3));
    assert_eq!(s.pieces[3].hp, 75);
    assert_eq!(s.pieces[1].ready, 16);
    assert_eq!(s.pieces[2].ready, 48);
    s.orders(&e, &[1, 0, 0], Some(&[0, 0, 0]));
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.aloft, 0);
    assert_eq!(s.pieces[3].hp, 0);
}

#[test]
fn blocked_charge_waits_or_tries_a_flank_without_shooting_through_traffic() {
    let mut b = battle(1, 2);
    b.actors[2].speed = 64;
    b.actors[2].mobile = true;
    let h = weapon(&mut b, 2, 0, 50);
    h.range = SCALE;
    h.locked = true;
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    for r in [Reply::Nearest, Reply::Focus] {
        let mut s = scene(&e, r);
        s.step(&e, r, 0);
        assert_eq!(s.pieces[0].hp, 100);
        assert_eq!(s.pieces[2].at.0, b.actors[2].pos.0);
        assert_eq!(s.pieces[2].at.1 != b.actors[2].pos.1, r.adverse());
    }
    let c = Context {
        flying: vec![1],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[0].hp, 50);
    assert!(s.pieces[2].at.0 < b.actors[2].pos.0);
}

#[test]
fn known_blocked_approach_cannot_be_walked_but_does_not_forbid_an_in_range_shot() {
    let mut b = battle(1, 1);
    b.actors[1].speed = 64;
    b.actors[1].mobile = true;
    let c = Context {
        blocked: vec![(1, 0)],
        ..Context::default()
    };
    for range in [SCALE, 4 * SCALE] {
        weapon(&mut b, 1, 0, 30).range = range;
        let e = Evidence::new(&b, &c).unwrap();
        for r in [Reply::Nearest, Reply::Focus, Reply::Kite] {
            let mut s = scene(&e, r);
            s.step(&e, r, 0);
            assert_eq!(s.pieces[0].hp, if range == SCALE { 100 } else { 70 });
            assert_eq!(s.pieces[1].at, b.actors[1].pos);
        }
    }
}

#[test]
fn a_pursuer_can_retain_a_lock_instead_of_obligingly_hitting_the_relief() {
    let mut b = battle(2, 1);
    b.actors[1].pos = Point(9 * SCALE, 11 * SCALE);
    b.actors[2].mobile = true;
    b.actors[2].speed = 25;
    b.actors[2].ready = 16;
    b.menus[0]
        .legal
        .push(Act::Move(Point(8 * SCALE, 10 * SCALE)));
    b.menus[1]
        .legal
        .push(Act::Move(Point(11 * SCALE, 11 * SCALE)));
    let c = Context::default();
    for locked in [false, true] {
        for i in 0..2 {
            let h = weapon(&mut b, 2, i, 50);
            h.range = 3 * SCALE;
            h.locked = locked;
        }
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        s.orders(&e, &[2, 2], None);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.pieces[2].order, Act::Pursue(0));
        s.step(&e, Reply::Nearest, 1);
        assert_eq!(s.pieces[1].hp, if locked { 100 } else { 50 });
        assert_eq!(s.pieces[2].order, Act::Pursue(if locked { 0 } else { 1 }));
    }
}

#[test]
fn a_nearer_stationary_only_target_cannot_mask_a_valid_moving_shot() {
    let mut b = battle(1, 2);
    b.menus[0]
        .legal
        .push(Act::Move(Point(8 * SCALE, 10 * SCALE)));
    weapon(&mut b, 0, 1, 100);
    weapon(&mut b, 0, 2, 50).moving = true;
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.orders(&e, &[3], None);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[1].hp, 100);
    assert_eq!(s.pieces[2].hp, 50);
}

#[test]
fn acquisition_uncertainty_never_removes_immediate_fire_or_overrides_a_known_timer() {
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 50);
    let c = Context {
        acquisition: vec![(1, 32)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Hold, Reply::Focus, Reply::Kite] {
        let mut s = scene(&e, m);
        s.step(&e, m, 0);
        assert_eq!(s.pieces[0].hp, if m.adverse() { 50 } else { 100 });
        s.step(&e, m, 1);
        s.step(&e, m, 2);
        assert_eq!(s.pieces[0].hp, 50);
    }
    b.actors[1].ready = 16;
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus] {
        let s = scene(&e, m);
        assert_eq!(s.pieces[1].ready, 16);
    }
    for bad in [(1, 49), (1, -1), (0, 16), (2, 16)] {
        let invalid = Context {
            acquisition: vec![bad],
            ..Context::default()
        };
        assert!(Evidence::new(&b, &invalid).is_err());
    }
}

#[test]
fn uncertain_turning_can_delay_a_moving_shot_but_not_an_explicit_stationary_shot() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 50).moving = true;
    b.menus[0]
        .legal
        .push(Act::Move(Point(8 * SCALE, 10 * SCALE)));
    let c = Context {
        turning: vec![0],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus] {
        let mut s = scene(&e, m);
        let mut stationary = s.clone();
        s.orders(&e, &[2], None);
        s.step(&e, m, 0);
        stationary.step(&e, m, 0);
        assert_eq!(stationary.pieces[1].hp, 50);
        assert_eq!(s.pieces[1].hp, if m.adverse() { 100 } else { 50 });
        s.step(&e, m, 1);
        assert_eq!(s.pieces[1].hp, 50);
    }
}

#[test]
fn airborne_hypothesis_survives_breakoff_shooter_death_and_target_reordering() {
    let mut b = battle(2, 1);
    b.actors[1].pos = Point(9 * SCALE, 11 * SCALE);
    b.menus[0]
        .legal
        .push(Act::Move(Point(3 * SCALE, 10 * SCALE)));
    weapon(&mut b, 2, 0, 75).range = 2 * SCALE;
    weapon(&mut b, 2, 1, 75).range = 2 * SCALE;
    weapon(&mut b, 1, 2, 100);
    let c = Context {
        incoming: vec![(2, 0, 19)],
        flight: vec![(2, 0, 24)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus, Reply::Hold, Reply::Kite] {
        let mut s = scene(&e, m);
        s.orders(&e, &[2, 0], None);
        assert_eq!(s.events.incoming, usize::from(m.adverse()));
        s.step(&e, m, 0);
        assert_eq!(s.pieces[2].hp, 0);
        assert!(s.pieces[0].at.0 < b.actors[0].pos.0);
        assert_eq!(s.pieces[0].hp, 100);
        s.orders(&e, &[1, 1], None);
        s.step(&e, m, 1);
        assert_eq!(s.pieces[0].hp, 100);
        s.step(&e, m, 2);
        assert_eq!(s.pieces[0].hp, if m.adverse() { 25 } else { 100 });
        assert_eq!(s.pieces[1].hp, 100);
        assert!(s.pending.is_empty());
    }
    assert_eq!(plan(&b, Budget::default(), &c).unwrap().stats.incoming, 1);
}

#[test]
fn in_flight_is_one_spent_round_and_never_reduces_a_known_cooldown() {
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 35).reload = 65;
    let c = Context {
        flight: vec![(1, 0, 18)],
        incoming: vec![(1, 0, 6)],
        ..Context::default()
    };
    for known in [0, 80] {
        b.actors[1].ready = known;
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Focus);
        assert_eq!(s.pieces[1].ready, if known == 0 { 53 } else { known });
        for tick in 0..4 {
            s.step(&e, Reply::Focus, tick);
        }
        assert_eq!(s.pieces[0].hp, 65);
        assert_eq!(s.events.delayed, 0);
    }
}

#[test]
fn only_strictly_earlier_impact_can_preempt_the_reply() {
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 100);
    weapon(&mut b, 0, 1, 100);
    b.actors[0].ready = 16;
    for due in [15, 16, 17] {
        let c = Context {
            flight: vec![(1, 0, due)],
            ..Context::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Focus);
        s.step(&e, Reply::Focus, 0);
        assert_eq!(s.pieces[0].hp, 100);
        assert_eq!(s.pieces[1].ready, 200);
        assert_eq!(s.events.delayed, 1);
        s.step(&e, Reply::Focus, 1);
        assert_eq!(s.pieces[1].hp, if due < 16 { 100 } else { 0 });
        s.step(&e, Reply::Focus, 2);
        assert_eq!(s.pieces[0].hp, 0);
        assert_eq!(s.events.delayed, 1);
    }
}

#[test]
fn splash_follows_the_delayed_impact_once_and_not_the_initial_shot() {
    let mut b = battle(1, 2);
    let h = weapon(&mut b, 0, 1, 80);
    h.splash = 2 * SCALE;
    h.edge = 50;
    weapon(&mut b, 0, 2, 60);
    let c = Context {
        flight: vec![(0, 1, 17)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    for tick in 0..4 {
        s.step(&e, Reply::Focus, tick);
        assert_eq!(s.pieces[1].hp, if tick < 2 { 100 } else { 20 });
        assert_eq!(s.pieces[2].hp, if tick < 2 { 100 } else { 55 });
    }
}

#[test]
fn flight_at_approach_range_starts_at_launch_and_not_at_order_time() {
    let mut b = battle(1, 1);
    let h = weapon(&mut b, 0, 1, 50);
    h.range = 2 * SCALE;
    h.locked = true;
    let c = Context {
        flight: vec![(0, 1, 18)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    s.step(&e, Reply::Nearest, 0);
    assert_eq!(s.pieces[0].ready, 208);
    assert_eq!(s.pending[0].due, 8 + 12);
    s.step(&e, Reply::Nearest, 1);
    assert_eq!(s.pieces[1].hp, 100);
    s.step(&e, Reply::Nearest, 2);
    assert_eq!(s.pieces[1].hp, 50);
}

#[test]
fn first_move_cannot_guarantee_a_free_projectile_or_double_count_a_clock() {
    let mut b = battle(1, 1);
    let h = weapon(&mut b, 0, 1, 50);
    h.moving = true;
    h.range = 3 * SCALE;
    b.menus[0]
        .legal
        .push(Act::Move(Point(7 * SCALE, 10 * SCALE)));
    let c = Context {
        flight: vec![(0, 1, 17)],
        timing: vec![Timing {
            actor: 0,
            target: 1,
            earliest: 8,
            latest: 24,
            delay: 16,
            samples: 3,
            phase: false,
        }],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for m in [Reply::Nearest, Reply::Focus] {
        let mut stationary = scene(&e, m);
        stationary.step(&e, m, 0);
        assert_eq!(stationary.pending[0].due, if m.adverse() { 24 } else { 16 });
        assert_eq!(stationary.events.clocks, 1);
        let mut moving = scene(&e, m);
        moving.orders(&e, &[2], None);
        moving.step(&e, m, 0);
        assert_eq!(moving.events.clocks, 0);
        assert_eq!(moving.pending.len(), usize::from(!m.adverse()));
    }
}

#[test]
fn malformed_flight_records_do_not_claim_arbitrary_damage() {
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 30);
    for rows in [
        vec![(1, 0, 0)],
        vec![(1, 0, 49)],
        vec![(0, 1, 1)],
        vec![(2, 0, 1)],
        vec![(1, 0, 2), (1, 0, 3)],
    ] {
        let c = Context {
            incoming: rows,
            ..Context::default()
        };
        assert!(Evidence::new(&b, &c).is_err());
    }
    for rows in [
        vec![(1, 0, 0)],
        vec![(1, 0, 129)],
        vec![(0, 0, 1)],
        vec![(1, 0, 1), (1, 0, 3)],
    ] {
        let c = Context {
            flight: rows,
            ..Context::default()
        };
        assert!(Evidence::new(&b, &c).is_err());
    }
    weapon(&mut b, 1, 0, 30).suicide = true;
    let c = Context {
        flight: vec![(1, 0, 18)],
        incoming: vec![(1, 0, 6)],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    assert!(e.incoming.is_empty());
    assert_eq!(e.flight(1, 0, 128), 0);
}

#[test]
fn final_interval_counts_only_impacts_arriving_inside_the_horizon() {
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 100);
    b.actors[1].ready = 112;
    for flight in [15, 16, 49] {
        let c = Context {
            flight: vec![(1, 0, flight)],
            ..Context::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        for tick in 0..8 {
            s.step(&e, Reply::Nearest, tick);
        }
        assert_eq!(s.pieces[0].hp, 100);
        s.finish(&e);
        assert_eq!(s.pieces[0].hp, if flight == 15 { 0 } else { 100 });
        assert_eq!(s.brink(&e) > 0, flight == 16);
    }
}

#[test]
fn approach_storage_is_reused_without_replaying_a_previous_branch() {
    let mut b = battle(1, 1);
    let h = weapon(&mut b, 0, 1, 25);
    h.range = 2 * SCALE;
    h.locked = true;
    let c = Context::default();
    let e = Evidence::new(&b, &c).unwrap();
    let mut scratch = Approaches::default();
    for (model, slot, hp) in [
        (Reply::Nearest, 0, 75),
        (Reply::Hold, 1, 100),
        (Reply::Focus, 0, 75),
    ] {
        let mut s = Sim::new(&e, model);
        s.orders(&e, &[slot], None);
        s.step_with(&e, model, 0, &mut scratch);
        assert_eq!(s.pieces[1].hp, hp, "{model:?} slot={slot}");
        let capacity = scratch.0.capacity();
        assert!(capacity >= 1);
        s.step_with(&e, model, 1, &mut scratch);
        assert_eq!(s.pieces[1].hp, hp, "{model:?} reload");
        assert_eq!(scratch.0.capacity(), capacity);
    }
}

#[test]
fn an_earlier_shot_preempts_approach_independently_of_actor_index() {
    for closer in [0, 1] {
        let mut b = battle(1, 1);
        let shooter = 1 - closer;
        b.actors[closer].mobile = true;
        b.actors[closer].speed = 32;
        let h = weapon(&mut b, closer, shooter, 25);
        h.range = 2 * SCALE;
        h.locked = true;
        weapon(&mut b, shooter, closer, 100);
        let c = Context {
            flight: vec![(shooter, closer, 4)],
            ..Context::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.pieces[shooter].hp, 100, "approach by actor {closer}");
        s.step(&e, Reply::Nearest, 1);
        assert_eq!(s.pieces[closer].hp, 0);
    }
}

#[test]
fn a_preexisting_projectile_can_preempt_a_late_entry_and_cannot_be_screened() {
    let mut b = battle(2, 1);
    b.actors[1].pos.1 += 3 * SCALE;
    let h = weapon(&mut b, 0, 2, 25);
    h.range = 2 * SCALE;
    h.locked = true;
    weapon(&mut b, 2, 0, 100);
    let c = Context {
        incoming: vec![(2, 0, 4)],
        squads: vec![1, 1, 0],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Focus);
    s.step(&e, Reply::Focus, 0);
    assert_eq!(s.pieces[2].hp, 100);
    s.step(&e, Reply::Focus, 1);
    assert_eq!(s.pieces[0].hp, 0);
    assert_eq!(s.exchange.attacked[0][0], bit(2));
    assert_eq!(s.exchange.attacked[0][1], 0);
}

#[test]
fn a_blocked_first_order_does_not_count_as_a_handoff_participant() {
    let mut b = battle(2, 1);
    b.actors[1].pos = Point(9 * SCALE, 10 * SCALE);
    b.menus[0]
        .legal
        .push(Act::Move(Point(7 * SCALE, 10 * SCALE)));
    weapon(&mut b, 1, 2, 30);
    let c = Context {
        squads: vec![4, 4, 0],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Hold);
    s.orders(&e, &[2, 0], None);
    s.step(&e, Reply::Hold, 0);
    assert_eq!(s.pieces[0].at, b.actors[0].pos);
    assert_eq!(s.exchange.engaged, bit(1));
}

#[test]
fn suicide_has_only_death_blast_even_when_the_nominal_hit_is_large_or_zero() {
    for nominal in [1000, 0] {
        for blast in [0, 40] {
            let mut b = battle(1, 1);
            let h = weapon(&mut b, 0, 1, nominal);
            h.suicide = true;
            h.splash = 8 * SCALE;
            h.burst = 5;
            h.no_auto = true;
            b.blasts[1] = Blast {
                damage: blast,
                radius: 4 * SCALE,
                edge: 100,
            };
            let c = Context {
                flight: vec![(0, 1, 11)],
                ..Context::default()
            };
            let e = Evidence::new(&b, &c).unwrap();
            let mut s = scene(&e, Reply::Nearest);
            s.step(&e, Reply::Nearest, 0);
            assert_eq!(s.pieces[0].hp, 0, "nominal {nominal} blast {blast}");
            assert_eq!(
                s.pieces[1].hp,
                100 - blast,
                "nominal {nominal} blast {blast}"
            );
            assert_eq!(s.pieces[0].ready, 0);
            assert_eq!(s.events.delayed, 0);
            assert!(s.pending.is_empty());
            let expected = i64::from(blast) * 500 - (500 * 130 + 30 * 8);
            assert_eq!(crate::evaluate(&b, &[Act::Pursue(1)]).unwrap(), expected);
            let f = plan(
                &b,
                Budget {
                    nodes: 1,
                    ..Budget::default()
                },
                &c,
            )
            .unwrap();
            assert_eq!(f.decision.score, Some(expected));
        }
    }
}

#[test]
fn a_suicide_approach_uses_the_trigger_position_and_respects_the_blast_radius() {
    for radius in [SCALE, 2 * SCALE] {
        let mut b = battle(1, 1);
        let h = weapon(&mut b, 0, 1, 900);
        h.suicide = true;
        h.locked = true;
        h.range = 2 * SCALE;
        b.blasts[1] = Blast {
            damage: 40,
            radius,
            edge: 100,
        };
        let c = Context::default();
        let expected = if radius == SCALE { -65240 } else { -45240 };
        assert_eq!(crate::evaluate(&b, &[Act::Pursue(1)]).unwrap(), expected);
        let f = plan(
            &b,
            Budget {
                nodes: 1,
                ..Budget::default()
            },
            &c,
        )
        .unwrap();
        assert_eq!(f.decision.score, Some(expected));
    }
}

fn parasite_shot(raw: i32, sonic: bool) -> (crate::Battle, Context) {
    let mut b = battle(2, 1);
    b.actors[1].ready = 16;
    b.actors[2].hp = 60;
    weapon(&mut b, 1, 2, 40);
    let c = Context {
        effects: vec![Effect {
            target: 2,
            delay: 1,
            duration: 0,
            damage: 20,
            reload: 40,
            ..ability(EffectKind::Parasite)
        }],
        suppression: vec![(0, 5)],
        receivers: vec![crate::planning::Receiver {
            actor: 1,
            target: 2,
            raw,
            sonic,
        }],
        ..Context::default()
    };
    (b, c)
}

#[test]
fn drone_dies_with_a_host_only_during_third_party_suppression() {
    for (raw, sonic, armed) in [
        (6, false, true),
        (5, false, false),
        (4, false, false),
        (90, true, false),
    ] {
        for travel in [0, 17] {
            let (mut b, mut c) = parasite_shot(raw, sonic);
            if travel != 0 {
                b.actors[1].ready = 0;
                c.flight.push((1, 2, travel));
            }
            let e = Evidence::new(&b, &c).unwrap();
            let mut s = scene(&e, Reply::Nearest);
            s.step(&e, Reply::Nearest, 0);
            assert_eq!(s.hidden, bit(0));
            s.step(&e, Reply::Nearest, 1);
            if travel > 0 {
                assert_eq!(s.pieces[2].hp, 40);
                s.step(&e, Reply::Nearest, 2);
            }
            assert_eq!(s.pieces[2].hp, 0);
            assert_eq!(s.pieces[0].hp == 0, armed, "{raw} {travel} {sonic}");
            assert_eq!(s.hidden, 0);
            assert_eq!(s.events.suppressions, usize::from(armed));
            assert_eq!(s.events.suppressed_losses, usize::from(armed));
        }
    }
}

#[test]
fn suppression_uses_raw_receiver_damage_and_expires_at_the_actual_bite_frame() {
    // First bite at frame 1, third-party hit at 16, next bite at 41.
    // With threshold 5, a raw hit of 15 expires exactly at frame 41.
    for (raw, sonic, killed) in [(16, false, true), (15, false, false), (85, true, false)] {
        let (mut b, c) = parasite_shot(raw, sonic);
        b.hits[5].damage = 20;
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        for tick in 0..=3 {
            s.step(&e, Reply::Nearest, tick);
        }
        assert_eq!(s.pieces[2].hp, if sonic { 20 } else { 0 });
        assert_eq!(s.pieces[0].hp == 0, killed, "{raw} {sonic}");
        assert_eq!(s.hidden, 0);
        assert_eq!(s.events.suppressed_losses, usize::from(killed));
    }
}

#[test]
fn reject_duplicate_or_out_of_range_suppression_evidence() {
    let (b, c) = parasite_shot(6, false);
    for case in 0..6 {
        let mut altered = c.clone();
        match case {
            0 => altered.suppression.push((0, 0)),
            1 => altered.suppression[0].0 = 1,
            2 => altered.suppression[0].1 = -1,
            3 => altered.receivers.push(c.receivers[0]),
            4 => altered.receivers[0].raw = i32::MAX,
            _ => altered.receivers[0].target = usize::MAX,
        }
        assert!(Evidence::new(&b, &altered).is_err());
    }
}

fn turn_scene(heading: Option<Point>, rot: i32) -> (crate::Battle, Context) {
    let mut b = battle(1, 1);
    b.actors[0].speed = 16;
    b.menus[0]
        .legal
        .push(Act::Move(Point(14 * SCALE, 10 * SCALE)));
    b.menus[0]
        .legal
        .push(Act::Move(Point(6 * SCALE, 10 * SCALE)));
    let c = Context {
        drives: vec![crate::planning::Drive {
            actor: 0,
            rot,
            from: heading,
            earliest: 0,
            latest: 0,
        }],
        ..Context::default()
    };
    (b, c)
}
#[test]
fn hull_turns_consume_movement_and_carry_to_the_next_decision() {
    for (from, rot, reply, moved) in [
        (Some(Point(9 * SCALE, 10 * SCALE)), 5, Reply::Nearest, 16),
        (Some(Point(11 * SCALE, 10 * SCALE)), 5, Reply::Nearest, 0),
        (Some(Point(10 * SCALE, 9 * SCALE)), 5, Reply::Nearest, 4),
        (Some(Point(10 * SCALE, 11 * SCALE)), 5, Reply::Nearest, 4),
        (Some(Point(10 * SCALE, 11 * SCALE)), 0, Reply::Nearest, 16),
        (None, 5, Reply::Nearest, 16),
        (None, 5, Reply::Focus, 4),
    ] {
        let (b, c) = turn_scene(from, rot);
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, reply);
        s.orders(&e, &[2], None);
        s.step(&e, reply, 0);
        assert_eq!(s.pieces[0].at.0, 10 * SCALE + 16 * moved);
        if moved == 0 {
            s.step(&e, reply, 1);
            // 128 / 5 = 25 frames for a complete reversal.
            assert_eq!(s.pieces[0].at.0, 10 * SCALE + 7 * 16);
        }
    }
}
#[test]
fn a_reversal_cannot_teleport_into_a_locked_approach_shot() {
    for rot in [0, 5] {
        let (mut b, c) = turn_scene(Some(Point(11 * SCALE, 10 * SCALE)), rot);
        let h = weapon(&mut b, 0, 1, 40);
        h.range = 3 * SCALE - 64;
        h.locked = true;
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.pieces[1].hp, if rot == 0 { 60 } else { 100 });
        s.step(&e, Reply::Nearest, 1);
        assert_eq!(s.pieces[1].hp, 60);
    }
}

#[test]
fn initial_passive_scan_does_not_delay_an_explicit_attack() {
    for (slot, model, earliest, latest, tick) in [
        (0, Reply::Focus, 29, 29, 0),
        (1, Reply::Nearest, 29, 29, 2),
        (2, Reply::Nearest, 29, 29, 2),
        (2, Reply::Nearest, 0, 29, 0),
        (2, Reply::Focus, 0, 29, 2),
    ] {
        let (mut b, mut c) = turn_scene(None, 0);
        b.actors[0].speed = 6;
        c.drives[0].earliest = earliest;
        c.drives[0].latest = latest;
        weapon(&mut b, 0, 1, 50).moving = true;
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, model);
        s.orders(&e, &[slot], None);
        for k in 0..=tick {
            s.step(&e, model, k);
            assert_eq!(
                s.pieces[1].hp,
                if k < tick { 100 } else { 50 },
                "{slot} {model:?}"
            );
        }
    }
}
#[test]
fn drive_clocks_reject_invalid_indices_delays_and_implausible_spatial_jumps() {
    for case in 0..6 {
        let (b, mut c) = turn_scene(None, 5);
        match case {
            0 => c.drives[0].actor = usize::MAX,
            1 => c.drives[0].rot = -5,
            2 => c.drives[0].earliest = 1,
            3 => c.drives[0].latest = 49,
            4 => c.drives[0].from = Some(Point(i32::MAX, 7)),
            _ => c.drives.push(c.drives[0]),
        }
        assert!(Evidence::new(&b, &c).is_err());
    }
}

#[test]
fn calibrated_locks_reload_and_new_shots_are_mutually_exclusive_hypotheses() {
    use crate::planning::Cadence;
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 20).reload = 60;
    weapon(&mut b, 0, 1, 30).reload = 60;
    let mut c = Context {
        flight: vec![(1, 0, 22)],
        cadence: vec![
            Cadence::Ordered {
                actor: 0,
                ready: 28,
            },
            Cadence::Aiming {
                actor: 1,
                target: 0,
                remaining: 7,
                ready: 45,
            },
        ],
        ..Context::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for reply in [Reply::Focus, Reply::Nearest, Reply::Hold, Reply::Kite] {
        let mut s = scene(&e, reply);
        assert_eq!(s.pending.len(), usize::from(reply == Reply::Focus));
        assert_eq!(
            s.events.incoming, 0,
            "geometry never confirms a visible projectile"
        );
        s.step(&e, reply, 0);
        s.step(&e, reply, 1);
        assert_eq!(s.pieces[0].hp, if reply == Reply::Focus { 80 } else { 100 });
        assert_eq!(s.pieces[1].hp, if reply.adverse() { 100 } else { 70 });
        s.step(&e, reply, 2);
        assert_eq!(s.pieces[0].hp, 80, "a salvo is not counted twice");
    }
    c.cadence[1] = Cadence::Damage {
        actor: 1,
        target: 0,
        ready: 32,
    };
    let e = Evidence::new(&b, &c).unwrap();
    for reply in [Reply::Focus, Reply::Nearest, Reply::Hold, Reply::Kite] {
        let mut s = scene(&e, reply);
        assert_eq!(s.pieces[1].ready, if reply.adverse() { 0 } else { 32 });
        s.step(&e, reply, 0);
        s.step(&e, reply, 1);
        s.step(&e, reply, 2);
        assert_eq!(s.pieces[0].hp, if reply.adverse() { 80 } else { 100 });
    }
}

#[test]
fn reject_a_geometry_guess_that_duplicates_public_flight_or_exceeds_the_reload() {
    use crate::planning::Cadence;
    let mut b = battle(1, 1);
    weapon(&mut b, 1, 0, 20).reload = 60;
    let row = Cadence::Aiming {
        actor: 1,
        target: 0,
        remaining: 7,
        ready: 45,
    };
    for case in 0..6 {
        let mut c = Context {
            flight: vec![(1, 0, 22)],
            cadence: vec![row],
            ..Context::default()
        };
        match case {
            0 => c.incoming.push((1, 0, 9)),
            1 => c.flight.clear(),
            2 => c.cadence.push(row),
            3 => {
                c.cadence[0] = Cadence::Damage {
                    actor: 1,
                    target: 0,
                    ready: 61,
                }
            }
            4 => c.cadence[0] = Cadence::Ordered { actor: 1, ready: 2 },
            _ => {
                c.cadence[0] = Cadence::Aiming {
                    actor: 1,
                    target: 0,
                    remaining: 45,
                    ready: 12,
                }
            }
        }
        assert!(Evidence::new(&b, &c).is_err(), "{case}");
    }
}

#[test]
fn dispersed_units_are_not_extra_hit_points_for_a_single_prism_target() {
    use crate::planning::{Fan, Fragments};
    let mut b = battle(1, 5);
    for j in 1..6 {
        weapon(&mut b, 0, j, 40);
    }
    let p = Fragments {
        actor: 0,
        trigger: 0b111110,
        first: Fan {
            count: 2,
            rings: 2,
            damage: vec![0, 30, 30, 30, 30, 30],
        },
        second: None,
    };
    for (case, ids) in [
        ("line", vec![2, 3]),
        ("duplicate", vec![2]),
        ("immune", vec![3]),
        ("outside", vec![]),
        ("air", vec![3]),
        ("ineligible", vec![]),
    ] {
        let mut b = b.clone();
        let mut p = p.clone();
        match case {
            "duplicate" => b.actors[3].pos = b.actors[2].pos,
            "immune" => p.first.damage[2] = 0,
            "outside" => {
                for j in 2..6 {
                    b.actors[j].pos.1 += 4 * SCALE
                }
            }
            "ineligible" => p.trigger &= !(1 << 1),
            _ => (),
        }
        let c = Context {
            fragments: vec![p],
            flying: if case == "air" { vec![2] } else { vec![] },
            ..Default::default()
        };
        let e = Evidence::new(&b, &c).unwrap();
        let mut s = scene(&e, Reply::Nearest);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.pieces[1].hp, 60, "{case}");
        assert_eq!(s.events.fragments, ids.len(), "{case}");
        for j in 2..6 {
            assert_eq!(
                s.pieces[j].hp,
                if ids.contains(&j) { 70 } else { 100 },
                "{case} {j}"
            );
        }
    }
}

#[test]
fn fragment_positions_are_sampled_at_impact_and_bounded_to_two_generations() {
    use crate::planning::{Fan, Fragments};
    let mut b = battle(1, 4);
    for j in 1..5 {
        weapon(&mut b, 0, j, 40);
    }
    let f = Fragments {
        actor: 0,
        trigger: 0b11110,
        first: Fan {
            count: 1,
            rings: 1,
            damage: vec![0, 50, 50, 50, 50],
        },
        second: Some(Fan {
            count: 1,
            rings: 1,
            damage: vec![0, 30, 30, 30, 30],
        }),
    };
    let c = Context {
        fragments: vec![f.clone()],
        flight: vec![(0, 1, 16)],
        ..Default::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    for moved in [false, true] {
        let mut s = scene(&e, Reply::Nearest);
        s.step(&e, Reply::Nearest, 0);
        assert_eq!(s.events.fragments, 0);
        if moved {
            s.pieces[2].at.1 += 3 * SCALE;
        }
        s.step(&e, Reply::Nearest, 1);
        assert_eq!(s.pieces[1].hp, 60);
        assert_eq!(s.pieces[2].hp, if moved { 100 } else { 50 });
        assert_eq!(s.pieces[3].hp, if moved { 100 } else { 70 });
        assert_eq!(s.pieces[4].hp, 100);
        assert_eq!(s.events.fragments, if moved { 0 } else { 2 });
    }
    for case in 0..6 {
        let mut c = c.clone();
        match case {
            0 => c.fragments.push(f.clone()),
            1 => c.fragments[0].trigger |= 1,
            2 => c.fragments[0].actor = usize::MAX,
            3 => c.fragments[0].second.as_mut().unwrap().rings = 0,
            4 => c.fragments[0].first.count = 9,
            _ => c.fragments[0].first.damage.clear(),
        }
        assert!(matches!(Evidence::new(&b, &c), Err("fragment rows")));
    }
}

#[test]
fn burst_intervals_preserve_each_flight_and_the_post_burst_reload() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 10).burst = 5;
    let c = Context {
        burst_delays: vec![(0, [2, 11, 5, 6])],
        ..Default::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut s = scene(&e, Reply::Nearest);
    let mut loss = [0; MAX_ACTORS];
    let mut attackers = [0; MAX_ACTORS];
    let fire = |at| Volley {
        actor: 0,
        target: 1,
        at,
        flight: 12,
        wait: 0,
    };
    s.emit(&e, Reply::Nearest, 0, fire(0), &mut loss, &mut attackers);
    assert_eq!(s.pieces[0].ready, 2);
    assert_eq!(s.pending_loss(1, 11), 0);
    assert_eq!(s.pending_loss(1, 12), 10);
    s.emit(&e, Reply::Nearest, 16, fire(16), &mut loss, &mut attackers);
    assert_eq!(s.pieces[0].ready, 18);
    assert_eq!(loss[1], 10); // the second round arrived at frame 14
    assert_eq!(s.pending_loss(1, 24), 10); // first still pending until arrivals() runs
    assert_eq!(s.pending_loss(1, 25), 20);
    s.emit(&e, Reply::Nearest, 32, fire(32), &mut loss, &mut attackers);
    assert_eq!(s.pieces[0].ready, 224);
    assert_eq!(loss[1], 20);
    assert_eq!(s.pending_loss(1, 35), 20);
    assert_eq!(s.pending_loss(1, 36), 30);
    assert_eq!(s.pieces[0].burst, 0);
}

#[test]
fn stock_burst_midpoint_zero_interval_and_malformed_overrides_are_bounded() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 10).burst = 7;
    let c = Context {
        burst_delays: vec![(0, [0, -1, 1, 2])],
        ..Default::default()
    };
    let e = Evidence::new(&b, &c).unwrap();
    let mut p = Piece::default();
    let mut times = Vec::new();
    sequence(&mut p, b.hit(0, 1), 15, e.burst_delays[0], |n| {
        times.push(n)
    });
    assert_eq!(times, [0, 1, 5, 6, 8, 12]);
    assert_eq!(p.ready, 16);
    for burst_delays in [
        vec![(0, [-2; 4])],
        vec![(0, [100001; 4])],
        vec![(2, [4; 4])],
        vec![(0, [1; 4]), (0, [3; 4])],
    ] {
        let cfg = Context {
            burst_delays,
            ..Default::default()
        };
        assert!(Evidence::new(&b, &cfg).is_err());
    }
}
