use super::*;
use crate::{execute::resolve, rules::tests::compile, tracking::Registry};
use serde_json::{Value, json};

fn rules() -> Book {
    compile(
        r#"
[VehicleTypes]
1=BFRT
2=RIVAL
3=HEAVY
4=SAFE
5=FV
6=GUN
[InfantryTypes]
1=MAN
[BFRT]
Armor=heavy
Strength=600
Speed=4
Primary=Small
OpenTopped=yes
Passengers=5
SizeLimit=2
Cost=2000
OmniCrusher=yes
OmniCrushResistant=yes
Crusher=yes
[RIVAL]
Armor=heavy
Strength=400
Speed=6
Primary=RivalCannon
Cost=900
[HEAVY]
Armor=heavy
Strength=800
Speed=4
Primary=RivalCannon
Cost=1750
[SAFE]
Armor=heavy
Strength=1000
OmniCrushResistant=yes
Speed=2
Cost=3000
[FV]
Strength=200
Speed=10
Armor=light
Gunner=yes
Passengers=1
Primary=Small
Cost=600
[GUN]
Strength=400
Armor=heavy
Speed=4
Primary=Big
Cost=1200
[MAN]
Armor=none
Strength=100
Speed=4
Crushable=yes
Cost=100
[Small]
Damage=10
Range=5
ROF=15
Warhead=Test
[RivalCannon]
Damage=28
Range=6
ROF=60
Warhead=Test
[Big]
Damage=180
Range=8
ROF=50
Warhead=Test
[Test]
Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%
"#,
    )
}
fn enemy(id: &str, code: &str, x: i32, y: i32) -> Value {
    json!({"id":id,"type":code,"category":if code=="MAN"{"infantry"}else{"vehicle"},"owner":"other","health":100,"x":x,"y":y})
}
fn scene(i: u32) -> Value {
    let terrain: Vec<_> = (10..=30)
        .map(|y| json!({"x":10,"y":y,"cells":"g".repeat(21)}))
        .collect();
    json!({"tick":i,"frame":32000+i*16,"rally":[20,20],"maxOrdersPerStep":16,"allies":[],"buildings":[],"neutralBuildings":[],
        "units":[{"id":"fort","category":"vehicle","type":"BFRT","health":100,"x":20,"y":20,"capabilities":["march","stop","move_target"],"occupants":0}],
        "enemies":[enemy("foot","MAN",21,21),enemy("tank","RIVAL",23,20)],
        "actions":[],"production":[],"terrain":[],"exploredTerrain":terrain})
}
#[derive(Default)]
struct Field {
    registry: Registry,
    combat: Combat,
    map: Geography,
}
impl Field {
    fn run(&mut self, b: &Book, v: &Value, mode: &str) -> (Vec<String>, Activity) {
        let w = World::read(v).unwrap();
        let ids = self.registry.advance(&w, b);
        self.map.update(&w);
        let intel = Intel::read(&w, b, Policy::default());
        let t = Turn {
            w: &w,
            book: b,
            ids: &ids,
            map: &self.map,
            intel: &intel,
            policy: Default::default(),
        };
        let mut a = Activity::default();
        let id = ids.id(w.units[0]);
        match mode {
            "occupied" => {
                a.occupied.insert(id);
            }
            "posted" => {
                a.braced.insert(id);
            }
            _ => {}
        }
        let mut p = vec![];
        let mut r = self.combat.plan(&t, &mut a, &mut p);
        if mode == "override" {
            p.push((240, Intent::Stance(w.units[0], "stop")));
        }
        let mut orders = resolve(&w, p);
        if mode == "drop" {
            orders.clear()
        }
        self.combat.submitted(&t, &orders, &mut r);
        (orders, a)
    }
}

#[test]
fn blast_flags_require_a_bounded_conventional_payload() {
    let b = compile("[APOC]\nExplodes=yes\n[WH]\nCellSpread=.3");
    let mut target = b.get("APOC", "vehicle", 0, None);
    let hull = target;
    assert!(collision_margin(&hull, &target).is_some_and(|d| d > 0));
    for flag in ["Radiation", "PsychicDamage", "Poison"] {
        let b = compile(&format!(
            "[APOC]\nExplodes=yes\n[WH]\nCellSpread=.3\n{flag}=yes"
        ));
        let special = b.get("APOC", "vehicle", 0, None);
        assert_eq!(collision_margin(&hull, &special), None);
    }
    target.death.rad_level = 30;
    assert_eq!(collision_margin(&hull, &target), None);
    target.death.rad_level = 0;
    target.primary.suicide = true;
    assert_eq!(collision_margin(&hull, &target), None);
    target.primary.suicide = false;
    target.death.radius = 2 * SCALE;
    assert_eq!(collision_margin(&hull, &target), None);
    target.death.radius = SCALE / 3;
    target.death.base = 900;
    assert_eq!(collision_margin(&hull, &target), None);
    target.death = Default::default();
    assert_eq!(collision_margin(&hull, &target), None);
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn an_isolated_heavy_tank_can_be_crossed_but_its_cover_and_the_cargo_matter() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
        eprintln!("SKIP missing BURO_RULES_INI");
        return;
    };
    let b = Book::load(
        &crate::rules::Sources {
            base: Some(file.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let hull = b.get("BFRT", "vehicle", 0, None);
    let tank = b.get("APOC", "vehicle", 0, None);
    assert!(tank.explodes && hull.definitely_crushes(&tank));
    assert!(collision_margin(&hull, &tank).is_some());
    assert_eq!(
        collision_margin(&hull, &b.get("DTRUCK", "vehicle", 0, None)),
        None
    );
    let mut f = Field::default();
    let mut v = scene(1);
    v["enemies"] = json!([enemy("tank", "APOC", 25, 20)]);
    let (o, a) = f.run(&b, &v, "");
    assert_eq!(o, ["r:1:move_target:fort:tank"], "{:?}", a.events);
    v["tick"] = json!(2);
    v["frame"] = json!(32032);
    v["units"][0]["x"] = json!(21);
    v["units"][0]["health"] = json!(65);
    let (o, a) = f.run(&b, &v, "");
    assert!(
        o.is_empty() && f.combat.passes.len() == 1,
        "{o:?} {:?}",
        a.events
    );
    for case in ["full", "covered", "demolition"] {
        let mut v = scene(1);
        v["enemies"] = json!([enemy("tank", "APOC", 25, 20)]);
        match case {
            "full" => v["units"][0]["occupants"] = json!(5),
            "covered" => v["enemies"]
                .as_array_mut()
                .unwrap()
                .push(enemy("wing", "HTNK", 25, 22)),
            _ => v["enemies"][0]["type"] = json!("DTRUCK"),
        }
        let (o, a) = Field::default().run(&b, &v, "");
        assert!(!a.events.contains(&"fortress_cross"), "{case} {o:?}");
    }
}

#[test]
fn a_tank_takes_priority_over_nearby_infantry_without_an_attack_offer() {
    let mut f = Field::default();
    let b = rules();
    let (o, a) = f.run(&b, &scene(0), "drop");
    assert!(
        o.is_empty() && a.events.contains(&"fortress_cross") && f.combat.passes.is_empty(),
        "{:?}",
        a.events
    );
    let (o, a) = f.run(&b, &scene(1), "");
    assert_eq!(o, ["r:1:move_target:fort:tank"], "{:?}", a.events);
    assert_eq!(f.combat.passes.len(), 1);
    for i in 2..=5 {
        let mut v = scene(i);
        v["units"][0]["x"] = json!(20 + (i - 1) / 2);
        let (o, a) = f.run(&b, &v, "");
        assert!(
            o.is_empty() && a.occupied.len() == 1,
            "{i} {o:?} {:?}",
            a.events
        );
    }
    let mut overlap = scene(6);
    overlap["units"][0]["x"] = json!(23);
    let (o, a) = f.run(&b, &overlap, "");
    assert!(o.is_empty() && a.events.contains(&"fortress_overlap") && a.verified == 0);
    let mut v = scene(7);
    v["units"][0]["x"] = json!(23);
    v["enemies"] = json!([]);
    let (_, a) = f.run(&b, &v, "");
    assert!(a.events.contains(&"cross_cell_observed"));
    assert_eq!(a.verified, 0, "arrival is not a kill");
}

#[test]
fn a_pass_corrects_the_old_cell_only_after_a_fresh_command_wins() {
    let b = rules();
    let mut f = Field::default();
    let (o, _) = f.run(&b, &scene(0), "");
    assert_eq!(o, ["r:0:move_target:fort:tank"]);
    let changed = |i| {
        let mut v = scene(i);
        v["enemies"][1] = enemy(&format!("new{i}"), "RIVAL", 23, 21);
        v["units"][0]["x"] = json!(21);
        v
    };
    let (o, a) = f.run(&b, &changed(1), "drop");
    assert!(o.is_empty() && a.events.contains(&"fortress_correct"));
    assert_eq!(f.combat.passes.values().next().unwrap().goal, Cell(23, 20));
    let (o, a) = f.run(&b, &changed(2), "");
    assert_eq!(o, ["r:2:move_target:fort:new2"], "{:?}", a.events);
    let retained = f.combat.passes.values().next().unwrap();
    assert_eq!((retained.at, retained.goal), (32000, Cell(23, 21)));
    let (o, _) = f.run(&b, &changed(3), "");
    assert!(o.is_empty(), "the current endpoint has not changed");
    let mut last = changed(10);
    last["enemies"][1]["x"] = json!(24);
    let (_, a) = f.run(&b, &last, "");
    assert!(f.combat.passes.is_empty() && !a.events.contains(&"fortress_correct"));
}

#[test]
fn a_crossing_tank_requires_fresh_safety_and_must_not_restart_a_chase() {
    let b = rules();
    for case in [
        "escaping",
        "moved_away",
        "ambiguous",
        "recalled",
        "blocking",
        "entering",
        "lost_order",
        "unarmed",
    ] {
        let mut f = Field::default();
        let (o, _) = f.run(&b, &scene(0), "");
        assert_eq!(o, ["r:0:move_target:fort:tank"]);
        let mut v = scene(1);
        v["enemies"][1] = enemy("shifted", "RIVAL", 22, 20);
        match case {
            "moved_away" => v["enemies"][1]["x"] = json!(24),
            "escaping" => {
                v["enemies"][1]["x"] = json!(24);
                v["enemies"][1]["moving"] = json!(true);
            }
            "ambiguous" => v["enemies"]
                .as_array_mut()
                .unwrap()
                .push(enemy("peer", "RIVAL", 23, 21)),
            "blocking" => v["exploredTerrain"][10]["cells"] = json!("ggggggggggg0ggggggggg"),
            "entering" => v["units"][0]["x"] = json!(22),
            "unarmed" => v["units"][0]["capabilities"] = json!(["stop"]),
            "lost_order" => v["enemies"] = json!([]),
            _ => {}
        }
        let (o, a) = f.run(&b, &v, if case == "recalled" { "posted" } else { "" });
        assert!(!a.events.contains(&"fortress_correct"), "{case} {o:?}");
        assert_eq!(
            a.events.contains(&"fortress_overlap"),
            case == "entering",
            "{case}"
        );
        assert_eq!(
            f.combat.passes.len(),
            usize::from(case == "entering"),
            "{case} {o:?}"
        );
    }
}

#[test]
fn a_superseding_order_releases_a_pass_even_when_the_target_stays_in_place() {
    let b = rules();
    let mut field = Field::default();
    assert_eq!(
        field.run(&b, &scene(0), "").0,
        ["r:0:move_target:fort:tank"]
    );
    assert_eq!(field.run(&b, &scene(1), "override").0, ["r:1:stop:fort"]);
    assert!(field.combat.passes.is_empty());
    assert_eq!(
        field.run(&b, &scene(2), "").0,
        ["r:2:move_target:fort:tank"]
    );
}

#[test]
fn a_pass_respects_speed_terrain_armour_and_command_ownership() {
    let b = rules();
    for case in [
        "immune",
        "unknown",
        "moving",
        "far",
        "wall",
        "low",
        "posted",
        "occupied",
        "no_move",
        "other_car",
        "screened",
        "allied",
        "passenger",
        "cheap",
        "live",
    ] {
        let mut v = scene(0);
        match case {
            "immune" => v["enemies"][1]["type"] = json!("SAFE"),
            "unknown" => v["enemies"][1]["type"] = json!("unseen"),
            "moving" => v["enemies"][1]["moving"] = json!(true),
            "far" => v["enemies"][1]["x"] = json!(26),
            "wall" => v["exploredTerrain"][10]["cells"] = json!("ggggggggggg0ggggggggg"),
            "low" => v["units"][0]["health"] = json!(45),
            "no_move" => v["units"][0]["capabilities"] = json!(["march"]),
            "other_car" => v["units"][0]["type"] = json!("FV"),
            "screened" => {
                v["enemies"]
                    .as_array_mut()
                    .unwrap()
                    .push(enemy("support", "GUN", 24, 21));
                v["enemies"]
                    .as_array_mut()
                    .unwrap()
                    .push(enemy("help", "GUN", 25, 21));
            }
            "passenger" => {
                v["units"][0]["occupants"] = json!(5);
                v["enemies"]
                    .as_array_mut()
                    .unwrap()
                    .push(enemy("support", "GUN", 24, 21));
            }
            "allied" => {
                v["enemies"].as_array_mut().unwrap().pop();
            }
            "cheap" => v["enemies"][1]["health"] = json!(1),
            _ => {}
        }
        let (o, a) = Field::default().run(&b, &v, case);
        assert_eq!(
            a.events.contains(&"fortress_cross"),
            case == "live",
            "{case} {o:?} {:?}",
            a.events
        );
    }
}
#[test]
fn two_fortresses_split_high_value_targets_and_release_under_covering_fire() {
    let b = rules();
    let mut f = Field::default();
    let mut v = scene(0);
    let mut other = v["units"][0].clone();
    other["id"] = json!("other");
    other["y"] = json!(21);
    v["units"].as_array_mut().unwrap().push(other);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(enemy("big", "HEAVY", 23, 21));
    let (o, a) = f.run(&b, &v, "");
    assert_eq!(o.len(), 2, "{o:?} {:?}", a.events);
    assert_eq!(o.iter().filter(|s| s.ends_with(":big")).count(), 1);
    assert_eq!(o.iter().filter(|s| s.ends_with(":tank")).count(), 1);
    v["tick"] = json!(1);
    v["frame"] = json!(32016);
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(enemy("help", "GUN", 24, 21));
    v["enemies"]
        .as_array_mut()
        .unwrap()
        .push(enemy("help2", "GUN", 24, 22));
    let (o, a) = f.run(&b, &v, "");
    assert!(
        f.combat.passes.is_empty() && a.events.contains(&"cross_released"),
        "{o:?} {:?}",
        a.events
    );
}
