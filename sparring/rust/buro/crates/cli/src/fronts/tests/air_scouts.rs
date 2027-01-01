use super::*;
use crate::production::Production;

fn view(v: &Value, check: impl FnOnce(&Turn)) {
    with_map(v, &[], |base| {
        let book = compile(
            "[VehicleTypes]\n10=ZEP\n11=DISK\n12=LIFT\n13=SIEGE\n[InfantryTypes]\n10=JUMPJET\n11=DOG\n[AircraftTypes]\n10=ORCA\n11=EYE\n[ZEP]\nSpeed=5\nCost=2000\nBalloonHover=yes\nArmor=medium\n[DISK]\nSpeed=15\nCost=1750\nBalloonHover=yes\n[LIFT]\nSpeed=12\nCost=800\nPassengers=4\nHoverAttack=yes\n[SIEGE]\nSpeed=14\nCost=1200\nHoverAttack=yes\nIsSimpleDeployer=yes\n[JUMPJET]\nSpeed=9\nCost=600\nBalloonHover=yes\n[DOG]\nSpeed=8\nCost=200\nDetectDisguise=yes\n[ORCA]\nSpeed=16\nCost=1000\nAmmo=1\n[EYE]\nSpeed=10\nCost=500",
        );
        check(&Turn {
            book: &book,
            ..*base
        });
    });
}

#[test]
fn a_gap_between_sorties_does_not_loan_heavy_aircraft_to_the_scouts() {
    let mut state = base();
    let mut light = unit(6, "JUMPJET", 8, 19);
    light["category"] = json!("infantry");
    let mut plane = unit(4, "ORCA", 9, 19);
    plane["category"] = json!("aircraft");
    state["units"] = json!([
        unit(0, "DISK", 9, 20),
        unit(1, "ZEP", 10, 20),
        unit(2, "LIFT", 11, 20),
        unit(3, "SIEGE", 12, 20),
        plane,
        light
    ]);
    view(&state, |t| {
        let mut a = Activity::default();
        let jet = t.ids.id(*t.w.units.last().unwrap());
        a.occupied.insert(jet);
        assert!(Member::air_scouts(t, &a).next().is_none());
        a.occupied.remove(&jet);
        let members = Member::air_scouts(t, &a).collect::<Vec<_>>();
        assert_eq!(members.iter().map(|m| m.id).collect::<Vec<_>>(), [jet]);
        Commander::default().scout(t, &members, &mut a);
        assert_eq!(a.assignments[&jet].role, Role::Scout);
    });
}

#[test]
fn light_observers_still_need_current_permission_to_leave() {
    for (field, val, expected) in [
        ("health", json!(100), true),
        ("mode", json!("repair"), false),
        ("occupants", json!(1), false),
        ("capabilities", json!(["guard"]), false),
    ] {
        let mut v = base();
        let mut eye = unit(0, "EYE", 8, 19);
        eye["category"] = json!("aircraft");
        eye[field] = val;
        v["units"] = json!([eye]);
        view(&v, |t| {
            assert_eq!(
                Member::air_scouts(t, &Activity::default()).next().is_some(),
                expected,
                "{field}"
            )
        });
    }
}

#[test]
fn a_heavy_airframe_is_neither_a_vacancy_filler_nor_a_scout_purchase() {
    for mode in ["offered", "queued", "idle", "alone"] {
        let mut v = base();
        v["actions"] = json!([{"id":"air","kind":"produce","category":"vehicle","type":"DISK"}]);
        if mode != "alone" {
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"dog","kind":"produce","category":"infantry","type":"DOG"}));
        }
        if mode == "idle" {
            v["units"] = json!([unit(0, "ZEP", 8, 19)]);
        }
        if mode == "queued" {
            v["production"] = json!([{"category":"vehicle","type":"DISK","progress":90}]);
        }
        view(&v, |t| {
            let scout = scouting::request(t, &Activity::default(), &Production::default(), false);
            assert_eq!(
                scout.map(|q| q.bid.1).as_deref(),
                (mode != "alone").then_some("DOG"),
                "{mode}"
            );
        });
    }
}
