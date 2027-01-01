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
        let mut s = Self::empty();
        let mut opening = view(0, "DOG", "", &[]);
        opening["units"][0]["type"] = json!(code);
        assert_eq!(s.step(opening, false).0, ["board-eng"]);
        s
    }
    fn empty() -> Self {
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
        Self {
            book,
            reg: Default::default(),
            ride: None,
        }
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
        ride.submitted(
            &t,
            &orders,
            &crate::execute::dispatched(&t, &orders),
            &mut a,
        );
        (orders, passenger, a)
    }
}

fn direct(i: u32) -> Value {
    let mut v = view(i, "DOG", "", &[]);
    v["actions"] = json!([]);
    v["units"][1]["capabilities"] = json!(["board"]);
    v
}

#[test]
fn an_authorized_board_can_be_the_only_way_to_reach_a_distant_car() {
    use crate::relay::travel::{Pick, choose};
    for (capability, offer) in [(true, false), (false, true), (false, false)] {
        let mut s = Scene::empty();
        let mut v = direct(1);
        v["units"][0]["x"] = json!(14);
        v["units"][0]["capabilities"] = json!(["march"]);
        if !capability {
            v["units"][1]["capabilities"] = json!([]);
        }
        if offer {
            add(
                &mut v,
                "actions",
                json!({"kind":"board","id":"take","unit":"eng","target":"van"}),
            );
        }
        let w = World::read(&v).unwrap();
        let ids = s.reg.advance(&w, &s.book);
        let mut t = Turn {
            w: &w,
            book: &s.book,
            ids: &ids,
            intel: &Intel::read(&w, &s.book, Default::default()),
            map: &Geography::default(),
            policy: Default::default(),
        };
        t.policy.entry = Entry::Ride;
        let decision = choose(
            &t,
            &mut Activity::default(),
            Cell(23, 10),
            &Default::default(),
            &mut Default::default(),
        );
        let meeting = match decision {
            Pick::Go(ride) => Some(ride.meet),
            _ => None,
        };
        assert_eq!(
            meeting,
            (capability || offer).then_some(Cell(14, 10)),
            "capability={capability} offer={offer}"
        );
    }
}

#[test]
fn direct_board_retries_after_budget_loss_and_confirms_only_from_cargo() {
    let mut s = Scene::empty();
    let mut v = view(0, "DOG", "", &[]);
    v["maxOrdersPerStep"] = json!(0);
    let (orders, _, a) = s.step(v, false);
    assert!(orders.is_empty());
    assert!(!a.events.contains(&"relay_board_sent"));
    assert!(s.ride.as_ref().unwrap().sent.is_none());

    let mut next = direct(1);
    next["units"][0]["id"] = json!("v2");
    next["units"][1]["id"] = json!("e2");
    let mut other = next["units"][0].clone();
    other["id"] = json!("other");
    other["x"] = json!(18);
    add(&mut next, "units", other);
    add(
        &mut next,
        "actions",
        json!({"kind":"board","unit":"e2","target":"other","id":"different"}),
    );
    let (orders, _, a) = s.step(next, false);
    assert_eq!(orders, ["r:1:board:e2:v2"]);
    assert!(a.events.contains(&"relay_board_sent"));
    assert!(!a.events.contains(&"relay_aboard_inferred"));
    let mut loaded = view(2, "DOG", "", &["eng"]);
    loaded["units"][0]["passengers"] = json!(["e2"]);
    let (orders, _, a) = s.step(loaded, false);
    assert!(a.events.contains(&"relay_aboard_inferred"));
    assert_eq!(orders, ["drive"]);
}

#[test]
fn direct_board_requires_authority_and_confirmed_room() {
    for case in [
        "capability",
        "unknown",
        "capacity",
        "full",
        "mismatch",
        "bad-size",
        "unknown-type",
        "too-long",
    ] {
        let mut v = direct(0);
        let car = &mut v["units"][0];
        match case {
            "unknown" => {
                car["passengers"] = Value::Null;
                car["occupants"] = Value::Null;
            }
            "capacity" => car["capacity"] = Value::Null,
            "full" => {
                car["passengers"] = json!(["a", "b", "c"]);
                car["occupants"] = json!(3);
                car["passengerSizeUsed"] = json!(5);
            }
            "mismatch" => car["occupants"] = json!(1),
            "bad-size" => car["passengerSizeUsed"] = json!(-1),
            "unknown-type" => car["type"] = json!("UNKNOWN"),
            "too-long" => car["id"] = json!("v".repeat(96)),
            _ => v["units"][1]["capabilities"] = json!([]),
        }
        let (orders, _, a) = Scene::empty().step(v, false);
        assert!(orders.is_empty(), "{case} {orders:?}");
        assert!(!a.events.contains(&"relay_board_sent"), "{case}");
    }
}

#[test]
fn a_companion_can_board_without_an_offer_when_its_size_fits() {
    for (capacity, fits) in [(2, false), (3, true)] {
        let mut s = Scene::new();
        let mut v = view(1, "DRON", "APOC", &["eng"]);
        v["units"][0]["capacity"] = json!(capacity);
        v["units"][1]["capabilities"] = json!(["board"]);
        v["actions"]
            .as_array_mut()
            .unwrap()
            .retain(|o| o["kind"] != "board");
        let (orders, _, a) = s.step(v, false);
        assert_eq!(a.events.contains(&"relay_guest_sent"), fits);
        if fits {
            assert_eq!(orders, ["r:1:board:guest:van"]);
            let (_, _, a) = s.step(view(2, "DRON", "APOC", &["eng", "guest"]), false);
            assert!(a.events.contains(&"relay_guest_aboard"));
        } else {
            assert_eq!(orders, ["drive"]);
        }
    }
}

#[test]
fn listed_and_direct_board_share_screening_and_need_exact_current_receipts() {
    use crate::execute::{board, board_sent};
    let mut s = Scene::empty();
    let mut v = view(1, "DOG", "", &[]);
    v["units"][0]["x"] = json!(20);
    v["units"][1]["x"] = json!(12);
    v["units"][1]["capabilities"] = json!(["board", "stop"]);
    let stale = v.clone();
    let old = World::read(&stale).unwrap();
    let w = World::read(&v).unwrap();
    let ids = s.reg.advance(&w, &s.book);
    let mut intel = Intel::read(&w, &s.book, Default::default());
    intel.knowledge.hazards.push(crate::memory::Hazard {
        center: Cell(20, 10),
        reach: 4,
        age: 0,
        visible: false,
    });
    let t = Turn {
        w: &w,
        book: &s.book,
        ids: &ids,
        intel: &intel,
        map: &Geography::default(),
        policy: Default::default(),
    };
    let (u, car) = (w.units[1], w.units[0]);
    let offered = board(&t, u, car).unwrap();
    assert_eq!(resolve(&w, vec![(246, offered)]), ["board-eng"]);
    let direct = Intent::Interact(u, "board", car);
    assert_eq!(resolve(&w, vec![(246, direct)]), ["r:1:board:eng:van"]);
    for intent in [offered, direct] {
        let mut plan = vec![(246, intent)];
        let mut a = Activity::default();
        crate::watch::screen(&t, &mut a, &mut plan);
        assert!(plan.is_empty());
        assert!(a.events.contains(&"ambush_approach_blocked"));
        let sent = resolve(&w, vec![(246, intent), (247, Intent::Stance(u, "stop"))]);
        assert!(!board_sent(&t, u, car, &sent));
    }
    assert!(board(&t, old.units[1], car).is_none());
    for other in [u, w.units[2], w.targets["base"], old.units[0]] {
        assert!(board(&t, u, other).is_none());
        assert!(resolve(&w, vec![(246, Intent::Interact(u, "board", other))]).is_empty());
    }
    for (id, accepted) in [
        ("board-eng", true),
        ("board-guest", false),
        ("r:1:board:eng:van", true),
        ("r:0:board:eng:van", false),
        ("r:1:board:guest:van", false),
        ("r:1:board:eng:other", false),
        ("r:1:board:eng:van:extra", false),
    ] {
        assert_eq!(board_sent(&t, u, car, &[id.to_owned()]), accepted, "{id}");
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
