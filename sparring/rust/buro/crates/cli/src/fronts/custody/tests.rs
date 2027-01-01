use super::super::tests::{base, unit, with_map};
use super::*;
use crate::{investment::Haul, strategic::Intel, tracking::Registry};
use std::collections::BTreeSet;

const CAR: Cell = Cell(40, 19);
const PAD: Cell = Cell(60, 19);

/// Four tanks and four soldiers around the vehicle, two tanks at the old base.
fn road(foes: &[(i32, i32)]) -> Value {
    let mut v = base();
    v["buildings"] =
        json!([{"id":"plant","type":"NAWEAP","category":"building","x":6,"y":19,"health":100}]);
    let mut units = (0..4)
        .map(|i| unit(i, "APOC", CAR.0 - 3 + 2 * i as i32, CAR.1 + 3))
        .collect::<Vec<_>>();
    units.extend((4..8).map(|i| unit(i, "E2", CAR.0 - 8 + i as i32, CAR.1 - 3)));
    units.extend((8..10).map(|i| unit(i, "APOC", i as i32, 23)));
    v["units"] = json!(units);
    v["enemies"] = json!(foes.iter().enumerate().map(|(i, p)|
        json!({"id":format!("e{i}"),"type":"APOC","category":"vehicle","x":p.0,"y":p.1,"owner":"P2","health":100}))
        .collect::<Vec<_>>());
    v
}

#[derive(Default)]
struct Trip {
    commander: Commander,
    registry: Registry,
    frame: u32,
}

impl Trip {
    /// The escort that is left after one turn, by the numbers of `road`.
    fn step(
        &mut self,
        foes: &[(i32, i32)],
        leg: Leg,
        options: &[&str],
        call: impl FnOnce(&mut Activity, &mut crate::operations::Directive),
    ) -> (BTreeSet<usize>, Activity) {
        self.frame += 16;
        let mut v = road(foes);
        v["frame"] = json!(4_800 + self.frame);
        v["tick"] = json!((4_800 + self.frame) / 16);
        let mut out = None;
        with_map(&v, options, |t| {
            let ids = self.registry.advance(t.w, t.book);
            let mut intel = Intel::read(t.w, t.book, t.policy);
            intel.directive = t.intel.directive.clone();
            let op = &mut intel.directive.operation;
            op.tank = Some(t.book.get("APOC", "vehicle", 0, None));
            let mut a = Activity {
                haul: Some(Haul {
                    at: CAR,
                    goal: PAD,
                    leg,
                }),
                ..Default::default()
            };
            call(&mut a, op);
            let t = Turn {
                ids: &ids,
                intel: &intel,
                ..*t
            };
            if self.frame == 16 {
                // The turn before, all eight were told to go with the vehicle.
                self.commander.custody.seats = t.w.units[..8]
                    .iter()
                    .map(|&u| (t.ids.id(u), Seat::new(u)))
                    .collect();
            }
            self.commander.plan(&t, &mut a);
            let guards =
                t.w.units
                    .iter()
                    .enumerate()
                    .filter(|(_, u)| {
                        a.assignments
                            .get(&t.ids.id(**u))
                            .is_some_and(|o| o.escort())
                    })
                    .map(|(i, _)| i)
                    .collect();
            out = Some((guards, a));
        });
        out.unwrap()
    }
}

#[test]
fn an_ordinary_muster_never_takes_a_guard() {
    let mut trip = Trip::default();
    // The race no longer asks for anybody once the vehicle is near its place.
    for leg in [Leg::Travel, Leg::Unpack, Leg::Unpack, Leg::Settle] {
        let (guards, a) = trip.step(&[], leg, &[], |_, _| {});
        assert_eq!(guards, (0..8).collect(), "{leg:?}");
        assert!(!a.events.contains(&"convoy_guard_released"));
        for (id, o) in a.assignments.iter().filter(|(_, o)| o.escort()) {
            let (near, far) = (o.goal.d(CAR).min(o.goal.d(PAD)), 9 * 9);
            assert!((16..=far).contains(&near), "{id:?} {leg:?}");
        }
    }
    let (guards, _) =
        Trip::default().step(&[], Leg::Unpack, &["--ablate", "convoy-hold"], |_, _| {});
    assert!(guards.is_empty(), "this is what happened before");
}

#[test]
fn riflemen_walk_ahead_while_the_tanks_stay_with_the_vehicle() {
    let (_, a) = Trip::default().step(&[], Leg::Travel, &[], |_, _| {});
    let near = |p: Cell| {
        a.assignments
            .values()
            .filter(|o| o.escort() && o.goal.d(p) <= 81)
            .count()
    };
    assert_eq!((near(CAR), near(PAD)), (4, 4));
}

#[test]
fn an_alarm_at_home_gets_only_what_the_vehicle_can_spare() {
    let ring = |a: &mut Activity, _: &mut crate::operations::Directive| {
        a.rear_alarm = Some(Cell(5, 19));
    };
    let (quiet, a) = Trip::default().step(&[], Leg::Travel, &[], ring);
    assert_eq!(quiet.len(), 1, "one tank stays even on an empty road");
    assert!(a.events.contains(&"convoy_guard_released"));
    let (busy, a) = Trip::default().step(&[(52, 19)], Leg::Travel, &[], ring);
    assert!(busy.len() > 1 && busy.len() < 8, "{busy:?}");
    assert_eq!(a.peril, None);
    let crowd = (0..12).map(|i| (52, 13 + i)).collect::<Vec<_>>();
    let (all, a) = Trip::default().step(&crowd, Leg::Travel, &[], ring);
    assert_eq!(all, (0..8).collect());
    assert!(a.peril.is_some() && a.events.contains(&"convoy_in_peril"));
}

#[test]
fn a_recall_and_a_rush_follow_the_same_rule() {
    for kind in 0..2 {
        let call = |_: &mut Activity, op: &mut crate::operations::Directive| {
            if kind == 0 {
                op.recall = true;
            } else {
                op.rush_defense = Some(crate::operations::RushDefense {
                    anchor: Cell(8, 19),
                    toward: Cell(20, 19),
                    focus: None,
                });
            }
        };
        let (guards, a) = Trip::default().step(&[(52, 19)], Leg::Unpack, &[], call);
        assert!(guards.len() > 1 && guards.len() < 8, "{kind} {guards:?}");
        // The others answer the call, and nobody is counted twice.
        assert!(a.assignments.len() > guards.len());
    }
}

#[test]
fn the_same_guards_stay_when_the_alarm_flickers() {
    let mut trip = Trip::default();
    let mut seen = Vec::new();
    for i in 0..6 {
        let (guards, _) = trip.step(&[(52, 19)], Leg::Travel, &[], |a, _| {
            a.rear_alarm = (i % 2 == 0).then_some(Cell(5, 19));
        });
        seen.push(guards);
    }
    let core = seen[0].clone();
    assert!(!core.is_empty());
    assert!(seen.iter().all(|g| core.is_subset(g)), "{seen:?}");
}

#[test]
fn a_guard_with_other_work_is_not_claimed() {
    let mut trip = Trip::default();
    let task = trip.commander.custody.desk.borrow_mut().open();
    let (first, _) = trip.step(&[], Leg::Travel, &[], |_, _| {});
    assert_eq!(first.len(), 8);
    let desk = Rc::clone(&trip.commander.custody.desk);
    let own = trip.commander.custody.task.unwrap();
    let id = *trip.commander.custody.seats.keys().next().unwrap();
    assert_eq!(desk.borrow().owner(id), Some(own));
    desk.borrow_mut().hand_over(id, own, task, 9_000).unwrap();
    let (second, _) = trip.step(&[], Leg::Travel, &[], |_, _| {});
    assert_eq!(second.len(), 7);
    // The journey is over, and every claim of the escort with it.
    trip.commander.custody.dismiss();
    assert!(first.len() == 8 && desk.borrow().owner(id) == Some(task));
    assert!(trip.commander.custody.seats.is_empty());
}

#[test]
fn guards_stand_beside_the_yard_and_never_on_its_ground() {
    let v = road(&[]);
    with_map(&v, &[], |t| {
        for toward in [Cell(91, 19), Cell(5, 19), Cell(60, 40)] {
            let q = screen(t, PAD, toward, YARD).unwrap();
            assert!((49..=81).contains(&q.d(PAD)));
            assert!(q.d(toward) < PAD.d(toward));
        }
        // The rows of this map end at 45. There is no ground beyond.
        assert_eq!(screen(t, Cell(60, 70), PAD, YARD), None);
    });
    // Without a chart the first match starts in the dark.
    with_map(&v, &[], |t| {
        let map = crate::geography::Geography::default();
        let t = Turn { map: &map, ..*t };
        let q = screen(&t, PAD, Cell(91, 19), YARD).unwrap();
        assert!(q.0 > PAD.0 && (49..=81).contains(&q.d(PAD)));
    });
}
