use super::*;
use crate::{
    execute::resolve,
    geography::Geography,
    investment::Investment,
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

fn rules() -> Book {
    compile(
        r#"
[General]
SpyMoneyStealPercent=.5
PrerequisiteTech=NATECH
[MultiplayerDialogSettings]
MultiEngineer=no
[InfantryTypes]
1=ENGINEER
2=E2
3=SENGINEER
4=SPY
5=DOG
[SPY]
Agent=yes
Infiltrate=yes
Strength=100
Speed=4
Cost=1000
Size=1
[DOG]
Strength=100
DetectDisguise=yes
Speed=8
Cost=200
[ENGINEER]
Engineer=yes
Cost=500
Speed=4
Size=1
Strength=75
[SENGINEER]
Engineer=yes
Cost=500
Speed=4
Size=1
Strength=75
[E2]
Strength=120
Speed=4
Primary=Gun
[Gun]
Damage=16
Range=6
ROF=12
Warhead=Bullet
[Bullet]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
[VehicleTypes]
1=FV
2=HTK
3=BFRT
[BFRT]
Crusher=yes
OmniCrusher=yes
OmniCrushResistant=yes
Passengers=5
SizeLimit=2
OpenTopped=yes
Speed=4
Cost=2000
Strength=600
[FV]
Gunner=yes
Primary=Gun
Cost=600
Strength=160
Speed=10
Passengers=1
SizeLimit=1
[HTK]
Primary=Gun
Cost=500
Strength=200
Speed=10
Passengers=5
SizeLimit=2
[BuildingTypes]
1=GACNST
2=NAHAND
3=GAWEAP
4=NAWEAP
5=NATECH
6=NAREFN
7=CAOILD
[CAOILD]
Capturable=yes
ProduceCashAmount=12
Strength=500
[NAREFN]
Spyable=yes
Storage=200
Strength=1000
DockUnload=yes
NumberOfDocks=1
[NATECH]
Strength=500
Spyable=yes
[GACNST]
ConstructionYard=yes
Strength=1000
[NAHAND]
Spyable=yes
Capturable=yes
Strength=500
Cost=500
Factory=InfantryType
[GAWEAP]
Strength=1000
Factory=UnitType
[NAWEAP]
Spyable=yes
Capturable=yes
Cost=2000
Strength=1000
Factory=UnitType
"#,
    )
}

fn base(human: bool, car: &str, man: &str) -> Value {
    json!({"tick":1125,"frame":18000,"rally":[10,10],"maxOrdersPerStep":16,
    "players":[{"name":"us","own":true,"country":"Americans"},{"name":"enemy","country":"Arabs","own":false,"human":human}],
    "allies":[],"neutralBuildings":[],"terrain":[],"exploredTerrain":[],"production":[],
    "buildings":[{"id":"y","type":"GACNST","x":10,"y":10,"health":100,"category":"building"},
    {"id":"b","type":"NAHAND","x":14,"y":14,"health":100,"category":"building"},
    {"id":"w","type":"GAWEAP","x":8,"y":13,"health":100,"category":"building"}],
    "units":[{"id":"car","type":car,"category":"vehicle","health":100,"x":14,"y":18,"capabilities":["march"],"occupants":0,"passengers":[],"capacity":if car=="FV"{1}else{5}}],
    "enemies":[{"id":"front","type":"NAHAND","category":"building","owner":"enemy","x":70,"y":19,"health":100}],
    "economy":{"credits":1800,"powerOutput":300,"powerDrain":120},
    "actions":[{"kind":"produce","category":"infantry","type":man,"id":"hire"}]})
}
fn rider(v: &mut Value, man: &str) {
    v["units"].as_array_mut().unwrap().push(json!({"type":man,"id":"rider","x":14,"y":16,"category":"infantry","health":100,"capabilities":["march"]}));
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"kind":"board","id":"embark","unit":"rider","target":"car"}));
}

#[derive(Default)]
struct Scene {
    group: Raiders,
    spies: crate::infiltration::CellTeam,
    hire: Vec<(u8, String)>,
    registry: Registry,
    map: Geography,
    market: Investment,
    claimed: bool,
    booked: Option<usize>,
    drop_order: bool,
}
impl Scene {
    fn funded() -> Self {
        let mut scene = Self::default();
        scene.market.active = 2;
        scene
    }
    fn run(&mut self, book: &Book, v: &Value) -> (Brief, Vec<String>, Activity) {
        let w = World::read(v).unwrap();
        self.map.atlas.opposite = Some(Cell(70, 20));
        self.map.update(&w);
        let ids = self.registry.advance(&w, book);
        let intel = Intel::read(&w, book, Default::default());
        let mut t = Turn {
            w: &w,
            book,
            ids: &ids,
            map: &self.map,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        if self.claimed {
            a.occupied.insert(ids.id(w.units[0]));
        }
        t.policy.gains = self.spies.assess(&t, &[], &mut a);
        let booked = self
            .booked
            .map(|index| ids.id(w.units[index]))
            .into_iter()
            .collect();
        t.policy.raid = self.group.assess(&t, &a, &self.market, &booked);
        let mut out = vec![];
        self.group.plan(&t, &Network::default(), &mut a, &mut out);
        self.hire = if a.raid_rest || self.spies.resting(&t) {
            vec![]
        } else {
            crate::infiltration::needs(&t)
        };
        self.spies.plan(&t, &mut a, &mut out);
        let mut orders = resolve(&w, out);
        if self.drop_order {
            orders.clear();
        }
        self.group.submitted(
            &t,
            &orders,
            &crate::execute::dispatched(&t, &orders),
            &mut a,
        );
        self.spies
            .submitted(&t, &orders, &crate::execute::dispatched(&t, &orders));
        (t.policy.raid, orders, a)
    }
}

#[test]
fn a_fortress_is_never_held_as_a_taxi_even_when_it_is_the_nearest_empty_seat() {
    let b = rules();
    for passenger in ["SPY", "ENGINEER"] {
        let mut v = base(true, "BFRT", passenger);
        rider(&mut v, passenger);
        v["economy"]["credits"] = json!(3500);
        let mut s = Scene::funded();
        let (p, o, a) = s.run(&b, &v);
        assert!(
            s.group.jobs.is_empty() && o.is_empty() && a.occupied.is_empty(),
            "{p:?} {o:?}"
        );
        v["units"].as_array_mut().unwrap().push(json!({"id":"fast","type":"FV","category":"vehicle","health":100,"x":18,"y":16,"capabilities":["march"],"occupants":0,"passengers":[],"capacity":1}));
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"take-fast","kind":"board","unit":"rider","target":"fast"}));
        let (_, o, a) = s.run(&b, &v);
        assert_eq!(o, ["take-fast"], "{passenger} {:?}", a.events);
        assert_eq!(a.occupied.len(), 2);
    }
}

#[test]
fn one_spy_for_a_legal_delivery_no_purchase_during_a_raid_or_queue() {
    let b = rules();
    for car in ["FV", "HTK"] {
        for human in [true, false] {
            let mut s = Scene::funded();
            let mut v = base(human, car, "SPY");
            v["economy"]["credits"] = json!(3000);
            v["enemies"][0]["type"] = json!("NATECH");
            let (p, _, _) = s.run(&b, &v);
            assert_eq!(p.spy, Some(Cell(70, 19)), "{car} {human} {p:?}");
            assert_eq!(s.hire, [(236, "SPY".to_string())]);
            assert_eq!(p.wants, (false, false));
            for case in ["low", "queued", "occupied", "detector", "home", "recover"] {
                v["economy"]["credits"] = json!(if case == "low" { 1899 } else { 3000 });
                v["production"] = if case == "queued" {
                    json!([{"type":"SPY","category":"infantry"}])
                } else {
                    json!([])
                };
                s.claimed = case == "occupied";
                s.market.raids.contact = case == "home";
                v["enemies"].as_array_mut().unwrap().truncate(1);
                if case == "detector" {
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"det","type":"DOG","category":"infantry","x":70,"y":20,"owner":"enemy","health":100}));
                }
                s.run(&b, &v);
                assert_eq!(
                    !s.hire.is_empty(),
                    case == "recover",
                    "{car} {human} {case}"
                );
            }
        }
    }
}

#[test]
fn a_spy_takes_the_vacant_car_retargets_around_a_dog_then_uses_a_fresh_entry() {
    let b = rules();
    for car in ["FV", "HTK"] {
        let mut s = Scene::funded();
        let mut v = base(true, car, "SPY");
        rider(&mut v, "SPY");
        v["enemies"][0]["type"] = json!("NATECH");
        v["units"][0]["capabilities"] = json!(["march", "stop"]);
        v["economy"]["credits"] = json!(3000);
        s.drop_order = true;
        let (_, o, a) = s.run(&b, &v);
        assert!(
            a.events.contains(&"raid_spy_pair") && o.is_empty(),
            "{car} {:?}",
            a.events
        );
        assert!(!a.events.contains(&"relay_board_sent"));
        s.drop_order = false;
        v["frame"] = json!(18016);
        v["tick"] = json!(1126);
        assert_eq!(s.run(&b, &v).1, ["embark"], "{car}");
        v["units"].as_array_mut().unwrap().truncate(1);
        v["units"][0]["passengers"] = json!(["rider"]);
        v["units"][0]["occupants"] = json!(1);
        v["actions"][1] = json!({"kind":"unload","unit":"car","id":"out"});
        let mut drop = None;
        for i in 2..=27 {
            let x = 14 + 2 * (i - 2);
            v["frame"] = json!(18000 + i * 16);
            v["tick"] = json!(1125 + i);
            v["units"][0]["x"] = json!(x);
            if i == 4 {
                v["enemies"].as_array_mut().unwrap().extend([
                    json!({"id":"dog","type":"DOG","category":"infantry","x":71,"y":19,"owner":"enemy","health":100}),
                    json!({"id":"money","type":"NAREFN","category":"building","x":59,"y":18,"owner":"enemy","health":100})]);
            }
            let (_, o, a) = s.run(&b, &v);
            assert!(s.hire.is_empty() && a.raid_rest, "{car} {i} {:?}", a.events);
            if i == 2 {
                assert!(
                    o.iter().any(|q| q.contains(":march:car:")),
                    "{o:?} {:?}",
                    a.events
                );
            }
            if i == 4 {
                assert!(a.events.contains(&"raid_retarget"), "{:?}", a.events);
            }
            if o.iter().any(|k| k == "out") {
                assert!((x - 59_i32).abs() <= 2);
                drop = Some(i);
                break;
            }
        }
        let i = drop.expect("no fresh safe unload") + 1;
        v["units"][0]["occupants"] = json!(0);
        v["units"][0]["passengers"] = json!([]);
        v["units"].as_array_mut().unwrap().push(
            json!({"id":"rider","type":"SPY","x":58,"y":19,"category":"infantry","health":100}),
        );
        v["frame"] = json!(18000 + i * 16);
        v["tick"] = json!(1125 + i);
        v["actions"][1] = json!({"kind":"infiltrate","unit":"rider","id":"enter","target":"money"});
        let (_, o, a) = s.run(&b, &v);
        assert_eq!(o, ["enter"], "{car} {:?}", a.events);
        assert!(
            !a.events.contains(&"cell_entry_unconfirmed") && a.events.contains(&"raid_spy_drop")
        );
    }
}

#[test]
fn a_fresh_uncovered_factory_funds_one_rider_independent_of_the_controller() {
    let mut b = rules();
    for (car, man) in [("FV", "ENGINEER"), ("HTK", "SENGINEER")] {
        for human in [false, true] {
            let mut v = base(human, car, man);
            for case in ["normal", "low cash", "pending", "closed", "restored"] {
                v["economy"]["credits"] = json!(if case == "low cash" { 850 } else { 1800 });
                v["production"] = if case == "pending" {
                    json!([{"type":man,"category":"infantry","state":"building"}])
                } else {
                    json!([])
                };
                b.engineer_ceiling = if case == "closed" { 20 } else { 100 };
                v["enemies"][0]["type"] = json!("NAWEAP");
                let (plan, orders, _) = Scene::funded().run(&b, &v);
                assert_eq!(
                    plan.wants,
                    (matches!(case, "normal" | "restored"), false),
                    "{case} {car} {human} {plan:?}"
                );
                assert!(orders.is_empty(), "a purchase is not a boarding");
            }
        }
    }
}

#[test]
fn fresh_guards_and_prior_claims_close_the_window_until_they_leave() {
    let b = rules();
    let mut v = base(true, "FV", "ENGINEER");
    rider(&mut v, "ENGINEER");
    let mut s = Scene::funded();
    v["enemies"].as_array_mut().unwrap().push(json!({"id":"guard","type":"E2","x":72,"y":19,"health":100,"category":"infantry","owner":"enemy"}));
    assert!(s.run(&b, &v).1.is_empty());
    v["enemies"].as_array_mut().unwrap().pop();
    s.claimed = true;
    assert!(s.run(&b, &v).1.is_empty());
    s.claimed = false;
    s.market.raids.contact = true;
    assert!(s.run(&b, &v).1.is_empty());
    s.market.raids.contact = false;
    s.drop_order = true;
    let (_, orders, a) = s.run(&b, &v);
    assert!(orders.is_empty() && a.events.contains(&"raid_pair"));
    assert!(!a.events.contains(&"relay_board_sent"));
    s.drop_order = false;
    v["frame"] = json!(18016);
    v["tick"] = json!(1126);
    let (_, orders, a) = s.run(&b, &v);
    assert_eq!(orders, ["embark"], "{:?}", a.events);
    assert!(a.events.contains(&"relay_board_sent"));
    v["frame"] = json!(18112);
    v["tick"] = json!(1132);
    s.market.active = 0;
    assert!(s.run(&b, &v).1.is_empty());
    assert!(s.group.jobs.is_empty());
}

#[test]
fn a_full_party_and_one_on_its_way_need_nothing() {
    assert_eq!(lacks(5, 0, 0, 0), (true, true));
    assert_eq!(lacks(5, 5, 1, 0), (false, true));
    assert_eq!(lacks(5, 5, 5, 0), (false, false));
    assert_eq!(lacks(5, 0, 0, 2), (false, false), "the cars come back");
    assert_eq!(lacks(0, 0, 0, 0), (false, false), "nothing left to take");
}

fn goal(x: i32, kind: Kind, id: &str) -> Goal<'_> {
    Goal {
        at: Cell(x, 0),
        shape: (3, 3),
        kind,
        id,
    }
}

#[test]
fn each_car_gets_its_own_house_and_the_yard_never_waits() {
    let goals = [
        goal(10, Kind::Power, "p"),
        goal(20, Kind::Factory, "f"),
        goal(30, Kind::ConYard, "y"),
    ];
    let names = |from: &[Cell]| -> Vec<&str> {
        (assign(from, &goals).into_iter())
            .map(|g| g.map_or("none", |g| g.id))
            .collect()
    };
    assert_eq!(names(&[Cell(0, 0)]), ["y"]);
    assert_eq!(names(&[Cell(0, 0), Cell(9, 0)]), ["f", "y"]);
    let four = [Cell(0, 0), Cell(1, 0), Cell(2, 0), Cell(3, 0)];
    assert_eq!(names(&four), ["y", "p", "f", "y"], "the last one helps");
    assert!(assign(&four, &[]).iter().all(Option::is_none));
}

#[test]
fn a_man_on_foot_takes_the_closest_door_and_leaves_no_house_to_two() {
    // The first man is closer to both houses, the second one only to the last.
    assert_eq!(pair(&[vec![2, 5], vec![9, 6]]), [Some(0), Some(1)]);
    assert_eq!(pair(&[vec![4, 5], vec![1, 6]]), [Some(1), Some(0)]);
    assert_eq!(pair(&[vec![4], vec![1]]), [None, Some(0)], "one house");
    assert_eq!(pair(&[vec![], vec![]]), [None, None]);
}

fn district(man: &str) -> Value {
    let mut v = base(true, "FV", man);
    rider(&mut v, man);
    v["buildings"][0]["y"] = json!(62);
    v["buildings"][1]["x"] = json!(20);
    v["units"][0]["x"] = json!(8);
    v["units"][0]["y"] = json!(16);
    v["units"][1]["x"] = json!(22);
    for u in v["units"].as_array_mut().unwrap() {
        u["mission"] = json!("Guard");
        u["moving"] = json!(false);
    }
    let kind = if man == "SPY" {
        v["enemies"][0]["type"] = json!("NATECH");
        v["enemies"].as_array_mut().unwrap().push(json!({
            "id":"sample","type":"E2","category":"infantry","owner":"enemy","x":54,"y":42,"health":100
        }));
        v["actions"].as_array_mut().unwrap().push(json!({
            "kind":"disguise","id":"mask","unit":"rider","target":"sample"
        }));
        "infiltrate"
    } else {
        "capture"
    };
    v["actions"].as_array_mut().unwrap().push(json!({
        "kind":kind,"id":"door","unit":"rider","target":"front"
    }));
    v
}

#[test]
fn district_pickup_uses_a_live_pair_after_the_yard_moves() {
    let book = rules();
    for (role, event) in [("ENGINEER", "raid_pair"), ("SPY", "raid_spy_pair")] {
        let v = district(role);
        let (brief, orders, a) = Scene::funded().run(&book, &v);
        assert_eq!(orders, ["embark"], "{role} {brief:?} {:?}", a.events);
        assert!(a.events.contains(&event) && a.events.contains(&"relay_board_sent"));
        assert_eq!((brief.crew, brief.wants), (1, (false, false)));
    }
    let mut v = district("SPY");
    v["actions"].as_array_mut().unwrap().remove(1);
    v["units"][1]["capabilities"] = json!(["march", "board"]);
    assert_eq!(Scene::funded().run(&book, &v).1, ["r:1125:board:rider:car"]);
}

#[test]
fn district_pickup_requires_local_idle_units_and_a_safe_entry() {
    let book = rules();
    for case in [
        "far", "camp", "factory", "moving", "loaded", "claimed", "car", "rider", "mask", "board",
        "entry", "dog", "contact", "income",
    ] {
        let mut s = Scene::funded();
        let mut v = district("SPY");
        match case {
            "far" => v["units"][1]["x"] = json!(23),
            "camp" => v["buildings"][1]["x"] = json!(40),
            "factory" => v["buildings"][2]["x"] = json!(40),
            "moving" => v["units"][0]["moving"] = json!(true),
            "loaded" => {
                v["units"][0]["occupants"] = json!(1);
                v["units"][0]["passengers"] = json!(["other"]);
            }
            "claimed" => s.claimed = true,
            "car" => s.booked = Some(0),
            "rider" => s.booked = Some(1),
            "mask" => v["actions"][2]["target"] = json!("stale"),
            "board" => v["actions"][1]["target"] = json!("stale"),
            "entry" => v["actions"][3]["target"] = json!("stale"),
            "dog" => v["enemies"].as_array_mut().unwrap().push(json!({
                "id":"guard","type":"DOG","category":"infantry","owner":"enemy","x":71,"y":19,"health":100
            })),
            "contact" => s.market.raids.contact = true,
            _ => s.market.active = 0,
        }
        let (plan, orders, a) = s.run(&book, &v);
        assert!(
            plan.pickup.is_none() && s.group.jobs.is_empty() && orders.is_empty(),
            "{case} {plan:?} {orders:?} {:?}",
            a.events
        );
    }
}

#[test]
fn district_pickup_rechecks_repairs_and_oil_before_taking_an_engineer() {
    let book = rules();
    for case in ["repair", "oil", "prior"] {
        let mut s = Scene::funded();
        let mut v = district("ENGINEER");
        match case {
            "repair" => {
                v["buildings"][1]["health"] = json!(70);
                v["actions"].as_array_mut().unwrap().push(json!({
                    "kind":"engineer_repair","id":"repair","unit":"rider","target":"b"
                }));
            }
            "oil" => {
                v["neutralBuildings"] = json!([{
                    "id":"well","type":"CAOILD","category":"building","x":25,"y":16,"health":100
                }])
            }
            _ => s.booked = Some(1),
        }
        let (p, _, _) = s.run(&book, &v);
        assert!(
            p.pickup.is_none() && s.group.jobs.is_empty(),
            "{case} {p:?}"
        );
        let mut fresh = district("ENGINEER");
        fresh["frame"] = json!(18016);
        fresh["tick"] = json!(1126);
        fresh["actions"][1]["id"] = json!("new");
        s.booked = None;
        assert_eq!(s.run(&book, &fresh).1, ["new"], "{case}");
    }
}
