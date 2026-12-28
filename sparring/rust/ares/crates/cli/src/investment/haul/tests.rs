use super::super::race::tests::{board, scenario};
use super::*;
use serde_json::json;

const OLD: Cell = Cell(10, 10);
const NEW: Cell = Cell(60, 10);

#[test]
fn a_journey_ends_with_a_gun_and_not_with_the_order_to_unpack() {
    let mut log = Log::default();
    // The opening vehicle has no journey, and a standing yard needs no guards.
    assert_eq!(log.observe(0, Some(OLD), None, None, false), None);
    assert_eq!(log.observe(16, None, Some(OLD), Some(NEW), false), None);
    let leg = |h: Option<Haul>| h.map(|h| h.leg);
    let h = log.observe(32, Some(OLD), None, Some(NEW), false);
    assert_eq!(leg(h), Some(Leg::Travel));
    let at = Cell(56, 10);
    let h = log.observe(48, Some(at), None, Some(NEW), false);
    assert_eq!(leg(h), Some(Leg::Unpack));
    // Lost for a moment, even together with the journey.
    let h = log.observe(100, None, None, None, false);
    assert_eq!(h.map(|h| (h.at, h.leg)), Some((at, Leg::Unpack)));
    let h = log.observe(112, None, Some(NEW), None, false);
    assert_eq!(leg(h), Some(Leg::Settle));
    assert_eq!(leg(log.observe(128, None, Some(NEW), None, false)), leg(h));
    assert_eq!(log.observe(144, None, Some(NEW), None, true), None);
    assert_eq!(log.observe(160, None, Some(NEW), None, false), None);
}

#[test]
fn neither_a_lost_vehicle_nor_an_unarmed_yard_binds_the_guards_for_ever() {
    let mut log = Log::default();
    log.observe(0, Some(OLD), None, Some(NEW), false).unwrap();
    assert!(log.observe(BLINK - 16, None, None, None, false).is_some());
    assert_eq!(log.observe(BLINK, None, None, None, false), None);
    log.observe(200, Some(NEW), None, Some(NEW), false).unwrap();
    let h = log.observe(216, None, Some(NEW), None, false).unwrap();
    assert_eq!(h.leg, Leg::Settle);
    let last = 216 + SETTLE;
    assert!(
        log.observe(last - 16, None, Some(NEW), None, false)
            .is_some()
    );
    assert_eq!(log.observe(last, None, Some(NEW), None, false), None);
    // The old yard elsewhere is not the arrival of this vehicle.
    log.observe(2_000, Some(NEW), None, Some(NEW), false)
        .unwrap();
    assert_eq!(log.observe(2_016, None, Some(OLD), None, false), None);
}

#[test]
fn the_vehicle_takes_the_first_way_out_that_is_in_time() {
    let back = Cell(20, 10);
    assert_eq!(choose(300, 250, Some(60), None), Choice::Go);
    assert_eq!(choose(100, 250, Some(60), Some((90, back))), Choice::Here);
    assert_eq!(choose(100, 250, None, Some((90, back))), Choice::Back(back));
    assert_eq!(choose(50, 250, Some(60), Some((90, back))), Choice::Cover);
    assert_eq!(choose(100, 250, None, None), Choice::Cover);
}

/// The vehicle on the road with a tank six cells behind it.
fn trip(peril: Option<i32>, deploy: bool, prepare: impl Fn(&mut Investment)) -> Vec<String> {
    let mut v = board();
    v["buildings"] = json!([]);
    v["units"] = json!([
        {"id":"mcv","type":"SMCV","category":"vehicle","capabilities":["march"],"x":30,"y":24,"health":100},
        {"id":"t","type":"HTNK","category":"vehicle","capabilities":["march"],"x":24,"y":24,"health":100}]);
    v["actions"] = if deploy {
        json!([{"id":"unpack","kind":"deploy","unit":"mcv"}])
    } else {
        json!([])
    };
    let mut orders = Vec::new();
    scenario(&v, 100, true, None, |t, i, a, _| {
        let car = t.w.units[0];
        let guard = t.ids.id(t.w.units[1]);
        i.transfer = Some(Journey {
            actor: Some(t.ids.id(car)),
            vehicle: car.code.to_owned(),
            yard: Cell(8, 24),
            goal: Cell(48, 24),
            until: t.w.frame + 900,
            mobile: true,
            issued: None,
            coast: false,
            returning: false,
        });
        prepare(i);
        a.haul = Some(Haul {
            at: car.pos,
            goal: Cell(48, 24),
            leg: Leg::Travel,
        });
        a.peril = peril;
        a.assignments.insert(
            guard,
            crate::fronts::Assignment::new(crate::fronts::Role::Patrol, car.pos, 0, 0),
        );
        let until = i.transfer.as_ref().unwrap().until;
        let mut out = Vec::new();
        i.steer_haul(t, a, &mut out);
        let late = i.transfer.as_ref().unwrap().until - until;
        assert_eq!(late, if out.is_empty() { 0 } else { 16 });
        orders = crate::execute::resolve(t.w, out);
        assert_eq!(a.deploying.len(), usize::from(orders == ["unpack"]));
    });
    orders
}

#[test]
fn an_undefended_vehicle_unpacks_or_falls_back_and_a_safe_one_drives_on() {
    let none = |_: &mut Investment| {};
    assert!(trip(None, true, none).is_empty(), "the guards will win");
    assert!(
        trip(Some(5_000), true, none).is_empty(),
        "it is there first"
    );
    assert_eq!(trip(Some(200), true, none), ["unpack"]);
    // It cannot unpack here. Six cells back there is the tank.
    let back = trip(Some(20), true, none);
    assert!(
        back.len() == 1 && back[0].contains(":march:mcv:24:24"),
        "{back:?}"
    );
    let seen = |i: &mut Investment| i.haul.trail = vec![Cell(8, 24), Cell(26, 24), Cell(30, 24)];
    let step = trip(Some(260), false, seen);
    assert!(
        step.len() == 1 && step[0].contains(":march:mcv:26:24"),
        "{step:?}"
    );
    // Danger cannot hold the vehicle on the road for the rest of the match.
    assert!(trip(Some(20), true, |i| i.haul.delayed = DELAY).is_empty());
}
