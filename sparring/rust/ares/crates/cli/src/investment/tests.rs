use super::*;
mod mobile;
mod unload;
#[test]
fn serial_depot_and_late_expansion_can_reverse_a_split() {
    let near = Patch {
        trip: 6,
        dock: 2,
        loads: 40,
        payout: 500,
        opens: 0,
    };
    let far = Patch {
        trip: 10,
        dock: 2,
        loads: 40,
        payout: 1000,
        opens: 0,
    };
    assert_eq!(near.income(1, 7), 0);
    assert_eq!(near.income(1, 8), 500);
    assert_eq!(near.income(2, 9), 500);
    assert_eq!(near.income(2, 10), 1000);
    assert_eq!(near.income(13, 100), 0);
    let (gain, map) = allocation(&[near, far], 6, 24);
    assert!(map[1] > 0);
    assert!(gain > near.income(6, 24));
    let (late, m) = allocation(&[near, Patch { opens: 18, ..far }], 6, 24);
    assert_eq!(late, near.income(6, 24));
    assert_eq!(m[1], 0);
    assert_eq!(allocation(&[], 3, 800), (0, vec![]));
}
#[test]
fn allocation_agrees_with_all_small_two_base_splits() {
    for n in 0..=8 {
        for t in 0..40 {
            let p = Patch {
                trip: 5,
                dock: 4,
                loads: 5,
                payout: 100,
                opens: 2,
            };
            let q = Patch {
                trip: 8,
                dock: 2,
                loads: 7,
                payout: 150,
                opens: 4,
            };
            let (cash, plan) = allocation(&[p, q], n, t);
            assert_eq!(
                cash,
                (0..=n)
                    .map(|k| p.income(k, t) + q.income(n - k, t))
                    .max()
                    .unwrap(),
                "{n} {t}"
            );
            assert!(plan.iter().sum::<usize>() <= n);
        }
    }
}
#[test]
fn liquidation_requires_extra_arrivals_not_extra_inventory() {
    let x = Window {
        cash: 0,
        income: 0,
        cost: 900,
        cadence: 10,
        travel: 8,
        deadline: 31,
        refund: 1500,
        delay: 2,
        queue: 0,
        lost: 700,
        swing: 1000,
        legal: true,
        retained: true,
        powered: true,
    };
    assert_eq!(x.extra(), 1);
    assert!(x.profitable());
    assert_eq!(Window { cost: 700, ..x }.extra(), 2);
    for case in [
        Window { cash: 1800, ..x },
        Window { income: 1800, ..x },
        Window { queue: 13, ..x },
        Window { deadline: 20, ..x },
        Window { lost: 1000, ..x },
        Window { refund: 0, ..x },
        Window { legal: false, ..x },
        Window {
            retained: false,
            ..x
        },
        Window {
            powered: false,
            ..x
        },
    ] {
        assert!(!case.profitable());
    }
    assert!(Window { deadline: 21, ..x }.profitable());
}
#[test]
fn middle_requires_both_sites_and_safe_window() {
    let x = MoveCase {
        gain: 1400,
        lost: 1000,
        travel: 100,
        deploy: 50,
        support: 120,
        intercept: 151,
        admitted: true,
        site: true,
        extension: true,
    };
    assert!(x.worthwhile());
    for case in [
        MoveCase {
            intercept: 150,
            ..x
        },
        MoveCase { support: 151, ..x },
        MoveCase {
            admitted: false,
            ..x
        },
        MoveCase { site: false, ..x },
        MoveCase {
            extension: false,
            ..x
        },
        MoveCase { lost: 1400, ..x },
    ] {
        assert!(!case.worthwhile());
    }
}
