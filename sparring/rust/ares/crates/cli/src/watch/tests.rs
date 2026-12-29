use super::*;
use crate::{
    blackout::{Blackout, Grid},
    execute::resolve,
    geography::Geography,
    rules::{Book, Sources, tests::compile},
    strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

mod sentries;
fn view(i: u32, x: Option<i32>, power: i32) -> Value {
    let mut v = json!({"frame":3072+i*16,"tick":192+i,"rally":[24,10],"maxOrdersPerStep":6,
"units":[],"enemies":[],"terrain":[],"allies":[],"neutralBuildings":[],"production":[],
"actions":[{"id":"train","kind":"produce","type":"DOG","category":"infantry"}],
"economy":{"credits":800,"powerOutput":power,"powerDrain":100}});
    v["buildings"]=Value::Array([("NACNST",10,10),("NAPOWR",15,10),("NAHAND",10,13),("NAREFN",10,17)].into_iter().map(|(code,x,y)|json!({"id":code,"category":"building","type":code,"health":100,"x":x,"y":y})).collect());
    v["exploredTerrain"] = Value::Array(
        (5..20)
            .map(|y| json!({"x":1,"y":y,"cells":"gggggggggggggggggggggggg"}))
            .collect(),
    );
    if let Some(x) = x {
        v["units"] = json!([{"id":format!("d{i}"),"type":"DOG","category":"infantry","health":100,"x":x,"y":10,"capabilities":["march","guard"]}]);
    }
    v
}

#[derive(Default)]
struct Scene {
    watch: Watch,
    towers: crate::tower::Defense,
    needs: Vec<(u8, &'static str)>,
    grid: Blackout,
    book: Book,
    reg: Registry,
    map: Geography,
}

impl Scene {
    fn new() -> Self {
        Self {
            book: compile(
                r#"
[General]
SpyPowerBlackout=1000
ForceShieldBlackoutDuration=480
PrerequisiteTech=NATECH
[InfantryTypes]
4=DOG
5=SPY
6=ENGINEER
7=TANY
8=GHOST
9=FLAKT
10=E1
11=E2
[TANY]
C4=yes
Speed=6
Strength=200
[GHOST]
C4=yes
Speed=5
Strength=150
[FLAKT]
Secondary=Flak
Cost=300
Speed=4
Strength=120
[E1]
Primary=Gun
Speed=4
Strength=100
[E2]
Primary=Gun
Speed=4
Strength=100
[AircraftTypes]
2=PDPLANE
3=ORCA
[PDPLANE]
Speed=15
Strength=2000
[ORCA]
Strength=200
Speed=14
[VehicleTypes]
5=SHAD
6=HTK
[SHAD]
Passengers=5
SizeLimit=2
Speed=14
Strength=180
[HTK]
Passengers=5
SizeLimit=2
Speed=8
Strength=180
[DOG]
DetectDisguise=yes
Cost=200
Speed=8
Strength=100
[SPY]
Agent=yes
Infiltrate=yes
Speed=4
Strength=75
[ENGINEER]
Engineer=yes
Speed=4
Strength=75
[BuildingTypes]
3=NAPOWR
4=GAPOWR
5=YAPOWR
6=NANRCT
7=NACNST
8=NAHAND
9=NAREFN
10=NAWEAP
11=CAOILD
12=NATECH
13=NAFLAK
14=NALASR
[NAWEAP]
Factory=UnitType
Cost=2000
Spyable=yes
Capturable=yes
Strength=1000
[NAHAND]
Factory=InfantryType
Cost=500
Spyable=yes
Capturable=yes
Strength=600
[NAREFN]
DockUnload=yes
NumberOfDocks=1
[CAOILD]
Capturable=yes
Strength=1000
[NATECH]
Spyable=yes
Cost=2000
Strength=600
[NAFLAK]
Cost=1000
Primary=Flak
Powered=yes
Power=-50
Strength=500
[NALASR]
Cost=500
Primary=Gun
Power=0
Powered=yes
Strength=400
[NAPOWR]
Cost=600
Power=150
Spyable=yes
Strength=750
[YAPOWR]
Cost=600
Power=150
ExtraPower=100
InfantryAbsorb=yes
Spyable=yes
Strength=700
[NACNST]
ConstructionYard=yes
Capturable=yes
Cost=3000
Strength=1000
"#,
            ),
            ..Default::default()
        }
    }
    fn run(&mut self, v: Value, mode: &str) -> (Vec<String>, Activity, Grid, Option<u8>) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let turn = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            intel: &intel,
            ids: &ids,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let mut out = vec![];
        let g = self.grid.observe(&turn, &mut a);
        let priority = sentry_priority(&turn, g);
        self.needs = rear_needs(&turn);
        if mode == "busy" {
            a.occupied.insert(ids.id(w.units[0]));
        }
        if matches!(mode, "reserve" | "busy" | "relay") {
            self.watch.protect_posts(&turn, &mut a);
            self.watch.protect_posts(&turn, &mut a);
        }
        if mode == "relay" {
            // Simulate an earlier escort pass claiming everyone not held for watch.
            a.occupied.extend(ids.units.keys().copied());
        }
        self.towers.plan(&turn, &mut a, &mut out);
        self.watch.plan(&turn, &mut a, &mut out);
        match mode {
            "steer" => {
                for (_, intent) in &mut out {
                    if let Intent::Route(_, p, _) = intent {
                        *p = Cell(9, 10);
                    }
                }
            }
            "remove" => out.clear(),
            "other" => out.iter_mut().for_each(|o| o.0 = 200),
            _ => {}
        }
        self.watch.routed(&turn, &out);
        let mut orders = resolve(&w, out);
        if mode == "drop" {
            orders.clear();
        }
        if mode == "shield" {
            orders.push(format!("r:{}:superweapon:ForceShieldSpecial:15:10", w.tick));
        }
        self.watch.submitted(&w, &orders);
        self.towers.submitted(&orders, &mut a);
        self.grid.submitted(&turn, &orders);
        (orders, a, g, priority)
    }
}

#[test]
fn waypoint_rewrite_is_not_arrival() {
    let mut s = Scene::new();
    let (o, a, ..) = s.run(view(0, Some(7), 150), "steer");
    assert_eq!(o, ["r:192:march:d0:9:10"], "{:?}", a.events);
    let p = s.watch.guards.values().next().unwrap();
    assert_eq!(p.asset, Cell(15, 10));
    assert_eq!(p.waypoint, Cell(9, 10));
    assert!(!p.on_station);
    let (o, a, ..) = s.run(view(1, Some(8), 150), "");
    assert!(a.events.contains(&"guard_continue"));
    assert_eq!(o.len(), 1);
    assert!(!a.events.contains(&"guard_arrived"));
    let mut arrivals = 0;
    for i in 2..=9 {
        let (_, a, ..) = s.run(view(i, Some(7 + i as i32), 150), "");
        arrivals += usize::from(a.events.contains(&"guard_arrived"));
    }
    assert_eq!(arrivals, 1);
    assert!(s.watch.guards.values().next().unwrap().on_station);
}

#[test]
fn no_confirmation_for_unsubmitted_or_other_route() {
    for mode in ["other", "remove", "drop"] {
        let mut s = Scene::new();
        let (_, a, ..) = s.run(view(0, Some(7), 150), mode);
        assert!(a.events.contains(&"guard_selected"));
        assert!(s.watch.guards.is_empty());
    }
}

#[test]
fn stalled_guard_releases_and_can_retry() {
    let mut s = Scene::new();
    for i in 0..=7 {
        let (_, a, ..) = s.run(view(i, Some(7), 150), "");
        assert_eq!(a.events.contains(&"guard_blocked"), i == 7);
    }
    assert!(s.watch.guards.is_empty());
    assert_eq!(s.watch.blocked.len(), 1);
    for i in 8..=24 {
        s.run(view(i, None, 150), "");
    }
    assert!(s.watch.blocked.is_empty());
    s.run(view(30, Some(7), 150), "");
    assert_eq!(s.watch.guards.len(), 1);
}

#[test]
fn offered_intercept_preempts_post() {
    let mut s = Scene::new();
    s.run(view(0, Some(10), 150), "");
    assert_eq!(s.watch.guards.len(), 1);
    let mut v = view(1, Some(11), 150);
    v["enemies"] = json!([{"id":"e","x":11,"y":11,"owner":"enemy","type":"ENGINEER","category":"infantry","health":100}]);
    v["actions"] = json!([{"id":"catch","unit":"d1","kind":"attack","target":"e"}]);
    let (o, a, ..) = s.run(v, "");
    assert_eq!(o, ["catch"], "{:?}", a.events);
    assert!(s.watch.guards.is_empty());
    assert_eq!(s.watch.attempts.len(), 1);
}

#[test]
fn provision_only_if_uncovered_and_affordable() {
    let mut s = Scene::new();
    assert_eq!(s.run(view(0, None, 150), "").3, Some(222));
    let mut v = view(1, None, 150);
    v["economy"]["credits"] = json!(300);
    assert_eq!(s.run(v, "").3, None);
    assert_eq!(s.run(view(2, Some(11), 150), "").3, None);
    let mut v = view(3, None, 0);
    v["economy"]["credits"] = json!(300);
    let (_, a, g, p) = s.run(v, "");
    assert_eq!(p, Some(233));
    assert!(g.unexplained);
    assert!(a.events.contains(&"grid_zero_unexplained"));
    assert!(!a.events.contains(&"spy_intercept"));
    let mut v = view(4, None, 0);
    v["production"] = json!([{"type":"DOG"}]);
    assert_eq!(s.run(v, "").3, None);
    let mut v = view(5, None, 0);
    v["actions"] = json!([]);
    assert_eq!(s.run(v, "").3, None);
}

#[test]
fn blackout_recovers_and_never_assumes_absorbed_infantry() {
    let mut s = Scene::new();
    for i in 0..=3 {
        let mut v = view(i, None, [650, 0, 0, 650][i as usize]);
        v["buildings"][1]["type"] = json!("YAPOWR");
        v["buildings"][1]["occupants"] = json!(5);
        if i == 2 {
            v["buildings"][1]["health"] = json!(50);
        }
        let (_, a, g, _) = s.run(v, "");
        assert_eq!(g.expansion_slack(-100), [-100, 46, -29, -100][i as usize]);
        assert_eq!(a.events.contains(&"grid_output_restored"), i == 3);
    }
}

#[test]
fn shield_window_is_shorter_and_stale_shield_is_not_assumed() {
    for (mode, end) in [("shield", 31), ("", 64)] {
        let mut s = Scene::new();
        s.run(view(0, None, 150), mode);
        for i in 1..=end {
            let (_, a, g, _) = s.run(view(i, None, 0), "");
            assert_eq!(g.unexplained, mode.is_empty() && i < end);
            assert_eq!(g.expansion_slack(-100), if i == end { -100 } else { 46 });
            assert_eq!(
                a.events.contains(&"grid_after_shield_order"),
                i == 1 && !mode.is_empty()
            );
            assert_eq!(a.events.contains(&"grid_wait_expired"), i == end);
        }
    }
    let mut s = Scene::new();
    s.run(view(0, None, 150), "shield");
    for i in 1..=2 {
        s.run(view(i, None, 150), "");
    }
    assert!(s.run(view(3, None, 0), "").2.unexplained);
}

#[test]
fn loss_or_gap_does_not_suppress_expansion() {
    for mode in ["loss", "jump", "nohp", "late", "changed", "missing"] {
        let mut s = Scene::new();
        if mode != "late" {
            s.run(view(0, None, 150), "");
        }
        let mut v = view(if mode == "jump" { 4 } else { 1 }, None, 0);
        match mode {
            "loss" => v["buildings"] = json!([]),
            "nohp" => v["buildings"][1]["health"] = Value::Null,
            "changed" => v["buildings"][1]["type"] = json!("YAPOWR"),
            "missing" => v["economy"]["powerDrain"] = Value::Null,
            _ => {}
        }
        let g = s.run(v, "").2;
        assert_eq!(g.expansion_slack(-100), -100, "{mode}");
        assert!(!g.unexplained);
    }
}

#[test]
#[ignore = "set ARES_RULES_INI"]
fn retail_generators_and_detectors() {
    let book = Book::load(
        &Sources {
            base: Some(std::env::var_os("ARES_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!((book.spy_blackout, book.shield_blackout), (1000, 1000));
    for (code, power) in [
        ("NAPOWR", 150),
        ("GAPOWR", 200),
        ("YAPOWR", 150),
        ("NANRCT", 2000),
    ] {
        let s = book.get(code, "building", 0, None);
        assert_eq!(s.power, power);
        assert!(s.spyable, "{code}");
    }
    for code in ["DOG", "ADOG"] {
        let s = book.get(code, "infantry", 0, None);
        assert!(s.detector);
        assert_eq!(s.price, 200);
    }
}
#[test]
fn lost_generator_while_waiting_and_real_deficit() {
    let mut s = Scene::new();
    for i in 0..=2 {
        let mut v = view(i, None, if i == 0 { 300 } else { 0 });
        v["economy"]["powerDrain"] = json!(285);
        if i < 2 {
            let mut extra = v["buildings"][1].clone();
            extra["id"] = json!("other");
            extra["x"] = json!(19);
            v["buildings"].as_array_mut().unwrap().push(extra);
        }
        let (_, _, g, _) = s.run(v, "");
        assert_eq!(g.expansion_slack(-285), [-285, 7, -139][i as usize]);
    }
    let mut v = view(3, None, 0);
    v["buildings"] = json!([]);
    let (_, _, g, _) = s.run(v, "");
    assert!(!g.unexplained);
    assert_eq!(g.expansion_slack(-100), -100);
}
#[test]
fn no_economic_or_detection_override_on_unknown_duration() {
    let mut s = Scene::new();
    s.book.spy_blackout = 0;
    s.run(view(0, None, 150), "");
    let (_, _, g, p) = s.run(view(1, None, 0), "");
    assert_eq!(g.expansion_slack(-100), -100);
    assert!(!g.unexplained);
    assert_eq!(p, Some(222));
}
#[test]
fn confirmed_guard_lost_then_replaced() {
    let mut s = Scene::new();
    s.run(view(0, Some(7), 150), "");
    let (_, a, _, p) = s.run(view(1, None, 150), "");
    assert!(a.events.contains(&"guard_missing"));
    assert!(s.watch.guards.is_empty());
    assert_eq!(p, Some(222));
}
mod rear;

#[test]
fn only_a_man_on_a_raid_walks_into_a_place_that_kills() {
    let v = view(0, Some(12), 150);
    let w = World::read(&v).unwrap();
    let mut scene = Scene::new();
    scene.map.update(&w);
    let ids = scene.reg.advance(&w, &scene.book);
    let mut intel = Intel::read(&w, &scene.book, Default::default());
    intel.knowledge.hazards.push(crate::memory::Hazard {
        center: Cell(20, 10),
        reach: 4,
        age: 0,
        visible: false,
    });
    let turn = Turn {
        w: &w,
        map: &scene.map,
        book: &scene.book,
        intel: &intel,
        ids: &ids,
        policy: Default::default(),
    };
    let dog = w.units[0];
    let left = |tasks: &mut Activity, to: Cell| {
        let mut plan: Plan = vec![(231, Intent::Route(dog, to, false))];
        screen(&turn, tasks, &mut plan);
        plan.len()
    };
    let mut tasks = Activity::default();
    assert_eq!(left(&mut tasks, Cell(20, 10)), 0);
    assert_eq!(tasks.events, ["ambush_approach_blocked"]);
    assert_eq!(left(&mut tasks, Cell(8, 10)), 1, "the other way is free");
    tasks.daring.insert(ids.id(dog));
    assert_eq!(left(&mut tasks, Cell(20, 10)), 1);
}
