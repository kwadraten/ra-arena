use super::super::Support;
use super::*;
use crate::{
    execute::resolve,
    geography::Geography,
    rules::{Book, Sources, tests::compile},
    strategic::Intel,
    tracking::Registry,
    world::World,
};
use serde_json::{Value, json};

const RULES: &str = r#"
[General]
AmerParaDropInf=E1
AmerParaDropNum=8
AllyParaDropInf=E1
AllyParaDropNum=6
SovParaDropInf=E2
SovParaDropNum=9
YuriParaDropInf=INIT
YuriParaDropNum=6
ParadropRadius=1024
[PDPLANE]
Speed=15
[ParaDropSpecial]
Type=ParaDrop
Action=ParaDrop
[AmericanParaDropSpecial]
Type=AmerParaDrop
Action=AmerParaDrop
[InfantryTypes]
3=E1
[E1]
Strength=125
Armor=none
Primary=Gun
"#;

fn sample(frame: u32) -> Value {
    let land: Vec<Value> = (4..56)
        .map(|y| json!({"x":2,"y":y,"cells":"g".repeat(72)}))
        .collect();
    json!({"tick":frame/16,"frame":frame,"rally":[12,16],"units":[],
    "buildings":[{"type":"GACNST","x":12,"y":12,"id":"base","category":"building"}],
    "players":[{"own":true,"country":"Americans"}],
    "enemies":[],"neutralBuildings":[],"terrain":[],"actions":[],"production":[],
    "exploredTerrain":land,
    "superweapons":[{"type":"ParaDropSpecial","target":"cell"}]})
}
fn step(policy: &mut Support, b: &Book, v: Value, sent: bool) -> (Vec<String>, Activity) {
    run(policy, b, v, sent, Default::default())
}
fn run(
    policy: &mut Support,
    b: &Book,
    v: Value,
    sent: bool,
    config: crate::options::Policy,
) -> (Vec<String>, Activity) {
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    let intel = Intel::read(&w, b, Default::default());
    let ids = Registry::default().advance(&w, b);
    let t = Turn {
        w: &w,
        map: &g,
        book: b,
        ids: &ids,
        intel: &intel,
        policy: config,
    };
    let mut a = Activity::default();
    let mut out = vec![];
    policy.plan(&t, &mut a, &mut out);
    let orders = resolve(&w, out);
    policy.submitted(&t, if sent { &orders } else { &[] });
    (orders, a)
}
fn pick(v: Value) -> Activity {
    step(&mut Support::default(), &compile(RULES), v, false).1
}
fn asset() -> Value {
    json!({"id":"b","type":"BASE","category":"building","x":44,"y":16,"owner":"other","health":100})
}
fn infantry(i: usize, x: i32) -> Value {
    json!({"id":format!("i{i}"),"type":"E1","category":"infantry","x":x,"y":16})
}

#[test]
fn compare_roles_and_block_gaps_for_escorted_columns() {
    let mut v = sample(0);
    assert!(pick(v.clone()).events.contains(&"drop_reserve"));
    v["enemies"] = json!([asset()]);
    assert!(pick(v.clone()).events.contains(&"drop_raid"));
    v["units"] = json!([{"id":"a","type":"APOC","x":35,"y":16,"category":"vehicle"},
                       {"id":"c","type":"APOC","x":36,"y":17,"category":"vehicle"}]);
    let chosen = pick(v.clone()).events;
    assert!(chosen.contains(&"drop_front"), "{chosen:?}");
    for i in 0..4 {
        v["units"].as_array_mut().unwrap().push(infantry(i, 34));
    }
    assert!(!pick(v.clone()).events.contains(&"drop_front"));
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"e","type":"I","owner":"other","category":"infantry","x":19,"y":18}));
    assert!(pick(v).events.contains(&"drop_reserve"));
}

#[test]
fn no_known_ground_or_rear_already_filled_waits() {
    let mut v = sample(0);
    v["units"] = Value::Array((0..7).map(|i| infantry(i, 11)).collect());
    assert!(pick(v).events.contains(&"drop_defer"));
    let mut v = sample(0);
    v["exploredTerrain"] = json!([]);
    assert!(pick(v).events.contains(&"drop_defer"));
    let mut v = sample(0);
    v["enemies"] =
        json!([{"id":"aa","type":"APOC","category":"vehicle","x":12,"y":16,"owner":"other"}]);
    assert!(pick(v).events.contains(&"drop_defer"));
}

#[test]
fn ground_ready_delay_uses_rules_and_expires_moving_front_before_fixed_sites() {
    for (level, expected) in [("-1", 375), ("1201", 301), ("0", 500)] {
        let b = compile(&format!(
            "{RULES}\n[General]\nFlightLevel=1500\nParachuteMaxFallRate=-4\n[PDPLANE]\nFlightLevel={level}"
        ));
        assert_eq!(b.support.descent(), expected);
    }
    let slow = compile(&format!(
        "{RULES}\n[General]\nFlightLevel=4500\nParachuteMaxFallRate=-1"
    ));
    let mut v = sample(0);
    v["enemies"] = json!([asset()]);
    v["units"] = json!([{"id":"a","type":"APOC","x":35,"y":16,"category":"vehicle"},
                       {"id":"c","type":"APOC","x":36,"y":17,"category":"vehicle"}]);
    assert!(pick(v.clone()).events.contains(&"drop_front"));
    assert!(
        step(&mut Support::default(), &slow, v.clone(), true)
            .1
            .events
            .contains(&"drop_raid")
    );
    let late = compile(&format!(
        "{RULES}\n[General]\nFlightLevel=9000\nParachuteMaxFallRate=-1"
    ));
    assert!(
        step(&mut Support::default(), &late, v, true)
            .1
            .events
            .contains(&"drop_defer")
    );
}

#[test]
fn approaching_route_and_ground_pressure_are_distinct() {
    let b = compile(RULES);
    let c = b.support.cargo.cargo(Kind::Drop, Country::America).unwrap();
    let (a, p) = (Cell(15, 15), Cell(50, 15));
    let mut r = Risk {
        pos: Cell(32, 15),
        air: 6,
        ground: 0,
        crush: false,
        spread: false,
    };
    assert_eq!(hazard(std::slice::from_ref(&r), p, a, c), Some(175));
    r.pos = Cell(32, 26);
    assert_eq!(hazard(std::slice::from_ref(&r), p, a, c), Some(0));
    r.pos = Cell(46, 15);
    assert_eq!(hazard(std::slice::from_ref(&r), p, a, c), None);
    r.air = 0;
    r.crush = true;
    assert_eq!(hazard(&[r], p, a, c), None);
    assert!(flight_frames(a, p, c.speed) > flight_frames(a, Cell(23, 15), c.speed));
}

fn plane(frame: u32, x: i32, troops: usize) -> Value {
    let mut v = sample(frame);
    v["units"] = json!([{"type":"PDPLANE","x":x,"y":16,"id":"plane","category":"aircraft"}]);
    v["units"]
        .as_array_mut()
        .unwrap()
        .extend((0..troops).map(|i| infantry(i, 13)));
    v
}

#[test]
fn provenance_requires_current_submission_unique_approach_and_growth() {
    let b = compile(RULES);
    for sent in [false, true] {
        let mut s = Support::default();
        let (o, _) = step(&mut s, &b, sample(0), sent);
        assert_eq!(o, ["r:0:superweapon:ParaDropSpecial:12:16"]);
        assert!(s.landing(0).is_none());
        step(&mut s, &b, plane(16, 20, 0), false);
        assert!(s.landing(16).is_none());
        step(&mut s, &b, plane(32, 17, 0), false);
        assert!(s.landing(32).is_none());
        let (_, events) = step(&mut s, &b, plane(48, 14, 2), false);
        assert_eq!(events.events.contains(&"drop_cohort"), sent);
        assert_eq!(s.landing(48), sent.then_some((Cell(12, 16), 32, 192, "E1")));
        assert!(s.landing(512).is_none());
        assert_eq!(s.landing_count(48), sent.then_some(6));
        assert!(s.landing_count(512).is_none());
        step(&mut s, &b, sample(0), false);
        assert!(s.landing(0).is_none());
    }
}

#[test]
fn same_tick_early_observation_catches_last_possible_batch_once() {
    let b = compile(RULES);
    let mut s = Support::default();
    step(&mut s, &b, sample(0), true);
    for f in (16..=160).step_by(16) {
        step(&mut s, &b, plane(f, 12, 0), false);
    }
    let v = plane(176, 12, 2);
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    let intel = Intel::read(&w, &b, Default::default());
    let ids = Registry::default().advance(&w, &b);
    let t = Turn {
        w: &w,
        map: &g,
        book: &b,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    let mut a = Activity::default();
    assert!(s.landing(176).is_none());
    s.observe_flight(&t, &mut a);
    assert_eq!(s.landing(176), Some((Cell(12, 16), 16, 176, "E1")));
    s.observe_flight(&t, &mut a);
    s.plan(&t, &mut a, &mut vec![]);
    assert_eq!(s.landing_count(176), Some(6));
    assert_eq!(a.events.iter().filter(|&&e| e == "drop_cohort").count(), 1);
    assert!(s.landing(192).is_none());
}

#[test]
fn reject_ambiguous_planes_jumps_and_unseen_flights() {
    let b = compile(RULES);
    for mode in 0..4 {
        let mut s = Support::default();
        step(&mut s, &b, sample(0), true);
        let mut v = plane(16, 35, 0);
        if mode == 0 {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"type":"PDPLANE","id":"o","x":36,"y":16}));
        }
        step(&mut s, &b, v, false);
        match mode {
            1 => {
                step(&mut s, &b, plane(32, 12, 3), false);
            }
            2 => {
                step(&mut s, &b, plane(160, 12, 3), false);
            }
            3 => {
                step(&mut s, &b, sample(32), false);
            }
            _ => {}
        }
        assert!(s.flight.is_none());
    }
}

fn assert_cargo(b: &Book) {
    assert_eq!(b.support.descent(), 500);
    let m = &b.support.cargo;
    for (kind, c, code, n) in [
        (Kind::American, Country::America, "E1", 8),
        (Kind::Drop, Country::America, "E1", 6),
        (Kind::Drop, Country::Iraq, "E2", 9),
        (Kind::Drop, Country::Yuri, "INIT", 6),
    ] {
        let l = m.cargo(kind, c).unwrap();
        assert_eq!((l.code, l.count, l.radius, l.speed), (code, n, 4, 38));
    }
    assert!(m.cargo(Kind::Drop, Country::Unknown).is_none());
}
#[test]
fn validate_manifest_and_reject_unsupported_multi_plane_overrides() {
    assert_cargo(&compile(RULES));
    for patch in [
        "[General]\nAllyParaDropInf=E1,E2",
        "[PDPLANE]\nSpeed=0",
        "[General]\nAllyParaDropNum=0",
    ] {
        let b = compile(&format!("{RULES}\n{patch}"));
        assert!(
            step(&mut Support::default(), &b, sample(0), true)
                .0
                .is_empty()
        );
    }
}

#[test]
#[ignore = "set ARES_RULES_INI to stock rulesmd.ini"]
fn retail_drop_loads_and_basic_reinforcement() {
    let b = Book::load(
        &Sources {
            base: Some(
                std::env::var_os("ARES_RULES_INI")
                    .expect("ARES_RULES_INI")
                    .into(),
            ),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert_cargo(&b);
    assert_eq!(b.support.descent_frames, Some(500));
    assert!(
        step(&mut Support::default(), &b, sample(0), true)
            .1
            .events
            .contains(&"drop_reserve")
    );
}

#[test]
fn ablation_preserves_legacy_channel_and_disables_tracking() {
    let options = crate::options::Options::parse(["--ablate".into(), "airdrop".into()]).unwrap();
    let b = compile(RULES);
    let mut v = sample(0);
    v["units"] = Value::Array((0..7).map(|i| infantry(i, 11)).collect());
    let mut s = Support::default();
    assert!(step(&mut s, &b, v.clone(), true).0.is_empty());
    let mut old = Support::default();
    let (orders, events) = run(&mut old, &b, v, true, options.policy);
    assert_eq!(orders, ["r:0:superweapon:ParaDropSpecial:12:16"]);
    assert_eq!(events.events, ["drop_claim"]);
    assert!(old.flight.is_none());
}

#[test]
fn passing_over_without_reinforcements_and_local_relocation_do_not_confirm() {
    let b = compile(RULES);
    let mut s = Support::default();
    let mut v = sample(0);
    v["units"] = json!([infantry(1, 44), infantry(2, 47)]);
    step(&mut s, &b, v, true);
    for frame in (16..=208).step_by(16) {
        let (_, a) = step(&mut s, &b, plane(frame, 12, 2), false);
        assert!(!a.events.contains(&"drop_cohort"));
        assert!(s.landing(frame).is_none());
    }
    assert!(s.flight.is_none());
}

#[test]
fn matching_tick_with_wrong_coordinates_never_seeds_a_landing() {
    let b = compile(RULES);
    let v = sample(0);
    let w = World::read(&v).unwrap();
    let mut g = Geography::default();
    g.update(&w);
    let intel = Intel::read(&w, &b, Default::default());
    let ids = Registry::default().advance(&w, &b);
    let t = Turn {
        w: &w,
        map: &g,
        book: &b,
        ids: &ids,
        intel: &intel,
        policy: Default::default(),
    };
    for bad in [
        "r:0:superweapon:ParaDropSpecial:12:17",
        "r:0:superweapon:ParaDropSpecial:12:16:0",
        "r:1:superweapon:ParaDropSpecial:12:16",
        "r:0:superweapon:AmericanParaDropSpecial:12:16",
    ] {
        let mut s = Support::default();
        s.plan(&t, &mut Activity::default(), &mut vec![]);
        assert!(s.pending.is_some());
        s.submitted(&t, &[bad.to_owned()]);
        assert!(s.flight.is_none());
    }
}
