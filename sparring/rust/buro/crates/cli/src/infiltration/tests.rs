use super::*;
use crate::{
    economy::{FACTORY, REFINERY},
    execute::resolve,
    geography::Geography,
    knowledge::LAB_CODES,
    rules::{Book, Sources, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

fn rules() -> Book {
    compile(
        r#"
[General]
SpyPowerBlackout=1000
SpyMoneyStealPercent=.5
PrerequisiteTech=NATECH
[InfantryTypes]
4=SPY
5=E1
6=E2
7=DOG
[SPY]
Agent=yes
Infiltrate=yes
Cost=1000
Speed=4
Strength=100
[E1]
Primary=TestAttack
Cost=200
Strength=125
Speed=4
[E2]
Cost=100
Strength=125
Speed=4
[DOG]
DetectDisguise=yes
Cost=200
Strength=100
Speed=8
[VehicleTypes]
9=HTK
[HTK]
Passengers=5
SizeLimit=2
Speed=8
Strength=180
Primary=TestAttack
[BuildingTypes]
5=NAREFN
6=NAPOWR
7=NATECH
8=TESLA
9=GAPILE
10=NAWEAP
[NAREFN]
Spyable=yes
Storage=200
Strength=1000
DockUnload=yes
NumberOfDocks=1
[NAPOWR]
Spyable=yes
Power=150
Strength=750
[NATECH]
Spyable=yes
Strength=500
[TestAttack]
Damage=30
ROF=30
Range=6
[TESLA]
Primary=TestAttack
Powered=yes
Power=-75
Strength=600
[GAPILE]
Spyable=yes
Factory=InfantryType
Strength=500
[NAWEAP]
Factory=UnitType
Spyable=yes
Strength=1000
"#,
    )
}
fn view(i: u32) -> Value {
    let spy = format!("s{i}");
    let model = format!("m{i}");
    let mut v = json!({"tick":i,"frame":i*16,"maxOrdersPerStep":4,"rally":[2,2],
 "buildings":[{"type":"GAPILE","id":"base","category":"building","x":3,"y":6,"health":100}],
 "units":[{"id":spy,"type":"SPY","category":"infantry","health":100,"x":10,"y":10,"capabilities":["march","stop"]},
 {"id":"a","type":"E1","category":"infantry","health":100,"x":11,"y":10},
 {"id":"b","type":"E1","category":"infantry","health":100,"x":11,"y":11}],
 "enemies":[{"id":"ref","type":"NAREFN","category":"building","owner":"red","x":15,"y":10,"health":100},
 {"id":model,"type":"E2","category":"infantry","owner":"red","x":13,"y":10,"health":100}],
 "actions":[{"id":"in","kind":"infiltrate","unit":spy,"target":"ref"},{"id":"hit","kind":"attack","unit":"a","target":model}],
 "terrain":[],"exploredTerrain":[],"production":[],"neutralBuildings":[],"allies":[],
 "economy":{"credits":1000,"powerDrain":10,"powerOutput":150}});
    v["exploredTerrain"] = Value::Array(
        (6..16)
            .map(|y| json!({"x":1,"y":y,"cells":"gggggggggggggggggggggggggggggg"}))
            .collect(),
    );
    v
}
fn disguise(i: u32) -> Value {
    let mut v = view(i);
    v["actions"].as_array_mut().unwrap().push(
        json!({"id":"mask","kind":"disguise","unit":format!("s{i}"),"target":format!("m{i}")}),
    );
    v
}
#[derive(Default)]
struct Scene {
    cell: CellTeam,
    skills: crate::skills::Manager,
    tactics: crate::tactics::Tactics,
    map: Geography,
    reg: Registry,
    memory: crate::memory::Memory,
    book: Book,
    want: Vec<(u8, String)>,
}
impl Scene {
    fn new() -> Self {
        Self {
            book: rules(),
            ..Default::default()
        }
    }
    fn run(&mut self, v: Value, mode: &str) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let mut intel = Intel::read(&w, &self.book, Default::default());
        if mode == "remember" {
            self.memory
                .observe(&w, &self.map, &self.book, &mut intel, Default::default());
        }
        let mut t = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            ids: &ids,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let delivered = if mode == "delivery" {
            vec![ids.id(*w.units.last().unwrap())]
        } else {
            vec![]
        };
        t.policy.gains = self.cell.assess(&t, &delivered, &mut a);
        self.want = needs(&t);
        let mut plan = vec![];
        if mode == "occupied" {
            a.occupied.insert(ids.id(w.units[0]));
        }
        if mode == "rider" {
            a.riders.insert(ids.id(w.units[0]), String::from("FV"));
        }
        if mode == "attack" {
            a.occupied.insert(ids.id(w.units[1]));
            plan.push((240, Intent::Offered(&v["actions"][1])));
        }
        if mode == "unload" {
            plan.push((240, Intent::Offered(&v["actions"][0])));
        }
        if mode == "engineer" {
            a.assault_sites.insert(Cell(13, 10));
        }
        if mode == "shared" {
            self.skills.observe_crew(&t, &mut a);
            self.skills.plan(&t, &mut a, &mut plan);
        }
        self.cell.plan(&t, &mut a, &mut plan);
        if mode == "shared" {
            self.tactics.plan(&t, &mut a, &mut plan);
        }
        let mut orders = resolve(&w, plan);
        if mode == "drop" {
            orders.clear();
        }
        let dispatched = crate::execute::dispatched(&t, &orders);
        self.cell.submitted(&t, &orders, &dispatched);
        if mode == "shared" {
            self.skills.submitted(&t, &orders, &dispatched);
            self.tactics.submitted(&t, &orders, &dispatched);
        }
        (orders, a)
    }
}

#[test]
fn a_nearby_dog_drone_or_armed_car_must_actually_engage_to_screen() {
    for (code, domain, foe) in [
        ("DOG", "infantry", "infantry"),
        ("DRON", "vehicle", "vehicle"),
        ("HTK", "vehicle", "infantry"),
    ] {
        let mut s = Scene::new();
        let contact = |i| {
            let mut v = view(i);
            v["units"][1]["type"] = json!(code);
            v["units"][1]["category"] = json!(domain);
            v["enemies"][1]["category"] = json!(foe);
            v
        };
        assert!(s.run(contact(0), "").0.is_empty(), "{code}");
        assert_eq!(s.run(contact(1), "attack").0, ["hit"], "{code}");
        let (orders, a) = s.run(contact(2), "");
        assert_eq!(orders, ["in"], "{code} {:?}", a.events);
        assert_eq!(a.occupied.len(), 1);
        assert_eq!(a.verified, 0);
    }
}

#[test]
fn near_door_entry_needs_an_observed_drop_and_a_fresh_safe_offer() {
    for case in [
        "first",
        "last",
        "unknown",
        "same",
        "dog",
        "no_offer",
        "busy",
        "not_sent",
        "old",
        "engineer",
        "contradiction",
        "ambiguous",
        "gun",
        "far",
    ] {
        let mut s = Scene::new();
        let mut before = view(0);
        let car = json!({"id":"car","type":"HTK","category":"vehicle","x":11,"y":10,
            "health":100,"occupants":2});
        before["units"] = json!([car]);
        before["actions"] = json!([{"id":"out","kind":"unload","unit":"car"}]);
        let _ = s.run(before, if case == "not_sent" { "" } else { "unload" });
        let mut after = view(if case == "old" { 8 } else { 1 });
        after["units"] = json!([after["units"][0], car]);
        after["units"][1]["id"] = json!("next");
        after["units"][1]["occupants"] = json!(1);
        after["enemies"][0]["x"] = json!(13);
        after["enemies"].as_array_mut().unwrap().truncate(1);
        after["actions"].as_array_mut().unwrap().truncate(1);
        match case {
            "last" => {
                after["units"][1]["occupants"] = Value::Null;
                after["units"][1]["passengers"] = json!([]);
            }
            "unknown" => after["units"][1]["occupants"] = Value::Null,
            "contradiction" => after["units"][1]["passengers"] = json!([]),
            "same" => after["units"][1]["occupants"] = json!(2),
            "far" => after["enemies"][0]["x"] = json!(17),
            "ambiguous" => after["units"].as_array_mut().unwrap().push(
                json!({"id":"s2","type":"SPY","category":"infantry","x":12,"y":10,"health":100}),
            ),
            "gun" => after["enemies"].as_array_mut().unwrap().push(
                json!({"id":"v","type":"APOC","category":"vehicle","owner":"red","x":14,"y":10}),
            ),
            "dog" => after["enemies"].as_array_mut().unwrap().push(
                json!({"id":"d","type":"DOG","category":"infantry","owner":"red","x":12,"y":10}),
            ),
            "no_offer" => after["actions"] = json!([]),
            _ => {}
        }
        let (orders, a) = s.run(after, if case == "busy" { "occupied" } else { case });
        if matches!(case, "first" | "last") {
            assert_eq!(orders, ["in"], "{case} {:?}", a.events);
            assert_eq!(a.occupied.len(), 1);
        } else {
            assert!(orders.is_empty(), "{case} {orders:?}");
        }
        assert_eq!(a.verified, 0);
    }
}

#[test]
fn a_disembarked_spy_retries_a_lost_budget_only_with_a_fresh_clear_offer() {
    let mut s = Scene::new();
    let mut before = view(0);
    let car = json!({"id":"car","type":"HTK","category":"vehicle","health":100,"x":10,"y":11,"occupants":1});
    before["units"] = json!([car]);
    before["actions"] = json!([{"id":"out","kind":"unload","unit":"car"}]);
    assert_eq!(s.run(before, "unload").0, ["out"]);
    let landed = |i| {
        let mut v = view(i);
        v["units"] = json!([v["units"][0], car]);
        v["units"][1]["occupants"] = json!(0);
        v["enemies"] = json!([v["enemies"][0]]);
        v["actions"] = json!([v["actions"][0]]);
        v["actions"][0]["id"] = json!(format!("enter-{i}"));
        v
    };
    let _ = s.run(landed(1), "drop");
    assert!(s.cell.run.as_ref().is_some_and(|r| r.sent.is_none()));
    let mut gap = landed(2);
    gap["actions"] = json!([]);
    let (o, a) = s.run(gap, "");
    assert!(o.is_empty() && a.occupied.len() == 1 && a.events.contains(&"cell_wait_door"));
    assert_eq!(s.run(landed(3), "").0, ["enter-3"]);
    assert!(s.run(landed(4), "").0.is_empty());
}

#[test]
fn active_queues_change_the_preferred_upgrade() {
    for (category, want) in [
        ("infantry", "GAPILE"),
        ("vehicle", "NAWEAP"),
        ("idle", "NATECH"),
    ] {
        let mut v = view(0);
        v["economy"]["credits"] = json!(3500);
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"garage","type":"NAWEAP","x":2,"y":3,"health":100,"category":"building"}),
        );
        if category != "idle" {
            v["production"] =
                json!([{"category":category,"type":if category=="infantry"{"E1"}else{"HTK"}}]);
        }
        for (i, c) in ["NATECH", "NAWEAP", "GAPILE"].into_iter().enumerate() {
            v["enemies"].as_array_mut().unwrap().push(json!({"id":c,"type":c,"owner":"red","category":"building","x":14,"y":9+i,"health":100}));
            v["actions"]
                .as_array_mut()
                .unwrap()
                .push(json!({"kind":"infiltrate","unit":"s0","target":c,"id":c}));
        }
        let (orders, a) = Scene::new().run(v, "");
        assert_eq!(orders, [want], "{category} {:?}", a.events);
    }
}

#[test]
fn arrival_evidence_must_match_the_admitted_category_not_a_surviving_veteran() {
    for (site, code, category, rank, deliver, accept, learn) in [
        ("NAWEAP", "HTK", "vehicle", 1, true, true, true),
        ("GAPILE", "E1", "infantry", 1, true, true, true),
        ("NAWEAP", "E1", "infantry", 1, true, true, false),
        ("GAPILE", "E1", "infantry", 1, false, true, false),
        ("GAPILE", "E1", "infantry", 0, true, true, false),
        ("GAPILE", "E1", "infantry", 1, true, false, false),
    ] {
        let mut s = Scene::new();
        let mut v = view(0);
        v["enemies"][0]["type"] = json!(site);
        let (o, a) = s.run(v, if accept { "" } else { "drop" });
        assert_eq!(!o.is_empty(), accept, "{site} {:?}", a.events);
        let mut next = view(1);
        next["actions"] = json!([]);
        next["units"] = json!([{"id":"born","category":category,"type":code,"x":4,"y":6,"veterancy":rank,"health":100}]);
        let (_, a) = s.run(next, if deliver { "delivery" } else { "" });
        assert_eq!(
            a.events.contains(&"ranked_arrival_after_spy"),
            learn,
            "{site} {code} {rank} {deliver} {accept} {:?}",
            a.events
        );
        assert_eq!(a.verified, 0);
    }
}

#[test]
fn a_lab_benefit_needs_a_new_legal_menu_entry() {
    for (prior, accept, new, learn) in [
        (false, true, true, true),
        (true, true, true, false),
        (false, false, true, false),
        (false, true, false, false),
    ] {
        let menu = json!({"id":"hire","type":"CCOMAND","kind":"produce","category":"infantry"});
        let mut s = Scene::new();
        let mut v = view(0);
        v["enemies"][0]["type"] = json!("NATECH");
        if prior {
            v["actions"].as_array_mut().unwrap().push(menu.clone());
        }
        let _ = s.run(v, if accept { "" } else { "drop" });
        let mut next = view(1);
        next["actions"] = if new { json!([menu]) } else { json!([]) };
        let (_, a) = s.run(next, "");
        assert_eq!(
            a.events.contains(&"tech_offer_after_spy"),
            learn,
            "{prior} {accept} {new} {:?}",
            a.events
        );
        assert_eq!(a.verified, 0);
    }
}

#[test]
fn disguise_then_mixed_entry_never_takes_the_screen() {
    let mut s = Scene::new();
    let (o, a) = s.run(disguise(0), "attack");
    assert_eq!(o, ["hit", "mask"], "{:?}", a.events);
    assert_eq!(a.occupied.len(), 2);
    assert!(a.events.contains(&"cell_cash"));
    let (o, a) = s.run(view(1), "");
    assert_eq!(o, ["in"]);
    assert_eq!(a.occupied.len(), 1);
    assert!(s.run(view(2), "").0.is_empty());
    let mut v = view(3);
    v["units"].as_array_mut().unwrap().remove(0);
    v["actions"] = json!([]);
    v["economy"]["credits"] = json!(3000);
    let (_, a) = s.run(v, "");
    assert!(a.events.contains(&"cell_cash_coincidence"));
    assert!(a.events.contains(&"cell_entry_unconfirmed"));
    assert_eq!(a.verified, 0);
}

#[test]
fn never_claim_other_tasks_or_create_cover() {
    for mode in ["occupied", "rider", "alone", "weak"] {
        let mut s = Scene::new();
        let mut v = disguise(0);
        if mode == "alone" {
            v["units"].as_array_mut().unwrap().pop();
        }
        if mode == "weak" {
            v["units"][1]["health"] = json!(25);
        }
        let (o, _) = s.run(v, mode);
        assert!(o.is_empty());
        assert!(s.cell.run.is_none());
    }
}

#[test]
fn no_false_confirmation_after_budget_drop() {
    let mut s = Scene::new();
    s.run(disguise(0), "drop");
    assert!(s.cell.run.as_ref().unwrap().mask.is_none());
    assert_eq!(s.run(disguise(1), "").0, ["mask"]);
    for i in 2..=4 {
        assert!(s.run(disguise(i), "").0.is_empty());
    }
    assert!(s.cell.run.is_none());
    let mut s = Scene::new();
    s.run(view(0), "drop");
    assert!(s.cell.run.as_ref().unwrap().sent.is_none());
    assert_eq!(s.run(view(1), "").0, ["in"]);
}

#[test]
fn detector_interrupt_and_target_loss() {
    for dog in [true, false] {
        let mut s = Scene::new();
        s.run(disguise(0), "");
        let mut v = view(1);
        if dog {
            v["enemies"][1]["type"] = json!("DOG");
        } else {
            v["enemies"][0]["owner"] = json!("other");
        }
        let (o, a) = s.run(v, "");
        assert_eq!(o, ["r:1:stop:s1"]);
        assert_eq!(a.interrupted, 1);
        assert!(s.cell.run.is_none());
    }
    let mut s = Scene::new();
    let mut v = view(0);
    v["enemies"][1]["type"] = json!("DOG");
    let (o, a) = s.run(v, "");
    assert!(o.is_empty());
    assert!(a.events.contains(&"cell_wait_detector"));
}
#[test]
fn no_blind_entry_with_missing_action_or_quiet_target() {
    for mode in ["offer", "quiet"] {
        let mut v = view(0);
        if mode == "offer" {
            v["actions"] = json!([]);
        } else {
            v["enemies"].as_array_mut().unwrap().pop();
            v["actions"].as_array_mut().unwrap().pop();
        }
        assert!(Scene::new().run(v, "").0.is_empty());
    }
}
#[test]
fn value_changes_with_supply_and_exposed_powered_buildings() {
    let mut v = view(0);
    for (i, code) in ["NAPOWR", "NATECH", "TESLA"].into_iter().enumerate() {
        v["enemies"].as_array_mut().unwrap().push(json!({"id":code,"type":code,"category":"building","owner":"red","health":100,"x":14,"y":11+i}));
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":format!("in{code}"),"kind":"infiltrate","target":code,"unit":"s0"}));
    }
    assert_eq!(Scene::new().run(v.clone(), "").0, ["inNAPOWR"]);
    v["enemies"].as_array_mut().unwrap().pop();
    v["actions"].as_array_mut().unwrap().pop();
    assert_eq!(Scene::new().run(v.clone(), "").0, ["in"]);
    v["economy"]["credits"] = json!(3500);
    assert_eq!(Scene::new().run(v, "").0, ["inNATECH"]);
}

#[test]
fn remote_power_only_wins_for_a_live_attack_on_the_same_grid() {
    let mut v = view(0);
    v["enemies"].as_array_mut().unwrap().extend([
        json!({"id":"plant","type":"NAPOWR","category":"building","owner":"red","health":100,"x":15,"y":11}),
        json!({"id":"defense","type":"TESLA","category":"building","owner":"red","health":100,"x":53,"y":11})
    ]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"cut","kind":"infiltrate","target":"plant","unit":"s0"}));
    v["units"].as_array_mut().unwrap().extend([
        json!({"id":"c","type":"E1","category":"infantry","health":100,"x":49,"y":10}),
        json!({"id":"d","type":"E1","category":"infantry","health":100,"x":49,"y":11}),
    ]);
    for mode in [
        "live",
        "other",
        "retreat",
        "lost",
        "out-of-sight",
        "noncombatant",
        "reopen",
    ] {
        let mut sample = v.clone();
        match mode {
            "other" => sample["enemies"][3]["owner"] = json!("green"),
            "retreat" => sample["units"][4]["x"] = json!(20),
            "lost" => sample["units"][4]["health"] = json!(0),
            "out-of-sight" => {
                sample["enemies"].as_array_mut().unwrap().pop();
            }
            "noncombatant" => sample["units"][4]["type"] = json!("SPY"),
            _ => {}
        }
        let (orders, a) = Scene::new().run(sample, "");
        let strike = matches!(mode, "live" | "reopen");
        assert_eq!(
            orders,
            [if strike { "cut" } else { "in" }],
            "{mode} {:?}",
            a.events
        );
        assert_eq!(a.events.contains(&"cell_remote_power"), strike);
    }
    let book = rules();
    let w = World::read(&v).unwrap();
    let ids = Registry::default().advance(&w, &book);
    let intel = Intel::read(&w, &book, Default::default());
    let map = Geography::default();
    let mut t = Turn {
        w: &w,
        ids: &ids,
        book: &book,
        intel: &intel,
        map: &map,
        policy: Default::default(),
    };
    let grid = grid::Windows::read(&t);
    let plant = Cell(15, 11);
    assert!(grid.remote(Benefit::Power, "red", plant, 480));
    assert!(!grid.remote(Benefit::Power, "red", plant, 481));
    assert!(!grid.remote(Benefit::Cash, "red", plant, 120));
    t.policy = crate::options::Options::parse(["--ablate", "spy-grid"].map(Into::into))
        .unwrap()
        .policy;
    assert!(!grid::Windows::read(&t).remote(Benefit::Power, "red", plant, 120));
}

#[test]
fn train_only_on_real_offer_and_sufficient_cover() {
    let mut s = Scene::new();
    let mut v = view(0);
    v["units"][0]["type"] = json!("E1");
    v["actions"] = json!([{"id":"make","kind":"produce","type":"SPY","category":"infantry"}]);
    v["economy"]["credits"] = json!(2300);
    s.run(v.clone(), "");
    assert_eq!(s.want, [(225, "SPY".to_owned())]);
    v["production"] = json!([{"type":"SPY"}]);
    s.run(v, "");
    assert!(s.want.is_empty());
}

#[test]
#[ignore = "set BURO_RULES_INI"]
fn stock_spy_fields() {
    let b = Book::load(
        &Sources {
            base: Some(std::env::var_os("BURO_RULES_INI").unwrap().into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_eq!(b.spy_percent, 50);
    assert_eq!(b.spy_blackout, 1000);
    assert!(b.get("SPY", "infantry", 0, None).spy);
    for &c in REFINERY {
        let s = b.get(c, "building", 0, None);
        assert!(s.spyable && s.storage > 0);
    }
    for &c in LAB_CODES {
        assert!(b.get(c, "building", 0, None).spyable);
    }
    for &c in FACTORY {
        assert_eq!(b.get(c, "building", 0, None).factory, "vehicle");
    }
}
#[test]
fn shared_actors_fallback_and_recovery() {
    let mut s = Scene::new();
    let (o, a) = s.run(disguise(0), "shared");
    assert_eq!(o, ["mask"], "{:?}", a.events);
    assert!(!a.events.contains(&"spy_claim"));
    let mut v = view(1);
    v["enemies"][1]["type"] = json!("DOG");
    assert_eq!(s.run(v, "shared").0, ["r:1:stop:s1"]);
    for i in 2..=9 {
        let mut v = view(i);
        v["enemies"][1]["type"] = json!("DOG");
        assert!(s.run(v, "shared").0.is_empty());
    }
    assert_eq!(s.run(disguise(10), "shared").0, ["mask"]);
    let mut v = disguise(0);
    v["units"].as_array_mut().unwrap().pop();
    let (o, a) = Scene::new().run(v, "shared");
    assert_eq!(o, ["mask"], "{:?}", a.events);
    assert!(!a.events.contains(&"cell_disguise"));
}
#[test]
fn a_lone_spy_loses_the_entry_if_a_detector_appears_on_the_way() {
    let mut scene = Scene::new();
    let lone = |i| {
        let mut v = view(i);
        v["units"].as_array_mut().unwrap().truncate(1);
        v["actions"].as_array_mut().unwrap().truncate(1);
        v["enemies"].as_array_mut().unwrap().truncate(1);
        v
    };
    let mut unsafe_view = lone(0);
    unsafe_view["enemies"].as_array_mut().unwrap().push(json!({"id":"d","type":"DOG","category":"infantry","x":12,"y":12,"owner":"red","health":100}));
    let (orders, a) = scene.run(unsafe_view, "shared");
    assert!(orders.is_empty(), "{orders:?}");
    assert!(!a.events.contains(&"spy_claim"));
    let (orders, a) = scene.run(lone(1), "shared");
    assert_eq!(orders, ["in"], "{:?}", a.events);
    assert!(a.assault_sites.contains(&Cell(15, 10)));
    let mut interrupted = lone(2);
    interrupted["units"][0]["moving"] = json!(true);
    interrupted["enemies"].as_array_mut().unwrap().push(json!({"id":"dog","type":"DOG","category":"infantry","x":12,"y":12,"owner":"red","health":100}));
    let (orders, a) = scene.run(interrupted, "shared");
    assert_eq!(orders, ["r:2:stop:s2"], "{:?}", a.events);
    assert!(!a.assault_sites.contains(&Cell(15, 10)));
    let mut fresh = lone(3);
    fresh["actions"][0]["id"] = json!("new");
    assert_eq!(scene.run(fresh, "shared").0, ["new"]);
}

#[test]
fn a_direct_entry_offer_does_not_authorize_a_long_unscreened_crossing() {
    let mut scene = Scene::new();
    let mut v = view(0);
    for name in ["units", "actions", "enemies"] {
        v[name].as_array_mut().unwrap().truncate(1);
    }
    v["enemies"][0]["x"] = json!(29);
    let (orders, a) = scene.run(v, "shared");
    assert!(a.events.contains(&"spy_claim"), "{:?}", a.events);
    assert!(
        orders.iter().any(|k| k.starts_with("r:0:march:s0:")),
        "{orders:?}"
    );
    assert!(!orders.iter().any(|k| k == "in"));
    assert!(a.assault_sites.is_empty());
    // An old target alias cannot keep a running entry alive.
    let mut lost = view(1);
    lost["units"].as_array_mut().unwrap().truncate(1);
    lost["units"][0]["moving"] = json!(true);
    lost["actions"] = json!([]);
    lost["enemies"] = json!([]);
    let (orders, a) = scene.run(lost, "shared");
    assert_eq!(orders, ["r:1:stop:s1"]);
    assert!(a.assault_sites.is_empty());
}

#[test]
fn moving_with_screen_is_not_a_cover_order() {
    let mut v = view(0);
    v["units"][0]["x"] = json!(5);
    v["enemies"][0]["x"] = json!(24);
    let (o, a) = Scene::new().run(v, "");
    assert!(a.events.contains(&"cell_follow"));
    assert_eq!(o.len(), 1);
    assert!(o[0].starts_with("r:0:march:s0:"));
    assert_eq!(a.occupied.len(), 1);
}
#[test]
fn progress_timeout_and_recovery() {
    let mut s = Scene::new();
    for i in 0..=10 {
        let mut v = view(i);
        v["actions"] = json!([]);
        let (_, a) = s.run(v, "");
        assert_eq!(a.events.contains(&"cell_break"), i == 10);
    }
    assert!(s.cell.run.is_none());
}
#[test]
fn brief_contact_can_end_before_entry_without_permanent_license() {
    for idle in [1u32, 7] {
        let mut s = Scene::new();
        let mut d = view(0);
        d["enemies"][1]["type"] = json!("DOG");
        assert!(s.run(d, "").1.events.contains(&"cell_wait_detector"));
        let mut v = disguise(1);
        v["enemies"][1]["x"] = json!(25);
        assert_eq!(s.run(v, "").0, ["mask"]);
        for i in 2..idle + 2 {
            let mut v = view(i);
            v["enemies"].as_array_mut().unwrap().pop();
            v["actions"] = json!([]);
            assert!(s.run(v, "").0.is_empty());
        }
        let mut v = view(idle + 2);
        v["enemies"].as_array_mut().unwrap().pop();
        v["actions"].as_array_mut().unwrap().pop();
        let (o, _) = s.run(v, "");
        assert_eq!(o == ["in"], idle == 1);
    }
}
