//! Synthetic public observations without a supplied atlas or topology.
//! Only the proposed destination is in live sight. The road was seen earlier.
use super::*;
use crate::{
    chart::Chart, geography::Geography, investment::race::tests::catalog, options::Policy,
};

fn current(case: &str, frame: u32) -> Value {
    let mut v = view();
    v["frame"] = frame.into();
    v["tick"] = (frame / 16).into();
    let gap = match case {
        "water" => '2',
        "fog" => '?',
        _ => '0',
    };
    v["exploredTerrain"] = json!(
        (12..=48)
            .map(
                |y| json!({"x":3,"y":y,"cells":format!("{}{gap}{}","0".repeat(25),"0".repeat(34))})
            )
            .collect::<Vec<_>>()
    );
    let mut cells = vec![];
    for x in 34..=61 {
        for y in 19..=45 {
            let p = Cell(x, y);
            let ore = (x - ORE.0).abs() <= 3 && (y - ORE.1).abs() <= 3;
            let mut c = json!({"x":p.0,"y":p.1,"height":0,"kind":0,"siteFlags":256});
            if ore && case != "depleted" {
                c["kind"] = 5.into();
                c["siteFlags"] = 2048.into();
                c["ore"] = 600.into();
                c["gems"] = true.into();
            } else {
                match case {
                    "slope" => c["siteFlags"] = 257.into(),
                    "no soil" => c["siteFlags"] = 0.into(),
                    "yard only" if !(37..=40).contains(&x) || !(29..=32).contains(&y) => {
                        c["siteFlags"] = 0.into()
                    }
                    "missing flags" => c["siteFlags"] = Value::Null,
                    "missing height" => c["height"] = Value::Null,
                    "uneven" => c["height"] = ((x + y) % 2).into(),
                    _ => {}
                }
            }
            cells.push(c);
        }
    }
    v["terrain"] = Value::Array(cells);
    v
}

#[derive(Default)]
struct Survey {
    map: Geography,
    chart: Chart,
    market: Investment,
}
impl Survey {
    fn observe(&mut self, v: &Value, test: impl FnOnce(&Turn, &mut Investment)) {
        self.sample(v, |t, i| {
            assert_eq!(t.map.atlas.fields[0].pos, ORE);
            test(t, i);
        })
    }

    fn sample(&mut self, v: &Value, test: impl FnOnce(&Turn, &mut Investment)) {
        let book = catalog();
        let policy = Policy {
            redeploy: Some(true),
            ..Policy::default()
        };
        let w = World::read(v).unwrap();
        self.map.update(&w);
        self.chart.observe(&w, &book, &mut self.map.atlas);
        assert!(!self.map.has_terrain() && !self.map.atlas.authored());
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, policy);
        Memory::default().observe(&w, &self.map, &book, &mut intel, policy);
        let t = Turn {
            w: &w,
            book: &book,
            map: &self.map,
            ids: &ids,
            intel: &intel,
            policy,
        };
        self.market.observe(&t, &mut Activity::default());
        test(&t, &mut self.market);
    }
}

fn launch(t: &Turn, i: &mut Investment) {
    let road = Cell(28, 24);
    assert!(t.map.walk(road) && !t.map.visible(road));
    authorize(
        t,
        i,
        |_| {},
        |t, i, a| {
            assert!(
                i.relocation_quote(ORE).is_some(),
                "{} {:?}",
                i.diagnostic(),
                a.events
            );
            assert!(
                !i.field_reachable(t, false, |_, _| false),
                "the campaign can veto the same route"
            );
            let mut plan = vec![];
            i.launch_race(t, a, &mut plan);
            let orders = resolve(t.w, plan);
            assert_eq!(orders, ["up"]);
            i.submitted(t, a, &orders, &dispatched(t, &orders));
            assert!(i.field_depot().is_none());
        },
    );
}

#[test]
fn a_visible_foundation_and_an_explored_road_allow_an_unbooked_move() {
    Survey::default().observe(&current("clear", 7040), launch);
}

#[test]
fn missing_or_incompatible_site_evidence_cannot_authorize_the_move() {
    for case in [
        "slope",
        "no soil",
        "missing flags",
        "missing height",
        "uneven",
        "yard only",
        "water",
        "no license",
    ] {
        let mut v = current(case, 7040);
        if case == "no license" {
            v["actions"].as_array_mut().unwrap().pop();
        }
        Survey::default().observe(&v, |t, i| {
            let mut p = Production::default();
            p.observe(t);
            let mut nav = Navigation::default();
            nav.update(t);
            let mut a = Activity::default();
            i.prepare(t, &mut a, &mut Vec::new(), &p, &mut nav);
            assert!(
                a.race.is_none() && !i.field_staging() && i.relocation_quote(ORE).is_none(),
                "{case}"
            );
        });
    }
}

#[test]
fn a_gap_in_the_observed_road_must_be_scouted_before_a_new_bid() {
    let mut s = Survey::default();
    for frame in [7040, 7232] {
        let v = current(if frame == 7040 { "fog" } else { "clear" }, frame);
        s.observe(&v, |t, i| {
            let mut p = Production::default();
            p.observe(t);
            let mut nav = Navigation::default();
            nav.update(t);
            let mut a = Activity::default();
            i.prepare(t, &mut a, &mut Vec::new(), &p, &mut nav);
            assert!(
                a.race.is_none() && i.relocation_quote(ORE).is_none(),
                "frame={frame}"
            );
        });
    }
    // A failed route leaves the next review to other fields.
    s.observe(&current("clear", 7424), launch);
}

#[test]
fn remembered_clear_ground_cannot_supply_missing_foundation_telemetry() {
    let mut s = Survey::default();
    for (frame, case, valid) in [
        (7040, "clear", true),
        (7056, "missing flags", false),
        (7072, "missing height", false),
        (7088, "clear", true),
    ] {
        s.observe(&current(case, frame), |t, _| {
            let site = t.map.relocation_site(t, ORE, t.w.home, (4, 4), "NAREFN");
            assert_eq!(site.is_some(), valid, "frame={frame} case={case}");
        });
    }
}

fn packed(mut v: Value) -> Value {
    v["buildings"].as_array_mut().unwrap().remove(0);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"car","category":"vehicle","type":"SMCV",
        "health":100,"x":9,"y":21,"capabilities":["march"]}));
    v["actions"] = json!([{"kind":"deploy","unit":"car","id":"recover"}]);
    v
}

#[test]
fn a_closed_opening_still_escorts_a_later_move_through_a_gap_in_vision() {
    let mut s = Survey::default();
    s.observe(&current("clear", 7040), |t, i| {
        i.race.cancel();
        launch(t, i);
    });
    let mut fog = packed(current("clear", 7056));
    fog["terrain"] = json!([]);
    s.observe(&fog, |t, i| {
        let mut a = Activity::default();
        i.recheck_relocation(t, &mut a);
        i.plan_race(t, &mut a, &mut Navigation::default());
        let escort = a.field_escort().expect("a second move still needs cover");
        assert_eq!(escort.escort, Some(Cell(9, 21)));
        let mut out = vec![];
        i.stage(t, &mut a, &mut out);
        let actor = t.ids.id(t.w.units[2]);
        assert!(a.occupied.contains(&actor) && i.race.moving);
        Construction::default().plan(t, &mut a, &mut out);
        assert!(resolve(t.w, out).iter().all(|id| id != "recover"));
    });
    s.sample(&packed(current("depleted", 7104)), |t, i| {
        assert!(t.map.atlas.fields.is_empty());
        let mut a = Activity::default();
        i.recheck_relocation(t, &mut a);
        assert!(i.transfer.is_none() && i.field_depot().is_none() && !i.field_staging());
        let mut out = vec![];
        Construction::default().plan(t, &mut a, &mut out);
        assert_eq!(resolve(t.w, out), ["recover"]);
        assert!(a.deploying.reserved(t.ids.id(t.w.units[2])));
    });
}

#[test]
fn an_empty_chart_retires_old_bids_until_ore_is_seen_again() {
    let mut s = Survey::default();
    s.observe(&current("clear", 7040), |_, i| {
        assert!(!i.reserve.live.is_empty())
    });
    s.sample(&current("depleted", 7104), |t, i| {
        assert!(t.map.atlas.fields.is_empty() && i.reserve.live.is_empty());
        let mut p = Production::default();
        p.observe(t);
        let mut nav = Navigation::default();
        nav.update(t);
        i.prepare(t, &mut Activity::default(), &mut vec![], &p, &mut nav);
        assert!(i.relocation_quote(ORE).is_none() && !i.field_staging());
    });
    s.observe(&current("clear", 7296), launch);
}

#[test]
fn depletion_during_a_turn_keeps_the_deploy_lock_but_cancels_the_follow_up() {
    let mut s = Survey::default();
    s.observe(&current("clear", 7040), launch);
    s.observe(&packed(current("clear", 7056)), |t, i| {
        i.stage(t, &mut Activity::default(), &mut vec![]);
    });
    let pad = s.market.transfer.as_ref().unwrap().goal;
    let mut construction = Construction::default();
    for (frame, case) in [(7088, "clear"), (7104, "depleted")] {
        let mut v = packed(current(case, frame));
        v["units"][2]["x"] = pad.0.into();
        v["units"][2]["y"] = pad.1.into();
        s.sample(&v, |t, i| {
            let mut a = Activity::default();
            construction.observe(t, &mut a);
            i.recheck_relocation(t, &mut a);
            let mut out = vec![];
            i.stage(t, &mut a, &mut out);
            construction.plan(t, &mut a, &mut out);
            let orders = resolve(t.w, out);
            if case == "clear" {
                assert_eq!(orders, ["recover"]);
                construction.submitted(t, &dispatched(t, &orders), &orders);
            } else {
                assert!(t.map.atlas.fields.is_empty() && i.race.moving);
                assert!(orders.is_empty() && a.deploying.turning(t.ids.id(t.w.units[2])));
            }
        });
    }
    let mut arrived = current("depleted", 7120);
    arrived["buildings"][0]["x"] = (pad.0 - 1).into();
    arrived["buildings"][0]["y"] = (pad.1 - 1).into();
    s.sample(&arrived, |t, i| {
        let mut a = Activity::default();
        construction.observe(t, &mut a);
        i.recheck_relocation(t, &mut a);
        i.stage(t, &mut a, &mut vec![]);
        assert!(a.events.contains(&"mcv_redeployed"));
        assert!(i.field_depot().is_none() && !i.field_staging() && i.transfer.is_none());
    });
}
