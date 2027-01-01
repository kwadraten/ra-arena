use super::*;
use crate::{
    execute, geography::Geography, options::Policy, rules::tests::compile_art, strategic::Intel,
    tracking::Registry,
};

fn sample() -> Value {
    json!({"tick":0,"frame":0,"rally":[7,7],"maxOrdersPerStep":8,
        "units":[{"id":"u","type":"APOC","category":"vehicle","health":100,"x":8,"y":7,"capabilities":["stop"]}],
        "buildings":[{"id":"y","type":"NACNST","category":"building","x":3,"y":3,"health":100}],
        "actions":[{"id":"f","kind":"force_attack","unit":"u","x":11,"y":7}],
        "production":[{"category":"building","type":"NAPOWR","progress":80,"state":"building"}],
        "neutralBuildings":[],"enemies":[],"terrain":[{"x":11,"y":7,"kind":5}],
        "exploredTerrain":[{"x":0,"y":7,"cells":"gggggggggggggggg"}]})
}
fn site() -> Site {
    Site {
        goal: Cell(18, 7),
        footprint: Rect {
            at: Cell(11, 7),
            size: (1, 1),
        },
        cell: Cell(11, 7),
        score: 700,
        code: "NAPOWR",
        queued: true,
        delivery: None,
    }
}
#[derive(Default)]
struct Example {
    manager: Manager,
    reg: Registry,
}
impl Example {
    fn tick(
        &mut self,
        v: &mut Value,
        now: u32,
        proof: bool,
        run: impl FnOnce(&mut Manager, &Turn, &mut Activity),
    ) {
        let mut book = compile_art(
            "[BuildingTypes]\n3=NAPOWR\n4=NACNST\n5=NAREFN\n[NAREFN]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nCost=2000\n[HARV]\nStorage=40\nHarvester=yes\nSpeed=5\nDock=NAREFN\n[APOC]\nSpeed=5\n[WH]\nAnimList=One\n[NAPOWR]\nCost=400\n[NACNST]\nCost=3000\n",
            if proof {
                "[One]\nCrater=yes\n[NAREFN]\nFoundation=2x1\n"
            } else {
                ""
            },
        );
        book.ore = 25;
        book.gems = 50;
        v["frame"] = now.into();
        v["tick"] = (now / 16).into();
        let w = World::read(v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = self.reg.advance(&w, &book);
        let policy = Policy::default();
        let intel = Intel::read(&w, &book, policy);
        let t = Turn {
            w: &w,
            book: &book,
            map: &map,
            ids: &ids,
            intel: &intel,
            policy,
        };
        run(&mut self.manager, &t, &mut Activity::default());
    }
    fn start(&mut self, v: &mut Value) {
        self.tick(v, 16, true, |m, t, a| {
            let (work, action) = actor(t, a, site()).unwrap();
            assert!(matches!(work.task, Job::Fire { .. }));
            m.pending = Some(work);
            m.submitted(t, &[text(action, "id").to_owned()], a);
            assert!(m.job.is_some());
            assert!(a.events.contains(&"clearance_fire"));
        });
    }
}
fn plan(m: &mut Manager, t: &Turn, a: &mut Activity) -> Vec<String> {
    let mut out = vec![];
    m.plan(
        t,
        &Investment::default(),
        &Production::default(),
        a,
        &mut out,
    );
    execute::resolve(t.w, out)
}

#[test]
fn a_previous_defense_pick_cannot_bypass_a_new_exclusion() {
    use crate::takeover::Reserve;
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    v["actions"] = json!([
        {"id":"danger","kind":"place","category":"defense","type":"NALASR","x":11,"y":7},
        {"id":"safe","kind":"place","category":"defense","type":"NALASR","x":26,"y":7},
        {"id":"house","kind":"place","category":"building","type":"NAPOWR","x":25,"y":7}
    ]);
    v["terrain"] = json!([]);
    for now in [32, 48, 64, 80] {
        q.tick(&mut v, now, true, |m, t, a| {
            let pick = |id: &str| *t.w.offers.iter().find(|v| v["id"] == id).unwrap();
            let mut out = vec![(252, Intent::Offered(pick("danger")))];
            a.reserve = Reserve::Intercept(Cell(11, 7));
            m.plan(
                t,
                &Investment::default(),
                &Production::default(),
                a,
                &mut out,
            );
            let blocked = now < 80;
            assert_eq!(a.extension.exclusion.is_some(), blocked, "at {now}");
            assert_eq!(a.reserve.pending(), !blocked, "at {now}");
            assert_eq!(a.events.contains(&"reserve_withdrawn"), blocked);
            if blocked {
                assert!(a.extension.accepts(t, pick("safe")));
                out.push((250, Intent::Offered(pick("safe"))));
            }
            let ids = execute::resolve(t.w, out);
            assert_eq!(ids.contains(&"danger".to_owned()), !blocked);
            assert_eq!(ids.contains(&"safe".to_owned()), blocked);
            m.submitted(t, &ids, a);
        });
    }
}

#[test]
fn a_deferred_building_leaves_the_other_lane_and_its_reservation_alone() {
    use crate::takeover::Reserve;
    let mut v = sample();
    v["actions"] = json!([
        {"id":"a","kind":"place","category":"building","type":"NAPOWR","x":21,"y":7},
        {"id":"b","kind":"place","category":"defense","type":"NALASR","x":27,"y":7}
    ]);
    for state in [
        Reserve::Open,
        Reserve::Waiting,
        Reserve::Intercept(Cell(27, 7)),
    ] {
        Example::default().tick(&mut v, 32, true, |_, t, a| {
            a.reserve = state;
            a.extension.defer = Some("NAPOWR");
            let mut out: Plan =
                t.w.offers
                    .iter()
                    .map(|&v| (242, Intent::Offered(v)))
                    .collect();
            recheck(t, a, &mut out);
            assert_eq!(a.reserve, state);
            assert_eq!(execute::resolve(t.w, out), ["b"]);
        });
    }
}
#[test]
fn clear_stop_expire_then_place_never_infers_success_from_an_order() {
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    q.tick(&mut v, 32, true, |m, t, a| {
        assert!(plan(m, t, a).is_empty());
        assert!(a.occupied.contains(&m.job.unwrap().actor));
        assert!(m.job.unwrap().seen.is_none());
    });
    v["units"][0]["id"] = "new".into();
    v["terrain"] = json!([]);
    v["actions"] =
        json!([{"id":"p","kind":"place","category":"building","type":"NAPOWR","x":11,"y":7}]);
    for f in [48, 64, 80, 112] {
        q.tick(&mut v, f, true, |m, t, a| {
            let commands = plan(m, t, a);
            if f <= 64 {
                assert_eq!(commands, [format!("r:{}:stop:new", f / 16)]);
                if f == 64 {
                    m.submitted(t, &commands, a);
                }
            } else {
                assert!(commands.is_empty());
            }
            assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), f >= 112);
            assert_eq!(a.verified, 0);
            if f >= 112 {
                assert!(a.extension.bias("NAPOWR", Cell(11, 7)) < 0);
                m.submitted(t, &["p".into()], a);
            }
        });
    }
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"p","x":11,"y":7,"type":"NAPOWR","health":100,"category":"building"}));
    q.tick(&mut v, 128, true, |m, t, a| {
        plan(m, t, a);
        assert_eq!(a.verified, 1);
        assert!(m.job.is_none());
    });
}

#[test]
fn an_ambiguous_alias_is_not_a_stop_and_only_the_exposed_site_stays_blocked() {
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    let unit = v["units"][0].clone();
    v["units"] = json!([unit, unit]);
    v["units"][0]["id"] = "a".into();
    v["units"][0]["y"] = 6.into();
    v["units"][1]["id"] = "b".into();
    v["units"][1]["y"] = 8.into();
    for f in [32, 224, 240, 272, 288] {
        if f == 240 {
            v["units"] = json!([]);
        }
        q.tick(&mut v, f, true, |m, t, a| {
            assert!(plan(m, t, a).is_empty());
            assert_eq!(a.events.contains(&"clearance_actor_lost"), f == 32);
            assert_eq!(a.extension.exclusion.is_some(), f < 288);
            assert!(a.extension.defer.is_none());
            assert!(m.job.is_none_or(|j| j.stopped.is_none()));
        });
    }
    assert!(q.manager.job.is_none());
}

#[test]
fn impossible_or_unassigned_attacks_cannot_begin_a_job() {
    for cause in [
        "art",
        "target",
        "unoccupied",
        "injured",
        "no-stop",
        "missing",
        "ally",
        "trade",
        "inexpensive",
        "gems",
        "unseen",
        "idle",
    ] {
        let mut v = sample();
        match cause {
            "target" => v["actions"][0]["target"] = "e".into(),
            "injured" => v["units"][0]["health"] = 20.into(),
            "no-stop" => v["units"][0]["capabilities"] = json!([]),
            "missing" => v["actions"] = json!([]),
            "ally" => v["allies"] = json!([{"x":11,"y":7}]),
            "gems" => v["terrain"][0]["gems"] = true.into(),
            "unseen" => v["exploredTerrain"] = json!([]),
            _ => {}
        }
        Example::default().tick(&mut v, 16, cause != "art", |m, t, a| {
            let mut s = site();
            if cause == "inexpensive" {
                s.score = 5;
            }
            if cause == "unoccupied" {
                a.occupied.insert(t.ids.id(t.w.units[0]));
            }
            if cause == "trade" {
                a.breaking.insert(t.ids.id(t.w.units[0]));
            }
            if cause == "gems" {
                s.score = 510;
            }
            let r = actor(t, a, s);
            if cause == "idle" {
                m.pending = Some(r.unwrap().0);
                m.submitted(t, &[], a);
                assert!(m.job.is_none());
            } else {
                assert!(r.is_none(), "{cause}");
            }
        })
    }
}
#[test]
fn interruption_requires_current_alias_and_fog_never_confirms_ore_removal() {
    let mut v = sample();
    let mut q = Example::default();
    q.start(&mut v);
    v["exploredTerrain"] = json!([]);
    v["terrain"] = json!([]);
    v["units"][0]["id"] = "other".into();
    v["units"][0]["capabilities"] = json!(["guard"]);
    q.tick(&mut v, 32, true, |m, t, a| {
        let orders = plan(m, t, a);
        assert_eq!(orders, ["r:2:guard:other"]);
        m.submitted(t, &orders, a);
        assert!(m.job.unwrap().seen.is_none());
    });
    q.tick(&mut v, 80, true, |m, t, a| {
        assert!(plan(m, t, a).is_empty());
        assert!(m.job.is_none());
        assert_eq!(a.interrupted, 1);
        assert_eq!(a.verified, 0);
    });
}

#[test]
fn a_missing_sample_stops_fire_but_only_the_exact_offer_can_confirm_land() {
    let mut v = sample();
    let mut q = Example::default();
    q.start(&mut v);
    v["terrain"] = json!([]);
    v["actions"] =
        json!([{"id":"p","kind":"place","type":"NAPOWR","category":"building","x":10,"y":7}]);
    q.tick(&mut v, 32, true, |m, t, a| {
        assert!(t.map.visible(AT));
        let commands = plan(m, t, a);
        assert_eq!(commands, ["r:2:stop:u"]);
        assert!(m.job.unwrap().seen.is_none());
        m.submitted(t, &commands, a);
    });
    v["actions"][0]["x"] = 11.into();
    for now in [48, 64, 80] {
        q.tick(&mut v, now, true, |m, t, a| {
            assert!(plan(m, t, a).is_empty());
            assert_eq!(m.job.unwrap().seen, Some(48));
            assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), now == 80);
            assert_eq!(a.events.contains(&"clearance_place_available"), now == 80);
            assert_eq!(a.verified, 0);
        });
    }
}

fn stopped_gun() -> (Example, Value) {
    let mut q = Example::default();
    let mut v = sample();
    q.start(&mut v);
    v["terrain"] = json!([{"x":11,"y":7,"kind":0}]);
    v["actions"] =
        json!([{"id":"p","kind":"place","type":"NAPOWR","category":"building","x":11,"y":7}]);
    v["units"][0]["mission"] = "Attack".into();
    v["units"][0]["targetX"] = 11.into();
    v["units"][0]["targetY"] = 7.into();
    q.tick(&mut v, 32, true, |m, t, a| {
        let commands = plan(m, t, a);
        assert_eq!(commands, ["r:2:stop:u"]);
        m.submitted(t, &commands, a);
        assert_eq!(m.job.unwrap().clear_since, Some(32));
    });
    (q, v)
}

#[test]
fn an_attack_after_stop_cancels_the_wait_until_a_new_dispatch() {
    let (mut q, mut v) = stopped_gun();
    v["units"][0]["id"] = "fresh".into();
    q.tick(&mut v, 48, true, |m, t, a| {
        assert_eq!(plan(m, t, a), ["r:3:stop:fresh"]);
        assert!(a.events.contains(&"clearance_still_firing"));
        m.submitted(t, &[], a);
        assert_eq!(m.job.unwrap().stopped, Some(32));
        assert!(m.job.unwrap().clear_since.is_none());
    });
    v["units"][0]["capabilities"] = json!(["guard"]);
    v["units"][0]["targetX"] = Value::Null;
    v["units"][0]["targetY"] = Value::Null;
    q.tick(&mut v, 80, true, |m, t, a| {
        let orders = plan(m, t, a);
        assert_eq!(orders, ["r:5:guard:fresh"]);
        assert!(!a.extension.accepts(t, &t.w.view["actions"][0]));
        m.submitted(t, &orders, a);
        assert_eq!(m.job.unwrap().stopped, Some(80));
    });
    v["units"][0]["mission"] = "Area_Guard".into();
    for now in [96, 112, 128] {
        q.tick(&mut v, now, true, |m, t, a| {
            assert!(plan(m, t, a).is_empty());
            assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), now == 128);
        });
    }
}

#[test]
fn a_recalled_shooter_keeps_its_orders_but_reopens_the_site_only_after_observed_recovery() {
    let (mut q, mut v) = stopped_gun();
    for now in [80, 96, 112, 144, 160] {
        if now == 96 {
            v["units"][0]["mission"] = "Unknown".into();
        }
        if now == 112 {
            v["units"][0]["mission"] = "Guard".into();
        }
        q.tick(&mut v, now, true, |m, t, a| {
            if now == 80 {
                a.breaking.insert(m.job.unwrap().actor);
            }
            assert!(plan(m, t, a).is_empty());
            assert!(a.occupied.is_empty());
            assert_eq!(m.job.unwrap().clear_since, (now >= 112).then_some(112));
            assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), now == 160);
        });
    }
}

#[test]
fn a_new_combat_target_does_not_inherit_the_old_stop() {
    for object in [true, false] {
        let (mut q, mut v) = stopped_gun();
        if object {
            v["units"][0]["target"] = "enemy".into();
            v["units"][0]["targetX"] = Value::Null;
            v["units"][0]["targetY"] = Value::Null;
        } else {
            v["units"][0]["targetX"] = 14.into();
        }
        for now in [48, 80] {
            q.tick(&mut v, now, true, |m, t, a| {
                assert!(plan(m, t, a).is_empty());
                assert!(a.occupied.is_empty());
                assert_eq!(m.job.unwrap().clear_since, Some(32));
                assert_eq!(a.extension.accepts(t, &t.w.view["actions"][0]), now == 80);
            });
        }
    }
}

#[test]
fn losing_identity_after_dispatch_does_not_release_a_plausible_active_gun() {
    let (mut q, mut v) = stopped_gun();
    let unit = v["units"][0].clone();
    v["units"] = json!([unit, unit]);
    v["units"][0]["id"] = "left".into();
    v["units"][0]["y"] = 6.into();
    v["units"][1]["id"] = "right".into();
    v["units"][1]["y"] = 8.into();
    for now in [48, 80, 96, 128, 144] {
        if now == 96 {
            v["units"] = json!([]);
        }
        q.tick(&mut v, now, true, |m, t, a| {
            assert!(plan(m, t, a).is_empty());
            assert_eq!(a.extension.exclusion.is_some(), now < 144);
            assert_eq!(m.job.is_none(), now == 144);
            assert_eq!(a.verified, 0);
        });
    }
}

const ORE: Cell = Cell(18, 7);
const AT: Cell = Cell(11, 7);
const OTHER: Cell = Cell(12, 7);

#[test]
fn a_sellable_dock_can_be_the_only_provider_during_work() {
    for second in [false, true] {
        let mut v = sample();
        v["buildings"].as_array_mut().unwrap().push(json!({
            "id":"old","type":"NAREFN","category":"building","x":8,"y":7,"health":100
        }));
        if second {
            v["buildings"].as_array_mut().unwrap().push(json!({
                "id":"other","type":"NAPOWR","category":"building","x":13,"y":7,"health":100
            }));
        }
        Example::default().tick(&mut v, 64, true, |_, t, a| {
            let old = *t.w.bases.iter().find(|b| b.id == "old").unwrap();
            assert!(!a.extension.needs_anchor(t, old));
            a.extension.path.push(("NAPOWR", AT));
            assert_eq!(a.extension.needs_anchor(t, old), !second);
            a.extension.reserved_site = a.extension.path.pop();
            assert_eq!(a.extension.needs_anchor(t, old), !second);
            a.extension.reserved_site = None;
            assert!(!a.extension.needs_anchor(t, old));
        });
    }
}

fn mine() -> Value {
    let mut v = sample();
    v["units"] = json!([{"id":"miner","type":"HARV","category":"vehicle",
        "health":100,"x":8,"y":7,"cargo":0}]);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"dock","type":"NAREFN","category":"building","x":4,"y":3,"health":100
    }));
    v["terrain"] = json!([{"x":11,"y":7,"kind":5},{"x":12,"y":7,"kind":5}]);
    v["actions"] = json!([
        {"id":"one","kind":"harvest","unit":"miner","x":11,"y":7},
        {"id":"two","kind":"harvest","unit":"miner","x":12,"y":7}
    ]);
    v
}

fn scheduled(m: &mut Manager, t: &Turn, a: &mut Activity, goal: Option<Cell>) -> Vec<String> {
    let mut inv = Investment::default();
    inv.next_field = goal;
    a.extension.path = vec![("NAPOWR", Cell(9, 7)), ("NAREFN", AT)];
    a.extension.gain = 3200;
    a.extension.goal = goal;
    a.extension.obstacles = vec![AT, OTHER];
    let mut out = vec![];
    m.plan(t, &inv, &Production::default(), a, &mut out);
    execute::resolve(t.w, out)
}

fn first_cell(v: &mut Value) -> Example {
    let mut q = Example::default();
    q.tick(v, 64, true, |m, t, a| {
        let sent = scheduled(m, t, a, Some(ORE));
        assert_eq!(sent, ["one"]);
        m.submitted(t, &sent, a);
    });
    q
}

#[test]
fn an_explored_cell_or_an_old_clear_sample_never_advances_the_worker() {
    let mut v = mine();
    let mut q = first_cell(&mut v);
    for now in [80, 96, 112, 128] {
        v["terrain"] = json!([{"x":12,"y":7,"kind":5}]);
        let fresh = now == 96 || now == 128;
        if fresh {
            v["terrain"]
                .as_array_mut()
                .unwrap()
                .push(json!({"x":11,"y":7,"kind":0,"ore":0}));
        }
        q.tick(&mut v, now, true, |m, t, a| {
            assert!(t.map.visible(AT));
            let orders = scheduled(m, t, a, Some(ORE));
            assert_eq!(orders, if fresh { vec!["two"] } else { vec![] }, "{now}");
            assert_eq!(a.events.contains(&"clearance_observed"), now == 96);
            assert_eq!(a.occupied.is_empty(), !fresh);
            assert!(a.extension.defer.is_none());
            m.submitted(t, if now == 128 { &orders } else { &[] }, a);
            assert_eq!(
                m.job.unwrap().site.cell,
                if now == 128 { OTHER } else { AT }
            );
        });
    }
}

#[test]
fn an_unobserved_or_conflicting_cell_cannot_renew_a_worker_lease() {
    let mut v = mine();
    let mut q = first_cell(&mut v);
    v["terrain"] = json!([{"x":12,"y":7,"kind":5},{"x":11,"y":7,"kind":0,"ore":25},
        {"x":11,"y":7,"kind":0,"ore":0}]);
    for now in [80, 720] {
        q.tick(&mut v, now, true, |m, t, a| {
            assert!(scheduled(m, t, a, Some(ORE)).is_empty());
            assert!(!a.events.contains(&"clearance_observed"));
            assert!(a.occupied.is_empty());
            assert_eq!(m.job.is_none(), now == 720);
            assert_eq!(a.extension.reserved_site.is_none(), now == 720);
        });
    }
}

#[test]
fn losing_the_provider_releases_work_even_while_the_dock_is_paid() {
    for retiring in [false, true] {
        let mut v = mine();
        let mut q = first_cell(&mut v);
        v["production"] =
            json!([{"type":"NAREFN","category":"building","state":"building","progress":9}]);
        v["buildings"].as_array_mut().unwrap().push(json!({
            "id":"power","type":"NAPOWR","category":"building","x":9,"y":7,"health":100
        }));
        v["terrain"][0]["kind"] = 0.into();
        q.tick(&mut v, 80, true, |m, t, a| {
            assert_eq!(scheduled(m, t, a, Some(ORE)), ["two"]);
            m.submitted(t, &[], a);
            assert!(m.job.unwrap().seen.is_some());
        });
        if !retiring {
            v["buildings"].as_array_mut().unwrap().pop();
        }
        q.tick(&mut v, 96, true, |m, t, a| {
            if retiring {
                a.retiring.insert(Cell(9, 7));
            }
            assert!(scheduled(m, t, a, Some(ORE)).is_empty());
            assert!(m.job.is_none());
            assert!(a.extension.reserved_site.is_none());
            assert!(a.occupied.is_empty());
            assert!(a.events.contains(&"clearance_released"));
        });
    }
}

#[test]
fn two_visible_cells_are_harvested_while_the_provider_is_in_production() {
    let mut v = mine();
    let mut q = Example::default();
    q.tick(&mut v, 64, true, |m, t, a| {
        assert_eq!(
            targets(t, &Investment::default(), ORE),
            BTreeSet::from([AT, OTHER])
        );
        let orders = scheduled(m, t, a, Some(ORE));
        assert_eq!(orders, ["one"]);
        assert!(m.job.is_none());
        m.submitted(t, &orders, a);
        assert_eq!(m.job.unwrap().site.cell, AT);
        assert_eq!(a.verified, 0);
    });
    v["units"][0]["id"] = "alias".into();
    v["units"][0]["cargo"] = 11.into();
    v["actions"] = json!([{"id":"fresh","kind":"harvest","unit":"alias","x":12,"y":7}]);
    q.tick(&mut v, 80, true, |m, t, a| {
        assert!(scheduled(m, t, a, Some(ORE)).is_empty());
        assert!(m.job.unwrap().seen.is_none());
    });
    v["terrain"][0]["kind"] = 0.into();
    for now in [96, 112] {
        q.tick(&mut v, now, true, |m, t, a| {
            let orders = scheduled(m, t, a, Some(ORE));
            assert_eq!(orders, ["fresh"], "frame {now}");
            m.submitted(t, if now == 96 { &[] } else { &orders }, a);
            assert_eq!(m.job.unwrap().site.cell, if now == 96 { AT } else { OTHER });
            assert!(!a.events.contains(&"clearance_placed"));
        });
    }
    v["terrain"][1]["kind"] = 0.into();
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"power","type":"NAPOWR","category":"building","x":9,"y":7,"health":100
    }));
    v["production"] =
        json!([{"type":"NAREFN","category":"building","state":"building","progress":7}]);
    v["actions"] = json!([]);
    q.tick(&mut v, 128, true, |m, t, a| {
        assert!(scheduled(m, t, a, Some(ORE)).is_empty());
        assert!(a.occupied.is_empty());
        assert!(m.job.unwrap().seen.is_some());
    });
    // The dock can arrive after the worker has gone back to ordinary mining.
    v["units"] = json!([{"id":"tank","type":"APOC","category":"vehicle",
        "mission":"Guard","health":100,"x":12,"y":7}]);
    v["exploredTerrain"]
        .as_array_mut()
        .unwrap()
        .push(json!({"x":0,"y":8,"cells":"gggggggggggggggg"}));
    v["production"] =
        json!([{"type":"NAREFN","category":"building","state":"ready","progress":100}]);
    v["actions"] = json!([{"id":"move","unit":"tank","kind":"move","x":10,"y":7}]);
    q.tick(&mut v, 880, true, |m, t, a| {
        assert_eq!(scheduled(m, t, a, Some(ORE)), ["move"]);
        assert_eq!(a.extension.defer, Some("NAREFN"));
        assert_eq!(a.verified, 0);
    });
    v["units"][0]["x"] = 10.into();
    v["actions"] =
        json!([{"id":"place","kind":"place","type":"NAREFN","category":"building","x":11,"y":7}]);
    q.tick(&mut v, 896, true, |m, t, a| {
        assert!(scheduled(m, t, a, Some(ORE)).is_empty());
        assert!(a.events.contains(&"clearance_place_available"));
        assert_eq!(a.extension.bias("NAREFN", OTHER), 0);
        m.submitted(t, &["place".into()], a);
        assert_eq!(a.verified, 0);
    });
    v["production"] = json!([]);
    v["actions"] = json!([]);
    v["buildings"].as_array_mut().unwrap().push(json!({
        "id":"new","type":"NAREFN","category":"building","x":11,"y":7,"health":100
    }));
    q.tick(&mut v, 912, true, |m, t, a| {
        scheduled(m, t, a, None);
        assert_eq!(a.verified, 1);
        assert!(a.events.contains(&"clearance_placed"));
        assert!(m.job.is_none());
    });
}

#[test]
fn a_changed_route_cannot_reserve_a_worker_or_turn_the_tank_into_a_miner() {
    for reason in [
        "missing",
        "full",
        "fire",
        "wrong tile",
        "no dock",
        "conflict",
        "unfunded",
    ] {
        let mut v = mine();
        match reason {
            "missing" => v["actions"] = json!([]),
            "full" => v["units"][0]["cargo"] = 40.into(),
            "fire" => {
                v["units"] = sample()["units"].clone();
                v["actions"] = sample()["actions"].clone();
            }
            "wrong tile" => v["actions"][0]["x"] = 10.into(),
            "no dock" => {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            "unfunded" => v["production"] = json!([]),
            _ => {}
        }
        Example::default().tick(&mut v, 64, true, |m, t, a| {
            if reason == "conflict" {
                a.occupied.insert(t.ids.id(t.w.units[0]));
            }
            assert!(scheduled(m, t, a, Some(ORE)).is_empty(), "{reason}");
            assert!(m.pending.is_none(), "{reason}");
        });
    }
    for reason in [
        "jump",
        "lost",
        "changed",
        "recalled",
        "cancelled",
        "unseen",
        "unload lost",
        "injured",
    ] {
        let mut v = mine();
        let mut q = Example::default();
        q.tick(&mut v, 64, true, |m, t, a| {
            let orders = scheduled(m, t, a, Some(ORE));
            assert_eq!(orders, ["one"]);
            m.submitted(t, &orders, a);
        });
        match reason {
            "lost" => {
                v["units"] = json!([]);
                v["actions"] = json!([]);
            }
            "cancelled" => v["production"] = json!([]),
            "unload lost" => {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            "injured" => v["units"][0]["health"] = 42.into(),
            "unseen" => {
                v["terrain"] = json!([]);
                v["exploredTerrain"] = json!([]);
            }
            _ => {}
        }
        q.tick(
            &mut v,
            if reason == "jump" { 816 } else { 80 },
            true,
            |m, t, a| {
                if reason == "recalled" {
                    a.occupied.insert(t.ids.id(t.w.units[0]));
                }
                let goal = if reason == "changed" { None } else { Some(ORE) };
                assert!(scheduled(m, t, a, goal).is_empty(), "{reason}");
                assert!(m.job.is_none(), "{reason}");
                assert!(!a.events.contains(&"clearance_placed"), "{reason}");
            },
        );
    }
}

#[test]
fn a_ready_dock_moves_only_an_idle_bystander_and_releases_after_a_short_wait() {
    for reason in [
        "free",
        "worker",
        "moving",
        "campaign",
        "claimed",
        "under attack",
        "wrong cell",
        "missing sample",
        "unready",
        "no provider",
    ] {
        let mut v = sample();
        v["production"] =
            json!([{"type":"NAREFN","category":"building","state":"ready","progress":100}]);
        v["terrain"] =
            json!([{"x":11,"y":7,"kind":0},{"x":12,"y":7,"kind":0},{"x":9,"y":7,"kind":0}]);
        v["units"][0]["x"] = 12.into();
        if reason != "no provider" {
            v["buildings"][0]["x"] = 9.into();
            v["buildings"][0]["y"] = 6.into();
        }
        v["exploredTerrain"]
            .as_array_mut()
            .unwrap()
            .push(json!({"x":0,"y":8,"cells":"gggggggggggggggg"}));
        v["units"][0]["mission"] = "Guard".into();
        v["actions"] = json!([
            {"id":"go","kind":"move","unit":"u","x":9,"y":7},
            {"id":"inside","kind":"move","unit":"u","x":11,"y":7}
        ]);
        match reason {
            "worker" => v["units"][0]["type"] = "HARV".into(),
            "moving" => v["units"][0]["moving"] = true.into(),
            "wrong cell" => v["units"][0]["x"] = 10.into(),
            "missing sample" => {
                v["terrain"].as_array_mut().unwrap().remove(0);
            }
            "unready" => v["production"][0]["state"] = "building".into(),
            _ => {}
        }
        let mut q = Example::default();
        for now in [16, 32, 144, 160] {
            if now == 160 {
                v["units"][0]["x"] = 9.into();
                v["actions"] = json!([{"id":"put","kind":"place","type":"NAREFN","category":"building","x":11,"y":7}]);
            }
            q.tick(&mut v, now, true, |m, t, a| {
                a.extension.gain = 2100;
                a.extension.goal = Some(ORE);
                a.extension.path = vec![("NAREFN", AT)];
                if reason == "campaign" {
                    a.breaking.insert(t.ids.id(t.w.units[0]));
                }
                if reason == "claimed" {
                    a.occupied.insert(t.ids.id(t.w.units[0]));
                }
                if reason == "under attack" {
                    a.rear_alarm = Some(ORE);
                }
                let orders = plan(m, t, a);
                let moves = reason == "free" && now < 144;
                assert_eq!(
                    orders,
                    if moves { vec!["go"] } else { vec![] },
                    "{reason} frame {now}"
                );
                assert_eq!(a.extension.defer.is_some(), moves, "{reason} frame {now}");
                assert_eq!(a.verified, 0);
            });
        }
    }
}
