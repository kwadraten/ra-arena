use super::*;
use crate::{
    execute::resolve, geography::Geography, rules::tests::compile, strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

struct Scene {
    book: Book,
    reg: Registry,
    ride: Option<Ride>,
}

fn view(i: u32, guest: &str, guard: &str, cargo: &[&str]) -> Value {
    let x = if i < 3 { 6 } else { 9 };
    let mut v = json!({
        "tick":i,"frame":320+i*16,"rally":[13,10],"maxOrdersPerStep":4,
        "neutralBuildings":[],"terrain":[],"production":[],"buildings":[],
        "units":[{"type":"HTK","category":"vehicle","id":"van","x":x,"y":10,"health":100,
                  "passengers":cargo,"occupants":cargo.len(),"capacity":5}],
        "enemies":[{"id":"base","type":"NACNST","category":"building","x":13,"y":10,"owner":"red","health":100}],
        "actions":[{"kind":"move","unit":"van","id":"drive","x":12,"y":10}]
    });
    if cargo.contains(&"guest") && guest == "DRON" {
        v["units"][0]["passengerSizeUsed"] = json!(cargo.len() + 1);
    }
    if !cargo.contains(&"eng") {
        add(
            &mut v,
            "units",
            json!({"type":"ENGINEER","category":"infantry","id":"eng","x":x+1,"y":10,"health":100}),
        );
        add(
            &mut v,
            "actions",
            json!({"kind":"board","unit":"eng","target":"van","id":"board-eng"}),
        );
    }
    if !cargo.contains(&"guest") {
        add(
            &mut v,
            "units",
            json!({"type":guest,"category":if guest=="DRON" {"vehicle"} else {"infantry"},
            "id":"guest","x":x,"y":11,"health":100}),
        );
        add(
            &mut v,
            "actions",
            json!({"kind":"board","unit":"guest","target":"van","id":"board-guest"}),
        );
        add(
            &mut v,
            "actions",
            json!({"kind":"attack","unit":"guest","target":"guard","id":"screen"}),
        );
    }
    if !cargo.is_empty() {
        add(
            &mut v,
            "actions",
            json!({"kind":"unload","unit":"van","id":"unload"}),
        );
    }
    if !guard.is_empty() {
        let category = match guard {
            "APOC" => "vehicle",
            "NAPOWR" => "building",
            _ => "infantry",
        };
        add(
            &mut v,
            "enemies",
            json!({"id":"guard","type":guard,"category":category,"x":12,"y":11,"owner":"red","health":100}),
        );
    }
    v
}
fn add(v: &mut Value, key: &str, item: Value) {
    v[key].as_array_mut().unwrap().push(item);
}
impl Scene {
    fn new() -> Self {
        Self::with_vehicle("HTK")
    }
    fn with_vehicle(code: &str) -> Self {
        let book = compile(
            r#"
[General]
SpyPowerBlackout=1000
[VehicleTypes]
4=HTK
[InfantryTypes]
3=DOG
4=ENGINEER
5=SPY
[BuildingTypes]
3=NACNST
4=NAPOWR
[NAPOWR]
Spyable=yes
Power=150
[NACNST]
ConstructionYard=yes
Capturable=yes
[ENGINEER]
Engineer=yes
Size=1
Speed=4
[DOG]
Primary=Gun
Speed=8
Size=1
DetectDisguise=yes
[DRON]
Speed=10
Size=2
[SPY]
Agent=yes
Infiltrate=yes
Speed=4
Size=1
[HTK]
Speed=8
Passengers=5
SizeLimit=2
"#,
        );
        let mut s = Self {
            book,
            reg: Default::default(),
            ride: None,
        };
        let mut opening = view(0, "DOG", "", &[]);
        opening["units"][0]["type"] = json!(code);
        assert_eq!(s.step(opening, false).0, ["board-eng"]);
        s
    }
    fn step(&mut self, v: Value, busy: bool) -> (Vec<String>, Option<String>, Activity) {
        let w = World::read(&v).unwrap();
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let t = Turn {
            w: &w,
            book: &self.book,
            ids: &ids,
            intel: &intel,
            map: &Geography::default(),
            policy: Default::default(),
        };
        let ride = self.ride.get_or_insert_with(|| {
            Ride::new(
                &t,
                ids.id(w.units[0]),
                ids.id(w.units[1]),
                "ENGINEER",
                Cell(13, 10),
                Cell(6, 10),
            )
        });
        let mut a = Activity::default();
        if busy {
            a.occupied
                .insert(ids.id(*w.units.iter().find(|u| u.id == "guest").unwrap()));
        }
        let mut plan = vec![];
        let passenger = match ride.advance(&t, &mut a, &mut plan, None, false) {
            Status::Passenger(id) => Some(ids.get(id).unwrap().id.to_owned()),
            Status::Failed => Some("failed".into()),
            Status::Working => None,
        };
        let orders = resolve(&w, plan);
        ride.submitted(&t, &orders, &mut a);
        (orders, passenger, a)
    }
}

#[test]
fn matching_guard_boards_once_and_screens_before_engineer_exits() {
    for (guest, enemy) in [("DOG", "DOG"), ("DRON", "APOC"), ("SPY", "NAPOWR")] {
        let mut s = Scene::new();
        let (orders, _, a) = s.step(view(1, guest, enemy, &["eng"]), false);
        assert_eq!(orders, ["board-guest"], "{guest} {:?}", a.events);
        let loaded = |i| view(i, guest, enemy, &["guest", "eng"]);
        assert_eq!(s.step(loaded(2), false).0, ["drive"]);
        assert_eq!(s.step(loaded(3), false).0, ["unload"]);
        let mut partial = view(4, guest, enemy, &["eng"]);
        partial["actions"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["kind"] != "unload");
        add(
            &mut partial,
            "units",
            json!({"id":"other","type":"ENGINEER","category":"infantry","x":10,"y":11,"health":100}),
        );
        let (orders, p, _) = s.step(partial, false);
        assert_eq!(p, None, "{guest} passenger still inside");
        if guest == "SPY" {
            assert!(orders.is_empty());
        } else {
            assert_eq!(orders, ["screen"], "{guest}");
        }
        assert_eq!(
            s.step(view(5, guest, enemy, &[]), false).1.as_deref(),
            Some("eng")
        );
    }
}

#[test]
fn engineer_may_exit_before_the_other_passenger() {
    let mut s = Scene::new();
    for (i, cargo) in [
        (1, &["eng"][..]),
        (2, &["guest", "eng"]),
        (3, &["guest", "eng"]),
    ] {
        s.step(view(i, "DOG", "DOG", cargo), false);
    }
    let (_, who, _) = s.step(view(4, "DOG", "DOG", &["guest"]), false);
    assert_eq!(who.as_deref(), Some("eng"));
}

#[test]
fn no_detour_for_unavailable_unneeded_or_unsafe_guests() {
    for case in [
        "unoffered",
        "busy",
        "far",
        "quiet",
        "mismatch",
        "seat",
        "size",
        "unknown",
        "detector",
        "unsafe",
        "different-owner",
        "patrolling",
        "full",
        "no-second-site",
    ] {
        let (guest, enemy) = match case {
            "size" | "seat" => ("DRON", "APOC"),
            "detector" | "unsafe" | "different-owner" => ("SPY", "NAPOWR"),
            "no-second-site" => ("SPY", ""),
            "mismatch" => ("DOG", "APOC"),
            "quiet" => ("DOG", ""),
            _ => ("DOG", "DOG"),
        };
        let mut v = view(1, guest, enemy, &["eng"]);
        match case {
            "unoffered" => v["actions"][1]["target"] = json!("other"),
            "far" => v["units"][1]["x"] = json!(11),
            "full" => {
                v["units"][0]["type"] = json!("FV");
                v["units"][0]["capacity"] = json!(1);
            }
            "patrolling" => v["units"][1]["mission"] = json!("Move"),
            "different-owner" => v["enemies"][1]["owner"] = json!("blue"),
            "seat" => v["units"][0]["capacity"] = json!(2),
            "size" => v["units"][0]["passengerSizeUsed"] = json!(4),
            "unknown" => {
                v["units"][0].as_object_mut().unwrap().remove("passengers");
            }
            "detector" => add(
                &mut v,
                "enemies",
                json!({"id":"dog","type":"DOG","category":"infantry","x":13,"y":12,"owner":"red","health":100}),
            ),
            "unsafe" => add(
                &mut v,
                "enemies",
                json!({"id":"tank","type":"APOC","category":"vehicle","x":13,"y":9,"owner":"red","health":100}),
            ),
            _ => (),
        }
        let (orders, _, a) =
            Scene::with_vehicle(text(&v["units"][0], "type")).step(v, case == "busy");
        assert_eq!(orders, ["drive"], "{case} {:?}", a.events);
    }
}

#[test]
fn a_different_passenger_never_replaces_the_engineer() {
    for during in [false, true] {
        let mut s = Scene::new();
        if during {
            s.step(view(1, "DOG", "DOG", &["eng"]), false);
        }
        let mut v = view(2, "DOG", "DOG", &["eng"]);
        v["units"][0]["passengers"] = json!(["unrelated"]);
        let (orders, who, a) = s.step(v, false);
        assert!(orders.is_empty());
        assert!(!a.events.contains(&"relay_aboard_inferred"));
        if during {
            assert_eq!(who.as_deref(), Some("failed"));
        }
    }
}

#[test]
fn dismount_needs_current_offers_and_the_manifested_engineer() {
    let mut s = Scene::new();
    s.step(view(1, "DOG", "DOG", &["eng"]), false);
    for i in [2, 3] {
        s.step(view(i, "DOG", "DOG", &["guest", "eng"]), false);
    }
    let mut wrong = view(4, "DOG", "", &[]);
    wrong["units"][1]["id"] = json!("unrelated");
    let (orders, who, _) = s.step(wrong, false);
    assert!(orders.is_empty());
    assert!(who.is_none());
    let (_, who, _) = s.step(view(5, "DOG", "", &[]), false);
    assert_eq!(who.as_deref(), Some("eng"));
}

#[test]
fn failed_or_dropped_secondary_board_does_not_hold_the_engineer() {
    for dropped in [true, false] {
        let mut s = Scene::new();
        let mut v = view(1, "DOG", "DOG", &["eng"]);
        if dropped {
            v["maxOrdersPerStep"] = json!(0);
        }
        s.step(v, false);
        let i = if dropped { 2 } else { 6 };
        let mut v = view(i, "DOG", "DOG", &["eng"]);
        v["units"][0]["x"] = json!(6);
        assert_eq!(s.step(v, false).0, ["drive"]);
    }
}
