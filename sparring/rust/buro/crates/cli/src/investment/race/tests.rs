use super::*;
use crate::{geography::Geography, memory::Memory, options::Policy, tracking::Registry};
use serde_json::{Value, json};

pub(in crate::investment) fn board() -> Value {
    let buildings=["NACNST","NAWEAP","NAREFN","NAHAND","NAPOWR"].iter().enumerate().map(|(i,c)|json!({"id":format!("b{i}"),"type":c,"category":"building","x":8+4*i,"y":20,"health":100})).collect::<Vec<_>>();
    json!({"frame":3200,"exploredTerrain":[],"tick":200,"rally":[8,20],"buildings":buildings,
        "units":[{"id":"tank","type":"HTNK","category":"vehicle","capabilities":["march","attack_march"],"x":13,"y":24,"health":100},
        {"id":"miner","type":"HARV","category":"vehicle","x":16,"y":24,"health":100}],
        "actions":[{"kind":"undeploy","unit":"b0","id":"up"},{"kind":"sell","unit":"b0","id":"sell"},
        {"kind":"produce","type":"HTNK","category":"vehicle","id":"tank1"}],
        "enemies":[],"neutralBuildings":[],"production":[],"terrain":[],
        "economy":{"credits":4800,"powerOutput":400,"powerDrain":100}})
}

pub(in crate::investment) fn scenario(
    v: &Value,
    other: i32,
    flat: bool,
    prev: Option<i32>,
    test: impl FnOnce(&Turn, &mut Investment, &mut Activity, Plan),
) {
    scenario_without(&[], v, other, flat, prev, test);
}

pub(in crate::investment) fn catalog() -> crate::rules::Book {
    crate::rules::tests::compile_art(
        "[General]\nBaseUnit=SMCV\n[VehicleTypes]\n5=HTNK\n6=SMCV\n[BuildingTypes]\n3=NAWEAP\n4=NAREFN\n5=NACNST\n6=NAPOWR\n7=NAHAND\n8=NALASR\n[NALASR]\nCost=500\nStrength=400\nIsBaseDefense=yes\nPrimary=Gun\n[NACNST]\nConstructionYard=yes\nCost=3000\nUndeploysInto=SMCV\n[NAWEAP]\nFactory=UnitType\nCost=2000\n[NAPOWR]\nPower=150\n[NAHAND]\nFactory=InfantryType\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\nFreeUnit=HARV\n[HARV]\nSpeed=4\nCost=1400\nStorage=40\nHarvester=yes\nDock=NAREFN\n[InfantryTypes]\n4=E2\n[E2]\nArmor=none\nStrength=100\nSpeed=4\nCost=100\nPrimary=Gun\n[HTNK]\nStrength=400\nArmor=heavy\nSpeed=6\nCost=900\nPrimary=Gun\n[SMCV]\nCost=3000\nSpeed=4\nDeploysInto=NACNST",
        "[NACNST]\nFoundation=4x4",
    )
}

fn scenario_without(
    off: &[&str],
    v: &Value,
    other: i32,
    flat: bool,
    prev: Option<i32>,
    test: impl FnOnce(&Turn, &mut Investment, &mut Activity, Plan),
) {
    let options = off.iter().flat_map(|name| ["--ablate", name]);
    let options = crate::options::Options::parse(options.map(std::ffi::OsString::from)).unwrap();
    let book = catalog();
    let mut map = Geography::default();
    map.atlas.fields = vec![
        Field {
            pos: Cell(48, 32),
            cells: 90,
            gems: 90,
        },
        Field {
            pos: Cell(9, 10),
            cells: other,
            gems: 0,
        },
    ];
    map.atlas.map_hash = "a".repeat(64);
    map.atlas.rules_hash = "b".repeat(64);
    let rows = (1..60)
        .map(|y| [y, 1, 85, if flat || y < 20 { 3 } else { 1 }, 0])
        .collect::<Vec<_>>();
    map.import(&json!({"schema":1,"source":map.atlas.map_hash,"rules":map.atlas.rules_hash,"theater":"TEST","rows":rows})).unwrap();
    let policy = Policy {
        redeploy: Some(true),
        ..options.policy
    };
    let mut memory = Memory::default();
    if let Some(x) = prev {
        let mut prior = v.clone();
        prior["frame"] = json!(3184);
        prior["enemies"][0]["x"] = json!(x);
        let w = World::read(&prior).unwrap();
        map.update(&w);
        let mut intel = Intel::read(&w, &book, policy);
        memory.observe(&w, &map, &book, &mut intel, policy);
    }
    let w = World::read(v).unwrap();
    map.update(&w);
    let ids = Registry::default().advance(&w, &book);
    let mut intel = Intel::read(&w, &book, policy);
    memory.observe(&w, &map, &book, &mut intel, policy);
    let t = Turn {
        w: &w,
        book: &book,
        map: &map,
        intel: &intel,
        ids: &ids,
        policy,
    };
    let mut a = Activity::default();
    let mut nav = Navigation::default();
    nav.update(&t);
    let mut inv = Investment::default();
    inv.observe(&t, &mut a);
    let mut plan = vec![];
    inv.plan_race(&t, &mut a, &mut nav);
    intel.directive.operation = crate::operations::Commander::default().plan(&t, &inv, &a);
    let t = Turn {
        w: &w,
        book: &book,
        map: &map,
        intel: &intel,
        ids: &ids,
        policy,
    };
    crate::fronts::Commander::default().plan(&t, &mut a);
    inv.launch_race(&t, &mut a, &mut plan);
    test(&t, &mut inv, &mut a, plan);
}
#[test]
fn empty_rear_harvester_can_change_depots_despite_local_ore() {
    let mut v = board();
    v["frame"] = json!(8000);
    v["buildings"][0]["x"] = json!(39);
    v["buildings"][0]["y"] = json!(29);
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"ref","type":"NAREFN","category":"building","x":43,"y":32,"health":100}));
    v["terrain"] = json!([{"x":9,"y":10,"kind":5},{"x":48,"y":32,"kind":5,"gems":true}]);
    v["actions"] = json!([{"id":"local","unit":"miner","kind":"harvest","x":9,"y":10}]);
    v["exploredTerrain"] = json!([]);
    v["units"][1]["capabilities"] = json!(["march", "march_path"]);
    for cargo in [0, 20] {
        v["units"][1]["cargo"] = json!(cargo);
        scenario(&v, 100, true, None, |t, i, a, _| {
            assert_eq!(i.hub, Some(Cell(39, 29)));
            assert!(i.dispatch.contains(&(Cell(48, 32), 1)), "{:?}", i.dispatch);
            let mut nav = Navigation::default();
            nav.update(t);
            let mut out = vec![];
            i.rebalance_mines(t, a, &mut out, &mut nav);
            assert_eq!(a.events.contains(&"miner_transfer"), cargo == 0);
            if cargo == 0 {
                assert!(matches!(out[0].1, Intent::Route(_, Cell(48, 32), false)));
                let mut a = Activity::default();
                i.dispatch.retain(|(p, _)| *p != Cell(48, 32));
                i.rebalance_mines(t, &mut a, &mut Vec::new(), &mut nav);
                assert!(a.occupied.is_empty());
            }
        });
    }
}
#[test]
fn off_axis_prize_needs_room_and_share() {
    scenario(&board(), 100, true, None, |_, i, a, p| {
        assert!(
            a.events.contains(&"field_first_yard"),
            "{:?} {:?}",
            i.race.diagnostic(),
            a.events
        );
        assert!(i.destination.is_some() && i.race.moving && !i.selling);
        assert!(
            p.iter()
                .any(|(_, o)| matches!(o,Intent::Offered(v) if v["id"]=="up"))
        );
    });
    for (other, flat) in [(2000, true), (100, false)] {
        scenario(&board(), other, flat, None, |_, i, _, p| {
            assert!(p.is_empty() && i.race.site.is_none())
        });
    }
}
#[test]
fn observed_approach_stages_instead_of_selling_the_yard() {
    let mut v = board();
    v["units"].as_array_mut().unwrap().remove(0);
    v["enemies"] = json!([{"id":"e","owner":"alpha","category":"vehicle","type":"SMCV","x":69,"y":32,"health":100}]);
    for prev in [None, Some(68), Some(69), Some(70)] {
        scenario(&v, 100, true, prev, |t, i, a, p| {
            assert!(
                !i.selling,
                "{:?} {:?}",
                i.race.diagnostic(),
                t.intel.knowledge.contacts
            );
            assert!(
                p.iter()
                    .all(|(_, o)| !matches!(o, Intent::Offered(v) if v["id"] == "sell"))
            );
            assert!(i.race.staging && !i.race.moving);
            assert!(a.events.iter().all(|e| *e != "field_sell_intercept"));
        });
    }
}
#[test]
fn rush_cancels_active_field_race_without_selling() {
    scenario(&board(), 100, true, None, |t, i, _, _| {
        assert!(i.race.moving && i.transfer.is_some());
        let mut intel = Intel::read(t.w, t.book, t.policy);
        intel.directive.counter = crate::memory::Strategy::Rush;
        let turn = Turn {
            intel: &intel,
            ..*t
        };
        let mut a = Activity::default();
        i.guard_rush(&turn, &mut a);
        assert!(!i.race.moving && !i.race.committed());
        assert!(i.race.site.is_none());
        assert!(i.transfer.is_none());
        assert!(!i.selling);
        assert!(a.events.contains(&"field_race_abort"));
        assert!(a.interrupted >= 1);
    });
}
#[test]
fn rush_returns_an_undeployed_mcv_home() {
    let mut v = board();
    v["buildings"].as_array_mut().unwrap().remove(0);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"mcv","type":"SMCV","category":"vehicle","x":18,"y":24,"health":100}));
    scenario(&v, 100, true, None, |t, i, _a, _| {
        let mut intel = Intel::read(t.w, t.book, t.policy);
        intel.directive.counter = crate::memory::Strategy::Rush;
        let turn = Turn {
            intel: &intel,
            ..*t
        };
        let mut a = Activity::default();
        i.guard_rush(&turn, &mut a);
        let j = i.transfer.as_ref().expect("return journey");
        assert!(j.returning && j.mobile && j.goal == t.w.home);
        assert!(a.events.contains(&"mcv_return"));
        assert!(!i.selling);
        let mut out = Vec::new();
        i.stage(&turn, &mut a, &mut out);
        assert!(i.transfer.is_some(), "return trip must survive staging");
        assert!(out.iter().any(|(_, intent)| matches!(
            intent,
            Intent::Route(u, dest, false) if u.id == "mcv" && *dest == turn.w.home
        )));
        assert!(
            out.iter()
                .all(|(_, intent)| !matches!(intent, Intent::Offered(a) if a["kind"] == "sell"))
        );
    });
}
#[test]
fn deployed_opponent_is_a_pressure_target_not_a_sale() {
    let mut v = board();
    v["enemies"] = json!([{"id":"e","owner":"alpha","category":"building","type":"NACNST","x":55,"y":32,"health":100}]);
    scenario(&v, 100, true, None, |_, i, a, _| {
        assert!(i.race.staging && !i.race.moving);
        assert_eq!(i.race.site.unwrap().escort, 2);
        assert_eq!(a.race.unwrap().focus, Some(Cell(55, 32)));
    });
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"t2","type":"HTNK","category":"vehicle","capabilities":["march","attack_march"],"x":14,"y":24,"health":100}));
    scenario(&v, 100, true, None, |_, i, a, _| {
        assert!(
            a.events.contains(&"field_contest"),
            "{:?} {:?}",
            i.race.diagnostic(),
            a.events
        );
        let r = a.race.unwrap();
        assert_eq!(r.focus, Some(r.goal));
        assert!(a.assignments.values().any(|o| o.escort()) && !i.selling);
    });
}
#[test]
fn late_deploy_reconciles_only_the_planned_site_once() {
    scenario(&board(), 100, true, None, |_, i, _, _| {
        let pad = i.race.site.unwrap().pad;
        i.race.finish(4000, false);
        assert!(!i.race.reconcile(4016, Some(Cell(8, 20))));
        assert!(i.race.reconcile(4128, Some(Cell(pad.0 - 3, pad.1 - 1))));
        assert!(!i.race.reconcile(4144, Some(pad)));
        assert_eq!(i.field_depot(), Some(Cell(48, 32)));
        i.race.finish(4200, false);
        assert!(!i.race.reconcile(4800, Some(pad)));
    });
}
#[test]
fn building_queue_must_drain_and_late_game_must_not_restart() {
    let mut v = board();
    v["production"] = json!([{"type":"NAPOWR","category":"building"}]);
    scenario(&v, 100, true, None, |_, i, _, p| {
        assert!(i.field_staging() && i.transfer.is_none() && p.is_empty())
    });
    v["production"] = json!([]);
    v["frame"] = json!(12000);
    scenario(&v, 100, true, None, |_, i, _, p| {
        assert!(!i.field_staging() && p.is_empty())
    });
}
#[test]
fn posterior_never_combines_funds_and_capacity_from_different_worlds() {
    use buro_strategy::belief::{BeliefFilter, Observation};
    let mut e = crate::memory::Estimate {
        belief: BeliefFilter::new(false).update(&Observation::default()),
        ..Default::default()
    };
    let h = &mut e.belief.hypotheses;
    h.truncate(2);
    for (n, v) in h.iter_mut().enumerate() {
        v.prob_bps = 5000;
        v.estimated_cash = if n == 0 { 9000 } else { 0 };
        v.capacity900 = if n == 0 { 0 } else { 900 };
        v.income900 = 0;
        v.constrained_hidden_army = 100;
    }
    assert_eq!(reinforcement(&e, 900), 100);
    e.belief.hypotheses[1].income900 = 900;
    assert_eq!(reinforcement(&e, 900), 550);
    assert_eq!(reinforcement(&e, -50), 100);
}

#[test]
fn immobile_tank_does_not_authorize_the_yard_to_pack() {
    let mut v = board();
    v["units"][0]["mode"] = json!("repair");
    scenario(&v, 100, true, None, |_, i, a, _| {
        assert!(
            i.race.staging && !i.race.moving && i.transfer.is_none(),
            "{:?}",
            a.events
        );
    });
}

#[test]
fn mixed_escort_must_reach_the_yard_or_walk_ahead_in_time() {
    let mut v = board();
    v["enemies"] = json!([{"id":"e","owner":"alpha","category":"building","type":"NACNST","x":55,"y":32,"health":100}]);
    for i in 0..4 {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("i{i}"),"type":"E2","category":"infantry","capabilities":["march"],"x":36,"y":24,"health":100}));
    }
    // Twenty-eight cells ahead the men will be at the new place first.
    let cases: [(i32, bool, &[&str]); 3] = [
        (36, true, &[]),
        (36, false, &["vanguard"]),
        (12, true, &["vanguard"]),
    ];
    for (x, ready, off) in cases {
        for u in v["units"].as_array_mut().unwrap().iter_mut().skip(2) {
            u["x"] = json!(x);
        }
        scenario_without(off, &v, 100, true, None, |t, i, a, orders| {
            let op = &t.intel.directive.operation;
            assert_eq!(op.escort, Some(Cell(8, 20)));
            assert_eq!(op.escort_count, 2);
            let guard = a
                .assignments
                .iter()
                .filter(|(_, job)| job.escort())
                .map(|(&id, _)| t.ids.get(id).unwrap().code)
                .collect::<Vec<_>>();
            assert!(
                guard.contains(&"E2") && guard.contains(&"HTNK"),
                "{guard:?}"
            );
            assert_eq!(i.race.moving, ready, "x={x} {:?}", a.events);
            assert_eq!(
                orders
                    .iter()
                    .any(|(_, i)| matches!(i,Intent::Offered(v) if v["id"]=="up")),
                ready
            );
        });
    }
}

#[test]
fn a_pack_dispatched_for_another_reason_cannot_start_a_transfer() {
    for owns in [false, true] {
        scenario(&board(), 100, true, None, |t, i, a, _| {
            let at = i.transfer.as_ref().unwrap().yard;
            assert!(a.deploying.departing(at));
            if !owns {
                a.deploying = Default::default();
                assert!(a.deploying.claim_fold(at));
            }
            assert!(!a.deploying.claim_fold(at));
            assert!(a.deploying.claim_fold(Cell(at.0 + 12, at.1)));
            i.submitted(t, a, &["up".into()], &Default::default());
            assert_eq!(i.race.moving, owns);
            assert_eq!(
                i.transfer.as_ref().and_then(|j| j.issued),
                owns.then_some(t.w.frame)
            );
        });
    }
}

#[test]
fn a_preempted_pack_needs_a_new_escort_check() {
    scenario(&board(), 100, true, None, |t, i, a, _| {
        assert!(i.race.moving);
        i.submitted(t, a, &[], &Default::default());
        assert!(!i.race.moving && i.transfer.is_none() && i.destination.is_none());
        a.assignments.clear();
        i.plan_race(t, a, &mut Navigation::default());
        let mut orders = vec![];
        i.launch_race(t, a, &mut orders);
        assert!(i.race.staging && i.transfer.is_none() && orders.is_empty());
    });
}

#[test]
fn riflemen_who_come_too_late_do_not_release_the_yard() {
    let mut v = board();
    v["enemies"] = json!([{"id":"e","owner":"alpha","category":"building","type":"NACNST","x":55,"y":32,"health":100}]);
    for i in 0..4 {
        v["units"].as_array_mut().unwrap().push(json!({"id":format!("i{i}"),"type":"E2","category":"infantry","capabilities":["march"],"x":36,"y":24,"health":100}));
    }
    scenario(&v, 100, true, None, |t, i, a, _| {
        assert!(i.race.moving);
        i.race.finish(t.w.frame, false);
        i.race = Race {
            site: i.race.site,
            staging: true,
            ..Race::default()
        };
        i.transfer = None;
        i.race.site.as_mut().unwrap().eta = 20;
        let mut orders = vec![];
        i.launch_race(t, a, &mut orders);
        assert!(i.race.staging && i.transfer.is_none() && orders.is_empty());
    });
}
