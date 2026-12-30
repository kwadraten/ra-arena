use super::*;
use crate::{Blast, Body, Hit, Menu, SCALE};
use evidence::{Evidence, Reply};
use menu::{Book, Path};
use score::Cache;

pub(super) fn battle(friendly: usize, count: usize) -> Battle {
    let n = friendly + count;
    let unit = Body {
        hp: 100,
        full: 100,
        value: 500,
        threat: 30,
        mobile: true,
        speed: 32,
        pos: Point(10 * SCALE, 10 * SCALE),
        ..Body::default()
    };
    let mut b = Battle {
        actors: vec![unit; n],
        friendly,
        hits: vec![Hit::default(); n * n],
        blasts: vec![Blast::default(); n * n],
        menus: vec![
            Menu {
                scripts: [Act::Pursue(friendly); 5],
                legal: (friendly..n).map(Act::Pursue).chain([Act::Guard]).collect()
            };
            friendly
        ],
        ..Battle::default()
    };
    for (i, a) in b.actors[friendly..].iter_mut().enumerate() {
        a.pos = Point((13 + i as i32) * SCALE, 10 * SCALE);
        a.mobile = false;
        a.speed = 0;
    }
    b
}
pub(super) fn weapon(b: &mut Battle, i: usize, j: usize, damage: i32) -> &mut Hit {
    let n = b.actors.len();
    let slot = &mut b.hits[i * n + j];
    *slot = Hit {
        damage,
        range: 6 * SCALE,
        reload: 200,
        ..Hit::default()
    };
    slot
}
pub(super) fn contact(owner: &str, code: &str) -> Track {
    Track::Contact {
        owner: owner.into(),
        code: code.into(),
    }
}
pub(super) fn cc(i: usize, j: usize) -> Control {
    Control {
        actor: i,
        target: j,
        range: 6 * SCALE,
        reload: 32,
        capacity: 1,
        limit: 0,
    }
}

fn path_score(b: &Battle, c: &Context, f: &Forecast) -> i64 {
    path_result(b, c, f).value
}

fn path_result(b: &Battle, c: &Context, f: &Forecast) -> score::Score {
    let e = Evidence::new(b, c).unwrap();
    let codes = |actions: &[Act]| {
        let mut xs = [0; crate::MAX_FRIENDS];
        for (i, a) in actions.iter().enumerate() {
            xs[i] = b.menus[i].legal.iter().position(|x| x == a).unwrap() as u8;
        }
        xs
    };
    let p = Path {
        root: codes(&f.decision.plan),
        next: codes(&f.next),
        later: codes(&f.later),
    };
    Cache::default()
        .score(&e, p, &mut Stats::default(), None)
        .unwrap()
}

#[test]
fn a_shot_then_break_contact_then_return_beats_every_constant_action() {
    let mut b = battle(1, 1);
    let back = Act::Move(Point(8 * SCALE, 10 * SCALE));
    b.menus[0].legal.push(back);
    let h = weapon(&mut b, 0, 1, 60);
    h.range = 4 * SCALE;
    h.reload = 32;
    h.locked = true;
    h.no_auto = true;
    b.actors[1].ready = 32;
    weapon(&mut b, 1, 0, 100).range = 4 * SCALE;
    let mut c = Context {
        tracks: vec![Track::Own(7), contact("B", "tower")],
        ..Context::default()
    };
    let f = plan(&b, Budget::default(), &c).unwrap();
    c.multistep = false;
    let one = plan(&b, Budget::default(), &c).unwrap();
    assert!(f.decision.score > one.decision.score, "{f:?} vs {one:?}");
    assert_eq!(one.stats.followups, 0);
    assert_eq!(f.decision.plan, [Act::Pursue(1)]);
    assert_eq!(f.next, [back]);
    assert_eq!(f.later, [Act::Pursue(1)]);
    assert_eq!(f.stats.depth, 3);
    assert!(f.stats.cache_hits > 0 && f.stats.followups > 0);
    c.multistep = true;
    assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
    c.previous = f.hints;
    c.frame = 16;
    let a = plan(
        &b,
        Budget {
            nodes: 3,
            ..Budget::default()
        },
        &c,
    )
    .unwrap();
    assert_eq!(a.stats.reused, 1);
    assert_eq!(
        memory::rebind(&b, &c, 0),
        Some((back, Some(Act::Pursue(1))))
    );
    c.reuse = false;
    assert_eq!(plan(&b, Budget::default(), &c).unwrap().stats.reused, 0);
}

#[test]
fn two_disjoint_targets_can_be_removed_by_a_joint_order_under_two_nodes() {
    let mut b = battle(2, 2);
    for i in 0..2 {
        for j in 2..4 {
            weapon(&mut b, i, j, 100);
        }
    }
    let cfg = Budget {
        nodes: 2,
        ..Budget::default()
    };
    let mut c = Context::default();
    let together = plan(&b, cfg, &c).unwrap();
    assert_eq!(together.stats.joint, 1);
    assert_ne!(together.decision.plan[0], together.decision.plan[1]);
    c.joint = false;
    let single = plan(&b, Budget { free: 0, ..cfg }, &c).unwrap();
    assert_eq!(single.decision.free, []);
    assert_eq!(single.decision.plan, [Act::Pursue(2); 2]);
    assert!(together.decision.score > single.decision.score);
    assert_eq!(single.stats.joint, 0);
}

#[test]
fn all_stages_are_bounded_deterministic_and_asymmetric() {
    let mut b = battle(4, 6);
    let actors = b.actors.len();
    for i in 0..4 {
        b.menus[i].scripts[2] = Act::Pursue(5);
        b.menus[i]
            .legal
            .push(Act::Move(Point(8 * SCALE, 11 * SCALE)));
        b.actors[i].group = (i % 2) as u16;
        for j in 4..actors {
            weapon(&mut b, i, j, 30 + i as i32 * 7).reload = 32;
            weapon(&mut b, j, i, 25).reload = 48;
        }
    }
    let c = Context::default();
    for nodes in [0, 1, 2, 3, 8, 12, 24, 96] {
        for free in [0, 1, 4] {
            let cfg = Budget {
                nodes,
                free,
                ..Budget::default()
            };
            let f = plan(&b, cfg, &c).unwrap();
            assert_eq!(f, plan(&b, cfg, &c).unwrap());
            let d = &f.decision;
            assert!(d.nodes <= f.stats.cap && f.stats.cap <= nodes);
            assert!(d.free.len() <= free);
            assert!(d.responses <= 4 * d.nodes);
            assert_eq!(
                d.seed_nodes + d.group_nodes + d.individual_nodes + d.expanded_nodes,
                d.nodes
            );
            assert!(d.score >= d.script_score);
            assert_eq!(d.responses, f.stats.branches);
            if nodes > 0 {
                assert_eq!(Some(path_score(&b, &c, &f)), d.score);
            }
            for v in [&d.plan, &f.next, &f.later] {
                for (i, a) in v.iter().enumerate() {
                    let m = &b.menus[i];
                    assert!(m.legal.contains(a));
                    if !d.free.contains(&i) {
                        assert!(m.scripts.contains(a));
                    }
                }
            }
        }
    }
}

#[test]
fn retained_baselines_have_no_new_model_or_memory_side_effects() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 25);
    for algorithm in [
        Algorithm::Script,
        Algorithm::Pgs,
        Algorithm::Sss,
        Algorithm::Uniform,
        Algorithm::Asymmetric,
    ] {
        let cfg = Budget {
            algorithm,
            nodes: if algorithm == Algorithm::Asymmetric {
                0
            } else {
                20
            },
            free: 1,
        };
        let c = Context {
            weights: [0; 4],
            tracks: vec![Track::Own(9)],
            ..Context::default()
        };
        let f = plan(&b, cfg, &c).unwrap();
        assert_eq!(f.decision, search(&b, cfg).unwrap());
        assert_eq!(f.next, f.decision.plan);
        assert_eq!(f.later, f.decision.plan);
        assert!(f.hints.is_empty());
    }
}

#[test]
fn a_target_hint_rebinds_to_a_new_menu_index_and_rejects_ambiguous_or_lost_contacts() {
    let mut b = battle(1, 2);
    b.actors[1].mobile = true;
    b.actors[1].speed = 16;
    let mut c = Context {
        tracks: vec![Track::Own(2), contact("Blue", "F"), contact("Red", "F")],
        ..Context::default()
    };
    c.previous = memory::remember(&b, &c, &[Act::Pursue(1)], &[]);
    c.tracks.swap(1, 2);
    b.actors.swap(1, 2);
    b.actors[2].pos.0 += 100;
    c.frame = 16;
    assert_eq!(memory::rebind(&b, &c, 0), Some((Act::Pursue(2), None)));
    for variant in 0..8 {
        let mut z = c.clone();
        let mut t = b.clone();
        match variant {
            0 => z.frame = 32,
            1 => z.tracks[2] = Track::Unknown,
            2 => {
                z.tracks[1] = z.tracks[2].clone();
                t.actors[1] = t.actors[2];
            }
            3 => z.tracks[2] = contact("Green", "F"),
            4 => t.actors[0].group = 8,
            5 => t.menus[0].legal.retain(|a| *a != Act::Pursue(2)),
            6 => z.previous.push(z.previous[0].clone()),
            _ => t.actors[2].pos.0 += SCALE * 5,
        }
        assert_eq!(memory::rebind(&t, &z, 0), None, "variant {variant}");
    }
}

#[test]
fn control_no_chase_no_walking_through_danger_and_no_unreported_expansion() {
    let mut b = battle(1, 1);
    b.menus[0]
        .legal
        .push(Act::Move(Point(20 * SCALE, 10 * SCALE)));
    b.menus[0].scripts[2] = Act::Guard;
    let h = weapon(&mut b, 1, 0, 25);
    h.range = SCALE;
    let mut c = Context {
        controls: vec![cc(0, 1)],
        ..Context::default()
    };
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.decision.plan, [Act::Pursue(1)]);
    assert_eq!(f.stats.controls, 1);
    c.controls[0].range = 2 * SCALE;
    let e = Evidence::new(&b, &c).unwrap();
    let book = Book::new(&e, 1).unwrap();
    assert_eq!(book.choices[0], [1]);
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.decision.plan, [Act::Guard]);
    b.menus[0].scripts = [Act::Pursue(1); 5];
    assert_eq!(
        plan(
            &b,
            Budget {
                free: 0,
                ..Budget::default()
            },
            &c
        ),
        Err("unsafe script portfolio")
    );
}

#[test]
fn empty_invalid_and_conflicting_evidence_cannot_expand_a_scene() {
    let b = battle(1, 1);
    let check = |c: Context| plan(&b, Budget::default(), &c).is_err();
    assert!(check(Context {
        weights: [0; 4],
        ..Context::default()
    }));
    assert!(check(Context {
        tracks: vec![Track::Unknown, Track::Own(2)],
        ..Context::default()
    }));
    assert!(check(Context {
        tracks: vec![Track::Own(1)],
        ..Context::default()
    }));
    assert!(check(Context {
        controls: vec![cc(0, 1), cc(0, 1)],
        ..Context::default()
    }));
    assert!(check(Context {
        repair: vec![2],
        ..Context::default()
    }));
    assert!(check(Context {
        links: vec![Link {
            controller: 0,
            subject: 1,
            limit: 0
        }],
        ..Context::default()
    }));
    assert!(check(Context {
        effects: vec![Effect {
            actor: 0,
            target: 1,
            kind: EffectKind::Erase,
            range: 1,
            reload: 1,
            delay: 0,
            duration: 1,
            damage: 0
        }],
        ..Context::default()
    }));
    let c = Context::default();
    let e = Evidence::new(&b, &c);
    assert!(e.is_ok());
    assert_eq!(e.unwrap().replies, [(Reply::Nearest, 1)]);
    assert!(
        plan(
            &b,
            Budget {
                nodes: 4097,
                ..Budget::default()
            },
            &Context::default()
        )
        .is_err()
    );
}

fn crowded(f: usize, hostile: usize, extra: usize) -> (Battle, Context) {
    let mut b = battle(f + extra, hostile);
    b.menus.truncate(f);
    let n = b.actors.len();
    let mut c = Context::default();
    for i in 0..n {
        let friendly = i < b.friendly;
        let x = if friendly { 10 } else { 14 };
        let group = i % 4;
        b.actors[i].pos = Point((x + group as i32) * SCALE, (10 + i as i32 / 4) * SCALE);
        b.actors[i].group = group as u16;
        b.actors[i].full = 500;
        b.actors[i].hp = 400;
        b.actors[i].mobile = i < f || !friendly;
        b.actors[i].speed = if b.actors[i].mobile { 12 } else { 0 };
        c.tracks.push(if friendly {
            Track::Own(i as u64)
        } else {
            contact("B", "vehicle")
        });
        if !b.actors[i].mobile {
            c.objectives.push(Objective {
                actor: i,
                kind: ObjectiveKind::Factory,
            });
        }
        for j in 0..n {
            if (j < b.friendly) == friendly {
                continue;
            }
            let h = weapon(&mut b, i, j, 40);
            h.reload = 48;
            h.moving = true;
        }
    }
    for (i, m) in b.menus.iter_mut().enumerate() {
        let retreat = Act::Move(Point(7 * SCALE, (10 + i as i32 / 4) * SCALE));
        m.legal.push(retreat);
        m.scripts = [
            m.legal[0],
            m.legal[i % hostile],
            Act::Guard,
            retreat,
            m.legal[hostile - 1],
        ];
    }
    (b, c)
}

#[test]
fn caller_can_buy_additional_rollouts_without_escaping_the_shared_budget() {
    let (b, c) = crowded(20, 20, 8);
    let e = Evidence::new(&b, &c).unwrap();
    let base = menu::cap(&e, 192);
    let extended = menu::cap(&e, 512);
    assert!(extended > base, "{extended} versus {base}");
    assert!(
        menu::cap(&e, 96) >= 18,
        "a normal front can reserve late joint actions"
    );
    for total in [0, 1, 6, 7, 12, 24, 48, 96, 192, 256, 512, 1024, 2048, 4096] {
        let cap = menu::cap(&e, total);
        assert!(cap <= total, "cap={cap} total={total}");
        assert!(
            cap >= menu::cap(&e, total.saturating_sub(1)),
            "total={total}"
        );
    }
    let tiny = plan(
        &b,
        Budget {
            nodes: 1,
            ..Budget::default()
        },
        &c,
    )
    .unwrap();
    assert_eq!(tiny.decision.nodes, 1);
    let broad = Budget {
        nodes: 512,
        ..Budget::default()
    };
    let a = plan(&b, broad, &c).unwrap();
    assert_eq!(a, plan(&b, broad, &c).unwrap());
    assert!(a.stats.followups > 0 && a.decision.nodes > base && a.decision.nodes <= extended);
}

#[test]
fn scale_can_be_ablated_and_remains_bounded_in_four_busy_encounters() {
    let (b, mut c) = crowded(20, 20, 8);
    for i in 0..b.friendly {
        for j in b.friendly..b.actors.len() {
            c.flight.extend([(i, j, 12), (j, i, 12)]);
        }
    }
    let ask = |c: &Context, n| menu::cap(&Evidence::new(&b, c).unwrap(), n);
    let revised = ask(&c, 48);
    c.scale = false;
    assert_eq!(ask(&c, 48), 6);
    assert_eq!(ask(&c, 512), ask(&c, 192));
    assert!(revised > 6 && revised * 4 <= 192);
    c.scale = true;
    c.adaptive = false;
    assert_eq!(ask(&c, 512), 512);
    c.adaptive = true;
    assert_eq!(ask(&c, 48), revised);
}

#[test]
#[ignore = "slow timing diagnostic only, run fast --ignored --nocapture"]
fn large_budget_latency() {
    use std::{hint::black_box, time::Instant};
    let (b, mut c) = crowded(20, 20, 8);
    for i in 0..b.friendly {
        for j in b.friendly..b.actors.len() {
            let frames = (b.actors[i].pos.distance(b.actors[j].pos) + 84) / 85;
            c.flight.extend([(i, j, frames), (j, i, frames)]);
        }
    }
    for (total, scenes) in [
        (96, 1),
        (192, 1),
        (192, 4),
        (512, 1),
        (512, 4),
        (4096, 1),
        (4096, 4),
    ] {
        let cfg = Budget {
            nodes: total / scenes,
            free: 4 / scenes,
            ..Budget::default()
        };
        let sample = plan(&b, cfg, &c).unwrap();
        let mut us = [0; 101];
        for t in &mut us {
            let now = Instant::now();
            for _ in 0..scenes {
                assert_eq!(
                    sample,
                    black_box(plan(black_box(&b), cfg, black_box(&c)).unwrap())
                );
            }
            *t = now.elapsed().as_micros();
        }
        us.sort_unstable();
        eprintln!(
            "scenes={scenes} total={total} each={} future={} p50={}us p95={}us p99={}us max={}us",
            sample.decision.nodes, sample.stats.followups, us[50], us[95], us[99], us[100]
        );
    }
}

#[test]
fn large_scenes_adapt_the_node_ceiling_and_support_the_last_legal_slot() {
    let (b, mut c) = crowded(20, 20, 8);
    let e = Evidence::new(&b, &c).unwrap();
    let cap = menu::cap(&e, 192);
    assert!((8..192).contains(&cap));
    c.adaptive = false;
    assert_eq!(menu::cap(&Evidence::new(&b, &c).unwrap(), 192), 192);
    let mut b = battle(1, 1);
    let m = &mut b.menus[0];
    m.legal = vec![Act::Guard; 255];
    m.legal.push(Act::Pursue(1));
    weapon(&mut b, 0, 1, 100);
    let f = plan(&b, Budget::default(), &Context::default()).unwrap();
    assert_eq!(f.decision.plan, [Act::Pursue(1)]);
    assert!(f.stats.duplicates > 0);
    b.menus[0].legal.push(Act::Guard);
    assert_eq!(
        plan(&b, Budget::default(), &Context::default()),
        Err("menu")
    );
}

#[test]
#[ignore = "timing diagnostic only, use profile fast with --ignored --nocapture"]
fn planning_cost() {
    use std::{hint::black_box, time::Instant};
    for (friendly, hostile, extra, scenes, flight) in [
        (2, 2, 0, 1, false),
        (6, 6, 2, 1, false),
        (12, 12, 4, 1, false),
        (20, 20, 8, 1, false),
        (12, 12, 4, 4, false),
        (20, 20, 8, 4, false),
        (6, 6, 2, 1, true),
        (20, 20, 8, 1, true),
        (12, 12, 4, 4, true),
        (20, 20, 8, 4, true),
    ] {
        let (mut b, mut c) = crowded(friendly, hostile, extra);
        if flight {
            for i in 0..b.friendly {
                for j in b.friendly..b.actors.len() {
                    let frames = (b.actors[i].pos.distance(b.actors[j].pos) + 84) / 85;
                    c.flight.push((i, j, frames));
                    c.flight.push((j, i, frames));
                }
            }
        }
        if scenes > 1 {
            c.squads = vec![0; b.actors.len()];
            c.squads[..friendly].fill(7);
            for i in (0..friendly).step_by(4) {
                b.actors[i].hp = 200;
            }
        }
        let cfg = Budget {
            nodes: 192 / scenes,
            free: 4 / scenes,
            ..Budget::default()
        };
        let f = plan(&b, cfg, &c).unwrap();
        let mut latency = Vec::new();
        for _ in 0..21 {
            let start = Instant::now();
            for _ in 0..scenes {
                let a = black_box(plan(black_box(&b), cfg, black_box(&c)).unwrap());
                assert_eq!(f, a);
            }
            latency.push(start.elapsed().as_micros());
        }
        latency.sort_unstable();
        eprintln!(
            "scenes={scenes} flight={flight} actors={} nodes={} replies={} prefix_hits={} followups={} p50={}us p95={}us max={}us",
            b.actors.len(),
            f.decision.nodes,
            f.decision.responses,
            f.stats.cache_hits,
            f.stats.followups,
            latency[10],
            latency[19],
            latency[20]
        );
    }
}

fn formation_scene() -> (Battle, Context) {
    let mut b = battle(3, 1);
    b.actors[0].hp = 30;
    b.actors[0].value = 1300;
    b.actors[1].pos = Point(8 * SCALE, 11 * SCALE);
    b.actors[1].value = 400;
    b.actors[2].pos = Point(10 * SCALE, 8 * SCALE);
    b.actors[2].hp = 35;
    b.actors[2].value = 1200;
    b.actors[3].ready = 16;
    b.actors[3].hp = 1000;
    b.actors[3].full = 1000;
    for i in 0..3 {
        let h = weapon(&mut b, i, 3, 30);
        h.moving = true;
        h.reload = 48;
        let answer = weapon(&mut b, 3, i, 50);
        answer.range = 4 * SCALE;
    }
    b.menus[0]
        .legal
        .push(Act::Move(Point(8 * SCALE, 10 * SCALE)));
    b.menus[1]
        .legal
        .push(Act::Move(Point(10 * SCALE, 11 * SCALE)));
    let c = Context {
        weights: [1, 0, 0, 0],
        squads: vec![7, 7, 7, 0],
        protected: vec![2],
        ..Context::default()
    };
    (b, c)
}

#[test]
fn rotation_spares_the_exposed_unit_and_keeps_the_third_shooting() {
    let (b, mut c) = formation_scene();
    let cfg = Budget {
        nodes: 2,
        free: 2,
        ..Budget::default()
    };
    let selected = plan(&b, cfg, &c).unwrap();
    assert_eq!(selected.handoffs, [(0, 1)], "{selected:?}");
    assert_eq!(selected.stats.rotations, 1);
    assert_eq!(selected.stats.rotated, 1);
    assert_eq!(selected.stats.screened, 1);
    assert_eq!(
        selected.decision.plan,
        [
            Act::Move(Point(8 * SCALE, 10 * SCALE)),
            Act::Move(Point(10 * SCALE, 11 * SCALE)),
            Act::Pursue(3)
        ]
    );
    let full = plan(&b, Budget::default(), &c).unwrap();
    assert!(full.stats.rotations > 1 && full.stats.depth == 3);
    assert!(full.decision.score >= selected.decision.score);
    c.formation = false;
    let base = plan(&b, cfg, &c).unwrap();
    assert!(selected.decision.score > base.decision.score);
    assert_eq!(Some(path_score(&b, &c, &selected)), selected.decision.score);
    assert!(base.handoffs.is_empty());
    assert_eq!(base.stats.rotations, 0);
}

#[test]
fn no_rotation_without_a_safe_same_squad_replacement_and_enough_free_actions() {
    let cfg = Budget {
        nodes: 12,
        free: 2,
        ..Budget::default()
    };
    for case in 0..11 {
        let (mut b, mut c) = formation_scene();
        let mut budget = cfg;
        match case {
            0 => c.squads[1] = 99,
            1 => c.squads.fill(0),
            2 => c.protected.push(1),
            3 => b.actors[1].hp = 40,
            4 => b.hits[13] = Hit::default(),
            5 => b.hits[13].damage = 100,
            6 => b.hits[13].splash = 3 * SCALE,
            7 => b.actors[3].ready = 0,
            8 => budget.free = 1,
            9 => b.menus[1].legal[2] = Act::Move(Point(11 * SCALE, 9 * SCALE)),
            _ => b.actors[1].speed = 1,
        }
        let f = plan(&b, budget, &c).unwrap();
        assert!(f.handoffs.is_empty(), "case {case} {f:?}");
        assert_eq!(f.stats.rotations, 0, "case {case} {f:?}");
    }
}

#[test]
fn direct_kill_beats_diluting_damage_and_a_losing_rotation_is_not_submitted() {
    let (mut b, c) = formation_scene();
    b.actors[3].hp = 90;
    b.hits[3].moving = false;
    b.hits[7].moving = false;
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert!(f.stats.rotations > 0);
    assert_eq!(f.decision.plan, [Act::Pursue(3); 3]);
    assert!(f.handoffs.is_empty());
    assert_eq!(f.stats.screened, 0);
}

#[test]
fn joint_swap_can_escape_a_strict_single_actor_local_optimum() {
    let mut b = battle(2, 2);
    b.menus[1].scripts = [Act::Pursue(3); 5];
    for i in 0..2 {
        weapon(&mut b, i, 2 + i, 85);
        weapon(&mut b, i, 3 - i, 100);
    }
    let mut c = Context {
        multistep: false,
        ..Context::default()
    };
    let cfg = Budget {
        nodes: 16,
        free: 2,
        ..Budget::default()
    };
    let joint = plan(&b, cfg, &c).unwrap();
    c.joint = false;
    let independent = plan(&b, cfg, &c).unwrap();
    assert_eq!(joint.decision.plan, [Act::Pursue(3), Act::Pursue(2)]);
    assert_eq!(independent.decision.plan, [Act::Pursue(2), Act::Pursue(3)]);
    assert!(joint.decision.score > independent.decision.score);
}

#[test]
fn future_only_rotation_cannot_be_reported_as_an_order_now() {
    let (mut b, c) = formation_scene();
    b.hits[3].moving = false;
    b.hits[7].moving = false;
    b.actors[3].ready = 32;
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.decision.plan, [Act::Pursue(3); 3], "{f:?}");
    assert!(
        matches!(f.next[0], Act::Move(_)) && matches!(f.next[1], Act::Move(_)),
        "{f:?}"
    );
    assert!(f.handoffs.is_empty());
    assert_eq!(f.stats.rotated, 0);
    assert_eq!(f.stats.screened, 0);
}

#[test]
fn response_mixture_tracks_a_worst_case_independently_of_the_mean() {
    let mut b = battle(1, 1);
    b.actors[1].pos = Point(17 * SCALE, 10 * SCALE);
    b.actors[1].speed = 32;
    b.actors[1].mobile = true;
    weapon(&mut b, 0, 1, 100).range = 5 * SCALE;
    weapon(&mut b, 1, 0, 50).range = SCALE;
    b.menus[0].scripts = [Act::Guard; 5];
    b.menus[0].legal = vec![Act::Guard];
    let candidate = |weights| {
        plan(
            &b,
            Budget::default(),
            &Context {
                weights,
                ..Context::default()
            },
        )
        .unwrap()
    };
    let a = candidate([1, 0, 0, 0]).decision.score.unwrap();
    let h = candidate([0, 0, 1, 0]).decision.score.unwrap();
    assert!(a > h);
    let f = candidate([3, 0, 1, 0]);
    assert_eq!(f.stats.worst, Some(h));
    let mean = (a * 3 + h) / 4;
    assert_eq!(f.stats.mean, Some(mean));
    assert_eq!(f.decision.score, Some((mean + h) / 2));
}

#[test]
fn close_indistinguishable_old_contacts_and_changed_squads_invalidate_hints() {
    let mut b = battle(1, 2);
    b.actors[1].speed = 12;
    b.actors[1].mobile = true;
    let mut c = Context {
        tracks: vec![Track::Own(9), contact("B", "F"), contact("B", "F")],
        squads: vec![3, 0, 0],
        ..Context::default()
    };
    assert!(memory::remember(&b, &c, &[Act::Pursue(1)], &[]).is_empty());
    c.previous = memory::remember(&b, &c, &[Act::Guard], &[]);
    c.frame = 16;
    c.squads[0] = 9;
    assert_eq!(memory::rebind(&b, &c, 0), None);
}

#[test]
fn passive_moving_shot_gets_out_of_shorter_range_without_delaying_fire() {
    let mut b = battle(1, 1);
    b.actors[0].pos = Point(5 * SCALE, 7 * SCALE);
    b.actors[1].pos = Point(8 * SCALE, 7 * SCALE);
    b.goal = Some(b.actors[1].pos);
    b.actors[0].speed = 25;
    for a in &mut b.actors {
        a.value = 800;
        a.hp = 200;
        a.full = 200;
    }
    let shot = Act::Pursue(1);
    let back = Act::Move(Point(SCALE, 7 * SCALE));
    b.menus[0] = Menu {
        legal: vec![shot, back],
        scripts: [shot, shot, shot, shot, back],
    };
    weapon(&mut b, 1, 0, 12).reload = 50;
    b.hits[2].range = 3 * SCALE;
    let gun = weapon(&mut b, 0, 1, 40);
    gun.reload = 180;
    gun.locked = true;
    for flight in [vec![], vec![(0, 1, 15)]] {
        let c = Context {
            flight,
            ..Context::default()
        };
        for (moving, manual) in [(true, false), (true, true), (false, false), (false, true)] {
            b.hits[1].moving = moving;
            b.hits[1].no_auto = manual;
            let f = plan(&b, Budget::default(), &c).unwrap();
            assert_eq!(
                f.decision.plan,
                [if moving && !manual { back } else { shot }],
                "{moving} {manual} {f:?}"
            );
            assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
        }
    }
}

#[test]
fn medium_reload_fronts_can_rotate_after_the_initial_volley_even_under_pressure() {
    for period in [65, 70, 80, 96, 112, 136] {
        let (mut b, c) = formation_scene();
        b.actors[3].ready = 0;
        b.actors[0].hp = 70;
        b.actors[1].urgency = 1050;
        for i in 0..3 {
            b.hits[12 + i].reload = period;
            b.hits[12 + i].damage = 40;
        }
        let f = plan(
            &b,
            Budget {
                nodes: 2,
                free: 2,
                ..Budget::default()
            },
            &c,
        )
        .unwrap();
        assert_eq!(f.handoffs, [(0, 1)], "period {period} {f:?}");
        assert_eq!(f.stats.screened, usize::from(period <= 112));
        assert!(f.decision.score > f.decision.script_score);
    }
}

fn fresh_line(count: usize, opponents: usize, armor: bool, percent: i32) -> (Battle, Context) {
    let mut b = battle(count, opponents);
    let mut c = Context {
        weights: [6, 4, 4, 2],
        ..Context::default()
    };
    let goal = Point(5 * SCALE, 10 * SCALE);
    b.goal = Some(goal);
    for i in 0..count {
        let (x, y) = [(10, 10), (11, 11), (11, 8)][i];
        let a = &mut b.actors[i];
        a.pos = Point(x * SCALE, y * SCALE);
        a.speed = 17;
        a.full = 300;
        a.value = 700;
        a.urgency = 700;
        a.hp = if i == 0 { percent * 3 } else { 300 };
        let m = &mut b.menus[i];
        m.legal.retain(|q| !matches!(q, Act::Guard));
        for (dx, dy) in [
            (3, 0),
            (2, 1),
            (2, -1),
            (1, 0),
            (0, 1),
            (0, -1),
            (-1, 0),
            (-2, 0),
            (-1, 1),
            (-1, -1),
        ] {
            m.legal
                .push(Act::Move(Point((x + dx) * SCALE, (y + dy) * SCALE)));
        }
        m.scripts[4] = m.legal[opponents];
        c.squads.push(8);
        c.tracks.push(Track::Own(i as u64));
    }
    for j in count..count + opponents {
        let a = &mut b.actors[j];
        a.pos = Point(goal.0, goal.1 - (j - count) as i32 * SCALE);
        a.mobile = true;
        a.speed = if armor { 15 } else { 17 };
        a.full = if armor { 400 } else { 300 };
        a.hp = a.full;
        a.value = if armor { 900 } else { 700 };
        c.acquisition.push((j, 32));
        c.squads.push(0);
        c.tracks.push(contact("B", "armor"));
        for i in 0..count {
            let h = weapon(&mut b, i, j, 65);
            h.range = 5 * SCALE;
            h.moving = true;
            h.locked = true;
            h.reload = 60;
            let h = weapon(&mut b, j, i, if armor { 90 } else { 65 });
            h.range = if armor { 1472 } else { 5 * SCALE };
            h.moving = true;
            h.locked = true;
            h.reload = if armor { 65 } else { 60 };
        }
    }
    (b, c)
}

#[test]
fn angled_replacement_can_preserve_cover_without_losing_the_first_shot() {
    for armor in [false, true] {
        let (b, c) = fresh_line(2, 1, armor, if armor { 45 } else { 35 });
        let f = plan(&b, Budget::default(), &c).unwrap();
        assert_eq!(f.handoffs, [(0, 1)], "armor={armor} {f:?}");
        assert_eq!(f.stats.screened, 1);
        assert!(f.decision.score > f.decision.script_score);
        let Act::Move(to) = f.decision.plan[0] else {
            panic!("exposed actor did not move")
        };
        assert!(to.0 > b.actors[0].pos.0 && to.1 != b.actors[0].pos.1);
        assert_eq!(f.decision.plan[1], Act::Pursue(2));
        assert_eq!(f.later, [Act::Pursue(2); 2]);
        assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
    }
}

#[test]
fn a_nearby_second_attacker_changes_the_viable_replacement_geometry() {
    for armor in [true, false] {
        let (b, c) = fresh_line(3, 2, armor, if armor { 50 } else { 45 });
        let f = plan(&b, Budget::default(), &c).unwrap();
        let mut off = c.clone();
        off.formation = false;
        let g = plan(&b, Budget::default(), &off).unwrap();
        assert!(f.stats.rotations > 0);
        if armor {
            assert_eq!(f.handoffs, [(0, 1)]);
            assert_eq!(f.decision.plan[2], Act::Pursue(4));
            assert!(f.decision.score > g.decision.score);
            // Both immediate focus and late acquisition are possible.
            let replies = path_result(&b, &c, &f).exchange;
            assert!(replies.iter().any(|s| s.survivors == 7));
            assert!(replies.iter().any(|s| s.survivors == 6));
        } else {
            // Against shorter reach, a direct counterattack can remove a
            // shooter before the projected handoff would pay for itself.
            assert!(f.handoffs.is_empty());
            assert_eq!(f.decision.plan, g.decision.plan);
            let mut alt = f.clone();
            alt.decision.plan = vec![
                Act::Move(Point(12 * SCALE, 9 * SCALE)),
                Act::Pursue(3),
                Act::Move(Point(9 * SCALE, 8 * SCALE)),
            ];
            alt.next = vec![alt.decision.plan[0], Act::Pursue(3), Act::Pursue(3)];
            alt.later = vec![Act::Pursue(3); 3];
            let trade = path_result(&b, &c, &alt);
            assert!(trade.exchange.iter().any(|s| s.survivors == 7));
            assert!(f.decision.score.unwrap() > trade.value);
        }
        assert!(f.decision.score > f.decision.script_score);
        assert!(f.stats.screened <= f.handoffs.len());
        assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
    }
}

#[test]
fn ablation_does_not_change_traffic_or_decisions_when_no_squad_can_relay() {
    let (b, mut c) = fresh_line(3, 2, false, 45);
    c.protected = vec![0, 1, 2];
    let enabled = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(enabled.stats.rotations, 0);
    c.formation = false;
    let disabled = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(enabled, disabled);
}

#[test]
fn shifted_two_step_plan_can_win_inside_two_nodes_and_yield_to_new_evidence() {
    let mut b = battle(1, 1);
    let retreat = Act::Move(Point(8 * SCALE, 10 * SCALE));
    b.menus[0].legal.push(retreat);
    b.actors[0].ready = 16;
    b.actors[1].ready = 16;
    let h = weapon(&mut b, 0, 1, 100);
    h.locked = true;
    h.range = 4 * SCALE;
    weapon(&mut b, 1, 0, 100).range = 4 * SCALE;
    let mut c = Context {
        tracks: vec![Track::Own(13), contact("B", "sentry")],
        ..Context::default()
    };
    c.previous = memory::remember(&b, &c, &[retreat], &[Act::Pursue(1)]);
    c.frame = 16;
    let cfg = Budget {
        nodes: 2,
        ..Budget::default()
    };
    let f = plan(&b, cfg, &c).unwrap();
    assert_eq!(f.decision.nodes, 2);
    assert_eq!(f.stats.continued, 1);
    assert_eq!(f.stats.kept, 1);
    assert_eq!(f.stats.kept_continuations, 1);
    assert_eq!(f.decision.plan, [retreat]);
    assert_eq!(f.next, [Act::Pursue(1)]);
    assert!(f.decision.score > f.decision.script_score);
    assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
    c.multistep = false;
    let one = plan(&b, cfg, &c).unwrap();
    assert_eq!(one.stats.reused, 1);
    assert_eq!(one.stats.continued, 0);
    assert!(f.decision.score > one.decision.score);
    c.multistep = true;
    c.shift = false;
    let constant = plan(&b, cfg, &c).unwrap();
    assert_eq!(constant.decision, one.decision);
    assert_eq!(constant.stats.continued, 0);
    assert_eq!(constant.stats.kept_continuations, 0);
    c.shift = true;
    b.actors[0].ready = 0;
    let immediate = plan(&b, cfg, &c).unwrap();
    assert_eq!(immediate.stats.continued, 1);
    assert_eq!(immediate.stats.kept, 0);
    assert_eq!(immediate.stats.kept_continuations, 0);
    assert_eq!(immediate.decision.plan, [Act::Pursue(1)]);
    assert_eq!(immediate.decision.score, immediate.decision.script_score);
}

#[test]
fn second_hint_is_rebound_independently_and_cannot_bypass_the_script_budget() {
    let mut b = battle(1, 2);
    let retreat = Act::Move(Point(8 * SCALE, 10 * SCALE));
    b.menus[0].legal.push(retreat);
    let mut c = Context {
        tracks: vec![
            Track::Own(13),
            contact("B", "sentry"),
            contact("C", "sentry"),
        ],
        ..Context::default()
    };
    c.previous = memory::remember(&b, &c, &[Act::Pursue(1)], &[retreat]);
    c.frame = 16;
    let cfg = Budget {
        nodes: 3,
        free: 0,
        ..Budget::default()
    };
    let f = plan(&b, cfg, &c).unwrap();
    assert_eq!((f.stats.reused, f.stats.continued), (1, 0));
    c.previous = memory::remember(&b, &c, &[retreat], &[Act::Pursue(1)]);
    c.frame = 32;
    c.tracks.swap(1, 2);
    b.actors.swap(1, 2);
    assert_eq!(
        memory::rebind(&b, &c, 0),
        Some((retreat, Some(Act::Pursue(2))))
    );
    c.tracks[2] = Track::Unknown;
    assert_eq!(memory::rebind(&b, &c, 0), Some((retreat, None)));
    b.menus[0].legal.pop();
    assert_eq!(memory::rebind(&b, &c, 0), None);
}

#[test]
fn more_flight_work_reduces_the_cap_but_never_exceeds_or_raises_a_caller_limit() {
    let (b, mut c) = crowded(20, 20, 8);
    let direct = menu::cap(&Evidence::new(&b, &c).unwrap(), 192);
    for i in 0..b.friendly {
        for j in b.friendly..b.actors.len() {
            c.flight.extend([(i, j, 19), (j, i, 19)]);
        }
    }
    let delayed = Evidence::new(&b, &c).unwrap();
    assert!(menu::cap(&delayed, 192) < direct);
    for max in [0, 1, 2, 6, 7, 16, 64, 192] {
        assert!(menu::cap(&delayed, max) <= max);
    }
    c.adaptive = false;
    assert_eq!(menu::cap(&Evidence::new(&b, &c).unwrap(), 192), 192);
}

#[test]
fn finish_a_wounded_runner_before_it_can_leave_passive_range() {
    let (mut b, mut c) = fresh_line(1, 1, false, 35);
    c.flight = vec![(0, 1, 18), (1, 0, 18)];
    b.actors[1].hp = 30;
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.decision.plan, [Act::Pursue(1)], "{f:?}");
    assert_eq!(Some(path_score(&b, &c, &f)), f.decision.score);
}

#[test]
fn two_vehicles_may_share_a_victim_but_cannot_book_the_same_cell() {
    let mut b = battle(2, 1);
    b.actors[1].pos.1 += SCALE;
    let goal = Act::Move(Point(9 * SCALE, 10 * SCALE));
    let mut c = Context::default();
    for i in 0..2 {
        weapon(&mut b, i, 2, 40);
        c.drives.push(Drive {
            actor: i,
            rot: 5,
            ..Drive::default()
        });
        b.menus[i].legal.push(goal);
        b.menus[i].scripts[4] = goal;
    }
    let e = Evidence::new(&b, &c).unwrap();
    let mut p = Path::constant([0; crate::MAX_FRIENDS]);
    assert!(!p.conflicts(&e));
    p.later[..2].fill(2);
    assert!(p.conflicts(&e));
    p.later[1] = 0;
    p.root[1] = 2;
    assert!(!p.conflicts(&e));
    p.next[..2].fill(2);
    assert!(p.conflicts(&e));
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert!(f.stats.conflicts > 0);
    for orders in [&f.decision.plan, &f.next, &f.later] {
        assert_ne!(*orders, vec![goal, goal]);
    }
    c.drives.pop();
    assert!(!p.conflicts(&Evidence::new(&b, &c).unwrap()));
}

#[test]
fn reserving_the_same_expanded_set_preserves_the_normal_actor_order() {
    let (b, mut on) = fresh_line(3, 2, true, 50);
    on.drives = (0..3)
        .map(|actor| Drive {
            actor,
            rot: 5,
            earliest: 29,
            latest: 29,
            from: None,
        })
        .collect();
    let mut off = on.clone();
    off.formation = false;
    let a = plan(&b, Budget::default(), &on).unwrap();
    let c = plan(&b, Budget::default(), &off).unwrap();
    assert_eq!(a.decision.free, c.decision.free);
    assert!(a.stats.rotations > 0 && a.stats.rotations <= a.stats.cap / 6);
    assert_eq!(c.stats.rotations, 0);
    assert_eq!(a.decision.script_score, c.decision.script_score);
    assert_eq!(a.decision.seed_nodes, c.decision.seed_nodes);
    assert_eq!(a.decision.group_nodes, c.decision.group_nodes);
    assert_eq!(a.decision.individual_nodes, c.decision.individual_nodes);
    assert_eq!(Some(path_score(&b, &on, &a)), a.decision.score);
}

#[test]
fn the_one_node_seed_finds_an_alternating_chain_without_using_an_undeclared_free_order() {
    let mut b = battle(3, 1);
    let x = Act::Move(Point(8 * SCALE, 10 * SCALE));
    let y = Act::Move(Point(9 * SCALE, 10 * SCALE));
    let z = Act::Move(Point(10 * SCALE, 11 * SCALE));
    let mut c = Context::default();
    for (i, (first, second)) in [(x, y), (y, z), (x, x)].into_iter().enumerate() {
        b.actors[i].pos.1 += i as i32 * SCALE;
        b.menus[i].scripts = [first, first, second, first, second];
        b.menus[i].legal = if first == second {
            vec![first, Act::Guard]
        } else {
            vec![first, second, Act::Guard]
        };
        c.drives.push(Drive {
            actor: i,
            rot: 5,
            ..Default::default()
        });
    }
    let cfg = Budget {
        nodes: 1,
        free: 0,
        ..Default::default()
    };
    let f = plan(&b, cfg, &c).unwrap();
    assert_eq!(f.decision.nodes, 1);
    assert_eq!(f.decision.plan, [y, z, x]);
    assert_eq!(f.next, [y, z, x]);
    assert_eq!(f.later, [y, z, x]);
    assert_eq!(f.stats.rerouted, 2);
    assert!(!f.stats.forced_overlap);
    assert_eq!(f.decision.script_score, f.decision.score);
    assert_eq!(f.decision.score, Some(path_score(&b, &c, &f)));
    assert!(f.decision.free.is_empty());
    b.menus[1].scripts = [y; 5];
    let blocked = plan(&b, cfg, &c).unwrap();
    assert!(blocked.stats.forced_overlap);
    assert_eq!(blocked.decision.plan, [x, y, x]);
    let free = plan(&b, Budget { free: 1, ..cfg }, &c).unwrap();
    assert!(!free.stats.forced_overlap);
    assert_eq!(free.decision.free.len(), 1);
    assert!(free.decision.plan.contains(&Act::Guard));
    assert_eq!(free.decision.nodes, 1)
}
#[test]
fn the_seed_leaves_shared_non_vehicle_destinations_alone() {
    let mut b = battle(2, 1);
    let goal = Act::Move(Point(8 * SCALE, 10 * SCALE));
    for m in &mut b.menus {
        m.legal.push(goal);
        m.scripts[0] = goal;
    }
    let f = plan(
        &b,
        Budget {
            nodes: 1,
            ..Default::default()
        },
        &Context::default(),
    )
    .unwrap();
    assert_eq!(f.stats.rerouted, 0);
    assert_eq!(f.decision.plan, [goal, goal]);
}

#[test]
fn a_continuing_attack_breaks_only_exact_ties_without_spending_another_node() {
    let mut b = battle(1, 2);
    b.actors[2] = b.actors[1];
    b.menus[0].scripts[1] = Act::Pursue(2);
    for j in 1..=2 {
        weapon(&mut b, 0, j, 40);
    }
    let plain = plan(&b, Budget::default(), &Context::default()).unwrap();
    let c = Context {
        sustained: vec![(0, 2)],
        ..Context::default()
    };
    let held = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(plain.decision.plan, [Act::Pursue(1)]);
    assert_eq!(held.decision.plan, [Act::Pursue(2)]);
    assert_eq!(
        (held.stats.sustained_eligible, held.stats.sustained_chosen),
        (1, 1)
    );
    assert_eq!(plain.decision.score, held.decision.score);
    assert_eq!(plain.stats.mean, held.stats.mean);
    assert_eq!(plain.stats.worst, held.stats.worst);
    assert!(held.decision.nodes <= Budget::default().nodes);
    weapon(&mut b, 0, 1, 100);
    weapon(&mut b, 1, 0, 150);
    b.actors[1].ready = 16;
    let urgent = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(urgent.decision.plan, [Act::Pursue(1)]);
    assert_eq!(
        (
            urgent.stats.sustained_eligible,
            urgent.stats.sustained_chosen
        ),
        (1, 0)
    );
}

#[test]
fn bad_continuation_evidence_cannot_grant_a_target_or_relabel_a_guard() {
    let mut b = battle(2, 2);
    weapon(&mut b, 0, 2, 40);
    weapon(&mut b, 0, 3, 40);
    b.menus[0].legal.retain(|&a| a != Act::Pursue(3));
    for sustained in [
        vec![(0, 2), (0, 2)],
        vec![(0, 3)],
        vec![(0, 0)],
        vec![(0, usize::MAX)],
        vec![(usize::MAX, 3)],
        vec![(1, 2)],
    ] {
        let c = Context {
            sustained,
            ..Context::default()
        };
        let f = plan(&b, Budget::default(), &c).unwrap();
        assert_eq!(
            (f.stats.sustained_eligible, f.stats.sustained_chosen),
            (0, 0)
        );
        assert_ne!(f.decision.plan[0], Act::Pursue(3));
    }
}

#[test]
fn a_one_use_effect_is_not_a_persistent_attack() {
    let mut b = battle(1, 1);
    weapon(&mut b, 0, 1, 40).suicide = true;
    let c = Context {
        sustained: vec![(0, 1)],
        ..Context::default()
    };
    let f = plan(&b, Budget::default(), &c).unwrap();
    assert_eq!(f.stats.sustained_eligible, 0);
}

#[test]
fn joint_line_offers_a_wait_and_lateral_move_before_contact() {
    let mut b = battle(3, 1);
    b.actors[3].pos = Point(22 * SCALE, 10 * SCALE);
    b.actors[3].mobile = true;
    let mut c = Context {
        squads: vec![9, 9, 9, 0],
        ..Default::default()
    };
    for i in 0..3 {
        let x = if i == 1 { 13 } else { 10 };
        let y = 9 + i as i32;
        b.actors[i].pos = Point(x * SCALE, y * SCALE);
        weapon(&mut b, i, 3, 25);
        weapon(&mut b, 3, i, 25);
        let step = Point((x + 1) * SCALE, y * SCALE);
        let spread = Point((x + 1) * SCALE, (y + i as i32 - 1) * SCALE);
        b.menus[i]
            .legal
            .extend([Act::Move(step), Act::Move(spread)]);
        c.orders.push(Orders {
            line: Some(Line {
                step,
                spread,
                lead: i == 1,
                can_stop: true,
            }),
            ..Orders::default()
        });
    }
    let plans = |b: &Battle, c: &Context| {
        let e = Evidence::new(b, c).unwrap();
        let book = Book::new(&e, 0).unwrap();
        let plans = cohesion::march(&e, &book);
        assert!(book.free.is_empty());
        assert!(book.choices.iter().all(|q| q.len() == 1));
        plans.map(|v| v.map(|r| menu::decode(b, r)))
    };
    let [advance, spread, wait] = plans(&b, &c);
    let advance = advance.unwrap();
    assert_eq!(advance[1], Act::Guard);
    assert_eq!(advance[0], Act::Move(Point(11 * SCALE, 9 * SCALE)));
    assert_eq!(spread.unwrap()[2], Act::Move(Point(11 * SCALE, 12 * SCALE)));
    assert_eq!(wait.unwrap(), [Act::Pursue(3), Act::Guard, Act::Pursue(3)]);
    // A screened interceptor should immediately take its shot on contact.
    b.actors[3].pos = Point(18 * SCALE, 10 * SCALE);
    assert!(
        plans(&b, &c)
            .iter()
            .flatten()
            .all(|r| r[1] == Act::Pursue(3))
    );
    b.actors[3].pos = Point(22 * SCALE, 10 * SCALE);
    c.squads[1] = 8;
    assert!(plans(&b, &c)[2].is_none());
    c.squads[1] = 9;
    c.joint = false;
    assert!(plans(&b, &c).iter().all(Option::is_none));
    c.joint = true;
    c.orders[1].line.as_mut().unwrap().can_stop = false;
    assert!(plans(&b, &c).iter().all(Option::is_none));
    c.orders[1].line.as_mut().unwrap().can_stop = true;
    b.menus[1].legal.retain(|&a| a != Act::Guard);
    assert!(plans(&b, &c).iter().all(Option::is_none));
    b.menus[1].legal.push(Act::Guard);
    assert!(plans(&b, &c)[2].is_some());
    let tiny = plan(
        &b,
        Budget {
            nodes: 1,
            free: 0,
            ..Default::default()
        },
        &c,
    )
    .unwrap();
    assert_eq!(tiny.decision.nodes, 1);
    assert_eq!(tiny.stats.march, [0; 3]);
    let cfg = Budget {
        nodes: 32,
        free: 0,
        ..Default::default()
    };
    let f = plan(&b, cfg, &c).unwrap();
    assert_eq!(f.stats.march, [1; 3]);
    assert!(f.decision.nodes <= 32 && f.decision.free.is_empty());
    assert_eq!(f, plan(&b, cfg, &c).unwrap());
}

#[test]
fn a_brake_never_recruits_another_squad_or_moves_into_the_leader() {
    let mut b = battle(4, 1);
    b.actors[4].pos = Point(24 * SCALE, 10 * SCALE);
    let mut c = Context {
        squads: vec![1, 1, 2, 2, 0],
        ..Default::default()
    };
    for i in 0..4 {
        let pos = Point(
            (10 + 2 * (i % 2) as i32) * SCALE,
            (10 + i as i32 / 2) * SCALE,
        );
        b.actors[i].pos = pos;
        let step = Point(pos.0 + 2 * SCALE, pos.1);
        b.menus[i].legal.push(Act::Move(step));
        c.orders.push(Orders {
            line: Some(Line {
                step,
                spread: step,
                lead: i % 2 == 1,
                can_stop: i != 1,
            }),
            ..Default::default()
        });
        weapon(&mut b, i, 4, 25);
    }
    let proposals = |c: &Context| {
        let e = Evidence::new(&b, c).unwrap();
        let book = Book::new(&e, 0).unwrap();
        cohesion::march(&e, &book).map(|r| r.map(|root| menu::decode(&b, root)))
    };
    let [a, s, w] = proposals(&c);
    assert!(a.is_none() && s.is_none());
    assert_eq!(
        w.unwrap(),
        [Act::Pursue(4), Act::Pursue(4), Act::Pursue(4), Act::Guard]
    );
    c.protected.push(3);
    assert!(proposals(&c).iter().all(Option::is_none));
    c.protected.clear();
    c.orders[1].line.as_mut().unwrap().can_stop = true;
    assert_eq!(
        proposals(&c)[2].as_deref(),
        Some([Act::Pursue(4), Act::Guard, Act::Pursue(4), Act::Guard].as_slice())
    );
    c.orders[0].line.as_mut().unwrap().step = Point(-1, SCALE);
    assert!(Evidence::new(&b, &c).is_err());
}

#[test]
fn a_reloading_leader_can_wait_only_until_its_next_shot_is_ready() {
    let mut b = battle(2, 1);
    let mut c = Context {
        squads: vec![8, 8, 0],
        ..Default::default()
    };
    b.actors[2].pos = Point(17 * SCALE, 10 * SCALE);
    b.actors[1].pos = Point(12 * SCALE, 10 * SCALE);
    for i in 0..2 {
        let step = Point(11 * SCALE, 10 * SCALE);
        c.orders.push(Orders {
            line: Some(Line {
                step,
                spread: step,
                lead: i == 1,
                can_stop: true,
            }),
            ..Default::default()
        });
        weapon(&mut b, i, 2, 25);
    }
    for (ready, waiting) in [(0, false), (16, false), (17, true), (65, true), (0, false)] {
        b.actors[1].ready = ready;
        let e = Evidence::new(&b, &c).unwrap();
        let book = Book::new(&e, 0).unwrap();
        let wait = cohesion::march(&e, &book)[2];
        assert_eq!(wait.is_some(), waiting, "ready {ready}");
    }
}

#[test]
fn a_static_siege_keeps_the_same_plan_and_accounting_as_four_full_rollouts() {
    let (mut b, mut c) = crowded(13, 2, 0);
    let n = b.actors.len();
    for j in b.friendly..n {
        b.actors[j].mobile = false;
        b.actors[j].speed = 0;
        b.hits[j * n..(j + 1) * n].fill(Hit::default());
        c.flight.push((0, j, 14));
    }
    c.weights = [1, 7, 5, 2];
    c.turning.push(1);
    c.drives.push(Drive {
        actor: 1,
        rot: 4,
        latest: 16,
        ..Drive::default()
    });
    c.cadence.push(Cadence::Ordered {
        actor: 0,
        ready: 96,
    });
    for (nodes, multi) in [(1, true), (28, false), (42, true)] {
        c.multistep = multi;
        let cfg = Budget {
            nodes,
            ..Budget::default()
        };
        let mut e = Evidence::new(&b, &c).unwrap();
        assert!(e.fixed_pairs);
        let paired = engine::run(&e, cfg).unwrap();
        e.fixed_pairs = false;
        let full = engine::run(&e, cfg).unwrap();
        assert_eq!(paired, full, "nodes={nodes}, multi={multi}");
        assert_eq!(paired.stats.branches, paired.decision.nodes * 4);
    }
}

#[test]
fn a_mobile_or_armed_contact_or_a_control_link_restores_independent_replies() {
    let mut b = battle(2, 1);
    let mut c = Context {
        flight: vec![(0, 2, 4)],
        ..Context::default()
    };
    weapon(&mut b, 0, 2, 10);
    let paired = |b: &Battle, c: &Context| Evidence::new(b, c).unwrap().fixed_pairs;
    assert!(paired(&b, &c));
    b.actors[2].speed = 12;
    b.actors[2].mobile = true;
    assert!(!paired(&b, &c));
    b.actors[2].mobile = false;
    b.actors[2].speed = 0;
    weapon(&mut b, 2, 0, 10).no_auto = true;
    assert!(!paired(&b, &c));
    b.hits[6] = Hit::default();
    c.links.push(Link {
        controller: 0,
        subject: 1,
        limit: 0,
    });
    assert!(!paired(&b, &c));
    c.links.clear();
    c.controls.push(cc(0, 2));
    assert!(!paired(&b, &c));
    c.controls.clear();
    c.weights[1] = 0;
    assert!(!paired(&b, &c));
    c.weights[1] = 4;
    assert!(paired(&b, &c));
}
