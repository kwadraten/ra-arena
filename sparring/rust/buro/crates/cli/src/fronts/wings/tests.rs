use super::*;
use crate::fronts::tests::{base, unit, with_map};

#[test]
fn opening_salvo_counts_ground_guns_that_can_reach_and_reload_within_the_window() {
    // Synthetic tank with a six-cell cannon and an eight-cell AA-only launcher.
    // It moves one cell every 16 frames. Readiness is a bit, not a timer.
    for (case, ready, ammo, distance, speed, minimum, expected) in [
        ("unknown", None, None, 9, 16, 0, 1),
        ("too far for ground", None, None, 10, 16, 0, 0),
        ("reloading", Some(false), Some(1), 6, 16, 0, 0),
        ("ready again", Some(true), Some(1), 6, 16, 0, 1),
        ("out of ammunition", Some(true), Some(0), 5, 16, 0, 0),
        ("can reverse", Some(true), Some(1), 1, 16, 4, 1),
        ("trapped", Some(true), Some(1), 1, 0, 4, 0),
        ("stationary", Some(true), Some(1), 4, 0, 4, 1),
    ] {
        let mut v = base();
        v["units"] = json!([unit(0, "APOC", 12, 18)]);
        v["units"][0]["weaponReady"] = json!(ready);
        v["units"][0]["ammo"] = json!(ammo);
        with_map(&v, &[], |t| {
            let u = t.w.units[0];
            let mut s = t.book.profile(u);
            s.primary.reload = 120;
            s.primary.min = minimum * SCALE;
            s.speed = speed;
            s.ammo = 1;
            let goal = Cell(u.pos.0 + distance, u.pos.1);
            let m = Member {
                id: t.ids.id(u),
                u,
                s,
            };
            assert_eq!(formation::fit(&[m], goal).2, expected, "{case}");
            let mut special = m;
            special.s.primary.effect = crate::rules::Effect::Control;
            assert_eq!(formation::fit(&[special], goal).2, 0, "control {case}");
        });
    }
}

#[test]
fn opening_salvo_keeps_an_arrived_reloading_unit_on_the_field() {
    let mut v = base();
    v["units"] = json!([unit(0, "APOC", 12, 18)]);
    v["units"][0]["weaponReady"] = false.into();
    with_map(&v, &[], |t| {
        let u = t.w.units[0];
        let mut s = t.book.profile(u);
        s.primary.reload = 120;
        s.speed = SCALE / 16;
        let m = Member {
            id: t.ids.id(u),
            u,
            s,
        };
        let goal = Cell(20, 18);
        assert_eq!(contact(&m, goal), 32, "AA is not ground reach");
        for (start, eta, first) in [(0, 32, 60), (32, 0, 28), (60, 0, 0), (90, 0, 0)] {
            let rank = crate::operations::attackers(std::iter::once((u, &s)), goal, start, 1800);
            assert_eq!(
                (rank[0].arrival_frame, rank[0].opening_delay),
                (eta, first),
                "start {start}"
            );
        }
        let mut short = m;
        short.s.primary.range -= 1;
        assert_eq!(contact(&short, goal), 33, "partial frames round up");
        // A shorter but faster secondary can supply the opening shot even
        // when the primary cannot. Only one actor contributes to the salvo.
        let mut twin = m;
        twin.s.secondary = s.primary;
        twin.s.secondary.range = 5 * SCALE;
        twin.s.secondary.reload = 32;
        assert_eq!(formation::fit(&[twin], goal).2, 1);
        twin.s.secondary.range -= 1;
        assert_eq!(formation::fit(&[twin], goal).2, 0);
        twin.s.secondary.range = 12 * SCALE;
        twin.s.secondary.base = 0;
        assert_eq!(formation::fit(&[twin], goal).2, 0);
        assert_eq!(contact(&twin, goal), 32, "empty secondary");
    });
}

#[test]
fn the_local_enemy_and_recognized_armour_keep_their_slots() {
    let target = Cell(31, 19);
    for (case, unknown, far, options, can_win) in [
        ("local", 0, 0, &[][..], false),
        ("outside radius", 0, 48, &[], false),
        ("unknown bodies", 48, 0, &[], false),
        ("disabled", 0, 48, &["--ablate", "lanchester-power"], true),
    ] {
        let mut v = base();
        v["units"] = json!(
            (0..unknown + 2)
                .map(|i| unit(i, "APOC", 28, 18 + (i % 2) as i32))
                .collect::<Vec<_>>()
        );
        v["enemies"] = json!((0..far + 5).map(|i| json!({
            "id": format!("e{i:02}"), "type":"APOC","category":"vehicle","owner":"P2","health":100,
            "x": if i < far { 80 } else { 30 + i - far }, "y":19
        })).collect::<Vec<_>>());
        with_map(&v, options, |t| {
            let group =
                t.w.units
                    .iter()
                    .enumerate()
                    .map(|(i, &u)| {
                        let mut s = t.book.profile(u);
                        s.body_known &= i >= unknown;
                        Member {
                            id: t.ids.id(u),
                            u,
                            s,
                        }
                    })
                    .collect::<Vec<_>>();
            assert_eq!(lanchester_can_win(t, &group, target, 24), can_win, "{case}");
        });
    }
}
