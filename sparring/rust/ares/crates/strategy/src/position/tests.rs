use super::*;

fn at(bearing: u8, distance: u32) -> Approach {
    Approach {
        bearing,
        distance: Some(distance),
    }
}
fn site() -> Position {
    Position {
        distance: 300,
        options: 2,
        edge: 0,
        avenues: Some(3),
        supply: 80,
        support: 40,
    }
}
#[test]
fn one_unknown_player_does_not_occupy_every_spawn() {
    let open = [at(0, 150), at(2, 450), at(4, 900)];
    let q = assess(site(), &[], &open, 1);
    // Race shares at these spawn points are 25%, 75% and 95%.
    assert_eq!(q.share, 65);
    assert_eq!(q.exposure, 0);
    assert_eq!(assess(site(), &[], &open, 3).share, 25);
    let known = assess(site(), &[at(2, 450)], &open, 0);
    assert_eq!(known.share, 75);
    assert!(known.settle > q.settle);
}
#[test]
fn reserves_and_mineral_exits_outweigh_a_dead_end_in_a_duel() {
    let open = site();
    let corner = Position {
        edge: 2,
        avenues: Some(1),
        options: 0,
        support: 0,
        ..open
    };
    let other = [at(0, 400)];
    let a = assess(open, &other, &[], 0);
    let b = assess(corner, &other, &[], 0);
    assert!(a.settle > b.settle && a.control > b.control);
    assert_eq!(b.adjust(-50), -50);
    assert_eq!(b.adjust(0), 0);
    assert!(
        b.adjust(3500) > a.adjust(1150),
        "large early gem field still eligible"
    );
}
#[test]
fn sheltered_flank_in_a_melee_and_the_cost_of_losing_the_only_exit() {
    let center = assess(site(), &[at(0, 370), at(3, 345), at(6, 360)], &[], 0);
    let side = Position {
        edge: 1,
        avenues: Some(2),
        options: 1,
        ..site()
    };
    let hostile = [at(1, 370), at(2, 345), at(2, 360)];
    let safe = assess(side, &hostile, &[], 0);
    assert!(center.exposure > safe.exposure);
    assert!(safe.settle > center.settle && safe.control > center.control);
    let trapped = assess(
        Position {
            avenues: Some(1),
            ..side
        },
        &hostile,
        &[],
        0,
    );
    assert!(trapped.settle < safe.settle);
    assert!(trapped.control < safe.control);
    let clear = assess(site(), &[at(0, 370)], &[], 0);
    assert!(clear.settle > center.settle);
}
#[test]
fn mixed_roster_samples_without_replacement_including_unreachable_islands() {
    let blocked = Approach {
        distance: None,
        bearing: 7,
    };
    let both = assess(site(), &[at(0, 300)], &[blocked, at(4, 210)], 1);
    assert_eq!(both.share, 42); // floor((50+35)/2)
    assert!(both.exposure > 0);
    assert_eq!(assess(site(), &[blocked], &[], 0).share, 100);
    let unknown = assess(site(), &[], &[], 3);
    assert_eq!(unknown.share, 50);
    assert_eq!(unknown.exposure, 0);
}
#[test]
fn weights_are_order_invariant_and_bounded() {
    let a = (0..16)
        .map(|j| at(j % 8, 40 * u32::from(j)))
        .collect::<Vec<_>>();
    for n in 0..=16 {
        let b = a.iter().copied().rev().collect::<Vec<_>>();
        let x = assess(site(), &[], &a, n);
        assert_eq!(x, assess(site(), &[], &b, n));
        assert!((5..=100).contains(&x.share));
        assert!((40..=160).contains(&x.control) && (40..=160).contains(&x.settle));
    }
}
