use super::*;
use crate::{
    execute::{dispatched, resolve},
    rules::{Book, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::json;

mod field;
mod shore;

fn needs(t: &Turn) -> Vec<(u8, &'static str)> {
    super::needs(t, &Airspace::assess(t))
}

fn book() -> Book {
    compile(
        r#"
[AircraftTypes]
2=BEAG
3=ORCA
4=FALC
5=HORNET
[VehicleTypes]
5=MTNK
6=DEST
7=AEGIS
8=SHAD
9=DRED
10=DISK
12=ZEP
[BuildingTypes]
4=GAAIRC
5=GAWEAP
6=GAREFN
7=GAYARD
8=NASAM
[GAAIRC]
NumberOfDocks=4
Power=-50
Cost=1000
[BEAG]
Primary=B
Cost=1200
Speed=14
Ammo=1
Strength=200
[ORCA]
Primary=H
Cost=1200
Speed=14
Ammo=1
Strength=200
[HORNET]
Primary=B
Speed=14
Ammo=1
Strength=200
[FALC]
Primary=H
Speed=14
Ammo=1
Strength=200
[B]
Damage=200
Range=6
ROF=20
[H]
Damage=150
Range=6
ROF=20
[GAWEAP]
Strength=380
Cost=2000
[GAREFN]
DockUnload=yes
NumberOfDocks=1
Strength=1000
Cost=2000
[MTNK]
Primary=Gun
Speed=7
Strength=300
Cost=700
[DEST]
Primary=B
Naval=yes
Speed=7
Strength=600
Cost=1000
[AEGIS]
Primary=Flak
Naval=yes
Speed=7
Strength=600
Cost=1200
[SHAD]
Primary=B
Speed=10
BalloonHover=yes
Passengers=5
[DISK]
Primary=B
Speed=12
Cost=1750
BalloonHover=yes
[ZEP]
Primary=B
Armor=light
Speed=5
Strength=2000
Cost=2000
BalloonHover=yes
[DRED]
Primary=Launcher
Naval=yes
Speed=5
[Launcher]
Damage=1
Range=25
ROF=80
Spawner=yes
[NASAM]
Primary=Flak
Power=-50
Powered=yes
[BuildingTypes]
11=GAPOWR
12=FREEAA
13=YAPOWR
[YAPOWR]
Power=150
Strength=700
[GAPOWR]
Power=200
Strength=750
[FREEAA]
Primary=Flak
Power=0
Powered=yes
[VehicleTypes]
11=ROVER
[ROVER]
Primary=Flak
Strength=175
Speed=7
[GAYARD]
Cost=1000
Power=-25
[FV]
Cost=600
[InfantryTypes]
7=DESO
8=JUMPJET
[DESO]
Strength=150
Armor=plate
Primary=Beam
Secondary=Field
Deployer=yes
DeployFire=yes
[Beam]
Damage=125
Range=6
ROF=50
[Field]
Damage=1
RadLevel=500
Warhead=Zone
Range=4
ROF=60
[Zone]
CellSpread=10
Radiation=yes
[JUMPJET]
Primary=Rifle
BalloonHover=yes
Speed=9
Strength=125
[Rifle]
Damage=25
Range=5
ROF=30
"#,
    )
}
fn base(i: u32, n: usize) -> Value {
    let mut units = vec![];
    let mut actions = vec![];
    for j in 0..n {
        let id = format!("a{i}_{j}");
        units.push(json!({"id":id,"x":6,"y":7+j,"category":"aircraft","type":"BEAG","health":100}));
        actions.push(json!({"kind":"attack","id":format!("strike{i}_{j}"),"unit":id,"target":format!("e{i}")}));
    }
    json!({"tick":i,"frame":16*i,"maxOrdersPerStep":5,"rally":[5,7],"units":units,
        "buildings":[{"id":"pad","x":5,"y":7,"type":"GAAIRC","category":"building"},
         {"id":"ref","x":6,"y":6,"type":"GAREFN","category":"building"}],
        "production":[],"neutralBuildings":[],"actions":actions,"terrain":[],"exploredTerrain":[],
        "players":[{"own":true,"country":"Alliance"}],
        "enemies":[{"id":format!("e{i}"),"x":22,"y":7,"type":"GAWEAP","category":"building","owner":"foe","health":100}],
        "economy":{"credits":5000,"powerOutput":200,"powerDrain":100}})
}

fn add(v: &mut Value, k: &str, item: Value) {
    v[k].as_array_mut().unwrap().push(item);
}
fn offer(v: &mut Value, code: &str) {
    add(
        v,
        "actions",
        json!({"id":format!("p{code}"),"kind":"produce","type":code}),
    );
}
fn tank(v: &mut Value, x: i32) {
    add(
        v,
        "units",
        json!({"id":format!("u{x}"),"x":x,"y":7,"category":"vehicle","type":"MTNK","health":100}),
    );
}
fn water_rect(v: &mut Value, width: i32, height: i32) {
    for x in 6..6 + width {
        for y in 7..7 + height {
            add(v, "terrain", json!({"x":x,"y":y,"kind":2}));
        }
    }
}

struct Scene {
    state: AirSea,
    book: Book,
    reg: Registry,
    map: Geography,
    no_cover: bool,
    no_shift: bool,
    no_intercept: bool,
    trophy: bool,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            state: Default::default(),
            book: book(),
            no_cover: false,
            no_shift: false,
            no_intercept: false,
            trophy: false,
            reg: Default::default(),
            map: Default::default(),
        }
    }
}
struct ResultView {
    orders: Vec<String>,
    tasks: Activity,
    needs: Vec<(u8, &'static str)>,
}
impl Scene {
    fn step(&mut self, v: Value, island: bool, lock: bool, send: bool) -> ResultView {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let mut intel = Intel::read(&w, &self.book, Default::default());
        if island {
            intel.directive.opening = Opening::Island;
        }
        if self.trophy {
            intel
                .knowledge
                .contacts
                .push(crate::memory::Contact::house("GAWEAP", Cell(55, 7)));
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &self.map,
            book: &self.book,
            policy: if self.no_cover || self.no_shift || self.no_intercept {
                let mut args = vec![];
                for flag in [
                    self.no_cover.then_some("air-cover"),
                    self.no_shift.then_some("siege-shift"),
                    self.no_intercept.then_some("field-intercept"),
                ]
                .into_iter()
                .flatten()
                {
                    args.push("--ablate".into());
                    args.push(flag.into());
                }
                crate::options::Options::parse(args).unwrap().policy
            } else {
                Default::default()
            },
        };
        let mut tasks = Activity::default();
        if lock {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = vec![];
        self.state.plan(&t, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        let sent = if send { &orders[..] } else { &[] };
        self.state.submitted(&t, sent, &dispatched(&t, sent));
        ResultView {
            orders,
            tasks,
            needs: needs(&t),
        }
    }
    fn advance(&mut self, v: Value) -> ResultView {
        self.step(v, false, false, true)
    }
}

#[test]
fn a_joint_sortie_survives_duplicate_queue_bids_and_a_full_column() {
    for (limit, expected) in [(16, 2), (3, 2), (2, 0)] {
        let mut v = base(0, 2);
        v["maxOrdersPerStep"] = json!(limit);
        add(
            &mut v,
            "actions",
            json!({"id":"produce","kind":"produce","type":"MTNK","category":"vehicle"}),
        );
        for i in 0..20 {
            add(
                &mut v,
                "units",
                json!({"id":format!("m{i}"),"type":"MTNK","category":"vehicle","x":2,"y":20+i,"health":100,"capabilities":["march"]}),
            );
        }
        let mut s = Scene::default();
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        let ids = Registry::default().advance(&w, &s.book);
        let intel = Intel::read(&w, &s.book, Default::default());
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map: &s.map,
            book: &s.book,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let mut plan = vec![(231, Intent::Offered(&v["actions"][2])); 24];
        s.state.plan(&t, &mut a, &mut plan);
        plan.extend(
            w.units
                .iter()
                .skip(2)
                .map(|&u| (166, Intent::Route(u, Cell(12, 10), false))),
        );
        let sent = resolve(&w, plan);
        s.state.submitted(&t, &sent, &dispatched(&t, &sent));
        assert_eq!(sent.len(), limit);
        assert_eq!(sent[0], "produce");
        assert_eq!(
            sent.iter().filter(|s| s.starts_with("strike")).count(),
            expected
        );
        assert_eq!(s.state.live.len(), expected);
    }
}

#[test]
fn joint_wing_and_ground_support() {
    let mut s = Scene::default();
    let first = s.advance(base(0, 3));
    assert_eq!(first.orders, ["strike0_0", "strike0_1"]);
    assert_eq!(first.tasks.events, ["wing_claim", "wing_claim"]);
    assert_eq!(s.state.live.len(), 2);
    let mut next = base(1, 2);
    next["enemies"][0]["health"] = json!(60);
    let state = s.advance(next);
    assert!(state.orders.is_empty());
    assert_eq!(state.tasks.verified, 0);
    assert!(state.tasks.events.contains(&"sortie_target_hp_down"));
    let mut lone = base(0, 1);
    assert!(Scene::default().advance(lone.clone()).orders.is_empty());
    tank(&mut lone, 16);
    assert_eq!(Scene::default().advance(lone).orders, ["strike0_0"]);
}

#[test]
fn conserve_aircraft_around_known_aa() {
    for (x, y, expected) in [(14, 7, 0), (15, 16, 0), (14, 18, 2), (39, 7, 2)] {
        let mut v = base(0, 2);
        add(
            &mut v,
            "enemies",
            json!({"id":"aa","x":x,"y":y,"type":"NASAM","category":"building"}),
        );
        assert_eq!(
            Scene::default().advance(v).orders.len(),
            expected,
            "{x} {y}"
        );
    }
    assert!(distance_to_path(Cell(0, 0), Cell(0, 0), Cell(0, 0), 3));
    assert!(!distance_to_path(Cell(511, 511), Cell(0, 0), Cell(0, 0), 3));
}

#[test]
fn no_alias_reuse_or_assumed_kill() {
    let mut s = Scene::default();
    assert_eq!(s.advance(base(0, 2)).orders.len(), 2);
    let mut v = base(1, 2);
    v["enemies"][0]["owner"] = json!("other");
    let changed = s.advance(v);
    assert_eq!(changed.tasks.interrupted, 2);
    assert!(s.state.live.is_empty() && changed.orders.is_empty());
    assert_eq!(changed.tasks.verified, 0);
    assert_eq!(s.advance(base(8, 2)).orders.len(), 2);
    let mut absent = base(9, 0);
    absent["enemies"] = json!([]);
    let gone = s.advance(absent);
    assert_eq!(gone.tasks.interrupted, 2);
    assert!(s.state.live.is_empty());
}

#[test]
fn expired_near_pad_is_not_proof_of_rearm() {
    let mut s = Scene::default();
    s.advance(base(0, 2));
    let step = s.advance(base(3, 2));
    assert_eq!(step.tasks.events, ["sortie_near_pad", "sortie_near_pad"]);
    assert!(s.state.live.is_empty() && step.orders.is_empty());
    assert!(s.advance(base(4, 2)).orders.is_empty());
    assert_eq!(s.advance(base(6, 2)).orders.len(), 2);
}

#[test]
fn no_specialist_transport_or_missile_orders() {
    for code in ["HORNET", "FALC", "SHAD", "V3ROCKET", "unknown"] {
        let mut v = base(0, 2);
        for u in v["units"].as_array_mut().unwrap() {
            u["type"] = json!(code);
        }
        assert!(Scene::default().advance(v).orders.is_empty(), "{code}");
    }
    let mut s = Scene::default();
    assert!(s.step(base(0, 2), false, true, true).orders.is_empty());
    assert_eq!(s.step(base(1, 2), false, false, false).orders.len(), 2);
    assert!(s.state.live.is_empty());
    let mut v = base(2, 2);
    v["actions"] = json!([]);
    assert!(s.advance(v).orders.is_empty());
}

#[test]
fn dock_budget_country_and_power() {
    let mut v = base(0, 0);
    for code in ["BEAG", "ORCA"] {
        offer(&mut v, code);
    }
    tank(&mut v, 7);
    assert_eq!(Scene::default().advance(v.clone()).needs, [(232, "BEAG")]);
    for cash in [2299, 2300] {
        let mut row = v.clone();
        row["economy"]["credits"] = json!(cash);
        assert_eq!(
            Scene::default().advance(row).needs.len(),
            usize::from(cash == 2300)
        );
    }
    v["players"][0]["country"] = json!("Americans");
    tank(&mut v, 8);
    assert_eq!(Scene::default().advance(v.clone()).needs, [(215, "ORCA")]);
    v["economy"]["powerOutput"] = json!(1);
    assert!(Scene::default().advance(v).needs.is_empty());
    let mut full = base(0, 4);
    tank(&mut full, 8);
    offer(&mut full, "BEAG");
    assert!(Scene::default().advance(full).needs.is_empty());
}

#[test]
fn connected_water_and_shipyard_request() {
    for (width, height, island, expected) in [
        (0, 0, true, false),
        (32, 1, true, false),
        (4, 7, true, false),
        (4, 8, true, true),
        (4, 8, false, false),
    ] {
        let mut v = base(0, 0);
        water_rect(&mut v, width, height);
        offer(&mut v, "GAYARD");
        let result = Scene::default().step(v, island, false, true);
        assert_eq!(
            result.needs.contains(&(225, "GAYARD")),
            expected,
            "{width} {height} {island}"
        );
    }
}

#[test]
fn coast_standoff_and_inland_rejection() {
    for (code, x, expected) in [
        ("DEST", 11, true),
        ("DEST", 15, false),
        ("DRED", 22, true),
        ("DRED", 33, false),
    ] {
        let mut v = base(0, 1);
        v["units"][0]["type"] = json!(code);
        v["units"][0]["category"] = json!("naval");
        v["enemies"][0]["x"] = json!(x);
        water_rect(&mut v, 4, 4);
        assert_eq!(
            !Scene::default().advance(v).orders.is_empty(),
            expected,
            "{code} {x}"
        );
    }
}

#[test]
fn anti_air_and_island_escort_never_bypass_offers() {
    let mut v = base(0, 0);
    add(
        &mut v,
        "buildings",
        json!({"id":"yard","x":6,"y":7,"category":"building","type":"GAYARD"}),
    );
    add(
        &mut v,
        "enemies",
        json!({"id":"sky","x":8,"y":12,"category":"aircraft","type":"BEAG"}),
    );
    assert!(
        Scene::default()
            .step(v.clone(), true, false, true)
            .needs
            .is_empty()
    );
    for c in ["FV", "DEST", "AEGIS"] {
        offer(&mut v, c);
    }
    let r = Scene::default().step(v, true, false, true);
    assert_eq!(r.needs, [(234, "FV"), (233, "AEGIS"), (224, "DEST")]);
}

#[test]
fn return_only_uses_a_current_move_candidate() {
    let mut s = Scene::default();
    let mut first = base(0, 1);
    first["enemies"][0]["health"] = json!(35);
    assert_eq!(s.advance(first).orders, ["strike0_0"]);
    let mut airborne = base(1, 1);
    airborne["units"][0]["x"] = json!(10);
    airborne["enemies"][0]["health"] = json!(35);
    assert!(s.advance(airborne).orders.is_empty());
    let mut danger = base(2, 1);
    danger["units"][0]["x"] = json!(13);
    danger["units"][0]["health"] = json!(33);
    danger["units"][0]["capabilities"] = json!(["enter"]);
    danger["terrain"] = json!([{"x":10,"y":7,"kind":0}]);
    danger["actions"] = json!([{"id":"near","kind":"move","unit":"a2_0","x":10,"y":7}]);
    let diverted = s.advance(danger);
    assert_eq!(diverted.orders, ["near"]);
    assert_eq!(diverted.tasks.events, ["sortie_return_attempt"]);
    let mut near = base(3, 1);
    near["units"][0]["x"] = json!(10);
    let back = s.advance(near);
    assert_eq!(back.tasks.events, ["sortie_return_offset"]);
    assert!(s.state.live.is_empty());
    assert_eq!(back.tasks.verified, 0);
}

#[test]
fn unconfirmed_order_expires_and_can_be_reassigned() {
    let mut s = Scene::default();
    let make = |i| {
        let mut row = base(i, 1);
        row["units"][0]["type"] = json!("DISK");
        row["units"][0]["category"] = json!("vehicle");
        row
    };
    assert_eq!(s.advance(make(0)).orders, ["strike0_0"]);
    assert!(s.advance(make(4)).orders.is_empty());
    let expired = s.advance(make(5));
    assert_eq!(expired.tasks.events, ["sortie_expired"]);
    assert_eq!(expired.tasks.interrupted, 1);
    assert_eq!(s.advance(make(7)).orders, ["strike7_0"]);
}
fn protected(i: u32) -> Value {
    let mut v = base(i, 2);
    add(
        &mut v,
        "enemies",
        json!({"id":format!("aa{i}"),"type":"NASAM","category":"building","x":16,"y":8,"owner":"foe","health":100}),
    );
    add(
        &mut v,
        "enemies",
        json!({"id":format!("grid{i}"),"type":"GAPOWR","category":"building","x":28,"y":5,"owner":"foe","health":100}),
    );
    v
}
#[test]
fn ground_priority_only_for_same_owner_decisive_power() {
    let mut s = Scene::default();
    let r = s.advance(protected(0));
    assert!(r.orders.is_empty());
    assert_eq!(r.tasks.occupied.len(), 2);
    assert_eq!(r.tasks.air_targets["aa0"], 1650);
    assert_eq!(r.tasks.air_targets["grid0"], 1450);
    let mut v = protected(1);
    v["enemies"][2]["owner"] = json!("other");
    let a = s.advance(v).tasks;
    assert_eq!(a.air_targets.len(), 1);
    assert!(a.air_targets.contains_key("aa1"));
    let mut v = protected(2);
    add(
        &mut v,
        "enemies",
        json!({"id":"other","type":"GAPOWR","owner":"foe","category":"building","x":25,"y":12,"health":100}),
    );
    let a = s.advance(v).tasks;
    assert_eq!(a.air_targets.len(), 1);
    let mut v = protected(3);
    v["enemies"].as_array_mut().unwrap().pop();
    let r = s.advance(v);
    assert!(r.orders.is_empty());
    assert!(r.tasks.air_targets.contains_key("aa3"));
}
#[test]
fn mobile_unpowered_and_other_sides_prevent_grid_shortcut() {
    for (kind, owner, category) in [
        ("ROVER", "foe", "vehicle"),
        ("FREEAA", "foe", "building"),
        ("NASAM", "other", "building"),
    ] {
        let mut v = protected(0);
        add(
            &mut v,
            "enemies",
            json!({"id":"extra","type":kind,"category":category,"x":17,"y":9,"owner":owner,"health":100}),
        );
        let r = Scene::default().advance(v);
        assert!(r.orders.is_empty());
        assert!(r.tasks.air_targets.contains_key("extra"), "{kind}");
        assert!(!r.tasks.air_targets.contains_key("grid0"));
    }
}
#[test]
fn stale_aa_only_blocks_and_expires() {
    let mut s = Scene::default();
    s.advance(protected(0));
    for i in 1..20 {
        let r = s.advance(base(i, 2));
        assert!(r.orders.is_empty());
        assert!(r.tasks.air_targets.is_empty());
    }
    assert_eq!(s.advance(base(20, 2)).orders.len(), 2);
    let mut s = Scene::default();
    s.advance(protected(0));
    let mut v = base(1, 2);
    add(
        &mut v,
        "buildings",
        json!({"id":"ours","x":16,"y":8,"type":"NASAM","category":"building","health":100}),
    );
    assert_eq!(s.advance(v).orders.len(), 2);
}
#[test]
fn mobile_aa_shorter_window_and_cell_refresh() {
    let mut s = Scene::default();
    let mut v = protected(0);
    v["enemies"][1]["type"] = json!("ROVER");
    v["enemies"][1]["category"] = json!("vehicle");
    assert!(s.advance(v).orders.is_empty());
    assert!(s.advance(base(1, 2)).orders.is_empty());
    assert_eq!(s.advance(base(4, 2)).orders.len(), 2);
    let mut s = Scene::default();
    s.advance(protected(0));
    let mut v = base(1, 2);
    add(&mut v, "terrain", json!({"x":16,"y":8,"kind":0}));
    assert_eq!(s.advance(v).orders.len(), 2);
}
#[test]
fn air_cover_ablation_preserves_old_hard_veto() {
    let mut s = Scene {
        no_cover: true,
        ..Default::default()
    };
    let r = s.advance(protected(0));
    assert!(r.tasks.air_targets.is_empty() && r.orders.is_empty());
    assert_eq!(s.advance(base(1, 2)).orders.len(), 2);
}
#[test]
fn attrition_requires_confirmed_sortie_and_aggregate_decrease() {
    let mut s = Scene::default();
    s.advance(base(0, 2));
    let r = s.advance(base(1, 0));
    assert!(r.tasks.events.contains(&"wing_attrition_pause"));
    for i in 2..=16 {
        assert!(s.advance(base(i, 2)).orders.is_empty());
    }
    assert_eq!(s.advance(base(17, 2)).orders.len(), 2);
    let mut s = Scene::default();
    s.step(base(0, 2), false, false, false);
    assert!(s.advance(base(1, 0)).tasks.events.is_empty());
    assert_eq!(s.advance(base(2, 2)).orders.len(), 2);
    let mut v = base(0, 2);
    v["units"][0]["health"] = json!(60);
    assert!(Scene::default().advance(v).orders.is_empty());
}
#[test]
fn uncertain_second_producer_prevents_power_bonus() {
    for (code, hp) in [("GAPOWR", 24), ("YAPOWR", 20)] {
        let mut v = protected(0);
        add(
            &mut v,
            "enemies",
            json!({"id":"other","x":30,"y":6,"type":code,"owner":"foe","health":hp,"category":"building"}),
        );
        let r = Scene::default().advance(v);
        assert!(!r.tasks.air_targets.contains_key("grid0"), "{code}");
        assert!(r.tasks.air_targets.contains_key("aa0"));
        assert!(r.orders.is_empty());
    }
}
#[test]
fn shared_power_for_multiple_aa_positions_and_alias_refresh() {
    let mut s = Scene::default();
    let mut v = protected(0);
    add(
        &mut v,
        "enemies",
        json!({"id":"two","x":12,"y":7,"type":"NASAM","owner":"foe","health":100,"category":"building"}),
    );
    let r = s.advance(v);
    assert_eq!(r.tasks.air_targets["grid0"], 2500);
    let mut v = protected(1);
    v["enemies"][1]["x"] = json!(39);
    add(&mut v, "terrain", json!({"x":12,"y":7,"kind":0}));
    add(&mut v, "terrain", json!({"x":16,"y":8,"kind":0}));
    let r = s.advance(v);
    assert!(r.tasks.air_targets.is_empty());
    assert_eq!(r.orders.len(), 2);
}
#[test]
fn siege_shift_requests_heavy_air_during_stall_and_allows_single_aa_for_zep() {
    let mut v = base(0, 1);
    v["units"][0]["type"] = json!("DISK");
    v["units"][0]["category"] = json!("vehicle");
    add(
        &mut v,
        "enemies",
        json!({"id":"aa1","type":"NASAM","category":"building","x":15,"y":7,"owner":"foe","health":100}),
    );
    offer(&mut v, "DISK");
    let w = World::read(&v).unwrap();
    let map = Geography::default();
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &book());
    let b = book();
    let mut intel = Intel::read(&w, &b, Default::default());
    intel.directive.development.stalled = true;
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        map: &map,
        book: &b,
        policy: Default::default(),
    };
    assert!(needs(&t).contains(&(228, "DISK")));
    let mut air = AirSea::default();
    let mut tasks = Activity::default();
    let mut out = vec![];
    air.plan(&t, &mut tasks, &mut out);
    assert_eq!(resolve(&w, out), ["strike0_0"]);

    // Counterexample: ablating siege-shift blocks DISK both in needs and against single AA.
    let policy = crate::options::Options::parse(["--ablate", "siege-shift"].map(Into::into))
        .unwrap()
        .policy;
    let t_off = Turn { policy, ..t };
    assert!(!needs(&t_off).contains(&(228, "DISK")));
    let mut air_off = AirSea::default();
    let mut tasks_off = Activity::default();
    let mut out_off = vec![];
    air_off.plan(&t_off, &mut tasks_off, &mut out_off);
    assert!(resolve(&w, out_off).is_empty());
}

fn amphibious_book() -> Book {
    compile(
        r#"
[VehicleTypes]
1=MTNK
2=DEST
3=LCRF
[BuildingTypes]
1=GAYARD
2=GAREFN
3=GAWEAP
[MTNK]
Primary=Gun
Cost=700
Strength=300
Speed=7
Size=2
[Gun]
Damage=90
ROF=45
Range=5
[DEST]
Primary=Gun
Naval=yes
Cost=1000
Strength=600
Speed=7
[LCRF]
Naval=yes
SpeedType=Hover
MovementZone=Amphibious
Passengers=12
SizeLimit=6
Cost=600
Strength=300
Speed=6
[GAYARD]
Cost=1000
Power=-25
[GAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=2000
[GAWEAP]
Cost=2000
"#,
    )
}

#[test]
fn cut_off_switches_needs_to_amphibious_and_naval_maneuvers_into_range() {
    let b = amphibious_book();
    let mut v = base(0, 0);
    v["buildings"] = json!([
        {"id":"ref","x":6,"y":6,"type":"GAREFN","category":"building"},
        {"id":"yard","x":7,"y":8,"type":"GAYARD","category":"building"}
    ]);
    v["units"] = json!([
        {"id":"s1","x":8,"y":8,"type":"DEST","category":"naval","health":100,"capabilities":["march","attack_march"]}
    ]);
    v["enemies"] = json!([
        {"id":"es","x":20,"y":8,"type":"DEST","category":"naval","owner":"foe","health":100}
    ]);
    water_rect(&mut v, 16, 6);
    offer(&mut v, "LCRF");
    let w = World::read(&v).unwrap();
    let mut map = Geography::default();
    map.update(&w);
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &b);
    let mut intel = Intel::read(&w, &b, Default::default());
    intel.directive.operation.blocked = true;
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        map: &map,
        book: &b,
        policy: Default::default(),
    };
    assert!(needs(&t).contains(&(227, "LCRF")));
    let mut air = AirSea::default();
    let mut tasks = Activity::default();
    let mut out = vec![];
    air.plan(&t, &mut tasks, &mut out);
    let orders = resolve(&w, out);
    assert!(
        orders.iter().any(|o| o.starts_with("r:0:attack_march:s1:")),
        "{orders:?}"
    );
    assert!(tasks.events.contains(&"naval_advance"));

    // Counterexample: ablating amphibious disables both cut_off transport request and maneuver
    let policy = crate::options::Options::parse(["--ablate", "amphibious"].map(Into::into))
        .unwrap()
        .policy;
    let t_off = Turn { policy, ..t };
    assert!(!needs(&t_off).contains(&(227, "LCRF")));
    let mut air_off = AirSea::default();
    let mut tasks_off = Activity::default();
    let mut out_off = vec![];
    air_off.plan(&t_off, &mut tasks_off, &mut out_off);
    assert!(resolve(&w, out_off).is_empty());
}

#[test]
fn multi_hovercraft_convoy_boards_crosses_beaches_and_unloads() {
    let b = amphibious_book();
    let mut reg = Registry::default();
    let mut map = Geography::default();
    let mut air = AirSea::default();

    let mut terrain = vec![];
    for x in 4..=34 {
        for y in 4..=12 {
            let kind = if (8..=28).contains(&x) { 2 } else { 0 };
            terrain.push(json!({"x":x,"y":y,"kind":kind}));
        }
    }
    let step = |reg: &mut Registry,
                map: &mut Geography,
                air: &mut AirSea,
                frame: u32,
                units: Value,
                actions: Value,
                island: bool| {
        let v = json!({
            "tick": frame / 16, "frame": frame, "maxOrdersPerStep": 8, "rally": [6, 7],
            "units": units,
            "buildings": [{"id":"ref","x":5,"y":6,"type":"GAREFN","category":"building"}],
            "enemies": [{"id":"e0","x":31,"y":7,"type":"GAWEAP","category":"building","owner":"foe","health":100}],
            "neutralBuildings": [],
            "actions": actions,
            "terrain": terrain,
            "exploredTerrain": [],
            "production": [],
            "economy": {"credits": 3000, "powerOutput": 200, "powerDrain": 100}
        });
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = reg.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, Default::default());
        if island {
            intel.directive.opening = Opening::Island;
        }
        let t = Turn {
            w: &w,
            ids: &ids,
            intel: &intel,
            map,
            book: &b,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        air.plan(&t, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        air.submitted(&t, &orders, &dispatched(&t, &orders));
        (orders, tasks.events)
    };

    // Counterexample: on normal connected land map, ferry stays completely silent
    let (land_o, land_e) = step(
        &mut Registry::default(),
        &mut Geography::default(),
        &mut AirSea::default(),
        0,
        json!([
            {"id":"h1","x":9,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"t1","x":7,"y":7,"type":"MTNK","category":"vehicle","health":100,"capabilities":["march"]}
        ]),
        json!([{"id":"b1","kind":"board","unit":"t1","target":"h1"}]),
        false,
    );
    assert!(land_o.is_empty() && !land_e.contains(&"ferry_claim"));

    // 1) Staging & boarding 2 hovercraft at home shore (never emits enter)
    let (o0, e0) = step(
        &mut reg,
        &mut map,
        &mut air,
        0,
        json!([
            {"id":"h1","x":8,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"h2","x":8,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"t1","x":7,"y":7,"type":"MTNK","category":"vehicle","health":100,"capabilities":["march"]},
            {"id":"t2","x":7,"y":8,"type":"MTNK","category":"vehicle","health":100,"capabilities":["march"]}
        ]),
        json!([]),
        true,
    );
    assert!(e0.contains(&"ferry_claim"));
    assert!(o0.iter().all(|o| !o.contains(":enter:")));

    // Step 2: board offers appear -> both board
    let (o1, _) = step(
        &mut reg,
        &mut map,
        &mut air,
        16,
        json!([
            {"id":"h1","x":8,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"h2","x":8,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"t1","x":7,"y":7,"type":"MTNK","category":"vehicle","health":100,"capabilities":["march"]},
            {"id":"t2","x":7,"y":8,"type":"MTNK","category":"vehicle","health":100,"capabilities":["march"]}
        ]),
        json!([
            {"id":"b1","kind":"board","unit":"t1","target":"h1"},
            {"id":"b2","kind":"board","unit":"t2","target":"h2"}
        ]),
        true,
    );
    assert!(
        o1.contains(&"b1".to_string()) && o1.contains(&"b2".to_string()),
        "{o1:?}"
    );

    // Step 3: tanks vanished -> boarded; no more idle tanks -> convoy WaitingConvoy -> Crossing
    let (o2, e2) = step(
        &mut reg,
        &mut map,
        &mut air,
        32,
        json!([
            {"id":"h1","x":8,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"h2","x":8,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]}
        ]),
        json!([]),
        true,
    );
    assert!(e2.contains(&"ferry_boarded"));
    assert!(o2.is_empty()); // entered WaitingConvoy on frame 32

    let (o3, e3) = step(
        &mut reg,
        &mut map,
        &mut air,
        48,
        json!([
            {"id":"h1","x":8,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"h2","x":8,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]}
        ]),
        json!([]),
        true,
    );
    assert!(e3.contains(&"ferry_launch"));
    assert!(o3.iter().any(|o| o.starts_with("r:3:march:h1:")), "{o3:?}");
    assert!(o3.iter().any(|o| o.starts_with("r:3:march:h2:")), "{o3:?}");

    // Step 4: cross at realistic speed (<= 3 cells / 16 frames for Speed=6), then on water near enemy shore without unload offer
    let mut f = 64;
    for x in [11, 14, 17, 20, 23, 26, 28] {
        let (ox, _) = step(
            &mut reg,
            &mut map,
            &mut air,
            f,
            json!([
                {"id":"h1","x":x,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
                {"id":"h2","x":x,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]}
            ]),
            json!([]),
            true,
        );
        assert!(ox.iter().all(|o| !o.contains("unload")), "x={x} {ox:?}");
        f += 16;
    }

    // Step 5: beached on dry shore with unload offer -> unloads!
    let (o5, _) = step(
        &mut reg,
        &mut map,
        &mut air,
        f,
        json!([
            {"id":"h1","x":29,"y":7,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]},
            {"id":"h2","x":29,"y":8,"type":"LCRF","category":"naval","health":100,"capabilities":["march","stop"]}
        ]),
        json!([
            {"id":"u1","kind":"unload","unit":"h1"},
            {"id":"u2","kind":"unload","unit":"h2"}
        ]),
        true,
    );
    assert!(
        o5.contains(&"u1".to_string()) && o5.contains(&"u2".to_string()),
        "{o5:?}"
    );
}

fn zep_view(i: u32, enemy: &str, x: i32, action: bool) -> Value {
    let mut v = base(i, 0);
    v["units"] = json!([{"id":"z","x":6,"y":7,"type":"ZEP","category":"vehicle","health":100,"capabilities":["march","attack_march"]}]);
    v["enemies"] = json!([{"id":enemy,"x":x,"y":7,"type":"GAWEAP","category":"building","owner":"foe","health":100}]);
    if action {
        v["actions"] = json!([{"id":"hit","kind":"attack","unit":"z","target":enemy}]);
    }
    v
}

#[test]
fn heavy_air_raids_toward_enemy_structures_and_accepts_aa() {
    let mut s = Scene::default();
    let r = s.advance(zep_view(0, "foe", 40, false));
    assert_eq!(r.tasks.events, ["air_raid_move"]);
    assert_eq!(r.orders.len(), 1);
    assert!(
        r.orders[0].starts_with("r:0:attack_march:z:"),
        "{:?}",
        r.orders
    );
    assert!(r.tasks.occupied.len() == 1);

    let mut v = zep_view(1, "foe", 40, true);
    add(
        &mut v,
        "enemies",
        json!({"id":"aa","x":20,"y":7,"type":"NASAM","category":"building","owner":"foe","health":100}),
    );
    let attacked = Scene::default().advance(v);
    assert!(
        attacked.orders.contains(&"hit".to_owned()),
        "{:?}",
        attacked.orders
    );
    assert!(attacked.tasks.events.contains(&"air_support_claim"));
}

#[test]
fn heavy_air_raid_respects_ablation_and_does_not_return_home_after_a_kill() {
    let mut off = Scene {
        no_shift: true,
        ..Default::default()
    };
    assert!(off.advance(zep_view(0, "foe", 40, false)).orders.is_empty());

    let mut s = Scene::default();
    let first = s.advance(zep_view(0, "foe", 14, true));
    assert_eq!(first.orders, ["hit"]);
    let next = s.advance(zep_view(1, "next", 40, false));
    assert!(
        next.tasks.events.contains(&"sortie_released"),
        "{:?}",
        next.tasks.events
    );
    assert!(
        next.tasks.events.contains(&"air_raid_move"),
        "{:?}",
        next.tasks.events
    );
    assert!(!next.tasks.events.contains(&"sortie_return_attempt"));
    assert!(
        next.orders[0].starts_with("r:1:attack_march:z:"),
        "{:?}",
        next.orders
    );
}

fn island_book() -> Book {
    compile(
        r#"
[InfantryTypes]
0=ENGINEER
1=JUMPJET
[VehicleTypes]
0=SHAD
1=LCRF
2=MTNK
[BuildingTypes]
0=GACNST
1=GAPOWR
2=GAREFN
3=GAYARD
4=GAAIRC
5=NAPOWR
6=CAOILD
[GACNST]
ConstructionYard=yes
Cost=2500
[GAPOWR]
Power=200
Cost=800
[GAREFN]
DockUnload=yes
NumberOfDocks=1
Cost=2000
[GAYARD]
Cost=1000
Power=-25
Naval=yes
[GAAIRC]
NumberOfDocks=4
Cost=1000
Power=-50
[NAPOWR]
Power=150
Strength=750
[CAOILD]
Capturable=yes
ProduceCashAmount=20
ProduceCashDelay=50
ProduceCashStartup=1000
Strength=1000
[ENGINEER]
Engineer=yes
Cost=500
Speed=4
Size=1
[JUMPJET]
Primary=JJGun
Cost=600
Speed=12
JumpJet=yes
Strength=150
[JJGun]
Damage=25
Range=6
ROF=25
[SHAD]
Cost=1000
Speed=10
BalloonHover=yes
Passengers=5
SizeLimit=1
Strength=200
[LCRF]
Cost=900
Speed=8
Naval=yes
MovementZone=Amphibious
Passengers=12
SizeLimit=6
Strength=300
[MTNK]
Primary=JJGun
Cost=700
Speed=7
Strength=300
"#,
    )
}

#[test]
fn an_operable_survey_boat_prevents_a_second_empty_lift_before_cash_flow() {
    let mut v = base(128, 0);
    v["buildings"] = json!([
        {"id":"cy","x":4,"y":4,"category":"building","type":"GACNST"},
        {"id":"port","x":6,"y":7,"category":"building","type":"GAYARD"},
    ]);
    v["enemies"] = json!([]);
    v["units"] = json!([{"id":"scow","x":6,"y":6,"type":"LCRF","category":"naval",
                         "health":100,"occupants":0,"capabilities":["march"]}]);
    v["neutralBuildings"] =
        json!([{"id":"oil1","x":40,"y":40,"category":"building","type":"CAOILD","health":100}]);
    for code in ["LCRF", "SHAD", "ENGINEER"] {
        offer(&mut v, code);
    }
    let b = island_book();
    let bids = |view: &Value, page: bool| {
        let w = World::read(view).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        if page {
            map.atlas.islets.push(Cell(40, 40));
        }
        let ids = Registry::default().advance(&w, &b);
        let policy = crate::options::Policy {
            mode: crate::options::MatchMode::Megawealth,
            ..Default::default()
        };
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let offers = needs(&t);
        ["LCRF", "SHAD", "ENGINEER"].map(|code| offers.iter().any(|&(_, c)| c == code))
    };
    assert_eq!(bids(&v, true), [false, false, true]);
    assert_eq!(bids(&v, false), [true, true, true]);
    v["units"][0]["health"] = 35.into();
    assert_eq!(bids(&v, true), [true, true, true]);
    v["units"][0]["health"] = 100.into();
    add(
        &mut v,
        "buildings",
        json!({"id":"ours","x":8,"y":25,"type":"CAOILD","category":"building","health":100}),
    );
    assert_eq!(bids(&v, true), [true, true, true]);
}

#[test]
fn a_funded_screen_precedes_an_idle_replacement_but_not_a_real_crossing() {
    use crate::options::{MatchMode, Policy};
    for (yard, lift, ship, man) in [
        ("GAYARD", "LCRF", "DEST", "ENGINEER"),
        ("NAYARD", "SAPC", "SUB", "SENGINEER"),
        ("YAYARD", "YHVR", "BSUB", "YENGINEER"),
    ] {
        let b = compile(&format!(
            "[General]\nBuildSpeed=.7\n[BuildingTypes]\n10=GACNST\n11={yard}\n12=CAOILD\n\
             [GACNST]\nConstructionYard=yes\nFactory=BuildingType\nStrength=1000\n\
             [{yard}]\nNaval=yes\nFactory=UnitType\nStrength=1500\n\
             [CAOILD]\nCapturable=yes\nStrength=1000\nProduceCashAmount=20\nProduceCashDelay=100\nProduceCashStartup=1000\n\
             [InfantryTypes]\n10={man}\n[{man}]\nEngineer=yes\nStrength=75\nSpeed=4\nCost=500\n\
             [VehicleTypes]\n10={lift}\n11={ship}\n12=SHAD\n\
             [{lift}]\nNaval=yes\nSpeed=6\nPassengers=12\nCost=850\nStrength=300\n\
             [SHAD]\nBalloonHover=yes\nSpeed=10\nPassengers=5\nCost=850\nStrength=300\n\
             [{ship}]\nNaval=yes\nSpeed=5\nCost=1000\nStrength=600\nPrimary=Gun"
        ));
        let cycle = b.duration(b.get(ship, "naval", 0, None), 1).unwrap();
        assert_eq!(cycle, 594);
        for (case, cash, ferry, screen) in [
            ("first", 900, true, false),
            ("one", 900, false, true),
            ("too long", 899, false, false),
            ("enough", 1000, false, true),
            ("both", 1850, true, true),
            ("hirable", 900, true, false),
            ("staffed", 900, true, false),
            ("queued", 900, true, false),
            ("no ship", 900, true, false),
            ("dark", 900, true, false),
            ("guarded", 900, true, false),
            ("two", 900, true, false),
            ("close", 900, false, true),
            ("far", 900, true, false),
            ("recent", 900, false, true),
            ("expired", 900, true, false),
        ] {
            let mut v = base(650, 0);
            v["economy"]["credits"] = cash.into();
            v["enemies"] = json!([]);
            v["buildings"] = json!([
                {"id":"home","type":"GACNST","category":"building","health":100,"x":4,"y":8},
                {"id":"port","type":yard,"category":"building","health":100,"x":9,"y":8},
            ]);
            for (name, category) in [(lift, "naval"), (ship, "naval"), ("SHAD", "vehicle")] {
                if name != ship || case != "no ship" {
                    add(
                        &mut v,
                        "actions",
                        json!({"kind":"produce","category":category,"type":name,"id":format!("p{name}")}),
                    );
                }
            }
            let well = |id: &str, x| json!({"id":id,"category":"building","type":"CAOILD","health":100,"x":x,"y":28});
            if case != "first" {
                add(&mut v, "buildings", well("one", 12));
            }
            if matches!(case, "two" | "close" | "far" | "recent" | "expired") {
                add(&mut v, "buildings", well("two", 21));
            }
            match case {
                "hirable" => add(&mut v, "neutralBuildings", well("free", 44)),
                "queued" => add(
                    &mut v,
                    "production",
                    json!({"type":man,"category":"infantry","state":"building"}),
                ),
                "staffed" => add(
                    &mut v,
                    "units",
                    json!({"type":man,"category":"infantry","health":100,"id":"rider","x":7,"y":8}),
                ),
                "guarded" => add(
                    &mut v,
                    "units",
                    json!({"type":ship,"category":"naval","health":100,"id":"guard","x":10,"y":8}),
                ),
                "close" | "far" => add(
                    &mut v,
                    "enemies",
                    json!({"type":ship,"category":"naval","owner":"foe","health":100,"id":"watch","x":if case=="close" {20}else{80},"y":8}),
                ),
                "dark" => v["buildings"][2]["online"] = false.into(),
                _ => {}
            }
            let w = World::read(&v).unwrap();
            let mut map = Geography::default();
            map.update(&w);
            let ids = Registry::default().advance(&w, &b);
            let policy = Policy {
                mode: MatchMode::Megawealth,
                ..Default::default()
            };
            let mut intel = Intel::read(&w, &b, policy);
            intel.directive.opening = Opening::Island;
            if matches!(case, "recent" | "expired") {
                let mut c = crate::memory::Contact::house(ship, Cell(20, 8));
                c.fixed = false;
                c.health = 100;
                c.seen = w.frame - cycle as u32 + u32::from(case == "recent");
                intel.knowledge.contacts.push(c);
            }
            let t = Turn {
                w: &w,
                map: &map,
                ids: &ids,
                book: &b,
                intel: &intel,
                policy,
            };
            let bids = needs(&t);
            let asks = |q| bids.iter().any(|&(_, c)| c == q);
            assert_eq!(
                (asks(lift), asks("SHAD"), asks(ship)),
                (ferry, ferry, screen),
                "{ship} {case} {bids:?}"
            );
            if matches!(case, "one" | "enough") {
                let mut p = crate::production::Production::default();
                p.observe(&t);
                let mut plan = vec![];
                crate::economy::plan(
                    &t,
                    &Default::default(),
                    &p,
                    Default::default(),
                    &Default::default(),
                    &mut Activity::default(),
                    &mut plan,
                );
                let orders = resolve(&w, plan);
                assert!(
                    !orders.contains(&format!("p{lift}")) && !orders.iter().any(|id| id == "pSHAD")
                );
                assert_eq!(
                    orders.contains(&format!("p{ship}")),
                    case == "enough",
                    "{ship} {case} {orders:?}"
                );
            }
        }
    }
}

#[test]
fn megawealth_unlocks_airsea_and_air_transport_without_refinery() {
    let mut v = base(0, 0);
    v["buildings"] = json!([
        {"id": "cy", "x": 4, "y": 4, "category": "building", "type": "GACNST"},
        {"id": "pw", "x": 6, "y": 4, "category": "building", "type": "GAPOWR"},
    ]);
    v["neutralBuildings"] = json!([
        {"id": "oil1", "x": 40, "y": 40, "category": "building", "type": "CAOILD"}
    ]);
    water_rect(&mut v, 6, 8);
    offer(&mut v, "GAYARD");
    offer(&mut v, "GAAIRC");
    offer(&mut v, "SHAD");

    let run_needs = |view: &Value, policy: crate::options::Policy| {
        let w = World::read(view).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let b = island_book();
        let ids = Registry::default().advance(&w, &b);
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy,
        };
        needs(&t)
    };

    // 1. Megawealth active on island: requests GAAIRC, GAYARD, and SHAD even with 0 refineries.
    let mw = crate::options::Policy {
        mode: crate::options::MatchMode::Megawealth,
        ..Default::default()
    };
    let n_mw = run_needs(&v, mw);
    assert!(
        n_mw.iter().any(|&(_, c)| c == "GAYARD"),
        "expected GAYARD in megawealth needs: {n_mw:?}"
    );
    assert!(
        n_mw.iter().any(|&(_, c)| c == "SHAD"),
        "expected SHAD in megawealth oil needs: {n_mw:?}"
    );

    // A busy construction queue can hide all refinery offers, even on a normal map.
    for id in ["battle", "meatgrind", "navalwar", "duel", "unknown"] {
        let info = json!({"mode":{"domain":"yr","id":id}});
        let policy = crate::options::Policy {
            mode: crate::options::MatchMode::from_info(&info),
            ..Default::default()
        };
        let mut busy = v.clone();
        busy["production"] = json!([{"type":"GAPOWR","category":"building","state":"building"}]);
        assert!(
            run_needs(&busy, policy).is_empty(),
            "unexpected refinery bypass in {id}"
        );
    }
    assert!(run_needs(&v, Default::default()).is_empty());
    let mut normal = v.clone();
    offer(&mut normal, "GAREFN");
    assert_eq!(
        run_needs(&normal, mw),
        n_mw,
        "an offer must not change the mode"
    );
    let n_norm = run_needs(&normal, crate::options::Policy::default());
    assert!(
        n_norm.is_empty(),
        "standard map with offered refinery must not bypass refinery gate: {n_norm:?}"
    );

    // 3. Counterexample: ablating megawealth disables the refinery-free bypass.
    let opts = crate::options::Options::parse(["--ablate".into(), "megawealth".into()]).unwrap();
    let n_ab = run_needs(
        &v,
        crate::options::Policy {
            mode: mw.mode,
            ..opts.policy
        },
    );
    assert!(
        n_ab.is_empty(),
        "ablating megawealth must block refinery-free airsea needs: {n_ab:?}"
    );
}

#[test]
fn island_rocketeer_scouts_harasses_retreats_and_skips_land_maps() {
    let mut v = base(0, 0);
    v["buildings"] = json!([
        {"id": "cy", "x": 10, "y": 10, "category": "building", "type": "GACNST"},
        {"id": "rf", "x": 12, "y": 10, "category": "building", "type": "GAREFN"},
        {"id": "af", "x": 14, "y": 10, "category": "building", "type": "GAAIRC"},
    ]);
    v["units"] = json!([
        {"id": "jj1", "x": 12, "y": 12, "category": "infantry", "type": "JUMPJET", "health": 100, "capabilities": ["march", "attack_march"]},
        {"id": "jj2", "x": 13, "y": 12, "category": "infantry", "type": "JUMPJET", "health": 100, "capabilities": ["march", "attack_march"]},
        {"id": "jj3", "x": 28, "y": 28, "category": "infantry", "type": "JUMPJET", "health": 35, "capabilities": ["march", "attack_march"]},
    ]);
    v["enemies"] = json!([
        {"id": "epw", "x": 22, "y": 14, "category": "building", "type": "NAPOWR", "owner": "foe", "health": 100}
    ]);
    v["actions"] = json!([
        {"id": "atk2", "kind": "attack", "unit": "jj2", "target": "epw"}
    ]);
    v["exploredTerrain"] = json!([
        {"x": 10, "y": 10, "cells": "00000000002222222222"},
        {"x": 10, "y": 12, "cells": "00000000002222222222"},
        {"x": 10, "y": 14, "cells": "00000000002222222222"}
    ]);
    offer(&mut v, "JUMPJET");

    let run = |island: bool, policy: crate::options::Policy| {
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let b = island_book();
        let ids = Registry::default().advance(&w, &b);
        let mut intel = Intel::read(&w, &b, policy);
        if island {
            intel.directive.opening = Opening::Island;
        }
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut air = AirSea::default();
        let mut tasks = Activity::default();
        let mut out = Vec::new();
        air.plan(&t, &mut tasks, &mut out);
        (needs(&t), tasks.events)
    };

    // 1. Island map: requests JUMPJET, scouts unseen sector, harasses enemy power, retreats wounded jj3.
    let naval = crate::options::Policy {
        mode: crate::options::MatchMode::NavalWar,
        ..Default::default()
    };
    let (n_is, ev_is) = run(true, naval);
    assert!(
        n_is.iter().any(|&(_, c)| c == "JUMPJET"),
        "expected JUMPJET need on island: {n_is:?}"
    );
    assert!(ev_is.contains(&"rocketeer_scout"), "events: {ev_is:?}");
    assert!(ev_is.contains(&"rocketeer_harass"), "events: {ev_is:?}");
    assert!(ev_is.contains(&"rocketeer_retreat"), "events: {ev_is:?}");

    // Topology alone cannot enable the new tactics. The referee ID can, even before exploration.
    assert!(!run(true, Default::default()).1.contains(&"rocketeer_scout"));
    assert!(run(false, naval).1.contains(&"rocketeer_scout"));
    let (n_land, ev_land) = run(false, crate::options::Policy::default());
    assert!(
        !ev_land.contains(&"rocketeer_scout") && !ev_land.contains(&"rocketeer_harass"),
        "connected land map must not trigger island rocketeer mode: {ev_land:?}"
    );
    assert!(
        !n_land.iter().any(|&(_, c)| c == "JUMPJET"),
        "connected land map should not demand JUMPJET: {n_land:?}"
    );

    // 3. Counterexample: ablating island-rocketeer disables island rocketeer scouting & harassment.
    let opts =
        crate::options::Options::parse(["--ablate".into(), "island-rocketeer".into()]).unwrap();
    let (_, ev_ab) = run(
        true,
        crate::options::Policy {
            mode: naval.mode,
            ..opts.policy
        },
    );
    assert!(
        !ev_ab.contains(&"rocketeer_scout") && !ev_ab.contains(&"rocketeer_harass"),
        "ablated island-rocketeer must not fire: {ev_ab:?}"
    );
}

#[test]
fn an_oil_pilot_releases_a_scout_and_can_ask_for_a_rider_again() {
    let mut reg = Registry::default();
    let mut air = AirSea::default();
    let mut map = Geography::default();
    let b = island_book();
    let policy = crate::options::Policy {
        mode: crate::options::MatchMode::NavalWar,
        ..Default::default()
    };
    for (i, (case, ready)) in [
        ("new", false),
        ("pier", true),
        ("scout", false),
        ("back", false),
        ("again", true),
        ("loaded", false),
        ("missing", false),
        ("moving", false),
        ("lost well", false),
        ("new well", true),
        ("embarking", false),
        ("wounded", false),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = base(i as u32, 0);
        v["enemies"] = json!([]);
        v["buildings"] = json!([{"id":"yard","x":10,"y":10,"category":"building","type":"GACNST"}]);
        v["units"] = json!([{"id":format!("sh{i}"),"x":11,"y":11,"category":"aircraft",
            "type":"SHAD","occupants":0,"health":100,"capabilities":["march","stop"]}]);
        let x = if case == "new well" { 55 } else { 50 };
        v["neutralBuildings"] =
            json!([{"id":"oil","x":x,"y":50,"category":"building","type":"CAOILD"}]);
        match case {
            "loaded" => v["units"][0]["occupants"] = 1.into(),
            "missing" => v["units"][0]["occupants"] = Value::Null,
            "moving" => v["units"][0]["moving"] = true.into(),
            "wounded" => v["units"][0]["health"] = 35.into(),
            "embarking" => v["units"].as_array_mut().unwrap().push(json!({
                "id":"r","x":12,"y":11,"category":"infantry","type":"ENGINEER","mission":"Enter"})),
            "lost well" => v["neutralBuildings"] = json!([]),
            _ => {}
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let ids = reg.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            book: &b,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        if case == "scout" {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        assert_eq!(
            air.oil_lift(&t, &tasks, &out).map(|r| r.goal),
            ready.then_some(Cell(x, 50)),
            "{case}"
        );
        air.plan(&t, &mut tasks, &mut out);
        if case == "scout" {
            assert!(out.is_empty());
        }
        if case == "back" {
            assert!(tasks.events.contains(&"air_ferry_claim"));
        }
    }
}

#[test]
fn air_transport_shad_boards_engineer_for_cross_water_oil() {
    let mut v = base(0, 0);
    v["buildings"] = json!([
        {"id": "cy", "x": 10, "y": 10, "category": "building", "type": "GACNST"},
        {"id": "pw", "x": 12, "y": 10, "category": "building", "type": "GAPOWR"},
    ]);
    v["units"] = json!([
        {"id": "sh1", "x": 11, "y": 11, "category": "aircraft", "type": "SHAD", "health": 100, "capabilities": ["march", "stop"]},
        {"id": "eng1", "x": 12, "y": 11, "category": "infantry", "type": "ENGINEER", "health": 100, "capabilities": ["march"]},
    ]);
    v["neutralBuildings"] = json!([
        {"id": "oil1", "x": 50, "y": 50, "category": "building", "type": "CAOILD"}
    ]);
    v["actions"] = json!([
        {"id": "brd1", "kind": "board", "unit": "eng1", "target": "sh1"}
    ]);
    let b = island_book();
    let mut map = Geography::default();
    let mut reg = Registry::default();
    let mut air = AirSea::default();
    let policy = crate::options::Policy {
        mode: crate::options::MatchMode::Megawealth,
        ..Default::default()
    };

    let w1 = World::read(&v).unwrap();
    map.update(&w1);
    let ids1 = reg.advance(&w1, &b);
    let mut intel1 = Intel::read(&w1, &b, policy);
    intel1.directive.opening = Opening::Island;
    let t1 = Turn {
        w: &w1,
        map: &map,
        book: &b,
        ids: &ids1,
        intel: &intel1,
        policy,
    };
    let mut tasks1 = Activity::default();
    let mut out1 = Vec::new();
    air.plan(&t1, &mut tasks1, &mut out1);
    assert!(
        tasks1.events.contains(&"air_ferry_claim"),
        "expected SHAD air_ferry_claim: {:?}",
        tasks1.events
    );

    v["frame"] = json!(16);
    v["tick"] = json!(1);
    let w2 = World::read(&v).unwrap();
    map.update(&w2);
    let ids2 = reg.advance(&w2, &b);
    let mut intel2 = Intel::read(&w2, &b, policy);
    intel2.directive.opening = Opening::Island;
    let t2 = Turn {
        w: &w2,
        map: &map,
        book: &b,
        ids: &ids2,
        intel: &intel2,
        policy,
    };
    let mut tasks2 = Activity::default();
    let mut out2 = Vec::new();
    air.plan(&t2, &mut tasks2, &mut out2);
    let orders2 = resolve(&w2, out2);
    assert!(
        orders2.contains(&"brd1".to_owned()),
        "expected SHAD to board ENGINEER via brd1: {orders2:?}"
    );
}

#[test]
fn lost_flak_contacts_are_vetoes_only_while_their_routes_are_unverified() {
    let b = book();
    for (name, stationary, age, crossing, risk) in [
        ("tower", true, 319, true, true),
        ("expired", true, 320, true, false),
        ("moving", false, 63, true, true),
        ("stale", false, 64, true, false),
        ("detour", true, 20, false, false),
    ] {
        let mut v = base(40, 0);
        v["enemies"] = json!([]);
        let w = World::read(&v).unwrap();
        let ids = Registry::default().advance(&w, &b);
        let map = Geography::default();
        let mut intel = Intel::read(&w, &b, Default::default());
        let mut seen =
            crate::memory::Contact::house(if stationary { "NASAM" } else { "ROVER" }, Cell(27, 7));
        seen.fixed = stationary;
        if !stationary {
            seen.category = "vehicle".to_owned();
        }
        seen.seen = w.frame - age;
        intel.knowledge.contacts.push(seen);
        let t = Turn {
            w: &w,
            book: &b,
            ids: &ids,
            map: &map,
            intel: &intel,
            policy: Default::default(),
        };
        let y = if crossing { 7 } else { 27 };
        let s = b.get("DISK", "vehicle", 0, None);
        assert_eq!(
            hazardous_air_route(&t, Cell(6, y), Cell(54, y), &s, 600),
            risk,
            "{name}"
        );
    }
}

#[test]
fn a_bomber_without_a_ground_commitment_can_take_an_open_flank() {
    let mut v = zep_view(1, "workshop", 48, false);
    // Several targets on the original bearing must not exhaust the
    // route budget before we consider the unguarded second factory.
    for i in 0..5 {
        add(
            &mut v,
            "enemies",
            json!({"id":format!("workshop{i}"),"x":49+i,"y":7,
            "type":"GAWEAP","category":"building","owner":"foe","health":100}),
        );
    }
    add(
        &mut v,
        "enemies",
        json!({"id":"other","x":6,"y":65,
        "type":"GAWEAP","category":"building","owner":"foe","health":100}),
    );
    for i in 0..3 {
        add(
            &mut v,
            "enemies",
            json!({"id":format!("flak{i}"),"x":31,"y":7+i,
            "type":"ROVER","category":"vehicle","owner":"foe","health":100}),
        );
    }
    let r = Scene::default().advance(v);
    assert!(
        r.tasks.events.contains(&"air_raid_divert"),
        "{:?}",
        r.tasks.events
    );
    assert_eq!(r.orders, ["r:1:attack_march:z:6:64"]);
}

#[test]
fn a_slow_bomber_inside_a_new_screen_can_leave_but_never_cross_another() {
    for (case, blocked, moving) in [
        ("open", false, false),
        ("blocked", true, false),
        ("returning", false, true),
    ] {
        let mut v = zep_view(1, "workshop", 64, false);
        v["units"][0]["x"] = json!(26);
        v["units"][0]["health"] = json!(30);
        v["units"][0]["moving"] = json!(true);
        v["units"][0]["mission"] = json!("Move");
        v["units"][0]["destinationX"] = json!(if moving { 5 } else { 60 });
        v["units"][0]["destinationY"] = json!(7);
        v["units"][0]["capabilities"] = json!(["march", "stop"]);
        for i in 0..3 {
            add(
                &mut v,
                "enemies",
                json!({"id":format!("gun{i}"),"type":"ROVER","x":31+i,"y":7,
                "category":"vehicle","owner":"foe","health":100}),
            );
        }
        if blocked {
            add(
                &mut v,
                "enemies",
                json!({"id":"rear","type":"ROVER","x":12,"y":7,
                "category":"vehicle","owner":"foe","health":100}),
            );
        }
        let result = Scene::default().advance(v);
        assert!(
            result.tasks.events.contains(&"air_raid_blocked"),
            "{case} {:?}",
            result.tasks.events
        );
        match case {
            "open" => assert_eq!(result.orders, ["r:1:march:z:5:7"]),
            "blocked" => assert_eq!(result.orders, ["r:1:stop:z"]),
            _ => assert!(result.orders.is_empty(), "{:?}", result.orders),
        }
    }
}

#[test]
fn heavy_strikes_and_fallback_marches_respect_the_same_screen() {
    let observed = |tick, action, guns| {
        let mut v = zep_view(tick, "workshop", 48, action);
        for i in 0..guns {
            add(
                &mut v,
                "enemies",
                json!({"id":format!("aa{i}"),"x":31,"y":7+i,"type":"ROVER","category":"vehicle","owner":"foe","health":100}),
            );
        }
        v
    };
    for action in [true, false] {
        // The slow airframe crosses each 18-cell zone in 384 frames.
        // Two batteries cost 1960 hp out and back, three cost 2940.
        let blocked = Scene::default().advance(observed(1, action, 3));
        assert!(blocked.orders.is_empty() && !blocked.tasks.occupied.is_empty());
        let clear = Scene::default().advance(observed(1, action, 2));
        assert_eq!(clear.orders.len(), 1, "{action}");
        assert_eq!(clear.orders[0] == "hit", action);
    }
    let mut s = Scene::default();
    assert_eq!(s.advance(observed(1, true, 0)).orders, ["hit"]);
    let mut surprise = observed(2, true, 3);
    surprise["units"][0]["moving"] = true.into();
    surprise["units"][0]["capabilities"] = json!(["march", "stop"]);
    assert_eq!(s.advance(surprise).orders, ["r:2:stop:z"]);
}

mod torpedo;
