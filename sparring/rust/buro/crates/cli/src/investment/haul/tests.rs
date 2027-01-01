use super::super::race::tests::{board, scenario};
use super::*;
use serde_json::{Value, json};

const OLD: Cell = Cell(10, 10);
const NEW: Cell = Cell(60, 10);

#[test]
fn a_transfer_must_let_the_yard_turn_before_retrying() {
    let mut v = board();
    v["maxOrdersPerStep"] = json!(4);
    v["buildings"] = json!([]);
    v["units"] = json!([{"id":"car","type":"SMCV","category":"vehicle","capabilities":["march"],"x":48,"y":24,"health":100}]);
    v["actions"] = json!([{"id":"unpack","kind":"deploy","unit":"car"}]);
    let mut construction = crate::construction::Construction::default();
    let mut issued = None;
    for (frame, ready) in [(3200, true), (3216, false), (3232, false), (3296, true)] {
        v["frame"] = json!(frame);
        v["tick"] = json!(frame / 16);
        scenario(&v, 100, true, None, |t, i, a, _| {
            let car = t.w.units[0];
            let id = t.ids.id(car);
            assert_eq!(*issued.get_or_insert(id), id, "stable car on {frame}");
            i.transfer = Some(Journey {
                actor: Some(id),
                vehicle: car.code.to_owned(),
                yard: Cell(8, 24),
                goal: car.pos,
                until: 4_200,
                mobile: true,
                issued: None,
                coast: true,
                returning: false,
            });
            let mut out = Vec::new();
            construction.observe(t, a);
            i.stage(t, a, &mut out);
            construction.plan(t, a, &mut out);
            let orders = crate::execute::resolve(t.w, out);
            assert_eq!(orders == ["unpack"], ready, "f{frame}: {orders:?}");
            if !ready {
                assert!(orders.is_empty(), "f{frame}: {orders:?}");
            }
            construction.submitted(t, &crate::execute::dispatched(t, &orders), &orders);
        });
    }
}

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
    limited_trip(peril, deploy, prepare, 4, None)
}

fn limited_trip(
    peril: Option<i32>,
    deploy: bool,
    prepare: impl Fn(&mut Investment),
    limit: u32,
    posted: Option<(i32, i32)>,
) -> Vec<String> {
    let mut v = board();
    v["maxOrdersPerStep"] = json!(limit);
    v["buildings"] = json!([]);
    v["units"] = json!([
        {"id":"mcv","type":"SMCV","category":"vehicle","capabilities":["march"],"x":30,"y":24,"health":100},
        {"id":"t","type":"HTNK","category":"vehicle","capabilities":["march"],"x":24,"y":24,"health":100}]);
    v["actions"] = if deploy {
        json!([{"id":"unpack","kind":"deploy","unit":"mcv"}])
    } else {
        json!([])
    };
    let mut construction = crate::construction::Construction::default();
    if let Some((frame, x)) = posted {
        let mut old = v.clone();
        old["frame"] = json!(frame);
        old["tick"] = json!(frame / 16);
        old["units"][0]["x"] = json!(x);
        scenario(&old, 100, true, None, |t, _, _, _| {
            let sent = ["unpack".into()];
            construction.submitted(t, &crate::execute::dispatched(t, &sent), &sent);
        });
    }
    let mut orders = Vec::new();
    scenario(&v, 100, true, None, |t, i, a, _| {
        construction.observe(t, a);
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
        let id = t.ids.id(car);
        let before = a.deploying.turning(id);
        i.steer_haul(t, a, &mut out);
        let mut ledger = crate::execute::ledger::Ledger::default();
        ledger.note(&out, HAUL_AUTHOR);
        orders = crate::execute::resolve(t.w, out);
        a.authors = ledger.authors(t, &ledger.settle(t.w, &orders));
        i.submitted(t, a, &orders, &crate::execute::dispatched(t, &orders));
        let late = i.transfer.as_ref().unwrap().until - until;
        assert_eq!(
            late,
            if orders.is_empty() { 0 } else { 16 },
            "peril={peril:?}, limit={limit}"
        );
        assert_eq!(
            a.deploying.turning(id),
            before,
            "a reservation is not an order"
        );
        if limit > 0 {
            assert_eq!(a.deploying.reserved(id), before || orders == ["unpack"]);
        }
        let mut later = Activity::default();
        construction.submitted(t, &crate::execute::dispatched(t, &orders), &orders);
        construction.observe(t, &mut later);
        assert_eq!(later.deploying.turning(id), before || orders == ["unpack"]);
    });
    orders
}

#[test]
fn a_rejected_avoidance_order_does_not_charge_the_journey() {
    for fire in [20, 200] {
        assert!(
            limited_trip(Some(fire), true, |_| {}, 0, None).is_empty(),
            "{fire}"
        );
    }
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
    // It is turning to unpack. A move would only start the turn again.
    for (reason, frame, x, wait) in [
        ("turning", 3152, 30, true),
        ("expired", 3104, 30, false),
        ("old position", 3184, 10, false),
        ("new clock", 3216, 30, false),
    ] {
        let orders = limited_trip(Some(20), true, none, 4, Some((frame, x)));
        assert_eq!(
            orders.is_empty(),
            wait,
            "{reason} f{frame} x{x}: {orders:?}"
        );
    }
    // Danger cannot hold the vehicle on the road for the rest of the match.
    assert!(trip(Some(20), true, |i| i.haul.delayed = DELAY).is_empty());
}

/// The gun and the purse for a journey of `way` cells that ends at (48, 24).
fn landing(way: i32, leg: Leg, foe: Option<i32>, prepare: impl Fn(&mut Value)) -> (i32, bool) {
    let mut v = board();
    let place = 48 - way;
    v["units"] =
        json!([{"id":"mcv","type":"SMCV","category":"vehicle","x":place,"y":24,"health":100}]);
    if leg == Leg::Settle {
        v["units"] = json!([]);
        v["buildings"] =
            json!([{"id":"y","type":"NACNST","category":"building","x":48,"y":24,"health":100}]);
    } else {
        v["buildings"] = json!([]);
    }
    v["actions"] = json!([{"id":"g","kind":"produce","type":"NALASR","category":"defense"}]);
    v["enemies"] = match foe {
        Some(x) => {
            json!([{"id":"e","type":"HTNK","category":"vehicle","owner":"P2","x":x,"y":24,"health":100}])
        }
        None => json!([]),
    };
    prepare(&mut v);
    let mut result = (0, false);
    scenario(&v, 100, true, None, |t, i, _, _| {
        i.active = 2;
        i.imminent = false;
        let h = Haul {
            at: Cell(place, 24),
            goal: Cell(48, 24),
            leg,
        };
        i.haul.now = Some(h);
        i.haul.gun = i.landing(t, Some(h), t.w.units.first().copied());
        result = (i.landing_purse(), i.landing_gun() == Some("NALASR"));
    });
    result
}

#[test]
fn the_yard_arrives_with_the_money_for_a_gun_when_somebody_may_come() {
    let same = |_: &mut Value| {};
    assert_eq!(landing(6, Leg::Unpack, Some(70), same), (500, false));
    assert_eq!(landing(0, Leg::Settle, Some(70), same), (500, true));
    // Nobody is known, or the way is still long.
    assert_eq!(landing(6, Leg::Unpack, None, same), (0, false));
    assert_eq!(landing(40, Leg::Travel, Some(70), same), (0, false));
    // Nobody can build it: the money goes back to work.
    let bare = |v: &mut Value| v["actions"] = json!([]);
    assert_eq!(landing(0, Leg::Settle, Some(70), bare), (0, false));
}

#[test]
fn a_place_from_the_map_book_gets_its_gun_before_anybody_is_seen() {
    let page = Some((Cell(92, 125), Cell(79, 122)));
    assert!(booked(page, Cell(79, 122)) && booked(page, Cell(82, 126)));
    assert!(!booked(page, Cell(92, 140)), "another place");
    assert!(!booked(None, Cell(79, 122)), "no page for this map");
}

#[test]
fn the_first_gun_stands_before_the_new_yard_and_not_at_the_old_houses() {
    let (yard, foe) = (Cell(79, 122), Cell(88, 34));
    let front = guard_post(yard, Some(foe), Cell(79, 117));
    assert!(front < guard_post(yard, Some(foe), Cell(79, 127)), "behind");
    let old = guard_post(yard, Some(foe), Cell(85, 157));
    assert!(old >= 9_000 && front < 300, "{front} {old}");
    assert_eq!(guard_post(yard, None, yard), 0, "nobody is known");

    let v = {
        let mut v = board();
        v["buildings"] =
            json!([{"id":"y","type":"NACNST","category":"building","x":48,"y":24,"health":100}]);
        v
    };
    scenario(&v, 100, true, None, |t, i, _, _| {
        let (near, far) = (Cell(50, 24), Cell(14, 24));
        assert_eq!(i.landing_site(t, "NALASR", far), 0, "no yard has landed");
        i.haul.post = Some((Cell(48, 24), t.w.frame));
        assert!(i.landing_site(t, "NALASR", near) + 3_000 < i.landing_site(t, "NALASR", far));
        assert_eq!(i.landing_site(t, "NAPOWR", far), 0, "only the gun");
    });
}

#[test]
fn a_late_gun_keeps_its_place_until_it_stands_or_nobody_builds_it() {
    let mut v = board();
    let yard = json!({"id":"y","type":"NACNST","category":"building","x":48,"y":24,"health":100});
    let gun = json!({"id":"g","type":"NALASR","category":"building","x":50,"y":26,"health":100});
    v["buildings"] = json!([yard]);
    let waits = |v: &Value, age: u32| {
        let mut left = false;
        scenario(v, 100, true, None, |t, i, a, _| {
            i.haul.post = Some((Cell(48, 24), t.w.frame - age));
            i.track_haul(t, a);
            left = i.haul.post.is_some();
        });
        left
    };
    assert!(waits(&v, LATE - 16), "it is still on the way");
    assert!(!waits(&v, LATE), "nobody built it");
    v["buildings"] = json!([yard, gun]);
    assert!(!waits(&v, 16), "it stands");
}

#[test]
fn a_finished_gun_waits_for_an_enemy_but_not_where_a_yard_has_just_landed() {
    let mut v = board();
    v["buildings"] =
        json!([{"id":"y","type":"NACNST","category":"building","x":48,"y":24,"health":100}]);
    v["production"] = json!([{"type":"NALASR","category":"defense","state":"ready"}]);
    v["enemies"] = json!([]);
    let kept = |landing: Option<Cell>| {
        let mut kept = false;
        scenario(&v, 100, true, None, |t, _, a, _| {
            a.landing = landing;
            crate::takeover::Manager::default().plan(t, a, &mut Vec::new());
            kept = a.reserve.pending();
        });
        kept
    };
    assert!(kept(None));
    assert!(!kept(Some(Cell(48, 24))));
}

#[test]
fn the_purse_is_only_kept_on_the_last_part_of_the_way() {
    assert!(saves(Leg::Travel, SAVING, true) && !saves(Leg::Travel, SAVING + 1, true));
    assert!(saves(Leg::Unpack, 9_999, true) && saves(Leg::Settle, 0, true));
    assert!(!saves(Leg::Settle, 0, false));
    assert_eq!(sentry("GACNST"), Some("GAPILL"));
    assert_eq!(sentry("GAPOWR"), None);
}
