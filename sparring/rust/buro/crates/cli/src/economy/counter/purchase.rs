use super::*;
use crate::{
    combat::Activity, execute::resolve, geography::Geography, memory::Memory, options::Options,
    production::Production, rules::tests::compile, strategic::Intel, tracking::Registry,
};
use serde_json::{Value, json};

#[test]
#[ignore = "set BURO_RULES_INI to stock rulesmd.ini"]
fn a_first_coast_guard_needs_a_real_lift_dock_and_favourable_trade() {
    let Some(file) = std::env::var_os("BURO_RULES_INI") else {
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
    for (line, gun, ferry, dock) in [
        ("LTNK", "YTNK", "YHVR", "YAYARD"),
        ("HTNK", "HTK", "SAPC", "NAYARD"),
    ] {
        for case in [
            "open",
            "armour",
            "funded",
            "no crossing",
            "no dock",
            "no post",
            "offline",
            "paid",
            "missing",
            "ordinary",
        ] {
            let mut v = scene();
            v["frame"] = json!(2880);
            v["tick"] = json!(180);
            v["enemies"] = if case == "armour" {
                json!([{"id":"e","type":"MTNK","category":"vehicle","x":29,"y":20,"health":100,"owner":"p2"}])
            } else {
                json!([])
            };
            v["buildings"][0]["type"] = json!(if case == "no dock" { "GACNST" } else { dock });
            if case != "no post" {
                let post = if gun == "YTNK" { "YAGGUN" } else { "NALASR" };
                v["buildings"].as_array_mut().unwrap().push(json!({"id":"post","type":post,"category":"building","x":18,"y":17,"health":100,"online":case!="offline"}));
            }
            if case == "funded" {
                v["buildings"].as_array_mut().unwrap().push(json!({"id":"oil","type":"CAOILD","category":"building","x":23,"y":17,"health":100}));
            }
            if case != "no crossing" {
                v["units"] = json!([{"id":"lift","type":ferry,"category":"vehicle","x":22,"y":20,"health":100}]);
            }
            if case == "paid" {
                v["units"].as_array_mut().unwrap().push(json!({"id":"cover","type":gun,"category":"vehicle","x":25,"y":20,"health":100}));
            }
            v["actions"][0]["type"] = json!(if case == "missing" { line } else { gun });
            v["actions"][1]["type"] = json!(line);
            at(&b, &v, &mut Memory::default(), &[], |t| {
                let mut t = Turn { ..*t };
                if case != "ordinary" {
                    t.policy.mode = crate::options::MatchMode::Megawealth;
                }
                assert_eq!(
                    coast_guard(&t, line),
                    (case == "open").then_some(gun),
                    "{case} {line}"
                );
            });
        }
    }
}

/// An extra miner finishes in 756 frames on this grid and the screen
/// in 324. The tenth rifleman is 33 cells away with a four-cell gun.
/// Keep the original order if a worker can safely finish first.
#[test]
fn only_a_timely_screen_can_win_the_tie_with_the_next_worker() {
    let book = rules("");
    for (case, expected) in [
        ("near", "train"),
        ("distant", "worker"),
        ("unseen", "worker"),
        ("not enough", "worker"),
        ("already armed", "worker"),
        ("broke", "worker"),
        ("last income", "worker"),
        ("dearer worker bid", "worker"),
        ("earlier escort", "line"),
    ] {
        let mut v = scene();
        v["rally"] = json!([20, 20]);
        v["buildings"][0]["online"] = json!(true);
        v["buildings"][0]["underConstruction"] = json!(false);
        v["units"] = json!([{"id":"hauler","type":"RIG","category":"vehicle",
            "x":22,"y":24,"health":100}]);
        if case == "distant" {
            for e in v["enemies"].as_array_mut().unwrap() {
                e["x"] = json!(e["x"].as_i64().unwrap() + 50);
            }
        }
        if case == "already armed" {
            v["units"]
                .as_array_mut()
                .unwrap()
                .push(json!({"id":"cover","type":"WAGON",
                "category":"vehicle","x":24,"y":26,"health":100}));
        }
        if case == "broke" {
            v["economy"]["credits"] = json!(300);
        }
        if case == "last income" {
            v["units"] = json!([]);
        }
        let mut memory = Memory::default();
        at(&book, &v, &mut memory, &[], |t| {
            assert_eq!(
                request(t, Some("LINE")),
                Some((236, "WAGON".into())),
                "{case}"
            );
        });
        if case == "unseen" {
            v["enemies"] = json!([]);
        }
        if case == "not enough" {
            v["enemies"].as_array_mut().unwrap().pop();
        }
        v["frame"] = json!(12016);
        v["tick"] = json!(751);
        at(&book, &v, &mut memory, &[], |t| {
            let mut p = Production::default();
            p.observe(t);
            let mut m = Investment::default();
            m.active = usize::from(case != "last income");
            let mut requests = [
                Request::from_pair((
                    if case == "dearer worker bid" {
                        237
                    } else {
                        236
                    },
                    "RIG",
                )),
                Request::from_pair((if case == "earlier escort" { 246 } else { 220 }, "LINE")),
                Request::from_pair((236, "WAGON")),
            ];
            // Even the last reported demand is insufficient if the
            // approaching body has disappeared at the point of admission.
            break_tie(t, &m, &p, &mut requests, 236, "WAGON");
            let mut out = vec![];
            schedule::Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), &p).suggest(
                t,
                &m,
                &Activity::default(),
                &crate::relay::Requests::default(),
                &mut requests,
                &mut out,
            );
            assert_eq!(resolve(t.w, out), [expected], "{case}");
        });
    }
}

// The worker has a better gun than the line tank. The only blast weapon
// is integral to a transport, without needing a passenger or a gunner.
fn rules(extra: &str) -> Book {
    compile(&format!(
        "[General]\nBuildSpeed=.7\n[VehicleTypes]\n4=LINE\n5=RIG\n6=WAGON\n\
         [LINE]\nPrimary=Slug\nStrength=390\nSpeed=6\nCost=950\nArmor=heavy\n\
         [RIG]\nHarvester=yes\nPrimary=Rapid\nStrength=800\nCost=1250\nSpeed=4\nArmor=heavy\n\
         [WAGON]\nPassengers=4\nPrimary=Burst\nStrength=230\nCost=550\nSpeed=7\nArmor=heavy\n{extra}\n\
         [InfantryTypes]\n3=FOOT\n4=FLIER\n5=LOOKOUT\n[FOOT]\nArmor=none\nPrimary=Rifle\nCost=110\nSpeed=4\nStrength=120\n\
         [FLIER]\nArmor=none\nPrimary=Rifle\nCost=110\nSpeed=7\nStrength=120\nBalloonHover=yes\n\
         [LOOKOUT]\nArmor=none\nPrimary=Rifle\nCost=25\nSpeed=4\nStrength=100\n\
         [BuildingTypes]\n3=FACTORY\n[FACTORY]\nStrength=900\nFactory=UnitType\n\
         [Rifle]\nDamage=12\nRange=4\nROF=20\nProjectile=P\nWarhead=Plain\n\
         [Slug]\nDamage=18\nRange=6\nROF=55\nProjectile=P\nWarhead=Plain\n\
         [Rapid]\nDamage=28\nRange=5\nROF=20\nProjectile=P\nWarhead=Plain\n\
         [Burst]\nDamage=24\nRange=5\nROF=20\nProjectile=P\nWarhead=BlastZone\n\
         [Plain]\nVerses=100%,100%,100%,100%,100%,100%\n\
         [BlastZone]\nCellSpread=1\nVerses=100%,100%,100%,100%,100%,100%\n\
         [AirOnly]\nDamage=80\nRange=8\nROF=10\nProjectile=AA\nWarhead=BlastZone\n"
    ))
}

fn scene() -> Value {
    let enemies=(0..10).map(|i| json!({"id":format!("e{i}"),"owner":"red","category":"infantry","type":"FOOT","health":100,"x":44+i,"y":22})).collect::<Vec<_>>();
    json!({"tick":750,"frame":12000,"rally":[20,20],"units":[],"enemies":enemies,
        "buildings":[{"id":"b","type":"FACTORY","category":"building","x":20,"y":20,"health":100}],
        "actions":[{"id":"train","kind":"produce","category":"vehicle","type":"WAGON"},
            {"id":"line","kind":"produce","category":"vehicle","type":"LINE"},
            {"id":"worker","kind":"produce","category":"vehicle","type":"RIG"}],
        "production":[],"terrain":[],"neutralBuildings":[],"economy":{"credits":5000,"powerOutput":100,"powerDrain":20}})
}

fn at(book: &Book, v: &Value, memory: &mut Memory, flags: &[&str], test: impl FnOnce(&Turn)) {
    let w = World::read(v).unwrap();
    let ids = Registry::default().advance(&w, book);
    let map = Geography::default();
    let policy = Options::parse(flags.iter().map(|&x| x.into()))
        .unwrap()
        .policy;
    let mut intel = Intel::read(&w, book, policy);
    memory.observe(&w, &map, book, &mut intel, policy);
    test(&Turn {
        w: &w,
        ids: &ids,
        map: &map,
        book,
        intel: &intel,
        policy,
    });
}

#[test]
fn the_crowd_bid_reaches_the_vehicle_lane_without_making_a_transport_line_armor() {
    at(&rules(""), &scene(), &mut Memory::default(), &[], |t| {
        assert!(!crate::valuation::line(
            t.book.get("WAGON", "vehicle", 0, None),
            "vehicle"
        ));
        assert!(t.book.has_role("RIG", Role::Miner));
        let bid = request(t, Some("LINE")).unwrap();
        assert_eq!(bid, (236, "WAGON".to_owned()));
        let mut p = Production::default();
        p.observe(t);
        assert!(crate::exchange::procurement::Table::assess(t, &p).permit(&bid.1));
        let start = |p: &Production, priority| {
            let mut requests = [
                Request::from_pair(bid.clone()),
                Request::from_pair((priority, "LINE")),
            ];
            let mut out = vec![];
            schedule::Offers::read(t.w, EconomyPolicy::read(&t.policy.knobs), p).suggest(
                t,
                &Investment::default(),
                &Activity::default(),
                &crate::relay::Requests::default(),
                &mut requests,
                &mut out,
            );
            resolve(t.w, out)
        };
        assert_eq!(start(&p, 245), ["line"]);
        let orders = start(&p, 220);
        assert_eq!(orders, ["train"]);
        p.submitted(t, &orders);
        assert!(p.requested("WAGON"));
        assert!(start(&p, 220).is_empty());
    });
}

#[test]
fn more_frequent_contacts_from_another_house_or_layer_do_not_price_the_crowd() {
    let book = rules("");
    for (owner, code) in [("blue", "LOOKOUT"), ("red", "FLIER")] {
        let mut v = scene();
        for i in 0..11 {
            v["enemies"].as_array_mut().unwrap().push(json!({
                "id":format!("s{i}"),"owner":owner,"type":code,"category":"infantry",
                "x":55+i,"y":35,"health":20
            }));
        }
        at(&book, &v, &mut Memory::default(), &[], |t| {
            assert_eq!(t.intel.knowledge.primary_entry().unwrap().0, "red");
            assert_eq!(
                request(t, Some("LINE")),
                Some((236, "WAGON".to_owned())),
                "{code}"
            );
        });
    }
}

#[test]
fn a_worker_or_a_passenger_slot_cannot_supply_missing_firepower() {
    for (name, extra) in [
        ("unarmed", "Primary=none"),
        ("air-only", "Primary=AirOnly"),
        ("immobile", "Speed=0"),
        ("not a transport gun", "Harvester=yes"),
    ] {
        at(&rules(extra), &scene(), &mut Memory::default(), &[], |t| {
            assert!(request(t, Some("LINE")).is_none(), "{name}");
        });
    }
}

#[test]
fn a_missing_offer_a_local_counterattack_and_expired_contacts_release_the_bid() {
    let book = rules("");
    for case in [
        "locked",
        "small",
        "mixed metadata",
        "armor",
        "home",
        "quota",
        "off",
        "restored",
    ] {
        let mut v = scene();
        match case {
            "locked" => {
                v["actions"].as_array_mut().unwrap().remove(0);
            }
            "small" => {
                v["enemies"].as_array_mut().unwrap().truncate(9);
            }
            "mixed metadata" => {
                v["enemies"][0]["type"] = json!("FLIER");
            }
            "armor" | "home" => {
                for i in 0..if case == "armor" { 3 } else { 1 } {
                    v["enemies"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"id":format!("armor{i}"),
                      "owner":"red","type":"LINE","category":"vehicle","health":100,
                      "x":if case=="home" {24} else {43+i},"y":20}));
                }
            }
            "quota" => {
                v["units"] = json!([{"id":"guard1","type":"WAGON","x":14,"y":19,"category":"vehicle"},{"id":"guard2","type":"WAGON","x":18,"y":16,"category":"vehicle"}])
            }
            _ => {}
        }
        let flags: &[&str] = if case == "off" {
            &["--ablate", "crowd-counter"]
        } else {
            &[]
        };
        at(&book, &v, &mut Memory::default(), flags, |t| {
            assert_eq!(
                request(t, Some("LINE")).is_some(),
                case == "restored",
                "{case}"
            );
        });
    }
    let mut memory = Memory::default();
    for (now, present) in [(12000, true), (12800, false), (12816, true)] {
        let mut v = scene();
        v["frame"] = json!(now);
        v["tick"] = json!(now / 16);
        if !present {
            v["enemies"] = json!([]);
        }
        at(&book, &v, &mut memory, &[], |t| {
            assert_eq!(request(t, Some("LINE")).is_some(), present, "frame {now}");
        });
    }
}

#[test]
fn a_funded_first_screen_keeps_building_only_while_the_race_is_live() {
    let b = rules(
        "[BuildingTypes]\n4=DOCK\n5=POST\n[DOCK]\nCost=2000\nDockUnload=yes\nNumberOfDocks=1\n\
         [POST]\nCost=500\nStrength=400\nIsBaseDefense=yes\n",
    );
    // With 1000 cash the second dock (1980/12) normally pauses the
    // screen (544/3). This is an actual head with a legal hold offer.
    for (case, expected) in [
        ("race", "hold-project"),
        ("hidden", "hold-car"),
        ("distant", "hold-car"),
        ("last worker", "hold-car"),
        ("no dock", "hold-car"),
        ("low power", "hold-car"),
        ("second screen", "hold-car"),
        ("too little", "hold-car"),
        ("behind another", "hold-car"),
        ("gun first", "hold-car"),
        ("second dock finishing", "hold-car"),
        ("unknown stage", "hold-car"),
        ("no hold", "hold-car"),
        ("disabled", "hold-car"),
    ] {
        let mut v = scene();
        v["economy"]["credits"] = 1000.into();
        v["buildings"].as_array_mut().unwrap().push(json!({
            "id":"dock","type":"DOCK","category":"building","x":21,"y":22,"health":100
        }));
        v["units"] =
            json!([{"id":"miner","type":"RIG","category":"vehicle","x":22,"y":22,"health":100}]);
        let mut p = Production::default();
        let mut memory = Memory::default();
        at(&b, &v, &mut memory, &[], |t| {
            p.observe(t);
            assert_eq!(
                request(t, Some("LINE")),
                Some((236, "WAGON".to_owned())),
                "{case}"
            );
        });
        let gun = case == "gun first";
        let lane = if gun { "defense" } else { "building" };
        let project = if gun { "POST" } else { "DOCK" };
        let car = if case == "behind another" {
            "LINE"
        } else {
            "WAGON"
        };
        v["frame"] = 12016.into();
        v["tick"] = 751.into();
        v["production"] = json!([
            {"type":project,"category":lane,"state":"building","progress":if gun {81} else {1}},
            {"type":car,"category":"vehicle","state":"building","progress":1}
        ]);
        v["actions"].as_array_mut().unwrap().push(json!({
            "id":"hold-car","kind":"hold","category":"vehicle","type":car
        }));
        if case != "no hold" {
            v["actions"].as_array_mut().unwrap().push(json!({
                "id":"hold-project","kind":"hold","category":lane,"type":project
            }));
        }
        match case {
            "hidden" => v["enemies"] = json!([]),
            "distant" => {
                for e in v["enemies"].as_array_mut().unwrap() {
                    e["x"] = json!(e["x"].as_i64().unwrap() + 50);
                }
            }
            "last worker" => v["units"] = json!([]),
            "no dock" => {
                v["buildings"].as_array_mut().unwrap().pop();
                v["production"][0]["progress"] = 37.into();
            }
            "low power" => v["economy"]["powerOutput"] = 0.into(),
            "second screen" => v["units"].as_array_mut().unwrap().push(json!({
                "id":"car","type":"WAGON","category":"vehicle","x":22,"y":25,"health":100
            })),
            "too little" => v["economy"]["credits"] = 510.into(),
            "behind another" => v["production"].as_array_mut().unwrap().push(json!({
                "type":"WAGON","category":"vehicle","state":"queued","progress":0,"queued":1
            })),
            "gun first" => v["economy"]["credits"] = 600.into(),
            "second dock finishing" => {
                v["production"][0]["progress"] = 81.into();
                v["economy"]["credits"] = 700.into();
            }
            "unknown stage" => v["production"][1]["progress"] = 2.into(),
            _ => (),
        }
        let flags: &[&str] = if case == "disabled" {
            &["--ablate", "crowd-counter"]
        } else {
            &[]
        };
        at(&b, &v, &mut memory, flags, |t| {
            p.observe(t);
            let mut m = Investment::default();
            m.active = usize::from(case != "last worker");
            let mut out = vec![];
            let mut a = Activity::default();
            let bid = request(t, Some("LINE"));
            let screen = bid.as_ref().map(|r| r.1.as_str());
            focus::plan(t, &m, &p, &mut a, &mut out, screen);
            assert_eq!(resolve(t.w, out), [expected], "{case}");
        });
    }
}
