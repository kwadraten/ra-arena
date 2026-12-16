use super::*;
use crate::{execute, geography::Geography, options::Policy, tracking::Registry};
#[derive(Default)]
struct Trial {
    r: Recovery,
    registry: Registry,
    prod: Production,
}
fn data() -> Value {
    json!({"tick":1,"frame":16,"maxOrdersPerStep":5,"rally":[8,9],"terrain":[{"x":13,"y":6,"kind":0}],"enemies":[],"neutralBuildings":[],
        "economy":{"credits":0,"powerOutput":300,"powerDrain":150},
        "buildings":[
        {"id":"y","x":5,"y":8,"type":"GACNST","category":"building","health":100},
        {"id":"p","x":2,"y":7,"type":"GAPOWR","category":"building","health":100},
        {"id":"w","x":8,"y":9,"type":"GAWEAP","category":"building","health":100},
        {"id":"z","x":12,"y":8,"type":"GAWEAP","category":"building","health":25}],
        "units":[{"id":"m","x":14,"y":10,"category":"vehicle","type":"CMIN","cargo":20,"health":100,"capabilities":["enter"]}],
        "production":[{"type":"GATECH","category":"building","state":"paused","progress":64,"queued":0}],
        "actions":[{"id":"stop","type":"GATECH","kind":"cancel","category":"building"},
        {"id":"w1","unit":"w","kind":"sell"},{"id":"w2","unit":"z","kind":"sell"}]})
}
fn book() -> crate::rules::Book {
    crate::rules::tests::compile(
        "[General]\nBuildSpeed=.7\nRefundPercent=50%\n[BuildingTypes]\n3=GACNST\n4=GAPOWR\n5=GAWEAP\n6=GAREFN\n7=GATECH\n[VehicleTypes]\n7=CMIN\n[CMIN]\nHarvester=yes\nDock=GAREFN,NAREFN\nStorage=20\nSpeed=10\n[GAWEAP]\nCost=2000\nFactory=UnitType\n[GATECH]\nCost=2000\n[GAREFN]\nCost=2000\nDockUnload=yes\nNumberOfDocks=1\n[GAPOWR]\nPower=300\n[GACNST]\nFactory=BuildingType\n",
    )
}
impl Trial {
    fn step(&mut self, v: &mut Value, frame: u32) -> (Vec<String>, Activity) {
        v["tick"] = (frame / 16).into();
        v["frame"] = frame.into();
        let b = book();
        let w = World::read(v).unwrap();
        let ids = self.registry.advance(&w, &b);
        let mut map = Geography::default();
        map.update(&w);
        let policy = Policy {
            record_economy: true,
            ..Policy::default()
        };
        let intel = Intel::read(&w, &b, policy);
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            intel: &intel,
            ids: &ids,
            policy,
        };
        let mut a = Activity::default();
        let mut plan = vec![];
        self.prod.observe(&t);
        self.r.plan(&t, &mut a, &mut plan, &self.prod);
        let orders = execute::resolve(&w, plan);
        self.r.submitted(&t, &orders);
        self.prod.submitted(&t, &orders);
        (orders, a)
    }
}

#[test]
fn an_idle_line_funds_the_gap_only_once_and_a_real_load_can_return() {
    let mut s = Trial::default();
    let mut v = data();
    assert_eq!(s.step(&mut v, 16).0, ["stop"]);
    assert_eq!(s.r.report.as_ref().unwrap()["release"], 1316);
    assert!(s.step(&mut v, 32).0.is_empty());
    v["production"] = json!([]);
    v["economy"]["credits"] = 1316.into();
    v["actions"][0] = json!({"kind":"produce","id":"ref","type":"GAREFN","category":"building"});
    let (o, a) = s.step(&mut v, 48);
    assert!(o.is_empty() && a.events.contains(&"recovery_lane_empty"));
    assert_eq!(s.r.lock, Some("GAREFN"));
    assert_eq!(s.step(&mut v, 64).0, ["w2"]);
    assert!(s.step(&mut v, 80).0.is_empty());
    v["buildings"].as_array_mut().unwrap().pop();
    v["economy"]["credits"] = 2316.into();
    assert!(s.step(&mut v, 128).1.events.contains(&"recovery_line_gone"));
    assert!(s.step(&mut v, 160).0.is_empty());
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"GAREFN","id":"r","x":10,"y":5,"health":100,"category":"building"}));
    assert!(
        s.step(&mut v, 176)
            .1
            .events
            .contains(&"recovery_depot_seen")
    );
    assert!(s.r.lock.is_none());
    v["units"][0]["id"] = "new".into();
    assert_eq!(s.step(&mut v, 256).0, ["r:16:enter:new:r"]);
    assert!(s.step(&mut v, 272).0.is_empty());
    v["units"][0]["cargo"] = 0.into();
    assert!(
        s.step(&mut v, 288)
            .1
            .events
            .contains(&"recovery_return_emptied")
    );
    assert!(s.r.loads.is_empty());
}

#[test]
fn do_not_strip_the_last_factory_or_double_count_tail_refunds() {
    for test in [
        "last",
        "tail",
        "dead",
        "empty",
        "denied",
        "unaffordable",
        "oil",
        "partial",
        "unknown",
    ] {
        let mut v = data();
        match test {
            "last" => {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            "tail" => v["production"][0]["queued"] = 1.into(),
            "dead" => v["buildings"][0]["type"] = "GAPILE".into(),
            "empty" => v["units"][0]["cargo"] = 0.into(),
            "denied" => v["actions"] = json!([]),
            "unaffordable" => v["production"][0]["progress"] = 9.into(),
            "oil" => v["buildings"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"oil","type":"CAOILD","x":6,"y":14})),
            "partial" => v["units"][0]["cargo"] = 15.into(),
            _ => v["production"][0]["progress"] = 2.into(),
        }
        let mut s = Trial::default();
        assert!(s.step(&mut v, 16).0.is_empty(), "{test}");
        assert!(s.r.lock.is_none(), "{test}");
    }
}
#[test]
fn unsubmitted_retries_use_brand_new_offers_but_unconfirmed_sales_back_off() {
    let mut s = Trial::default();
    let mut v = data();
    v["production"][0]["type"] = "GAREFN".into();
    v["maxOrdersPerStep"] = 0.into();
    assert!(s.step(&mut v, 16).0.is_empty());
    assert!(s.r.awaiting.is_none());
    v["maxOrdersPerStep"] = 2.into();
    v["actions"][2]["id"] = "sell_2".into();
    assert_eq!(s.step(&mut v, 32).0, ["sell_2"]);
    let (o, a) = s.step(&mut v, 320);
    assert!(o.is_empty() && a.events.contains(&"recovery_no_effect"));
    assert!(s.step(&mut v, 336).0.is_empty());
    assert_eq!(s.step(&mut v, 576).0, ["sell_2"]);
}
#[test]
fn ready_refund_suffices_and_a_nonmatching_miner_never_gets_enter() {
    let mut s = Trial::default();
    let mut v = data();
    v["production"][0]["state"] = "ready".into();
    v["production"][0]["progress"] = 100.into();
    assert_eq!(s.step(&mut v, 16).0, ["stop"]);
    v["production"] = json!([]);
    v["economy"]["credits"] = 2000.into();
    v["actions"][0] = json!({"kind":"produce","id":"ok","category":"building","type":"GAREFN"});
    assert!(s.step(&mut v, 32).0.is_empty());
    assert!(s.step(&mut v, 64).0.is_empty());
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"r","x":10,"y":5,"type":"GAREFN","health":100}));
    s.step(&mut v, 80);
    v["units"][0]["type"] = "HARV".into();
    assert!(s.step(&mut v, 160).0.is_empty());
}

#[test]
fn a_remote_full_hauler_can_reserve_the_berth_even_if_the_entrance_is_empty() {
    for other in [None, Some(1), Some(20), Some(0)] {
        let mut s = Trial::default();
        let mut v = data();
        s.step(&mut v, 16);
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"r","x":10,"y":5,"category":"building","type":"GAREFN","health":100}),
        );
        v["units"].as_array_mut().unwrap().push(
            json!({"id":"remote","x":35,"y":35,"category":"vehicle","type":"CMIN","cargo":other}),
        );
        s.step(&mut v, 32);
        let (orders, _) = s.step(&mut v, 112);
        assert_eq!(orders.len(), usize::from(other == Some(0)), "{other:?}");
        assert!(s.step(&mut v, 128).0.is_empty());
        assert!(s.step(&mut v, 688).0.is_empty());
    }
}

#[test]
fn losing_a_competitor_or_seeing_its_cargo_empty_does_not_prove_release() {
    for second in ["empty", "gone", "replaced"] {
        let mut s = Trial::default();
        let mut v = data();
        s.step(&mut v, 16);
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"r","x":10,"y":5,"category":"building","type":"GAREFN","health":100}),
        );
        v["units"].as_array_mut().unwrap().push(json!({"id":"second","x":31,"y":8,"type":"CMIN","category":"vehicle","cargo":if second=="replaced"{0}else{4}}));
        for n in (32..112).step_by(16) {
            assert!(s.step(&mut v, n).0.is_empty());
        }
        match second {
            "gone" => {
                v["units"].as_array_mut().unwrap().pop();
            }
            "empty" => v["units"][1]["cargo"] = 0.into(),
            _ => v["units"][1]["x"] = 71.into(),
        }
        assert!(s.step(&mut v, 112).0.is_empty(), "{second}");
        assert!(s.step(&mut v, 128).0.is_empty(), "{second}");
    }
}
