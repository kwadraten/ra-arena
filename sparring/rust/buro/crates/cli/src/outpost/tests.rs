use super::*;
use crate::{
    geography::Geography,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

const BASE: Cell = Cell(2, 7);
struct WorldTest {
    book: Book,
    map: Geography,
    ids: Registry,
    outpost: Outpost,
}
impl WorldTest {
    fn new(change: &str) -> Self {
        let book = compile(&format!(
            "[BuildingTypes]\n3=NACNST\n4=NAREFN\n[NACNST]\nConstructionYard=yes\n[NAREFN]\nDockUnload=yes\nNumberOfDocks=1\nFreeUnit=HARV\nStrength=1000\nPower=-50\nCost=2000\n[HARV]\nCrusher=yes\nHarvester=yes\nDock=NAREFN\nStrength=1000\nSpeed=4\nStorage=40\n[InfantryTypes]\n3=E1\n4=GGI\n5=ENGINEER\n[E1]\nStrength=125\nCrushable=yes\n[GGI]\nCrushable=yes\nDeployedCrushable=no\n[ENGINEER]\nCrushable=yes\nEngineer=yes\n{change}"
        ));
        Self {
            book,
            map: Default::default(),
            ids: Default::default(),
            outpost: Default::default(),
        }
    }
    fn run(&mut self, v: &Value, here: Option<Cell>) -> (Vec<String>, Activity) {
        let w = World::read(v).unwrap();
        self.map.update(&w);
        let ids = self.ids.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let t = Turn {
            w: &w,
            map: &self.map,
            ids: &ids,
            book: &self.book,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let mut out = vec![];
        self.outpost.step(&t, here, &mut a, &mut out);
        for &o in &w.offers {
            if o["kind"] == "place" {
                out.push((250, Intent::Offered(o)))
            }
        }
        let orders = crate::execute::resolve(&w, out);
        self.outpost.accept(&t, here, &orders, &mut a);
        (orders, a)
    }
    fn start(&mut self) {
        assert_eq!(self.run(&scene(0), Some(BASE)).0, ["place"]);
    }
}
fn scene(t: u32) -> Value {
    let mut v = json!({"tick":t,"frame":16*t,"rally":[8,7],"units":[],"buildings":[{"id":"base","category":"building","type":"NACNST","x":2,"y":7}],"actions":[{"id":"place","kind":"place","category":"building","type":"NAREFN","x":6,"y":7}],"production":[],"terrain":[{"kind":5,"x":12,"y":7}],"enemies":[],"neutralBuildings":[],"maxOrdersPerStep":4,"exploredTerrain":[{"x":1,"y":7,"cells":"ggggggggggggggggggggg"}],"economy":{"credits":4500,"powerOutput":200,"powerDrain":30}});
    if t > 0 {
        v["buildings"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"ref","category":"building","type":"NAREFN","x":6,"y":7}));
        v["units"] = json!([{"id":"harv","category":"vehicle","type":"HARV","x":8,"y":7,"cargo":0,"health":100,"capabilities":["move_target"]}]);
        v["enemies"] =
            json!([{"id":"en","type":"E1","category":"infantry","health":100,"x":10,"y":7}]);
        v["actions"] = json!([{"id":"dig","unit":"harv","kind":"harvest","x":12,"y":7}]);
    }
    v
}
#[test]
fn submitted_placement_then_new_track_then_move_and_return_do_not_imply_a_kill() {
    let mut s = WorldTest::new("");
    s.start();
    let (o, a) = s.run(&scene(1), Some(BASE));
    assert!(a.events.contains(&"outpost_new_miner"), "{:?}", a.events);
    assert_eq!(o, ["r:1:move_target:harv:en"]);
    assert!(a.events.contains(&"outpost_cross_sent"));
    let mut v = scene(2);
    v["units"][0]["id"] = json!("m2");
    v["units"][0]["x"] = json!(9);
    v["enemies"][0]["id"] = json!("en2");
    let (o, a) = s.run(&v, Some(BASE));
    assert!(o.is_empty());
    assert_eq!(a.occupied.len(), 1);
    let mut v = scene(3);
    v["units"][0]["x"] = json!(10);
    v["enemies"] = json!([]);
    let (o, a) = s.run(&v, Some(BASE));
    assert!(a.events.contains(&"outpost_cross_cell"));
    assert_eq!(a.verified, 0);
    assert_eq!(o, ["dig"]);
    assert!(s.outpost.guard.is_none());
}
#[test]
fn no_order_on_ambiguous_ownership_cargo_engineers_armor_or_missing_sight() {
    for change in 0..11 {
        let mut s = WorldTest::new(match change {
            0 => "[HARV]\nCrusher=no",
            1 => "[NAREFN]\nFreeUnit=DRON",
            2 => "[E1]\nCrushable=no",
            3 => "[E1]\nPrimary=Gun\n[Gun]\nDamage=5000",
            _ => "",
        });
        s.start();
        let mut v = scene(1);
        match change {
            4 => v["units"][0]["cargo"] = json!(3),
            5 => {
                let twin = v["units"][0].clone();
                v["units"].as_array_mut().unwrap().push(twin);
                v["units"][1]["id"] = json!("twin")
            }
            6 => v["enemies"][0]["type"] = json!("GGI"),
            7 => v["enemies"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"e","type":"ENGINEER","category":"infantry","x":13,"y":7})),
            8 => v["exploredTerrain"] = json!([]),
            9 => v["units"][0]["capabilities"] = json!([]),
            10 => v["units"][0]["health"] = json!(40),
            _ => {}
        }
        let (o, a) = s.run(&v, Some(BASE));
        assert!(o.is_empty(), "{change} {o:?}");
        assert!(a.occupied.is_empty());
    }
}
#[test]
fn elections_dropped_at_zero_budget_cannot_confirm_a_placement_or_crossing() {
    for drop_at in [0, 1] {
        let mut s = WorldTest::new("");
        for i in [0, 1] {
            let mut v = scene(i);
            if i == drop_at {
                v["maxOrdersPerStep"] = json!(0);
            }
            let (_, a) = s.run(&v, Some(BASE));
            assert!(!a.events.contains(&"outpost_cross_sent"));
        }
        let (o, _) = s.run(&scene(2), Some(BASE));
        assert_eq!(o.is_empty(), drop_at == 0);
    }
}
#[test]
fn a_returning_miner_or_stale_structure_never_counts_as_a_free_unit() {
    for case in 0..4 {
        let mut s = WorldTest::new("");
        let mut v = scene(0);
        if case == 0 {
            v["units"] = scene(1)["units"].clone()
        }
        s.run(&v, Some(BASE));
        let here = if case == 1 { None } else { Some(BASE) };
        let t = if case == 2 { 10 } else { 1 };
        let mut v = scene(t);
        if case == 3 {
            v["buildings"][1]["x"] = json!(7)
        }
        let (o, a) = s.run(&v, here);
        assert!(o.is_empty());
        assert!(!a.events.contains(&"outpost_new_miner"));
    }
}

#[test]
fn forward_cannon_needs_a_powered_offer_and_a_target_outside_the_blind_spot() {
    let book = compile(
        "[BuildingTypes]\n4=GACNST\n5=GAREFN\n6=GTGCAN\n7=NAWEAP\n[GACNST]\nConstructionYard=yes\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[GTGCAN]\nCost=2000\nPower=-100\nPowered=yes\nPrimary=Gun\n[Gun]\nRange=15\nMinimumRange=3\n[NAWEAP]\nFactory=UnitType\nArmor=heavy\nStrength=1000\nCost=2000",
    );
    let map = Geography::default();
    for (name, power, credits, enemy, offer, expect) in [
        ("siege", 300, 5000, 52, true, true),
        ("blackout", 100, 5000, 52, true, false),
        ("no production", 300, 5000, 52, false, false),
        ("no funds", 300, 1800, 52, true, false),
        ("out of reach", 300, 5000, 80, true, false),
        ("recovered", 300, 5000, 52, true, true),
    ] {
        let mut v = scene(0);
        v["buildings"] = json!([{"id":"base","type":"GACNST","category":"building","x":2,"y":7},{"id":"ref","type":"GAREFN","category":"building","x":39,"y":7}]);
        v["economy"] = json!({"credits":credits,"powerOutput":power,"powerDrain":50});
        v["enemies"] = json!([{"id":"enemy","type":"NAWEAP","category":"building","x":enemy,"y":7,"owner":"P2","health":100}]);
        v["actions"] = if offer {
            json!([{"id":"buy","type":"GTGCAN","category":"defense","kind":"produce"}])
        } else {
            json!([])
        };
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let result = battery::plan(&t, &Investment::default(), &Activity::default(), credits);
        assert_eq!(result.order, expect.then_some((241, "GTGCAN")), "{name}");
        let mut v = v.clone();
        v["actions"] = json!([{"id":"blind","type":"GTGCAN","category":"defense","kind":"place","x":51,"y":7},
          {"id":"forward","type":"GTGCAN","category":"defense","kind":"place","x":45,"y":7},
          {"id":"home","type":"GTGCAN","category":"defense","kind":"place","x":6,"y":7}]);
        let w = World::read(&v).unwrap();
        let t = Turn { w: &w, ..t };
        let placed = battery::plan(&t, &Investment::default(), &Activity::default(), credits);
        assert_eq!(
            placed.place.map(|o| text(o, "id")),
            (enemy == 52 && power == 300).then_some("forward"),
            "{name}"
        );
    }
}

#[test]
fn advance_cannon_beyond_a_covered_crossing_only_from_a_true_build_anchor() {
    let book = compile(
        "[BuildingTypes]\n4=GACNST\n5=GAREFN\n6=GTGCAN\n7=YAREFN\n[GACNST]\nConstructionYard=yes\n[GAREFN]\nDockUnload=yes\nNumberOfDocks=1\n[GTGCAN]\nCost=2000\nPower=-100\nPowered=yes\nPrimary=Gun\nBaseNormal=no\n[Gun]\nRange=15\nMinimumRange=3\n[YAREFN]\nBaseNormal=yes",
    );
    let map = Geography::default();
    for (anchor, direction, expected) in [
        ("GAREFN", 30, true),
        ("YAREFN", 30, false),
        ("GAREFN", -30, false),
    ] {
        let mut v = scene(0);
        v["buildings"] = json!([{"id":"base","type":"GACNST","category":"building","x":2,"y":7},
            {"id":"ref","type":anchor,"category":"building","x":27,"y":7},
            {"id":"gun","type":"GTGCAN","category":"building","x":20,"y":7}]);
        v["economy"] = json!({"credits":5000,"powerOutput":450,"powerDrain":150});
        v["enemies"] = json!([]);
        v["actions"] = json!([{"id":"overlap","type":"GTGCAN","category":"defense","kind":"place","x":19,"y":7},
            {"id":"advance","type":"GTGCAN","category":"defense","kind":"place","x":33,"y":7}]);
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &book);
        let mut intel = Intel::read(&w, &book, Default::default());
        let picture = std::rc::Rc::make_mut(&mut intel.directive.position);
        let f = Cell(29, 8);
        picture.ratings.insert(
            f,
            crate::territory::Site {
                rating: Default::default(),
                access: Default::default(),
                next: 1,
                home_distance: 265,
                direction,
                crossing: Some(Cell(32, 7)),
            },
        );
        picture.forward_arc.push((f, Cell(42, 7)));
        let t = Turn {
            w: &w,
            map: &map,
            book: &book,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let choice = battery::plan(&t, &Default::default(), &Default::default(), 5000);
        assert_eq!(
            choice.place.map(|v| text(v, "id")),
            expected.then_some("advance"),
            "{anchor} {direction}"
        );
    }
}
