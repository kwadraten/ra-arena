use super::*;
use crate::{combat::Turn, options::Options, rules::tests::compile, tracking::Registry};
use serde_json::json;

const OPENING: &str = "[VehicleTypes]
11=SMCV
12=TRK
[BuildingTypes]
11=NAPOWR
12=NAHAND
[InfantryTypes]
11=E2
[NAPOWR]
Cost=600
Strength=600
Armor=wood
Power=100
TechLevel=1
[NAHAND]
Cost=500
Strength=500
Armor=steel
Factory=InfantryType
TechLevel=1
[SMCV]
Cost=3000
Armor=heavy
Strength=600
Speed=4
TechLevel=1
[E2]
Strength=125
Armor=none
Cost=100
Speed=4
Primary=Gun
TechLevel=1
[TRK]
Speed=6
Cost=800
Strength=400
Primary=Shell
[Shell]
Damage=140
Range=6
ROF=28
Warhead=WH
Projectile=P";

fn book() -> Book {
    compile(OPENING)
}

fn view() -> Value {
    json!({"tick":0,"frame":0,"rally":[20,30],"units":[{"type":"SMCV","id":"u1","x":20,"y":30,
        "category":"vehicle","health":100}],"buildings":[],"enemies":[],"neutralBuildings":[],
        "economy":{"credits":10000},"actions":[{"id":"a1","kind":"deploy","unit":"u1"}],"terrain":[],
        "production":[],"players":[{"name":"us","own":true,"country":"Russians"},
                           {"name":"op","own":false,"human":true,"country":"Arabs"}]})
}
fn policy() -> Policy {
    Policy {
        short_game: Some(true),
        redeploy: Some(true),
        ..Policy::default()
    }
}

#[test]
fn production_and_movement_consume_the_same_opening_window() {
    let b = book();
    let a = start(&b, Country::Russia, true).unwrap();
    let f = start(&b, Country::Iraq, false).unwrap();
    // Six production periods for the plant, five for the barracks.
    // The stock single-precision .7 is just under the next period at 600.
    assert_eq!((a.plant, a.cycle), (594, 54));
    assert_eq!(needed(a.soldier, f.soldier), Some(GROUP));
    assert_eq!(margin(&a, &f, 304, 400), Some(0));
    assert_eq!(margin(&a, &f, 305, 400), Some(-1));
    assert_eq!(margin(&a, &f, 300, 410), Some(14));
    assert!(start(&b, Country::Unknown, false).is_none());
    assert!(start(&b, Country::France, true).is_none());
}

#[test]
fn an_incomplete_opening_or_a_banned_purchase_cannot_authorize_the_move() {
    for missing in [
        "Armor=wood",
        "Armor=steel",
        "Cost=600",
        "Cost=500",
        "Cost=100",
    ] {
        let b = compile(&OPENING.replacen(missing, "", 1));
        assert!(start(&b, Country::Russia, true).is_none(), "{missing}");
        assert!(start(&b, Country::Iraq, false).is_none(), "{missing}");
    }
    let mut b = book();
    for banned in [true, false] {
        let access = if banned { "banned" } else { "allowed" };
        b.tech.insert("NAHAND", &json!({"access":access})).unwrap();
        assert_eq!(
            start(&b, Country::Russia, true).is_some(),
            !banned,
            "{access}"
        );
        // Our menu cannot rule out an enemy barracks.
        assert!(start(&b, Country::Iraq, false).is_some(), "{access}");
    }
}

#[test]
fn the_last_fraction_of_a_cell_still_costs_a_frame() {
    let b = book();
    let v = view();
    let w = World::read(&v).unwrap();
    let mut map = Geography::default();
    map.atlas.heart = Some((Cell(54, 34), Cell(54, 30)));
    // 34 cells at ten subcells/frame need 871 frames. Equal production
    // cancels. The first rifle can fire in 966, one before deployment.
    for (enemy, safe) in [(Cell(62, 73), false), (Cell(62, 74), true)] {
        map.atlas.opposite = Some(enemy);
        assert_eq!(
            ready(&w, &map, &b, policy(), Country::Russia),
            safe,
            "{enemy:?}"
        );
    }
}

#[test]
fn distant_enemy_does_not_license_driving_into_a_second_plausible_rush() {
    let b = book();
    let v = view();
    let w = World::read(&v).unwrap();
    let p = policy();
    let mut map = Geography::default();
    map.atlas.heart = Some((Cell(54, 34), Cell(54, 30)));
    let intel = Intel::read(&w, &b, p);
    let choose =
        |g: &Geography, p: Policy| Director::default().decide(&w, g, &b, &intel, p).opening;
    assert_ne!(choose(&map, p), Opening::ForwardIndustry);
    map.atlas.opposite = Some(Cell(150, 30));
    assert_eq!(choose(&map, p), Opening::ForwardIndustry);
    map.atlas.leads.push((Cell(75, 30), 160_000));
    assert_ne!(choose(&map, p), Opening::ForwardIndustry);
    map.atlas.leads[0].1 = 100;
    assert_eq!(choose(&map, p), Opening::ForwardIndustry);
    map.atlas.opposite = Some(Cell(77, 30));
    assert_ne!(choose(&map, p), Opening::ForwardIndustry);
    let old = Options::parse(["--ablate", "camp-safety"].map(Into::into))
        .unwrap()
        .policy;
    assert_eq!(
        choose(
            &map,
            Policy {
                knobs: old.knobs,
                ..p
            }
        ),
        Opening::ForwardIndustry
    );
}

#[test]
fn new_contact_only_stops_the_first_journey_with_a_confirmed_deploy_menu() {
    let b = book();
    let mut v = view();
    let check = |v: &Value| {
        let p = policy();
        let w = World::read(v).unwrap();
        let mut intel = Intel::read(&w, &b, p);
        intel.directive.opening = Opening::ForwardIndustry;
        let ids = Registry::default().advance(&w, &b);
        let map = Geography::default();
        let t = Turn {
            w: &w,
            book: &b,
            map: &map,
            intel: &intel,
            policy: p,
            ids: &ids,
        };
        stop_march(&t, w.units[0], Cell(54, 30))
    };
    assert!(!check(&v));
    v["enemies"] = json!([{"id":"e1","type":"TRK","category":"vehicle","owner":"op","x":45,"y":30,"health":100}]);
    assert!(check(&v));
    v["enemies"][0]["x"] = json!(190);
    assert!(!check(&v));
    v["enemies"][0]["x"] = json!(45);
    v["actions"] = json!([]);
    assert!(!check(&v));
    v["actions"] = view()["actions"].clone();
    assert!(check(&v));
}

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn stock_ten_house_screens_open_only_with_time_to_defend() {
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
    // Stock, one producer, full power. The last three figures are the
    // plant plus barracks time, a rifle's cycle, and the four-rifle bill
    // including both buildings. Neither deployment nor travel is prepaid.
    let houses = [
        ("Americans", "AMCV", 756, 108, 2100),
        ("Alliance", "AMCV", 756, 108, 2100),
        ("French", "AMCV", 756, 108, 2100),
        ("Germans", "AMCV", 756, 108, 2100),
        ("British", "AMCV", 756, 108, 2100),
        ("Africans", "SMCV", 594, 54, 1500),
        ("Arabs", "SMCV", 594, 54, 1500),
        ("Confederation", "SMCV", 594, 54, 1500),
        ("Russians", "SMCV", 594, 54, 1500),
        ("YuriCountry", "PCV", 594, 108, 1900),
    ];
    let p = policy();
    for (name, mcv, plant, cycle, bill) in houses {
        let country = Country::from_house(name);
        let side = country.faction().unwrap();
        let y = yard_links_for(side);
        let rifle = BASIC_INFANTRY_CODES[side.slot()];
        let own = start(&b, country, true).unwrap_or_else(|| panic!("{name}"));
        assert_eq!(y.mcv, mcv, "{name}");
        assert_eq!((own.plant, own.cycle), (plant, cycle), "{name}");
        let power = b.get(y.power, "building", 0, None);
        let barracks = b.get(y.barracks, "building", 0, None);
        assert!(power.power + barracks.power >= 0, "{name}");
        assert_eq!(
            power.price + barracks.price + GROUP * own.soldier.price,
            bill,
            "{name}"
        );
        let mut v = view();
        v["players"][0]["country"] = json!(name);
        v["units"][0]["type"] = json!(mcv);
        let w = World::read(&v).unwrap();
        let access = b.unlocks(&w, false);
        assert!(access.possible(y.power, &[y.yard]), "{name}");
        assert!(access.possible(y.barracks, &[y.yard, y.power]), "{name}");
        assert!(
            access.possible(rifle, &[y.yard, y.power, y.barracks]),
            "{name}"
        );
        for (rival, ..) in houses {
            v["players"][1]["country"] = json!(rival);
            let w = World::read(&v).unwrap();
            let intel = Intel::read(&w, &b, p);
            let mut map = Geography::default();
            map.atlas.heart = Some((Cell(54, 34), Cell(54, 30)));
            map.atlas.opposite = Some(Cell(150, 30));
            let forward = |map: &Geography| {
                Director::default().decide(&w, map, &b, &intel, p).opening
                    == Opening::ForwardIndustry
            };
            assert!(forward(&map), "{name} vs {rival}: distant");
            map.atlas
                .leads
                .push((Cell(75, 30), buro_strategy::seat::UNIT / 8));
            assert!(!forward(&map), "{name} vs {rival}: plausible rush");
            map.atlas.leads[0].1 -= 1;
            assert!(forward(&map), "{name} vs {rival}: prior revised");
        }
    }
}
