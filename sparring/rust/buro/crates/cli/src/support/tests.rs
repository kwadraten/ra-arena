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

fn data(extra: &str) -> Book {
    compile(&format!(
        r#"
[General]
LightningCellSpread=10
LightningWarhead=Weather
LightningDamage=250
DominatorDamage=1000
DominatorCaptureRange=1
DominatorWarhead=Psi
ForceShieldRadius=4
ForceShieldDuration=500
ForceShieldBlackoutDuration=1000
[CombatDamage]
IronCurtainDuration=750
[BuildingTypes]
8=GACNST
9=NAMISL
[GACNST]
ConstructionYard=yes
Strength=1000
Armor=steel
Cost=3000
[NAMISL]
Strength=800
Cost=5000
SuperWeapon=NukeSpecial
[VehicleTypes]
8=MTNK
[MTNK]
Cost=700
Strength=300
Primary=Gun
[ParaDropSpecial]
Type=ParaDrop
Action=ParaDrop
[AmericanParaDropSpecial]
Type=AmerParaDrop
Action=AmerParaDrop
[ForceShieldSpecial]
Type=ForceShield
Action=ForceShield
[IronCurtainSpecial]
Type=IronCurtain
Action=IronCurtain
Range=1.4
[NukeSpecial]
Type=MultiMissile
Action=Nuke
WeaponType=NukeCarrier
[NukePayload]
Damage=600
Warhead=NUKE
[NUKE]
CellSpread=10
Verses=100%,100%,100%,200%,100%,100%,60%,100%,8%,100%,100%
[LightningStormSpecial]
Type=LightningStorm
Action=LightningStorm
[Weather]
CellSpread=2
Verses=1,1,1,1,1,1,1,1,.5,1,1
[PsychicDominatorSpecial]
Type=PsychicDominator
Action=PsychicDominator
[Psi]
CellSpread=7
Verses=0%,0%,0%,0%,0%,0%,100%,100%,6%,0%,0%
{extra}"#
    ))
}
struct Scene {
    book: Book,
    reg: Registry,
    map: Geography,
    support: Support,
}
impl Default for Scene {
    fn default() -> Self {
        Self {
            book: data(""),
            reg: Default::default(),
            map: Default::default(),
            support: Default::default(),
        }
    }
}
fn world(i: u32, code: &str) -> Value {
    json!({"frame":16*i,"tick":i,"rally":[8,7],"maxOrdersPerStep":5,"units":[],"buildings":[],"allies":[],
        "enemies":[{"id":"enemy","x":40,"y":40,"owner":"other","category":"building","type":"GACNST","health":100}],
        "superweapons":[{"type":code,"target":"cell"}],
        "economy":{"credits":4000,"powerOutput":200,"powerDrain":100},
        "neutralBuildings":[],"actions":[],"terrain":[],"exploredTerrain":[],"production":[]})
}
impl Scene {
    fn step(&mut self, v: Value, locked: bool, sent: bool) -> (Vec<String>, Activity) {
        let w = World::read(&v).unwrap();
        self.map.update(&w);
        let ids = self.reg.advance(&w, &self.book);
        let intel = Intel::read(&w, &self.book, Default::default());
        let t = Turn {
            w: &w,
            map: &self.map,
            book: &self.book,
            intel: &intel,
            ids: &ids,
            policy: Default::default(),
        };
        let mut tasks = Activity::default();
        if locked {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = vec![];
        self.support.plan(&t, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        self.support.submitted(&t, if sent { &orders } else { &[] });
        (orders, tasks)
    }
    fn play(&mut self, v: Value) -> Vec<String> {
        self.step(v, false, true).0
    }
}

#[test]
fn three_offensive_types_require_current_offer_and_exclude_friends() {
    for code in [
        "NukeSpecial",
        "LightningStormSpecial",
        "PsychicDominatorSpecial",
    ] {
        let v = world(0, code);
        assert_eq!(
            Scene::default().play(v.clone()),
            [format!("r:0:superweapon:{code}:40:40")]
        );
        for group in ["units", "allies", "buildings", "neutralBuildings"] {
            let mut nearby = v.clone();
            nearby[group] =
                json!([{"id":"friendly","x":42,"y":40,"type":"MTNK","category":"vehicle"}]);
            assert!(Scene::default().play(nearby).is_empty(), "{code} {group}");
        }
        let mut missing = v.clone();
        missing["allies"] = Value::Null;
        assert!(Scene::default().play(missing).is_empty());
        let mut hidden = v.clone();
        hidden["enemies"] = json!([]);
        assert!(Scene::default().play(hidden).is_empty());
        let mut timer_only = v;
        timer_only["superweapons"] = json!([]);
        timer_only["superweaponTimers"] =
            json!([{"type":code,"state":"ready","framesRemaining":0}]);
        assert!(Scene::default().play(timer_only).is_empty());
    }
}

#[test]
fn blast_size_and_map_overrides_change_choice() {
    let mut v = world(0, "LightningStormSpecial");
    v["units"] = json!([{"id":"m","type":"MTNK","x":55,"y":40}]);
    assert!(Scene::default().play(v.clone()).is_empty());
    v["units"][0]["x"] = json!(56);
    assert_eq!(Scene::default().play(v.clone()).len(), 1);
    let mut s = Scene {
        book: data("[General]\nLightningCellSpread=12"),
        ..Default::default()
    };
    assert!(s.play(v).is_empty());
    assert_eq!(s.book.support.get(Kind::Storm).unwrap().versus[8], 50);
    for extra in [
        "[NukeSpecial]\nWeaponType=Unknown",
        "[NukeSpecial]\nType=ChronoWarp",
        "[NUKE]\nVerses=1,2,3",
        "[NUKE]\nCellSpread=NaN",
        "[NukeSpecial]\nSW.RequiresTarget=all",
    ] {
        assert!(data(extra).support.get(Kind::Nuke).is_none(), "{extra}");
    }
}

#[test]
fn unsupported_click_types_and_cooldown_only_after_submission() {
    for code in [
        "Unknown",
        "ChronoSphereSpecial",
        "ChronoWarpSpecial",
        "SpyPlaneSpecial",
    ] {
        assert!(Scene::default().play(world(0, code)).is_empty(), "{code}");
    }
    let mut s = Scene::default();
    let mut v = world(0, "NukeSpecial");
    v["superweapons"][0]["target"] = json!("none");
    assert!(s.play(v).is_empty());
    assert_eq!(s.step(world(1, "NukeSpecial"), false, false).0.len(), 1);
    assert!(s.support.cooling.is_empty());
    assert_eq!(s.play(world(2, "NukeSpecial")).len(), 1);
    assert!(s.play(world(3, "NukeSpecial")).is_empty());
    assert_eq!(s.play(world(17, "NukeSpecial")).len(), 1);
}

const GEN: &str = "GeneticConverterSpecial";
const CONVERT: &str = r#"[General]
MutateExplosion=yes
InfantryMutate=GENDEATH
AnimToInfantry=BRUTE
[SpecialWeapons]
MutateExplosionWarhead=Cloud
[GeneticConverterSpecial]
Type=GeneticConverter
Action=GeneticConverter
Range=5
[Cloud]
CellSpread=5
PercentAtMax=1
InfDeath=9
Verses=100%,100%,100%,0%,0%,0%,0%,0%,0%,0%,0%
[InfantryTypes]
1=E1
2=BRUTE
3=ADOG
[E1]
Strength=125
Armor=none
Cost=200
[BRUTE]
Strength=200
Armor=plate
Cost=500
[ADOG]
NotHuman=yes
Strength=100
Armor=none
Cost=200
"#;

fn mutants(extra: &str) -> Scene {
    Scene {
        book: data(&format!("{CONVERT}{extra}")),
        ..Default::default()
    }
}

fn crowd(i: u32) -> Value {
    let mut v = world(i, GEN);
    v["enemies"] = json!([
        {"id":"l","x":36,"y":40,"owner":"other","category":"infantry","type":"E1","health":100},
        {"id":"r","x":44,"y":40,"owner":"other","category":"infantry","type":"E1","health":100},
        {"id":"c","x":40,"y":40,"owner":"other","category":"infantry","type":"E1","health":100}
    ]);
    v
}

#[test]
fn converter_uses_the_actual_cloud_and_limits_exposure_to_friends() {
    let v = crowd(0);
    assert_eq!(
        mutants("").play(v.clone()),
        ["r:0:superweapon:GeneticConverterSpecial:40:40"]
    );
    for extra in [
        "[General]\nMutateExplosion=no",
        "[General]\nAnimToInfantry=E1",
        "[Cloud]\nPercentAtMax=0",
        "[Cloud]\nCellSpread=2",
        "[Cloud]\nVerses=0,1,1,0,0,0,0,0,0,0,0",
        "[Cloud]\nInfDeath=3",
        "[GeneticConverterSpecial]\nSW.RequiresTarget=all",
    ] {
        assert!(mutants(extra).play(v.clone()).is_empty(), "{extra}");
    }
    for group in ["units", "buildings", "allies", "neutralBuildings"] {
        let mut jam = v.clone();
        jam[group] =
            json!([{"id":"own","type":"E1","x":40,"y":44,"category":"infantry","health":100}]);
        assert!(mutants("").play(jam).is_empty(), "{group}");
    }
    for (code, cat) in [
        ("E1", "aircraft"),
        ("MTNK", "vehicle"),
        ("UNKNOWN", "infantry"),
    ] {
        let mut wrong = v.clone();
        wrong["enemies"][1]["type"] = json!(code);
        wrong["enemies"][1]["category"] = json!(cat);
        assert!(mutants("").play(wrong).is_empty(), "{code}");
    }
    let mut absent = v;
    absent["superweapons"] = json!([]);
    assert!(mutants("").play(absent).is_empty());
}

#[test]
fn converter_only_tracks_delivered_orders_and_releases_missing_effects() {
    let mut s = mutants("");
    let (d, a) = s.step(crowd(0), false, false);
    assert_eq!(d.len(), 1);
    assert!(a.events.contains(&"mutation_claim"));
    assert!(s.support.cooling.is_empty());
    assert_eq!(s.play(crowd(1)).len(), 1);
    let mut next = world(2, GEN);
    next["units"] =
        json!([{"id":"b","type":"BRUTE","category":"infantry","x":71,"y":40,"health":100}]);
    assert!(
        !s.step(next.clone(), false, true)
            .1
            .events
            .contains(&"mutation_arrival")
    );
    next["frame"] = json!(48);
    next["tick"] = json!(3);
    next["units"][0]["x"] = json!(42);
    assert!(
        s.step(next, false, true)
            .1
            .events
            .contains(&"mutation_arrival")
    );
    assert!(s.play(crowd(4)).is_empty());
    assert_eq!(s.play(crowd(16)).len(), 1);
    let (r, a) = s.step(crowd(32), false, true);
    assert!(a.events.contains(&"mutation_unconfirmed"));
    assert_eq!(r.len(), 1);
}

const SCAN: &str = "[SpyPlaneSpecial]\nType=SpyPlane\nAction=SpyPlane\n[SPYP]\nPrimary=Camera\n[Camera]\nDamage=6\n[PsychicRevealSpecial]\nType=PsychicReveal\nAction=PsychicReveal\n[CombatDamage]\nPsychicRevealRadius=15";

fn scan_scene() -> Scene {
    let mut s = Scene {
        book: data(SCAN),
        ..Default::default()
    };
    s.map.atlas.starts = vec![Cell(8, 7), Cell(71, 70)];
    s.map.atlas.opposite = Some(Cell(71, 70));
    s
}

fn request(i: u32, code: &str) -> Value {
    let mut v = world(i, code);
    v["enemies"] = json!([]);
    v
}

#[test]
fn reconnaissance_can_look_behind_the_first_rifle_line() {
    use crate::{
        campaign::Country,
        options::{Options, Policy},
    };
    let claim = |v: &Value, country, policy| {
        let mut s = scan_scene();
        let w = World::read(v).unwrap();
        s.map.update(&w);
        let ids = s.reg.advance(&w, &s.book);
        let mut intel = Intel::read(&w, &s.book, policy);
        intel.directive.country = country;
        let t = Turn {
            w: &w,
            map: &s.map,
            book: &s.book,
            intel: &intel,
            ids: &ids,
            policy,
        };
        let mut out = vec![];
        s.support.plan(&t, &mut Activity::default(), &mut out);
        resolve(&w, out)
    };
    let mut scan = request(640, "PsychicRevealSpecial");
    scan["exploredTerrain"] = json!([{"x":71,"y":70,"cells":"g"}]);
    let policy = Policy::default();
    let key = Country::Yuri;
    let orders = claim(&scan, key, policy);
    assert_eq!(orders.len(), 1);
    let fields = orders[0].split(':').collect::<Vec<_>>();
    let at = Cell(fields[4].parse().unwrap(), fields[5].parse().unwrap());
    let gap = at.d(Cell(71, 70));
    assert!((1..15 * 15).contains(&gap), "{orders:?}");
    assert!(claim(&scan, Country::Russia, policy).is_empty());
    for gate in ["yuri-economy", "recon-support"] {
        let off = Options::parse(["--ablate", gate].map(Into::into))
            .unwrap()
            .policy;
        assert!(claim(&scan, key, off).is_empty(), "{gate}");
    }
    let mut located = scan.clone();
    located["enemies"] = world(640, "PsychicRevealSpecial")["enemies"].clone();
    located["enemies"][0]["x"] = 71.into();
    located["enemies"][0]["y"] = 70.into();
    assert!(claim(&located, key, policy).is_empty());
    scan["superweapons"] = json!([]);
    assert!(claim(&scan, key, policy).is_empty());
}

#[test]
fn reconnaissance_retries_unsubmitted_and_observes_information_separately() {
    for code in ["PsychicRevealSpecial", "SpyPlaneSpecial"] {
        let mut s = scan_scene();
        let (order, a) = s.step(request(1, code), false, false);
        assert_eq!(order, [format!("r:1:superweapon:{code}:71:70")]);
        assert!(a.events.contains(&"recon_claim"));
        assert_eq!(s.play(request(2, code)).len(), 1);
        assert!(s.play(request(3, code)).is_empty());
        let mut v = request(4, code);
        v["exploredTerrain"] = json!([{"x":71,"y":70,"cells":"g"}]);
        v["superweapons"] = json!([]);
        let (_, a) = s.step(v.clone(), false, false);
        assert!(a.events.contains(&"recon_view"), "{code}");
        assert!(!s.step(v, false, false).1.events.contains(&"recon_view"));
    }
}

#[test]
fn reconnaissance_respects_authority_visibility_and_interrupted_flights() {
    let code = "SpyPlaneSpecial";
    let mut s = scan_scene();
    let mut v = request(0, code);
    v["superweapons"][0]["target"] = json!("none");
    assert!(s.play(v).is_empty());
    assert_eq!(s.play(request(1, code)).len(), 1);
    let (again, a) = s.step(request(106, code), false, true);
    assert!(a.events.contains(&"recon_unconfirmed"));
    assert!(!a.events.contains(&"recon_view"));
    assert_eq!(again.len(), 1);
    // An observation from a different game must not confirm the old order.
    let mut v = request(0, code);
    v["exploredTerrain"] = json!(
        (50..90)
            .map(|y| json!({"x":50,"y":y,"cells":"g".repeat(40)}))
            .collect::<Vec<_>>()
    );
    let (orders, a) = s.step(v, false, true);
    assert!(orders.is_empty());
    assert!(!a.events.contains(&"recon_view"));
    assert!(s.play(request(1, code)).is_empty());
    assert_eq!(s.play(request(110, code)).len(), 1);
}

#[test]
fn reconnaissance_never_assumes_unsupported_rule_or_own_start_is_hostile() {
    for bad in ["Damage=0", "Damage=-4", "Damage=9999", "Damage=oops"] {
        let mut s = scan_scene();
        s.book = data(&SCAN.replace("Damage=6", bad));
        assert!(s.play(request(2, "SpyPlaneSpecial")).is_empty(), "{bad}");
    }
    let mut s = scan_scene();
    s.map.atlas.starts.truncate(1);
    s.map.atlas.opposite = None;
    assert!(s.play(request(0, "PsychicRevealSpecial")).is_empty());
    s.book = data(&SCAN.replace("Action=PsychicReveal", "Action=PsychicReveal\nPreClick=yes"));
    s.map.atlas.starts.push(Cell(80, 90));
    assert!(s.play(request(1, "PsychicRevealSpecial")).is_empty());
}

fn tank(id: &str, x: i32) -> Value {
    json!({"id":id,"type":"MTNK","category":"vehicle","x":x,"y":10,"health":100})
}
fn yard() -> Value {
    json!({"id":"base","type":"GACNST","x":10,"y":10,"category":"building","health":25})
}
#[test]
fn shield_requires_threatened_visible_owned_structure_and_blackout_budget() {
    let mut v = world(0, "ForceShieldSpecial");
    v["buildings"] = json!([yard()]);
    v["enemies"] = json!([tank("enemy", 15)]);
    assert!(Scene::default().play(v.clone()).is_empty());
    v["terrain"] = json!([{"x":10,"y":10,"kind":0}]);
    assert_eq!(
        Scene::default().play(v.clone()),
        ["r:0:superweapon:ForceShieldSpecial:10:10"]
    );
    let mut costly = Scene {
        book: data("[General]\nForceShieldBlackoutDuration=9000"),
        ..Default::default()
    };
    assert!(costly.play(v.clone()).is_empty());
    v["buildings"][0]["health"] = json!(80);
    assert!(Scene::default().play(v).is_empty());
}

#[test]
fn iron_curtain_never_targets_nearby_infantry() {
    let mut v = world(0, "IronCurtainSpecial");
    v["units"] = json!([tank("a", 10), tank("b", 11)]);
    v["enemies"] = json!([tank("e", 16)]);
    assert_eq!(Scene::default().play(v.clone()).len(), 1);
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"f","type":"I","category":"infantry","x":10,"y":11}));
    assert!(Scene::default().play(v).is_empty());
}

fn warning(i: u32, sec: i32, owner: &str) -> Value {
    let mut v = world(i, "unknown");
    v["enemies"][0]["type"] = json!("NAMISL");
    v["enemySuperweaponTimers"] =
        json!([{"player":owner,"type":"NukeSpecial","displaySecondsRemaining":sec}]);
    v["buildings"] = json!([yard()]);
    v["units"] = json!([tank("a", 12), tank("b", 11), tank("c", 9)]);
    v["terrain"] = json!([{"x":17,"y":10,"kind":0}]);
    v["actions"] = json!([{"kind":"move","id":"offset","unit":"a","x":17,"y":10}]);
    v
}
#[test]
fn display_bucket_requires_matching_owner_clock_and_free_step() {
    for (a, b, owner, locked, trigger) in [
        (7, 6, "other", false, true),
        (7, 6, "wrong", false, false),
        (0, 0, "other", false, false),
        (7, 6, "other", true, false),
        (2, 5, "other", false, false),
    ] {
        let mut s = Scene::default();
        assert!(s.play(warning(0, a, owner)).is_empty());
        let (orders, activity) = s.step(warning(1, b, owner), locked, true);
        assert_eq!(orders == ["offset"], trigger, "{a} {b} {owner} {locked}");
        assert_eq!(activity.verified, 0);
        assert!(s.play(warning(2, b - 1, owner)).is_empty() || !trigger);
    }
}

#[test]
fn paradrop_requires_height_adjusted_playfield_even_on_explored_walkable_ground() {
    let id = "1".repeat(64);
    let mut s = Scene::default();
    s.map.atlas = crate::atlas::Atlas::parse(
        &json!({"schema":1, "source":id,"rules":id,
 "size":"0,0,90,110","local":"3,5,84,90","starts":{"0":[40,82],"1":[146,77]},
 "tech":[],"regions":[]}),
        &format!("{id}-{id}"),
    )
    .unwrap();
    s.map
        .import(&json!({"schema":1,"source":id,"rules":id,"theater":"SNOW",
 "rows":[[81,28,2,67,10],[81,30,1,65,10],[81,31,1,67,10]]}))
        .unwrap();
    for (i, x) in [28, 29, 30, 31].into_iter().enumerate() {
        let mut v = world(i as u32, "AmericanParaDropSpecial");
        v["rally"] = json!([x, 81]);
        v["enemies"] = json!([]);
        v["terrain"] = json!([{"x":x,"y":81,"kind":0}]);
        let orders = s.play(v);
        assert_eq!(orders.len(), usize::from(x == 31), "{x} {orders:?}");
    }
}

#[test]
fn parachute_fallback_and_water_rejection() {
    let mut v = world(0, "ParaDropSpecial");
    assert_eq!(
        Scene::default().play(v.clone()),
        ["r:0:superweapon:ParaDropSpecial:8:7"]
    );
    v["terrain"] = json!([{"x":8,"y":7,"kind":2}]);
    assert!(Scene::default().play(v).is_empty());
}

#[test]
fn protect_planned_entries_and_reject_yard_sale_conflict() {
    let mut s = Scene::default();
    let mut v = world(0, "NukeSpecial");
    v["buildings"] = json!([yard()]);
    v["units"] = json!([tank("a", 9)]);
    v["terrain"] = json!([{"x":10,"y":10,"kind":0}]);
    v["enemies"].as_array_mut().unwrap().push(tank("e", 16));
    v["actions"] = json!([{"kind":"sell","id":"sale","unit":"base"}]);
    let w = World::read(&v).unwrap();
    s.map.update(&w);
    let ids = s.reg.advance(&w, &s.book);
    let intel = Intel::read(&w, &s.book, Default::default());
    let t = Turn {
        w: &w,
        ids: &ids,
        intel: &intel,
        book: &s.book,
        map: &s.map,
        policy: Default::default(),
    };
    let blast = s.book.support.get(Kind::Nuke).unwrap();
    let shield = s.book.support.get(Kind::Shield).unwrap();
    let empty = vec![];
    assert!(offensive(&t, blast, &empty).is_some());
    assert!(defensive(&t, Kind::Shield, shield, &empty).is_some());
    let march = vec![(90, Intent::Route(w.units[0], Cell(40, 39), true))];
    assert!(offensive(&t, blast, &march).is_none());
    let sale = vec![(95, Intent::Offered(&v["actions"][0]))];
    assert!(defensive(&t, Kind::Shield, shield, &sale).is_none());
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn original_support_profiles() {
    let Some(path) = std::env::var_os("BURO_RULES_INI") else {
        eprintln!("SKIP BURO_RULES_INI missing");
        return;
    };
    let book = Book::load(
        &Sources {
            base: Some(path.into()),
            ..Default::default()
        },
        None,
    )
    .unwrap();
    let set = &book.support;
    assert_eq!(set.effects.len(), 12);
    let m = set.get(Kind::Mutation).unwrap();
    assert_eq!(
        (m.radius, m.damage, m.versus[0], m.versus[3]),
        (5, 10000, 100, 0)
    );
    assert_eq!(set.get(Kind::SpyPlane).unwrap().radius, 6);
    assert_eq!(set.get(Kind::Reveal).unwrap().radius, 10);
    let n = set.get(Kind::Nuke).unwrap();
    assert_eq!((n.damage, n.radius, n.versus[8]), (600, 10, 8));
    let s = set.get(Kind::Storm).unwrap();
    assert_eq!((s.damage, s.scatter, s.radius), (250, 10, 2));
    let p = set.get(Kind::Mind).unwrap();
    assert_eq!((p.damage, p.radius, p.capture), (1000, 7, 1));
    assert_eq!(set.get(Kind::Shield).unwrap().blackout, 1000);
}

fn chrono_book() -> Book {
    data(
        r#"
[InfantryTypes]
2=E1
[E1]
Cost=100
Strength=100
Speed=4
[ChronoSphereSpecial]
Type=ChronoSphere
Action=ChronoSphere
PreClick=yes
[ChronoWarpSpecial]
Type=ChronoWarp
Action=ChronoWarp
PostClick=yes
PreDependent=ChronoSphere
Range=1.4
"#,
    )
}

#[test]
fn chronosphere_water_kill_armor_drop_safety_and_recovery() {
    let mut s = Scene {
        book: chrono_book(),
        ..Default::default()
    };
    // 1) Water kill two-step transaction
    let mut v = world(1, "ChronoSphereSpecial");
    v["players"] = json!([{"own":true},{"own":false}]);
    v["enemies"] = json!([
        {"id":"e1","x":25,"y":25,"owner":"other","category":"vehicle","type":"MTNK","health":100},
        {"id":"e2","x":26,"y":25,"owner":"other","category":"vehicle","type":"MTNK","health":100},
        {"id":"e3","x":25,"y":26,"owner":"other","category":"vehicle","type":"MTNK","health":100}
    ]);
    let mut water = vec![];
    for x in 15..=19 {
        for y in 15..=19 {
            water.push(json!({"x":x,"y":y,"kind":2}));
        }
    }
    v["terrain"] = json!(water);
    let (orders1, tasks1) = s.step(v.clone(), false, true);
    assert!(
        orders1.iter().any(
            |o| o.starts_with("r:1:superweapon:ChronoSphereSpecial:25:25")
                || o.starts_with("r:1:superweapon:ChronoSphereSpecial:26:25")
                || o.starts_with("r:1:superweapon:ChronoSphereSpecial:25:26")
        ),
        "{orders1:?}"
    );
    assert!(tasks1.events.contains(&"chrono_sphere_claim"));

    let mut v2 = world(2, "ChronoWarpSpecial");
    v2["players"] = v["players"].clone();
    v2["terrain"] = v["terrain"].clone();
    let (orders2, tasks2) = s.step(v2, false, true);
    assert_eq!(orders2.len(), 1);
    assert!(
        orders2[0].starts_with("r:2:superweapon:ChronoWarpSpecial:1"),
        "{orders2:?}"
    );
    assert!(tasks2.events.contains(&"chrono_warp_claim"));

    // 2) Counterexample: infantry inside 3x3 vetoes own-armor drop
    let mut s_drop = Scene {
        book: chrono_book(),
        ..Default::default()
    };
    let mut vd = world(1, "ChronoSphereSpecial");
    vd["players"] = json!([{"own":true},{"own":false}]);
    vd["units"] = json!([
        {"id":"t1","x":10,"y":10,"category":"vehicle","type":"MTNK","health":100},
        {"id":"t2","x":11,"y":10,"category":"vehicle","type":"MTNK","health":100},
        {"id":"t3","x":10,"y":11,"category":"vehicle","type":"MTNK","health":100},
        {"id":"gi","x":11,"y":11,"category":"infantry","type":"E1","health":100}
    ]);
    let mut land = vec![];
    for x in 32..=45 {
        for y in 32..=45 {
            land.push(json!({"x":x,"y":y,"kind":0}));
        }
    }
    vd["terrain"] = json!(land);
    assert!(s_drop.step(vd.clone(), false, true).0.is_empty());

    // Without infantry, own-armor drop succeeds in two steps
    vd["units"].as_array_mut().unwrap().pop();
    vd["tick"] = json!(2);
    vd["frame"] = json!(32);
    let (drop1, _) = s_drop.step(vd.clone(), false, true);
    assert!(
        drop1[0].starts_with("r:2:superweapon:ChronoSphereSpecial:10:10")
            || drop1[0].starts_with("r:2:superweapon:ChronoSphereSpecial:11:10")
            || drop1[0].starts_with("r:2:superweapon:ChronoSphereSpecial:10:11"),
        "{drop1:?}"
    );
    // Recovery if ChronoWarp disappears on later frame
    let mut v_lost = world(4, "NukeSpecial");
    v_lost["players"] = vd["players"].clone();
    let _ = s_drop.step(v_lost, false, true);
    assert!(
        s_drop
            .support
            .chrono_ready("ChronoSphereSpecial", Kind::ChronoSphere)
    );

    // 3) Edge-of-map rejection & ablation counterexample
    let mut s_edge = Scene {
        book: chrono_book(),
        ..Default::default()
    };
    let mut ve = world(1, "ChronoSphereSpecial");
    ve["players"] = json!([{"own":true},{"own":false}]);
    ve["enemies"] = json!([
        {"id":"e1","x":0,"y":0,"owner":"other","category":"vehicle","type":"MTNK","health":100},
        {"id":"e2","x":1,"y":0,"owner":"other","category":"vehicle","type":"MTNK","health":100},
        {"id":"e3","x":0,"y":1,"owner":"other","category":"vehicle","type":"MTNK","health":100}
    ]);
    ve["terrain"] = v["terrain"].clone();
    assert!(s_edge.step(ve, false, true).0.is_empty());

    let w = World::read(&v).unwrap();
    let mut reg = Registry::default();
    let ids = reg.advance(&w, &s.book);
    let mut map = Geography::default();
    map.update(&w);
    let policy = crate::options::Options::parse(["--ablate", "chrono"].map(Into::into))
        .unwrap()
        .policy;
    let intel = Intel::read(&w, &s.book, policy);
    let t = Turn {
        w: &w,
        map: &map,
        book: &s.book,
        intel: &intel,
        ids: &ids,
        policy,
    };
    let mut sup = Support::default();
    let mut tasks = Activity::default();
    let mut out = vec![];
    sup.plan(&t, &mut tasks, &mut out);
    assert!(out.is_empty());
}

#[test]
fn superweapon_kind_table_round_trips_and_rejects_unknown_codes() {
    for &(code, ty, action, kind) in KINDS {
        assert_eq!(Kind::parse(code), Some(kind), "{code}");
        assert_eq!(kind.types(), (ty, action), "{code}");
    }
    assert_eq!(Kind::parse("UnknownSpecial"), None);
    assert_eq!(Kind::parse(""), None);
}

#[test]
fn island_recon_scans_the_far_base_then_its_uncharted_shore() {
    use crate::campaign::{Country, Opening};
    use crate::options::{MatchMode, Options};
    let choose = |owner, flags: &[&str], mode, seen, radius| {
        let mut s = scan_scene();
        let mut v = request(300, "SpyPlaneSpecial");
        if seen > 0 {
            let cells = "g".repeat((seen * 2 + 1) as usize);
            v["exploredTerrain"] = json!(
                (70 - seen..=70 + seen)
                    .map(|y| json!({"x":71-seen, "y":y, "cells":cells}))
                    .collect::<Vec<_>>()
            );
        }
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        s.map.atlas.starts.push(Cell(24, 24));
        let ids = s.reg.advance(&w, &s.book);
        let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
            .unwrap()
            .policy;
        policy.mode = mode;
        let mut intel = Intel::read(&w, &s.book, policy);
        intel.directive.country = owner;
        intel.directive.opening = Opening::Island;
        let turn = Turn {
            w: &w,
            map: &s.map,
            book: &s.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        recon::Probe::default().choose(&turn, Kind::SpyPlane, radius)
    };
    use MatchMode::{NavalWar, Standard};
    let seat = Cell(71, 70);
    for owner in [Country::Iraq, Country::France, Country::Yuri] {
        assert_eq!(choose(owner, &[], NavalWar, 0, 6), Some(seat));
        for flag in ["fleet-scout", "sea-chain"] {
            assert_eq!(
                choose(owner, &["--ablate", flag], NavalWar, 0, 6),
                Some(Cell(24, 24))
            );
        }
        assert_eq!(choose(owner, &[], Standard, 0, 6), Some(Cell(24, 24)));
    }
    for (owner, radius) in [(Country::Iraq, 6), (Country::Yuri, 15)] {
        let fresh = choose(owner, &[], NavalWar, radius, radius).unwrap();
        assert!(seat.d(fresh) > radius * radius && seat.d(fresh) <= 8 * radius * radius);
        assert_eq!(
            choose(owner, &[], NavalWar, 2 * radius, radius),
            Some(Cell(24, 24))
        );
    }
}

#[test]
fn island_recon_revisits_known_sites_and_redirects_an_interrupted_flight() {
    use crate::{
        campaign::Opening,
        memory::Contact,
        options::{MatchMode, Policy},
    };
    let code = "SpyPlaneSpecial";
    let seat = Cell(71, 70);
    let site = Cell(42, 39);
    let mut s = scan_scene();
    let mut scan = |tick, site_present: bool, send: bool| {
        let v = request(tick, code);
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        let ids = s.reg.advance(&w, &s.book);
        let policy = Policy {
            mode: MatchMode::NavalWar,
            ..Policy::default()
        };
        let mut intel = Intel::read(&w, &s.book, policy);
        intel.directive.opening = Opening::Island;
        if site_present {
            let mut contact = Contact::house("GACNST", site);
            contact.quality = 65;
            intel.knowledge.contacts.push(contact);
        }
        let turn = Turn {
            w: &w,
            map: &s.map,
            book: &s.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        let mut out = vec![];
        s.support.plan(&turn, &mut tasks, &mut out);
        let resolved = resolve(&w, out);
        let target = s.support.pending.map(|(_, _, p)| p);
        let wrong = [format!("r:{tick}:superweapon:{code}:1:2")];
        s.support
            .submitted(&turn, if send { &resolved } else { &wrong });
        let other = s.support.probe.choose(&turn, Kind::Reveal, 6);
        (target, other, tasks.events)
    };
    assert_eq!(scan(100, true, false).0, Some(site));
    assert_eq!(
        scan(101, true, true).0,
        Some(site),
        "a different order did not arm this probe"
    );
    assert!(
        scan(129, true, false).0.is_none(),
        "the flight is still pending"
    );
    let (target, other, events) = scan(327, true, false);
    assert!(events.contains(&"recon_unconfirmed"));
    assert_eq!(target, Some(seat));
    assert_eq!(
        other,
        Some(site),
        "an instant reveal can check the missed site"
    );
    assert_eq!(
        scan(404, true, true).0,
        Some(site),
        "the missed flight is old"
    );
    let (target, _, events) = scan(632, false, true);
    assert!(events.contains(&"recon_unconfirmed"));
    assert_eq!(target, Some(seat));
    let (redirected, _, events) = scan(858, false, true);
    assert!(events.contains(&"recon_unconfirmed"));
    assert!(redirected.is_some_and(|p| seat.d(p) > 36));
}

#[test]
fn island_recon_can_retry_the_only_useful_site() {
    use crate::{
        campaign::Opening,
        options::{MatchMode, Policy},
    };
    let mut s = scan_scene();
    let v = request(500, "SpyPlaneSpecial");
    let w = World::read(&v).unwrap();
    s.map.update(&w);
    let ids = s.reg.advance(&w, &s.book);
    let policy = Policy {
        mode: MatchMode::NavalWar,
        ..Policy::default()
    };
    let mut intel = Intel::read(&w, &s.book, policy);
    intel.directive.opening = Opening::Island;
    // No other starts or base hypotheses from which to plan a detour.
    s.map.atlas.opposite = None;
    let turn = Turn {
        w: &w,
        map: &s.map,
        book: &s.book,
        ids: &ids,
        intel: &intel,
        policy,
    };
    let point = Cell(71, 70);
    let gap = recon::Probe::Interrupted {
        kind: Kind::SpyPlane,
        point,
        until: 9600,
    };
    assert_eq!(gap.choose(&turn, Kind::SpyPlane, 6), Some(point));
}

#[test]
fn island_recon_merges_remote_wells_and_checks_them_once_after_the_base_falls() {
    use crate::{
        campaign::Opening,
        memory::Contact,
        options::{MatchMode, Options},
    };
    let seat = Cell(71, 70);
    let well = Cell(51, 70);
    let remote = Cell(22, 24);
    let house = Cell(42, 39);
    let choose = |flags: &[&str], finale, last, house_view: Option<u32>| {
        let mut s = scan_scene();
        let code = "SpyPlaneSpecial";
        if let Some(tick) = last {
            let mut v = request(tick, code);
            v["exploredTerrain"] = json!([{"x":well.0, "y":well.1, "cells":"g"}]);
            s.map.update(&World::read(&v).unwrap());
        }
        let mut v = request(300, code);
        // The eastern third of the camera disc is visible from the
        // captured base. A distant oil field is completely unexplored.
        v["exploredTerrain"] = json!([
            {"x":55,"y":66,"cells":"g"}, {"x":55,"y":70,"cells":"g"}, {"x":55,"y":74,"cells":"g"}
        ]);
        if let Some(tick) = house_view {
            let cell = json!({"x":house.0, "y":house.1, "cells":"g"});
            if tick == 300 {
                v["exploredTerrain"].as_array_mut().unwrap().push(cell);
            } else {
                let mut prior = request(tick, code);
                prior["exploredTerrain"] = json!([cell]);
                s.map.update(&World::read(&prior).unwrap());
            }
        }
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        s.map.atlas.finale = finale;
        s.map.atlas.islets = vec![remote, well];
        s.map.atlas.objectives = vec![well];
        let ids = s.reg.advance(&w, &s.book);
        let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
            .unwrap()
            .policy;
        policy.mode = MatchMode::NavalWar;
        let mut intel = Intel::read(&w, &s.book, policy);
        intel.directive.opening = Opening::Island;
        intel.objective = Some(well);
        if house_view.is_some() {
            let mut contact = Contact::house("GACNST", house);
            contact.quality = 65;
            intel.knowledge.contacts.push(contact);
        }
        let turn = Turn {
            w: &w,
            map: &s.map,
            book: &s.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let target = recon::Probe::default().choose(&turn, Kind::SpyPlane, 6);
        let failed = recon::Probe::Interrupted {
            kind: Kind::SpyPlane,
            point: well,
            until: w.frame,
        };
        assert_ne!(
            failed.choose(&turn, Kind::SpyPlane, 6),
            Some(well),
            "redirect a failed flight"
        );
        let sites = recon::landmarks(&turn, crate::campaign::island::fleet_scout(&turn))
            .filter(|&(p, _)| p == well)
            .collect::<Vec<_>>();
        (target, sites)
    };
    let fallen = Some(16 * 180);
    let ordinary = (Some(seat), vec![(well, (8, false))]);
    let sweep = (Some(well), vec![(well, (24, true))]);
    assert_eq!(choose(&[], None, None, None), ordinary);
    assert_eq!(choose(&[], fallen, None, None), sweep);
    assert_eq!(choose(&[], fallen, Some(170), None), sweep);
    assert_eq!(choose(&[], fallen, Some(180), None), ordinary);
    assert_eq!(choose(&[], fallen, Some(200), None), ordinary);
    // A remembered building may sit in view when no fresh terrain
    // sample confirms its loss. A recent view also precludes a scan.
    assert_eq!(choose(&[], fallen, None, Some(300)), sweep);
    assert_eq!(choose(&[], fallen, None, Some(244)), sweep, "896 frames");
    assert_eq!(
        choose(&[], fallen, None, Some(243)),
        (Some(house), vec![(well, (8, false))])
    );
    assert_eq!(
        choose(&["--ablate", "fleet-scout"], fallen, None, None),
        ordinary
    );
}

#[test]
fn only_submitted_camera_coverage_can_outlive_the_turn() {
    use crate::{
        campaign::Opening,
        options::{MatchMode, Options},
    };
    let mut s = scan_scene();
    s.map.atlas.finale = Some(1200);
    let well = Cell(51, 70);
    s.map.atlas.islets = vec![well];
    let mut scan = |tick, offered: &[&str], send: bool, flags: &[&str]| {
        let mut v = request(tick, "SpyPlaneSpecial");
        v["superweapons"] = Value::Array(
            offered
                .iter()
                .map(|code| json!({"type":code,"target":"cell"}))
                .collect(),
        );
        let w = World::read(&v).unwrap();
        s.map.update(&w);
        let ids = s.reg.advance(&w, &s.book);
        let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
            .unwrap()
            .policy;
        policy.mode = MatchMode::NavalWar;
        let mut intel = Intel::read(&w, &s.book, policy);
        let mut tasks = Activity::default();
        // Flight evidence is observed before the camp and opening are known.
        s.support.observe_flight(
            &Turn {
                w: &w,
                map: &s.map,
                book: &s.book,
                ids: &ids,
                intel: &intel,
                policy,
            },
            &mut tasks,
        );
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &s.map,
            book: &s.book,
            ids: &ids,
            intel: &intel,
            policy,
        };
        let coverage = camera_coverage(&t, &tasks);
        let mut out = vec![];
        s.support.plan(&t, &mut tasks, &mut out);
        let target = s.support.pending.map(|(_, _, p)| p);
        let resolved = resolve(&w, out);
        s.support.submitted(&t, if send { &resolved } else { &[] });
        assert!(s.map.age(well, w.frame).is_none(), "no observation yet");
        (coverage, target)
    };
    let plane = &["SpyPlaneSpecial"][..];
    let both = &["SpyPlaneSpecial", "PsychicRevealSpecial", "SpyPlaneSpecial"][..];
    let none = (None, None);
    assert_eq!(scan(98, plane, false, &["--ablate", "fleet-scout"]).0, None);
    assert_eq!(
        scan(99, both, false, &[]),
        (Some((well, 10)), Some(well)),
        "instant reveal before a plane"
    );
    let proposed = (Some((well, 6)), Some(well));
    assert_eq!(
        scan(100, plane, false, &["--ablate", "recon-support"]),
        none
    );
    assert_eq!(scan(101, plane, false, &[]), proposed);
    assert_eq!(scan(102, &[], false, &[]), none, "no order accepted");
    assert_eq!(scan(103, plane, true, &[]), proposed);
    assert_eq!(
        scan(178, &[], false, &[]),
        (Some((well, 6)), None),
        "last flight frame"
    );
    assert_eq!(scan(179, &[], false, &[]), none, "missed flight");
    let (coverage, target) = scan(180, plane, false, &[]);
    assert_eq!(coverage, target.map(|p| (p, 6)));
    assert!(
        target.is_some_and(|p| p.d(well) > 36),
        "a missed flight redirects"
    );
}
