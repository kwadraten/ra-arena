use super::*;
fn basic() -> Side {
    Side {
        hp: 120,
        speed: 12,
        hit: Hit {
            damage: 40,
            range: SCALE * 5,
            reload: 32,
            ..Hit::default()
        },
        ..Side::default()
    }
}
fn fixed() -> Side {
    Side {
        hp: 150,
        speed: 10,
        hit: Hit {
            damage: 200,
            range: 18 * SCALE,
            min: 5 * SCALE,
            reload: 460,
            splash: SCALE,
            edge: 25,
            ..Hit::default()
        },
        trajectory: Trajectory::Fixed {
            speed: 38,
            prep: 60,
            child: true,
        },
        ..Side::default()
    }
}
fn trial(stance: Stance) -> Trial {
    Trial {
        range: 5 * SCALE,
        duration: 480,
        stance: [Stance::Close, stance],
        intercept: false,
    }
}
#[test]
fn simultaneous_exchange_clips_remaining_hp_and_does_not_invent_a_price() {
    let [a, b] = duel(basic(), basic(), trial(Stance::Hold)).unwrap();
    assert_eq!(a, b);
    assert_eq!((a.fell, a.first, a.fired), (Some(64), Some(0), 3));
    assert_eq!(a.proportional(120, Some(200)), Some(200));
    assert_eq!(a.proportional(120, None), None);
    assert_eq!(a.proportional(120, Some(0)), None);
    let mut single = basic();
    single.ammo = Some(1);
    let [a, b] = duel(single, basic(), trial(Stance::Close)).unwrap();
    assert_eq!(a.fell, Some(64));
    assert_eq!((b.damage, b.fell), (40, None));
    assert_eq!(b.proportional(120, Some(300)), Some(100));
}
#[test]
fn stationary_impact_is_a_ceiling_not_mobile_or_intercepted_damage() {
    for (stance, intercept, hp) in [
        (Stance::Hold, false, 200),
        (Stance::Hold, true, 0),
        (Stance::Cross, false, 0),
        (Stance::Retreat, false, 0),
    ] {
        let target = Side {
            hp: 1000,
            speed: 16,
            ..Default::default()
        };
        let t = Trial {
            range: SCALE * 12,
            intercept,
            ..trial(stance)
        };
        let [us, them] = duel(fixed(), target, t).unwrap();
        assert_eq!(them.damage, hp, "{stance:?} {intercept}");
        if hp == 0 {
            assert!(us.evaded > 0);
        }
    }
}
#[test]
fn a_tracked_hit_may_arrive_after_the_attacker_dies() {
    let mut fast = basic();
    fast.hit.damage = 180;
    let mut slow = fast;
    slow.trajectory = Trajectory::Tracked { speed: 32 };
    let [a, b] = duel(slow, fast, trial(Stance::Hold)).unwrap();
    assert_eq!(a.fell, Some(0));
    assert_eq!(b.fell, Some(40));
    assert_eq!(a.fired, 1);
}
#[test]
fn suicide_has_one_death_effect_and_no_projectile_or_fallback_hit() {
    for blast in [0, 23] {
        let mut source = basic();
        source.hit.suicide = true;
        source.death = Blast {
            damage: blast,
            radius: SCALE * 6,
            edge: 100,
        };
        let target = Side {
            hp: 100,
            ..Default::default()
        };
        for trajectory in [Trajectory::Immediate, Trajectory::Tracked { speed: 64 }] {
            source.trajectory = trajectory;
            let [a, b] = duel(source, target, trial(Stance::Hold)).unwrap();
            assert_eq!((a.fired, a.fell), (1, Some(0)));
            assert_eq!(b.damage, blast);
        }
        source.death.radius = SCALE * 2;
        assert_eq!(
            duel(source, target, trial(Stance::Hold)).unwrap()[1].damage,
            0
        );
    }
}
#[test]
fn crush_depends_on_motion_and_special_gate() {
    let mut heavy = Side {
        speed: 20,
        hp: 100,
        crush: true,
        ..Default::default()
    };
    let runner = Side {
        hp: 60,
        speed: 30,
        ..Default::default()
    };
    assert_eq!(
        duel(heavy, runner, trial(Stance::Close)).unwrap()[1].fell,
        Some(60)
    );
    assert_eq!(
        duel(heavy, runner, trial(Stance::Retreat)).unwrap()[1].damage,
        0
    );
    heavy.crush = false;
    assert_eq!(
        duel(heavy, runner, trial(Stance::Close)).unwrap()[1].damage,
        0
    );
}
#[test]
fn close_dead_zone_bounds_and_pending_overflow_are_explicit() {
    let mut t = trial(Stance::Hold);
    t.range = SCALE * 3;
    t.stance[0] = Stance::Hold;
    assert_eq!(duel(fixed(), basic(), t).unwrap()[0].fired, 0);
    t.range = SCALE * 7;
    let mut bad = fixed();
    bad.trajectory = Trajectory::Tracked { speed: 0 };
    assert!(duel(bad, basic(), t).is_none());
    bad.trajectory = Trajectory::Tracked { speed: 1 };
    bad.hit.reload = 1;
    assert!(duel(bad, basic(), t).is_none());
    t.duration = u32::MAX;
    assert!(duel(basic(), basic(), t).is_none());
}
