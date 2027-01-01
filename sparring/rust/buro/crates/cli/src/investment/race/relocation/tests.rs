use super::*;
use crate::{
    construction::Construction,
    execute::{dispatched, resolve},
    investment::race::tests::{board, scenario},
    memory::Memory,
    options::Options,
    tracking::Registry,
};
use serde_json::{Value, json};

const ORE: Cell = Cell(48, 32);

fn view() -> Value {
    let mut v = board();
    // Outside the opening race, with a newly observed, distant seam.
    v["frame"] = 7040.into();
    v["tick"] = 440.into();
    v["terrain"] = json!([{"x":48,"y":32,"kind":5,"gems":true}]);
    v["actions"].as_array_mut().unwrap().push(json!({
        "kind":"produce","type":"NAREFN","category":"building","id":"mill"
    }));
    v
}

// Keep the real two-stage contract: economic proposal, commander's
// allocation, actual assignment, and only then permission to pack.
fn prepare(v: &Value, off: Option<&str>, test: impl FnOnce(&Turn, &mut Investment, &mut Activity)) {
    allocate(v, off, |_| {}, test);
}

fn allocate(
    v: &Value,
    off: Option<&str>,
    amend: impl FnOnce(&mut crate::operations::Directive),
    test: impl FnOnce(&Turn, &mut Investment, &mut Activity),
) {
    scenario(v, 2000, true, None, |base, i, _, _| {
        let mut policy = base.policy;
        if let Some(name) = off {
            policy.knobs = Options::parse(["--ablate", name].map(Into::into))
                .unwrap()
                .policy
                .knobs;
        }
        let t = Turn { policy, ..*base };
        authorize(&t, i, amend, test);
    });
}

fn authorize(
    t: &Turn,
    i: &mut Investment,
    amend: impl FnOnce(&mut crate::operations::Directive),
    test: impl FnOnce(&Turn, &mut Investment, &mut Activity),
) {
    let mut p = Production::default();
    p.observe(t);
    let mut nav = Navigation::default();
    nav.update(t);
    let mut a = Activity::default();
    let mut out = Vec::new();
    i.prepare(t, &mut a, &mut out, &p, &mut nav);
    let mut intel = Intel::read(t.w, t.book, t.policy);
    Memory::default().observe(t.w, t.map, t.book, &mut intel, t.policy);
    intel.directive.operation = crate::operations::Commander::default().plan(t, i, &a);
    amend(&mut intel.directive.operation);
    let t = Turn {
        intel: &intel,
        ..*t
    };
    i.plan(&t, &mut a, &mut out, &p, &mut nav);
    crate::fronts::Commander::default().plan(&t, &mut a);
    test(&t, i, &mut a);
}

#[test]
fn an_idle_yard_moves_after_the_opening_without_buying_a_second_one() {
    for off in [None, Some("field-race"), Some("opening-mcv")] {
        prepare(&view(), off, |t, i, a| {
            let (cost, eta) = i
                .relocation_quote(ORE)
                .unwrap_or_else(|| panic!("{off:?} {}", i.diagnostic()));
            assert!(cost >= 0 && eta > 2 * t.book.builds);
            assert_eq!(i.relocation_quote(Cell(9, 10)), None);
            assert!(i.request.is_none() && i.field_depot().is_none());
            let mut out = vec![];
            i.launch_race(t, a, &mut out);
            let orders = resolve(t.w, out);
            assert_eq!(orders, ["up"], "{off:?} {:?}", a.events);
            assert!(i.race.moving && i.relocation_quote(ORE).is_none());
            i.submitted(t, a, &orders, &dispatched(t, &orders));
            assert_eq!(i.transfer.as_ref().unwrap().issued, Some(t.w.frame));
            assert!(
                i.field_depot().is_none(),
                "a pack receipt does not establish a depot"
            );
        });
    }
}

#[test]
fn an_urgent_build_unfunded_refinery_or_missing_evidence_keeps_the_yard() {
    for case in [
        "queue",
        "defence",
        "cannot pack",
        "no worker",
        "no factory",
        "power",
        "money",
        "no ore",
        "no escort",
        "no offer",
        "yard-relocation",
        "fronts",
        "campaign-search",
        "expansion",
        "economy",
    ] {
        let mut v = view();
        let mut off = None;
        match case {
            "queue" => v["production"] = json!([{"type":"NAPOWR","category":"building"}]),
            "defence" => {
                v["production"] = json!([{"type":"NALASR","category":"defense","paused":true}])
            }
            "cannot pack" => {
                v["actions"].as_array_mut().unwrap().remove(0);
            }
            "no worker" => {
                v["units"].as_array_mut().unwrap().pop();
            }
            "no factory" => v["buildings"][1]["underConstruction"] = true.into(),
            "power" => v["economy"]["powerOutput"] = 0.into(),
            "money" => v["economy"]["credits"] = 100.into(),
            "no ore" => v["terrain"] = json!([]),
            "no escort" => v["units"][0]["x"] = 32.into(),
            "no offer" => {
                v["actions"].as_array_mut().unwrap().pop();
            }
            _ => off = Some(case),
        }
        prepare(&v, off, |_, i, a| {
            assert!(
                i.relocation_quote(ORE).is_none() && !i.race.committed(),
                "{case} {:?}",
                a.events
            );
        });
    }
}

#[test]
fn chain_or_new_construction_preempts_the_pack_and_a_dropped_order_releases_it() {
    for case in ["chain", "build", "yard sold", "alarm", "escort", "dropped"] {
        prepare(&view(), None, |t, i, a| {
            assert!(i.relocation_quote(ORE).is_some());
            let mut plan = vec![];
            match case {
                "chain" => a.extension.prefer_chain = true,
                "build" => plan.push((
                    255,
                    Intent::Offered(
                        t.w.offers
                            .iter()
                            .copied()
                            .find(|x| x["id"] == "mill")
                            .unwrap(),
                    ),
                )),
                "yard sold" => plan.push((
                    255,
                    Intent::Offered(
                        t.w.actions(t.w.bases[0])
                            .find(|x| x["id"] == "sell")
                            .unwrap(),
                    ),
                )),
                "alarm" => a.rear_alarm = Some(t.w.home),
                "escort" => a.assignments.clear(),
                _ => {}
            }
            i.launch_race(t, a, &mut plan);
            assert_eq!(
                resolve(t.w, plan).iter().any(|v| v == "up"),
                case == "dropped",
                "{case}"
            );
            i.submitted(t, a, &[], &Default::default());
            assert!(
                i.transfer.is_none() && i.destination.is_none() && !i.race.committed(),
                "{case}"
            );
            assert!(i.relocation_quote(ORE).is_none());
        });
    }
}

#[test]
fn a_stalled_sole_vehicle_returns_to_local_deployment_without_claiming_the_field() {
    prepare(&view(), None, |t, i, a| {
        i.launch_race(t, a, &mut Vec::new());
        i.submitted(t, a, &["up".into()], &Default::default());
        let mut v = view();
        v["buildings"].as_array_mut().unwrap().remove(0);
        v["units"].as_array_mut().unwrap().push(json!({"id":"car","category":"vehicle","type":"SMCV","health":100,"x":18,"y":24,"capabilities":["march"]}));
        v["actions"] = json!([{"kind":"deploy","unit":"car","id":"recover"}]);
        v["frame"] = 7776.into();
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, t.book);
        let intel = Intel::read(&w, t.book, t.policy);
        let step = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            ..*t
        };
        let mut activity = Activity::default();
        i.observe(&step, &mut activity);
        let j = i.transfer.as_mut().unwrap();
        let actor = ids.id(w.units[2]);
        j.actor = Some(actor);
        j.mobile = true;
        i.convoy.progress = Some((actor, j.goal, w.units[2].pos, 7200));
        i.recheck_relocation(&step, &mut activity);
        let mut out = Vec::new();
        Construction::default().plan(&step, &mut activity, &mut out);
        assert_eq!(resolve(&w, out), ["recover"]);
        assert!(i.transfer.is_none() && i.field_depot().is_none() && !i.field_staging());
        assert!(activity.events.contains(&"yard_relocation_stop"));
    });
}

fn step(v: &Value, base: &Turn, test: impl FnOnce(&Turn)) {
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, base.book);
    let intel = Intel::read(&w, base.book, base.policy);
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        ..*base
    };
    test(&t);
}

#[test]
fn only_a_real_deployment_on_time_unlocks_the_new_refinery() {
    for late in [0, 16, 384] {
        prepare(&view(), Some("field-race"), |t, i, a| {
            i.launch_race(t, a, &mut Vec::new());
            i.submitted(t, a, &["up".into()], &Default::default());
            let goal = i.transfer.as_ref().unwrap().goal;
            let mut packed = view();
            packed["frame"] = 7056.into();
            packed["buildings"].as_array_mut().unwrap().remove(0);
            packed["units"].as_array_mut().unwrap().push(json!({"id":"car","category":"vehicle","type":"SMCV","health":100,"x":9,"y":21,"capabilities":["march"]}));
            packed["actions"] = json!([]);
            step(&packed, t, |step| {
                i.stage(step, &mut Activity::default(), &mut Vec::new());
                assert!(i.transfer.as_ref().unwrap().actor.is_some());
                assert!(i.field_depot().is_none());
            });
            packed["frame"] = 8000.into();
            packed["units"][2]["x"] = goal.0.into();
            packed["units"][2]["y"] = goal.1.into();
            packed["actions"] = json!([{"kind":"deploy","unit":"car","id":"land"}]);
            step(&packed, t, |step| {
                let mut orders = vec![];
                let mut tasks = Activity::default();
                i.stage(step, &mut tasks, &mut orders);
                let accepted = resolve(step.w, orders);
                assert_eq!(accepted, ["land"]);
                i.submitted(step, &tasks, &accepted, &dispatched(step, &accepted));
                assert!(i.field_depot().is_none());
            });
            let mut deployed = view();
            deployed["buildings"][0]["x"] = (goal.0 - 1).into();
            deployed["buildings"][0]["y"] = (goal.1 - 1).into();
            deployed["frame"] = 8016.into();
            deployed["buildings"][0]["underConstruction"] = (late > 0).into();
            step(&deployed, t, |step| {
                let mut tasks = Activity::default();
                i.stage(step, &mut tasks, &mut Vec::new());
                assert!(i.transfer.is_none());
                assert_eq!(i.field_depot(), (late == 0).then_some(ORE));
            });
            deployed["frame"] = (8016 + late).into();
            deployed["buildings"][0]["underConstruction"] = false.into();
            step(&deployed, t, |step| {
                let mut tasks = Activity::default();
                i.recheck_relocation(step, &mut tasks);
                i.plan_race(step, &mut tasks, &mut Navigation::default());
                assert_eq!(i.field_depot(), (late < 384).then_some(ORE));
                assert_eq!(tasks.events.contains(&"field_late_deployment"), late == 16);
            });
            // A destroyed or recaptured yard ends the follow-up, too.
            deployed["buildings"].as_array_mut().unwrap().remove(0);
            step(&deployed, t, |step| {
                i.recheck_relocation(step, &mut Activity::default());
                assert!(i.field_depot().is_none());
            });
        });
    }
}

#[test]
fn a_stale_quote_or_a_change_of_room_rules_cannot_authorize_packing() {
    for stale in [false, true] {
        prepare(&view(), None, |t, i, a| {
            assert!(i.relocation_quote(ORE).is_some());
            let mut policy = t.policy;
            if stale {
                i.race
                    .site
                    .as_mut()
                    .unwrap()
                    .relocation
                    .as_mut()
                    .unwrap()
                    .frame -= 16;
            } else {
                policy.redeploy = None;
            }
            let now = Turn { policy, ..*t };
            let mut plan = vec![];
            i.launch_race(&now, a, &mut plan);
            assert!(plan.is_empty() && a.race.is_none());
            assert!(
                i.transfer.is_none() && !i.field_staging() && i.relocation_quote(ORE).is_none()
            );
        });
    }
}

#[test]
fn only_a_confirmed_approach_changes_the_other_yards_arrival_time() {
    let mut v = board();
    v["enemies"] = json!([{"id":"other","owner":"alpha","type":"SMCV","category":"vehicle","health":100,"x":30,"y":32}]);
    for (prev, advances) in [
        (None, false),
        (Some(30), false),
        (Some(31), false),
        (Some(29), true),
    ] {
        scenario(&v, 2000, true, prev, |t, _, _, _| {
            let eta = rival_yard(t, ORE);
            assert_eq!(eta.is_some(), advances, "{prev:?}");
            if let Some(eta) = eta {
                assert!(eta > t.book.builds && eta < travel(t.w.home, ORE, 4));
            }
        });
    }
    v["enemies"] = json!([{"id":"other","owner":"alpha","type":"NACNST","category":"building","health":100,"x":54,"y":32}]);
    scenario(&v, 2000, true, None, |t, _, _, _| {
        assert_eq!(rival_yard(t, ORE), Some(0))
    });
}

#[test]
fn a_funded_chain_reclaims_the_lane_before_economic_orders() {
    prepare(&view(), None, |t, i, a| {
        let (previous, gain) = i.race.relocation().unwrap().previous;
        i.prefer_chain(t, a);
        assert!(i.relocation_quote(ORE).is_some());
        a.expansion = i.destination.or(i.next_field);
        a.extension.prefer_chain = true;
        i.prefer_chain(t, a);
        assert_eq!(a.expansion, previous);
        assert_eq!((i.next_field, i.extension_gain), (previous, gain));
        assert!(!i.field_staging() && a.race.is_none() && i.relocation_quote(ORE).is_none());
        let mut pending = vec![];
        i.launch_race(t, a, &mut pending);
        assert!(pending.is_empty());
        let mut v = view();
        v["frame"] = (t.w.frame + 16).into();
        step(&v, t, |now| {
            let mut next = Activity::default();
            let mut nav = Navigation::default();
            nav.update(now);
            let mut production = Production::default();
            production.observe(now);
            i.observe(now, &mut next);
            i.prepare(now, &mut next, &mut Vec::new(), &production, &mut nav);
            assert!(next.race.is_none() && !i.field_staging() && i.relocation_quote(ORE).is_none());
        });
    });
}

#[test]
fn one_review_can_lose_a_contested_field_but_cannot_turn_a_loss_into_profit() {
    let end = 300 + REVIEW as i32;
    for (rival, delta) in [
        (None, 50),
        (Some(300), 50),
        (Some(301), 500),
        (Some(end), 500),
        (Some(end + 1), 50),
    ] {
        assert_eq!(expiring(500, 450, 300, rival), delta);
    }
}

#[test]
fn a_rendezvous_without_todays_budget_does_not_compete_with_a_building_chain() {
    for case in ["zero", "other", "rush", "recall"] {
        allocate(
            &view(),
            None,
            |op| {
                assert!(
                    op.escort.is_some() && op.allocation.now.escort > 0,
                    "{case}"
                );
                match case {
                    "zero" => op.allocation.now.escort = 0,
                    "other" => op.escort = Some(ORE),
                    "recall" => op.recall = true,
                    "rush" => {
                        op.rush_defense = Some(crate::operations::RushDefense {
                            anchor: Cell(8, 20),
                            toward: ORE,
                            focus: None,
                        })
                    }
                    _ => unreachable!(),
                }
            },
            |_, i, a| {
                assert!(
                    !i.field_staging() && a.race.is_none() && i.relocation_quote(ORE).is_none(),
                    "{case}"
                );
            },
        );
    }
}

mod observed;
