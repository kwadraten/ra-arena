use super::*;
use crate::{
    execute::resolve, geography::Geography, rules::tests::compile, strategic::Intel,
    tracking::Registry,
};
use serde_json::{Value, json};

const RULES: &str = r#"
[General]
V3RocketType=CHILD
V3RocketPauseFrames=5
V3RocketTiltFrames=5
V3RocketDamage=200
[CombatDamage]
V3Warhead=Hit
[Hit]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
[BuildingTypes]
3=NACNST
4=NAFLAK
5=NAREFN
[NACNST]
ConstructionYard=yes
Strength=1000
[NAFLAK]
Primary=Flak
Strength=600
Power=-50
Powered=yes
Cost=1000
[NAREFN]
DockUnload=yes
NumberOfDocks=1
Power=-50
Strength=750
[VehicleTypes]
4=HTK
5=LAUNCHER
6=HEAVY
[HTK]
Primary=Gun
Secondary=Flak
Cost=500
Strength=200
Speed=8
[LAUNCHER]
Primary=Load
Strength=150
Spawns=CHILD
SpawnsNumber=1
SpawnRegenRate=150
[Load]
Spawner=yes
Damage=1
Range=18
ROF=150
[HEAVY]
BalloonHover=yes
Strength=2000
Primary=Gun
[AircraftTypes]
2=CHILD
3=PDPLANE
[CHILD]
MissileSpawn=yes
Spawned=yes
Speed=15
Strength=50
[PDPLANE]
Primary=Gun
Strength=1000
"#;

fn view(frame: u32, codes: &[&str]) -> Value {
    let mut v = json!({"frame":frame,"tick":frame/16,"rally":[23,10],"maxOrdersPerStep":6,
        "units":[],"buildings":[{"id":"base","type":"NACNST","category":"building","x":10,"y":10,"health":100}],
        "enemies":[],"terrain":[],"neutralBuildings":[],"production":[],
        "actions":[{"id":"tower","kind":"produce","type":"NAFLAK","category":"defense"},
           {"id":"mobile","kind":"produce","type":"HTK","category":"vehicle"}],
        "economy":{"powerOutput":150,"powerDrain":100,"credits":1400}});
    v["enemies"]=Value::Array(codes.iter().enumerate().map(|(i,c)|json!({"id":format!("x{i}"),"type":c,"category":if *c=="CHILD"{"aircraft"}else{"vehicle"},"health":100,"owner":"p2","x":17+i,"y":10})).collect());
    v["exploredTerrain"] = Value::Array(
        (5..20)
            .map(|y| json!({"y":y,"x":1,"cells":"gggggggggggggggggggggggg"}))
            .collect(),
    );
    v
}
#[derive(Default)]
struct Case {
    state: Controller,
    registry: Registry,
    geo: Geography,
    patch: &'static str,
}
impl Case {
    fn tick(&mut self, v: Value, submit: bool) -> (Screen, Vec<String>) {
        self.reroute(v, submit, None, false)
    }
    fn reroute(
        &mut self,
        v: Value,
        submit: bool,
        via: Option<Cell>,
        override_post: bool,
    ) -> (Screen, Vec<String>) {
        let book = compile(&format!("{RULES}\n{}", self.patch));
        let w = World::read(&v).unwrap();
        self.geo.update(&w);
        let ids = self.registry.advance(&w, &book);
        let intel = Intel::read(&w, &book, Default::default());
        let t = Turn {
            w: &w,
            book: &book,
            ids: &ids,
            map: &self.geo,
            intel: &intel,
            policy: Default::default(),
        };
        let (mut a, mut plan) = (Activity::default(), Vec::new());
        self.state.plan(&t, &mut a, &mut plan);
        if let Some(p) = via {
            for (_, order) in &mut plan {
                if let Intent::Route(_, goal, _) = order {
                    *goal = p;
                }
            }
        }
        if override_post {
            plan.push((247, Intent::Route(w.units[0], Cell(4, 12), false)));
        }
        self.state.routed(&t, &plan);
        let orders = resolve(&w, plan);
        self.state.submitted(&t, if submit { &orders } else { &[] });
        (a.screen, orders)
    }
}

#[test]
fn launcher_tracks_configured_child_and_ages_out_without_reusing_an_alias() {
    let mut s = Case::default();
    let (v, _) = s.tick(view(16, &["LAUNCHER"]), true);
    assert_eq!(v.payload, "CHILD");
    assert_eq!(v.needs, [(242, "NAFLAK".to_owned())]);
    let (v, o) = s.tick(view(32, &[]), true);
    assert_eq!(v.age, 16);
    assert!(o.is_empty());
    assert!(s.tick(view(2448, &[]), true).0.report().is_none());
    assert!(s.tick(view(2464, &["PDPLANE"]), true).0.report().is_none());
    s.patch = "[CHILD]\nMissileSpawn=no";
    assert!(
        s.tick(view(2480, &["LAUNCHER", "CHILD"]), true)
            .0
            .report()
            .is_none()
    );
}

#[test]
fn response_respects_pending_power_and_forbids_empty_or_immune_aa() {
    let mut s = Case::default();
    let mut v = view(16, &["CHILD"]);
    v["production"] = json!([{"category":"building","type":"NAREFN"}]);
    assert_eq!(s.tick(v.clone(), true).0.needs, [(241, "HTK".to_owned())]);
    v["production"] = json!([{"category":"vehicle","type":"HTK"}]);
    assert!(s.tick(v.clone(), true).0.needs.is_empty());
    v["production"] = json!([]);
    v["economy"]["credits"] = json!(70);
    assert_eq!(s.tick(v.clone(), true).0.needs, [(241, "HTK".to_owned())]);
    for patch in [
        "[AA]\nAA=no",
        "[Flak]\nWarhead=Blocked\n[Blocked]\nVerses=0%,0%,0%,0%,0%,0%,0%,0%,0%,0%,0%",
    ] {
        s.patch = patch;
        assert!(s.tick(v.clone(), true).0.needs.is_empty());
    }
}

#[test]
fn mobile_post_waits_only_after_an_executed_guard_and_releases_on_expiry() {
    let mut s = Case::default();
    let unit = |f: u32, threat: bool| {
        let mut v = view(f, if threat { &["CHILD"] } else { &[] });
        v["units"] = json!([{"id":format!("u{f}"),"type":"HTK","category":"vehicle","x":13,"y":10,"health":100,"capabilities":["march","guard"]}]);
        v
    };
    let (v, o) = s.tick(unit(16, true), false);
    assert_eq!(v.guards, 1);
    assert_eq!(o, ["r:1:guard:u16"]);
    assert!(s.state.posts.is_empty());
    assert_eq!(s.tick(unit(32, false), true).1, ["r:2:guard:u32"]);
    assert!(s.tick(unit(48, false), true).1.is_empty());
    assert_eq!(s.tick(unit(2528, false), true).0.guards, 0);
    assert!(s.state.posts.is_empty());
}

#[test]
fn intermediate_receipt_keeps_the_destination_but_does_not_restart_a_moving_guard() {
    let mut s = Case::default();
    let unit = |frame, x| {
        let mut v = view(frame, &["CHILD"]);
        v["units"] = json!([{"id":"truck","type":"HTK","category":"vehicle","x":x,"y":12,"health":100,"capabilities":["march","guard"]}]);
        v
    };
    let elbow = Cell(6, 12);
    let (_, lost) = s.reroute(unit(16, 2), true, Some(elbow), true);
    assert_eq!(lost, ["r:1:march:truck:4:12"]);
    assert!(s.state.posts.is_empty());
    let (_, accepted) = s.reroute(unit(32, 2), true, Some(elbow), false);
    assert_eq!(accepted, ["r:2:march:truck:6:12"]);
    let post = &s.state.posts.values().next().unwrap().assignment;
    assert_eq!(post.via, Some(elbow));
    assert_ne!(post.goal, elbow);
    assert!(s.tick(unit(48, 3), true).1.is_empty());
    assert!(s.tick(unit(64, 4), true).1.is_empty());
    assert!(s.tick(unit(80, 5), true).1.is_empty());
    assert!(s.tick(unit(96, 6), true).1[0].starts_with("r:6:march:truck:"));
}

#[test]
fn grounded_replacements_and_remote_contacts_cannot_manufacture_air_alerts() {
    let mut s = Case::default();
    let mut far = view(16, &["LAUNCHER"]);
    far["enemies"][0]["x"] = json!(110);
    assert!(s.tick(far, true).0.report().is_none());
    let (h, _) = s.tick(view(32, &["HEAVY"]), true);
    assert_eq!((h.payload.as_str(), h.wanted), ("HEAVY", 3));
    let mut s = Case {
        patch: "[HEAVY]\nBalloonHover=no",
        ..Default::default()
    };
    assert!(s.tick(view(32, &["HEAVY"]), true).0.report().is_none());
}
const BOMBER: &str = r#"
[HEAVY]
Speed=5
Primary=Bomb
[Bomb]
Damage=250
Range=1.5
ROF=50
Projectile=Bullet
Warhead=Hit
[Flak]
Range=6
Damage=35
Burst=1
ROF=50
Warhead=Hit
"#;
#[test]
fn a_short_range_bomber_needs_fire_outside_the_building_cluster() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(16, &["HEAVY"]);
    v["enemies"][0]["x"] = json!(32);
    v["units"] = json!([{"id":"truck","category":"vehicle","type":"HTK","health":100,"x":8,"y":9,"capabilities":["guard","march"]}]);
    let (h, orders) = s.tick(v, true);
    let lead = h.barrier.lead.unwrap();
    assert!(lead.0 > h.goal.unwrap().0 + 5, "{lead:?}");
    assert_eq!(h.barrier.hp, 2000);
    assert!(h.barrier.each > 0 && h.barrier.each < 400);
    assert!(h.wanted > 4);
    assert_eq!(h.guards, 1);
    assert!(orders[0].starts_with("r:1:march:truck:"));
    let h = s.tick(view(176, &[]), true).0;
    assert_eq!(h.goal, h.barrier.lead);
    assert!(s.tick(view(1312, &[]), true).0.report().is_none());
}
#[test]
fn a_live_target_in_range_outranks_an_interception_waypoint() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(32, &["HEAVY"]);
    v["enemies"][0]["health"] = json!(30);
    v["units"] = json!([{"id":"truck","category":"vehicle","type":"HTK","health":100,"x":18,"y":14,"capabilities":["guard","march"]}]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"shoot","kind":"attack","unit":"truck","target":"x0"}));
    let (h, o) = s.tick(v, true);
    assert_eq!(h.barrier.hp, 600);
    assert_eq!(o, ["shoot"]);
    let (h, o) = s.tick(view(48, &[]), true);
    assert_eq!(h.age, 16);
    assert!(o.is_empty());
}
#[test]
fn fixed_coverage_requires_power_and_range_and_other_flyers_stay_on_normal_posts() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(16, &["HEAVY"]);
    v["buildings"].as_array_mut().unwrap().push(
        json!({"id":"flak","type":"NAFLAK","x":13,"y":11,"health":100,"category":"building"}),
    );
    let (h, _) = s.tick(v.clone(), false);
    assert!(h.barrier.fixed > 0);
    v["economy"]["powerDrain"] = json!(280);
    v["tick"] = json!(2);
    v["frame"] = json!(32);
    let (h, _) = s.tick(v, false);
    assert_eq!(h.barrier.fixed, 0);
    let mut fast = Case {
        patch: "[HEAVY]\nSpeed=10\n[Gun]\nRange=10",
        ..Default::default()
    };
    let (h, _) = fast.tick(view(16, &["HEAVY"]), true);
    assert!(h.barrier.lead.is_none() && h.wanted == 3);
}

fn march_cell(order: &str) -> Cell {
    let parts = order.split(':').collect::<Vec<_>>();
    assert_eq!(parts[2], "march", "{order}");
    Cell(parts[4].parse().unwrap(), parts[5].parse().unwrap())
}

#[test]
fn two_ready_guards_use_different_sides_of_the_approach() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(16, &["HEAVY"]);
    v["enemies"][0]["x"] = json!(29);
    v["units"] = json!([
        {"id":"a","category":"vehicle","type":"HTK","health":100,"x":9,"y":10,"capabilities":["guard","march"]},
        {"id":"b","category":"vehicle","type":"HTK","health":100,"x":10,"y":10,"capabilities":["guard","march"]}]);
    let (_, o) = s.tick(v, true);
    assert_eq!(o.len(), 2);
    let (a, b) = (march_cell(&o[0]), march_cell(&o[1]));
    assert!(
        (a.1 - 10) * (b.1 - 10) < 0 && (a.1 - 10).abs() >= 3 && (b.1 - 10).abs() >= 3,
        "{o:?}"
    );
}

#[test]
fn an_exposed_vehicle_steps_aside_then_shoots_from_a_safe_cell() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(32, &["HEAVY"]);
    v["units"] = json!([{"id":"truck","category":"vehicle","type":"HTK","health":100,"x":16,"y":10,"capabilities":["guard","march"]}]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"shoot","kind":"attack","unit":"truck","target":"x0"}));
    let (_, o) = s.tick(v.clone(), true);
    let p = march_cell(&o[0]);
    assert!(p.d(Cell(17, 10)) <= 36 && (p.1 - 10).abs() >= 3, "{p:?}");
    v["frame"] = 48.into();
    v["tick"] = 3.into();
    let (_, o) = s.tick(v.clone(), true);
    assert!(o.is_empty(), "{o:?}");
    v["frame"] = 64.into();
    v["tick"] = 4.into();
    v["units"][0]["x"] = p.0.into();
    v["units"][0]["y"] = p.1.into();
    let (_, o) = s.tick(v, true);
    assert_eq!(o, ["shoot"]);
}

#[test]
fn a_shooter_with_no_walkable_escape_keeps_its_visible_shot() {
    let mut s = Case {
        patch: BOMBER,
        ..Default::default()
    };
    let mut v = view(16, &["HEAVY"]);
    v["exploredTerrain"] = json!([]);
    v["units"] = json!([{"id":"truck","category":"vehicle","type":"HTK","health":100,"x":16,"y":10,"capabilities":["guard","march"]}]);
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"shoot","kind":"attack","unit":"truck","target":"x0"}));
    let (_, o) = s.tick(v, true);
    assert_eq!(o, ["shoot"]);
}

#[test]
fn catalog_kinds_drive_screen_value_weights() {
    let book = compile(
        "[General]\nPrerequisiteTech=LABK\n[BuildingTypes]\n30=YARDK\n31=FACTK\n32=REFK\n33=BARRK\n34=LABK\n35=POWRK\n36=RADARK\n\
         [YARDK]\nConstructionYard=yes\n[FACTK]\nFactory=UnitType\n[REFK]\nDockUnload=yes\nNumberOfDocks=1\n\
         [BARRK]\nFactory=InfantryType\n[LABK]\nCost=100\n[POWRK]\nPower=100\n[RADARK]\nRadar=yes\nPower=-10\n",
    );
    let cases: &[(&str, i32)] = &[
        ("YARDK", 6),
        ("FACTK", 4),
        ("REFK", 4),
        ("BARRK", 3),
        ("LABK", 3),
        ("POWRK", 2),
        ("RADARK", 0),
        ("UNKNOWN", 0),
    ];
    for &(code, expected) in cases {
        assert_eq!(value(&book, code), expected, "{code}");
    }
}
