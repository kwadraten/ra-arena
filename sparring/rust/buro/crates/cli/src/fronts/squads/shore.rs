//! Use real association across distinct observations. The boat never
//! supplies a passenger manifest, an attack alias or a landing report.
use super::*;
use crate::{
    fronts::tests::{base, unit},
    geography::Geography,
    memory::Memory,
    options::Options,
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};

fn watch(
    code: &str,
    well: bool,
    steps: &[(i32, i32, u32)],
    flags: &[&str],
) -> Vec<(usize, Option<Role>)> {
    let book = compile(
        "[BuildingTypes]\n4=NACNST\n5=CAOILD\n[NACNST]\nConstructionYard=yes\nStrength=1000\n\
         [CAOILD]\nStrength=500\nCapturable=yes\nProduceCashAmount=20\nProduceCashDelay=30\n\
         [VehicleTypes]\n4=LCRF\n5=SAPC\n6=YHVR\n[APOC]\nSpeed=8\n\
         [SAPC]\nStrength=300\nArmor=heavy\nNaval=yes\nSpeed=8\nPassengers=12\n\
         [YHVR]\nStrength=300\nArmor=heavy\nNaval=yes\nSpeed=8\nPassengers=12\n\
         [LCRF]\nStrength=300\nArmor=heavy\nNaval=yes\nSpeed=8\nPassengers=12",
    );
    let policy = Options::parse(flags.iter().map(std::ffi::OsString::from))
        .unwrap()
        .policy;
    let mut roster = Roster::default();
    let mut registry = Registry::default();
    let mut memory = Memory::default();
    let mut map = Geography::default();
    let mut v = base();
    let at = if well { 35 } else { 5 };
    if well {
        assert_eq!(book.kind("CAOILD"), Kind::Oil);
        v["buildings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"oil","type":"CAOILD",
            "category":"building","x":at,"y":19,"health":100}));
    }
    v["exploredTerrain"] = json!(
        (1..32)
            .map(|y| json!({"x":0,"y":y,
        "cells":format!("{}{}", "0".repeat((at+8) as usize), "2".repeat(48))}))
            .collect::<Vec<_>>()
    );
    v["units"] = json!([
        unit(0, "APOC", at + 1, 18),
        unit(1, "APOC", at + 2, 19),
        unit(2, "APOC", at + 1, 20)
    ]);
    let mut answers = Vec::new();
    for &(dx, dy, frame) in steps {
        v["tick"] = json!(frame / 16);
        v["frame"] = json!(frame);
        v["enemies"] = if dx == 0 {
            json!([])
        } else {
            json!([{"id":format!("e{frame}"),
            "owner":"P2","type":code,"category":"vehicle","health":100,"x":at+dx,"y":19+dy}])
        };
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = registry.advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        memory.observe(&w, &map, &book, &mut intel, policy);
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            book: &book,
            policy,
            intel: &intel,
        };
        let members = w
            .units
            .iter()
            .map(|&u| Member {
                id: ids.id(u),
                u,
                s: book.profile(u),
            })
            .collect::<Vec<_>>();
        let mut a = Activity::default();
        a.assignments
            .insert(members[0].id, Assignment::new(Role::Scout, w.home, 0, 0));
        let threats = roster.reserve(&t, &members, &mut a, None);
        assert_eq!(a.assignments[&members[0].id].role, Role::Scout);
        let order = a.assignments.get(&members[1].id);
        if let Some(o) = order.filter(|o| o.role == Role::Cover) {
            assert!(o.focus.is_none() && map.land_reachable(o.goal));
            assert!(o.goal.0 > at && o.goal.0 < at + 8);
        }
        answers.push((threats, order.map(|o| o.role)));
        roster.plan(&t, &members, &mut a);
        if threats == 0 {
            assert!(
                a.assignments
                    .get(&members[1].id)
                    .is_none_or(|o| o.role != Role::Cover),
                "an expired screen is not a standing mission"
            );
        }
    }
    answers
}

#[test]
fn a_live_ferry_closing_on_the_yard_or_well_only_calls_a_local_screen() {
    let frames = [
        (23, 0, 4800),
        (22, 0, 4816),
        (21, 0, 4832),
        (22, 0, 4848),
        (21, 0, 4864),
        (0, 0, 4880),
    ];
    let out = (0, None);
    let screen = (1, Some(Role::Cover));
    for code in crate::knowledge::TRANSPORT_CODES {
        for well in [false, true] {
            assert_eq!(
                watch(code, well, &frames, &[]),
                [out, screen, screen, out, screen, out],
                "{code}, well={well}"
            );
        }
    }
    for knob in ["beach-watch", "association"] {
        assert_eq!(
            watch("SAPC", false, &frames, &["--ablate", knob]),
            [out; 6],
            "{knob}"
        );
    }
}

#[test]
fn no_advance_warning_from_a_glimpse_crossing_or_old_track_and_close_defense_still_works() {
    let frames = [
        (21, 2, 4800),
        (21, 1, 4816),
        (21, 1, 4832),
        (20, 1, 4896),
        (19, 1, 4912),
        (17, 0, 4928),
    ];
    let out = (0, None);
    assert_eq!(
        watch("LCRF", false, &frames, &[]),
        [
            out,
            out,
            out,
            out,
            (1, Some(Role::Cover)),
            (1, Some(Role::Intercept))
        ]
    );
}
