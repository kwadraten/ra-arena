use super::super::tests::roster;
use super::*;
use crate::{geography::Geography, memory::Memory, rules::tests::compile, tracking::Registry};

fn track(variant: &str, mut verify: impl FnMut(u32, &Combat, Actor)) {
    let book = compile(
        "[APOC]\nSpeed=7\nROT=5\nStrength=200\nOpportunityFire=yes\n[Gun]\nRange=5\nROF=60",
    );
    let mut v = roster();
    v["units"][0]["health"] = json!(100);
    if matches!(variant, "mixed" | "both") {
        let mut other = v["enemies"][0].clone();
        other["y"] = json!(8);
        other["id"] = json!("other");
        v["enemies"].as_array_mut().unwrap().push(other);
    }
    let flags = if matches!(
        variant,
        "timing" | "memory" | "opponent" | "adversarial" | "planning" | "cadence"
    ) {
        vec!["--ablate", variant]
    } else {
        vec![]
    };
    let policy = crate::options::Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let mut c = Combat::default();
    let mut registry = Registry::default();
    let mut memory = Memory::default();
    let mut map = Geography::default();
    for frame in (160..=256).step_by(16) {
        if variant == "gap" && frame == 176 {
            continue;
        }
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        if frame == 176 {
            match variant {
                "owner" => v["enemies"][0]["owner"] = json!("new"),
                "away" => v["units"][0]["x"] = json!(7),
                "far" => v["units"][0]["x"] = json!(2),
                _ => (),
            }
        }
        if frame == 208 {
            v["units"][0]["health"] = match variant {
                "both" => json!(60),
                "odd" => json!(90),
                _ => json!(80),
            };
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = registry.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        memory.observe(&w, &map, &book, &mut intel, policy);
        let turn = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            intel: &intel,
            map: &map,
            policy,
        };
        let id = ids.id(w.units[0]);
        c.cadence.observe(&turn);
        if frame <= 176 {
            let mut report = Report::default();
            report.claims.push(id);
            let submitted = match (frame, variant) {
                (160, "rejected") => vec![],
                (160, _) => vec!["fire".to_owned()],
                _ => vec!["back".to_owned()],
            };
            c.submitted(&turn, &submitted, &mut report);
        }
        verify(frame, &c, id);
    }
}

#[test]
fn unconfirmed_contacts_can_only_suggest_pending_shots_before_nominal_arrival() {
    for case in [
        "one",
        "owner",
        "away",
        "cadence",
        "gap",
        "far",
        "timing",
        "memory",
        "opponent",
        "adversarial",
        "planning",
    ] {
        track(case, |frame, c, id| {
            if !matches!(frame, 160 | 176 | 192) {
                return;
            }
            let has = c.cadence.enemy.values().any(|a| {
                a.victim == id
                    && matches!(a.predicted(frame, 1, 0), Some(p::Cadence::Aiming { .. }))
            });
            let expected = matches!(case, "one" | "away") && (176..=192).contains(&frame)
                || case == "owner" && frame == 192;
            assert_eq!(has, expected, "{case} {frame}");
        })
    }
}

#[test]
fn all_candidates_for_the_same_damage_bucket_must_be_needed_before_inferring_reload() {
    for (case, count) in [("one", 1), ("both", 2), ("mixed", 0), ("odd", 0)] {
        track(case, |frame, c, id| {
            if frame < 208 {
                return;
            }
            let inferred = c
                .cadence
                .enemy
                .values()
                .filter(|a| {
                    a.victim == id
                        && matches!(a.predicted(frame, 1, 0), Some(p::Cadence::Damage { .. }))
                })
                .count();
            assert_eq!(
                inferred,
                if frame < 240 { count } else { 0 },
                "{case} {frame}"
            );
        });
    }
}

#[test]
fn plausible_own_reload_after_a_move_requires_an_accepted_command_and_continuity() {
    for case in [
        "one",
        "rejected",
        "gap",
        "timing",
        "memory",
        "adversarial",
        "planning",
    ] {
        track(case, |frame, c, id| {
            let live = c.cadence.own.get(&id).map(|q| q.0);
            let expected = case == "one" && frame < 220 || case == "gap" && frame == 160;
            assert_eq!(live, expected.then_some(220), "{case} {frame}");
        })
    }
}
