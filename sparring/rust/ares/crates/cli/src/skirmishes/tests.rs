use super::*;

fn contact(id: u64, x: i32, target: &str) -> Contact<'_> {
    Contact {
        actor: Actor(id),
        pos: Cell(x, 4),
        target,
        aim: Cell(x, 10),
        special: false,
        hit: Hit {
            damage: 30,
            range: 6 * SCALE,
            ..Hit::default()
        },
        speed: 16,
        ready: 0,
        urgency: 0,
        value: 1000,
        choices: 1,
        protect: false,
    }
}

fn fronts() -> [Contact<'static>; 5] {
    [
        contact(1, 10, "a"),
        contact(2, 40, "b"),
        contact(3, 70, "c"),
        contact(4, 100, "d"),
        contact(5, 130, "e"),
    ]
}

fn budget(nodes: usize, free: usize) -> Budget {
    Budget {
        nodes,
        free,
        ..Budget::default()
    }
}

#[test]
fn lend_only_unused_admitted_nodes_to_the_largest_remaining_front() {
    let mut scenes = allocate(&fronts(), budget(96, 4));
    assert_eq!(scenes.len(), 4);
    assert_eq!(scenes[0].budget.nodes, 24);
    let available = Unspent::after(scenes[0].budget, 15, 7, 0);
    assert_eq!(available, Unspent { nodes: 8, free: 1 });
    scenes[2].slots.extend([5, 6]);
    let got = available.lend(&mut scenes[1..]);
    assert_eq!(got, available);
    assert_eq!(scenes[2].budget.nodes, 32);
    assert_eq!(scenes[2].budget.free, 2);
    // Nine nodes were trimmed for complexity. They never reappear.
    assert_eq!(
        7 + scenes[1..].iter().map(|s| s.budget.nodes).sum::<usize>(),
        87
    );
    assert_eq!(scenes[1..].iter().map(|s| s.budget.free).sum::<usize>(), 4);
    let next = Unspent::after(scenes[2].budget, 32, 16, 1);
    assert_eq!(next.lend(&mut scenes[3..]), Unspent { nodes: 16, free: 0 });
    assert_eq!(next.lend(&mut []), Unspent::default());
}

#[test]
fn no_cross_turn_or_phantom_search_credit() {
    let b = budget(24, 1);
    for (cap, used, actors) in [(25, 1, 0), (12, 13, 0), (12, 10, 2), (24, 24, 1)] {
        assert_eq!(Unspent::after(b, cap, used, actors), Unspent::default());
    }
    let mut first = allocate(&fronts(), b);
    let spare = Unspent::after(first[0].budget, 12, 1, 0);
    assert_eq!(spare.lend(&mut first[1..]).nodes, 11);
    let next = allocate(&fronts(), b);
    assert_eq!(next[1].budget.nodes, 12);
    assert_eq!(
        Unspent::after(
            Budget {
                algorithm: Algorithm::Uniform,
                ..b
            },
            12,
            1,
            0
        ),
        Unspent::default()
    );
}

#[test]
fn split_balanced_and_largest_remainders() {
    let input = fronts();
    let plans = allocate(&input, budget(193, 3));
    assert_eq!(
        plans
            .iter()
            .map(|s| (s.slots.clone(), s.budget.nodes, s.budget.free))
            .collect::<Vec<_>>(),
        [
            (vec![0], 49, 1),
            (vec![1], 48, 1),
            (vec![2], 48, 1),
            (vec![3], 48, 0)
        ]
    );
}

#[test]
fn exhausted_invalid_and_recovery() {
    let f = fronts();
    for (n, free, expected) in [
        (0, 0, 0),
        (1, 8, 1),
        (23, 8, 1),
        (24, 8, 2),
        (36, 8, 3),
        (48, 8, 4),
        (4097, 0, 0),
        (4, 9, 0),
        (4096, 8, 4),
    ] {
        let plans = allocate(&f, budget(n, free));
        assert_eq!(plans.len(), expected, "budget {n}/{free}");
        if n == 1 {
            assert_eq!(plans[0].budget.free, 0);
        }
    }
    for algorithm in [
        Algorithm::Pgs,
        Algorithm::Uniform,
        Algorithm::Sss,
        Algorithm::Script,
    ] {
        let plans = allocate(
            &f,
            Budget {
                algorithm,
                ..Budget::default()
            },
        );
        assert_eq!(plans.is_empty(), algorithm == Algorithm::Script);
        assert!(
            plans
                .iter()
                .all(|s| s.budget.free == 0 && s.budget.algorithm == algorithm)
        );
    }
    assert!(allocate(&[], budget(12, 1)).is_empty());
}

#[test]
fn same_target_focus_and_actor_exclusion() {
    let f = [
        contact(1, 10, "a"),
        contact(2, 11, "a"),
        contact(3, 70, "a"),
        contact(2, 75, "b"),
        contact(4, 80, "c"),
        contact(5, 80, "a"),
    ];
    let plans = allocate(&f, Budget::default());
    assert_eq!(plans.len(), 2);
    assert_eq!(plans[0].slots, [0, 1]);
    assert_eq!(plans[1].slots, [4]);
}

#[test]
fn close_range_reserves_cooldown_and_repositioning() {
    let mut f = fronts();
    let pick = |f: &[Contact]| allocate(f, budget(12, 1))[0].slots[0];
    f[0].ready = 160;
    f[1].hit.min = 7 * SCALE;
    f[1].hit.range = 9 * SCALE;
    f[1].speed = 0;
    f[2].hit.range = 5 * SCALE;
    f[2].speed = 15;
    assert_eq!(pick(&f), 3);
    f[2].speed = 16;
    assert_eq!(pick(&f), 2);
    f[1].speed = 16;
    assert_eq!(pick(&f), 1);
    f[0].ready = 16;
    assert_eq!(pick(&f), 0);
}

#[test]
fn urgent_defense_and_mixed_support_receive_more_work() {
    let mut f = fronts();
    f[1].value = 7000;
    f[2].protect = true;
    f[3].urgency = 4;
    f[4].choices = 8;
    let p = allocate(&f, budget(192, 2));
    assert_eq!(
        p.iter().map(|s| s.slots[0]).collect::<Vec<_>>(),
        [3, 2, 1, 4]
    );
    assert!(p[0].budget.nodes > p[3].budget.nodes);
    let mut f = [
        contact(1, 10, "a"),
        contact(2, 10, "a"),
        contact(3, 40, "b"),
        contact(4, 40, "b"),
    ];
    f[3].hit.range = 8 * SCALE;
    let p = allocate(&f, budget(192, 3));
    assert!(p[1].budget.nodes > p[0].budget.nodes);
    assert_eq!((p[0].budget.free, p[1].budget.free), (1, 2));
}

#[test]
fn no_invalid_input_or_chain_bridging() {
    let mut f = fronts();
    f[0].pos = Cell(i32::MAX, i32::MIN);
    f[1].target = "";
    f[2].hit.damage = 0;
    f[3].choices = 0;
    f[4].hit.min = i32::MAX;
    assert!(allocate(&f, Budget::default()).is_empty());
    let mut group: Vec<_> = (0..30).map(|i| contact(i, 10, "a")).collect();
    group.extend([contact(31, 22, "b"), contact(32, 23, "c")]);
    let plans = allocate(&group, Budget::default());
    assert_eq!(plans[0].slots.len(), MAX_FRIENDS);
    assert_eq!(plans[1].slots, [31, 30]);
    assert_eq!(plans[1].center, group[31].aim);
}

fn many(names: &[String]) -> Vec<Contact<'_>> {
    names
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let mut c = contact(i as u64, (10 + i % 7 * 40) as i32, t);
            c.urgency = (i % 3) as i32;
            c.choices = i % 13 + 1;
            c
        })
        .collect()
}

#[test]
fn hard_caps_and_permutation() {
    let names: Vec<_> = (0..MAX_CONTACTS).map(|i| i.to_string()).collect();
    let mut f = many(&names);
    let signature = |f: &[Contact], b: Budget| {
        let p = allocate(f, b);
        assert!(p.len() <= 4);
        assert_eq!(p.iter().map(|s| s.budget.nodes).sum::<usize>(), b.nodes);
        assert!(p.iter().map(|s| s.budget.free).sum::<usize>() <= b.free);
        let mut actors = BTreeSet::new();
        p.iter()
            .map(|s| {
                assert!(s.slots.len() <= MAX_FRIENDS && s.budget.free <= s.slots.len());
                assert_eq!(s.center, f[s.slots[0]].aim);
                let ids = s
                    .slots
                    .iter()
                    .map(|&i| {
                        assert!(actors.insert(f[i].actor));
                        assert!(f[i].pos.d(s.center) <= 400 && f[i].aim.d(s.center) <= 144);
                        f[i].actor
                    })
                    .collect::<Vec<_>>();
                (ids, s.budget.nodes, s.budget.free)
            })
            .collect::<Vec<_>>()
    };
    for nodes in [1, 2, 13, 23, 24, 47, 48, 49, 127, 192, 4096] {
        for free in [0, 1, 4, 8] {
            let b = budget(nodes, free);
            let before = signature(&f, b);
            f.reverse();
            assert_eq!(signature(&f, b), before, "budget {b:?}");
        }
    }
    let mut overflow = contact(999, 499, "extra");
    overflow.protect = true;
    f.push(overflow);
    assert_eq!(
        signature(&f, Budget::default()),
        signature(&f[..MAX_CONTACTS], Budget::default())
    );
}

#[test]
fn dispatched_search_respects_sum_of_global_caps() {
    use ares_search::{Act, Battle, Blast, Body, Menu, Point, search};
    let f = fronts();
    for cap in [budget(1, 0), budget(48, 2), budget(192, 4)] {
        let mut spent = (0, 0);
        for scene in allocate(&f, cap) {
            let c = f[scene.slots[0]];
            let body = |Cell(x, y)| Body {
                pos: Point(x * SCALE, y * SCALE),
                hp: 100,
                full: 100,
                value: 800,
                speed: c.speed,
                mobile: true,
                ..Body::default()
            };
            let fire = Act::Pursue(1);
            let mut scripts = [Act::Guard; 5];
            scripts[1] = fire;
            let battle = Battle {
                friendly: 1,
                actors: vec![body(c.pos), body(c.aim)],
                hits: vec![
                    Hit {
                        reload: 32,
                        ..c.hit
                    };
                    4
                ],
                blasts: vec![Blast::default(); 4],
                menus: vec![Menu {
                    scripts,
                    legal: vec![Act::Guard, fire, Act::Move(Point(0, 0))],
                }],
                ..Battle::default()
            };
            let result = search(&battle, scene.budget).unwrap();
            assert_eq!(result.plan.len(), 1);
            assert!(result.nodes >= 1 && result.nodes <= scene.budget.nodes);
            spent.0 += result.nodes;
            spent.1 += result.free.len();
        }
        assert!(
            spent.0 <= cap.nodes && spent.1 <= cap.free,
            "{spent:?} vs {cap:?}"
        );
    }
}

#[test]
#[ignore = "manual timing, no pass threshold"]
fn benchmark_full_input() {
    let names: Vec<_> = (0..MAX_CONTACTS).map(|i| i.to_string()).collect();
    let f = many(&names);
    let start = std::time::Instant::now();
    for _ in 0..2000 {
        std::hint::black_box(allocate(std::hint::black_box(&f), Budget::default()));
    }
    eprintln!(
        "256 contacts, four scenes: {:?}/decision",
        start.elapsed() / 2000
    );
}
