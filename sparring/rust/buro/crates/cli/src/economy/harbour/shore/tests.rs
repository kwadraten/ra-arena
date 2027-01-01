use super::*;
use crate::{
    campaign::Country,
    geography::Geography,
    memory::Memory,
    options::{MatchMode, Options},
    rules::tests::compile,
    strategic::Intel,
    tracking::Registry,
};
use serde_json::json;

fn ready_on_the_shore(t: &Turn, gun: &str, open: bool) {
    use crate::takeover::{Manager, Reserve};
    let mut v = t.w.view.clone();
    let offer =
        |id: &str, x| json!({"id":id,"type":gun,"category":"defense","kind":"place","x":x,"y":6});
    v["actions"] = json!([offer("rear", 1), offer("beach", 8)]);
    v["production"] = json!([{"type":gun,"category":"defense","state":"ready"}]);
    let w = World::read(&v).unwrap();
    let turn = Turn { w: &w, ..*t };
    let mut a = Activity::default();
    let mut out = Vec::new();
    Manager::default().plan(&turn, &mut a, &mut out);
    assert_eq!(
        a.reserve,
        if open {
            Reserve::Open
        } else {
            Reserve::Waiting
        }
    );
    crate::economy::plan(
        &turn,
        &Default::default(),
        &Default::default(),
        Default::default(),
        &Default::default(),
        &mut a,
        &mut out,
    );
    let orders = crate::execute::resolve(&w, out);
    if open {
        assert_eq!(orders, ["beach"]);
    } else {
        assert!(orders.is_empty(), "{orders:?}");
    }
}

fn selection(country: Country, case: &str) -> (bool, bool) {
    let links = crate::knowledge::yard_links_for(country.faction().unwrap());
    let (yard, camp) = (links.yard, links.barracks);
    let depot = links.refinery;
    let (gun, man, price) = if country.allied() {
        ("GAPILL", "E1", 500)
    } else if country.soviet() {
        ("NALASR", "E2", 500)
    } else {
        ("YAGGUN", "INIT", 1000)
    };
    let b = compile(&format!(
        "[General]\nBuildSpeed=.7\nBuildupTime=.06\n\
         [BuildingTypes]\n1={yard}\n2={camp}\n3={gun}\n4=PORT\n5={depot}\n\
         [{depot}]\nRefinery=yes\nDockUnload=yes\nNumberOfDocks=1\nStrength=800\n\
         [{yard}]\nFactory=BuildingType\nConstructionYard=yes\nStrength=1000\n\
         [{camp}]\nFactory=InfantryType\nStrength=500\n\
         [PORT]\nFactory=UnitType\nNaval=yes\nStrength=500\n\
         [{gun}]\nIsBaseDefense=yes\nStrength=500\nCost={price}\nPrimary=Gun\n\
         [InfantryTypes]\n1={man}\n[{man}]\nCost=200\nStrength=100\nArmor=none\nSpeed=4\nPrimary=Gun\n\
         [VehicleTypes]\n1=SAPC\n[SAPC]\nCost=900\nSpeed=6\nStrength=300\nPassengers=12\nNaval=yes\n\
         [Gun]\nRange=6\nROF=20\nDamage=60\nWarhead=AP\n\
         [AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n"
    ));
    let flags = if case == "disabled" {
        &["--ablate", "beach-watch"][..]
    } else {
        &[]
    };
    let mut policy = Options::parse(flags.iter().map(|&s| s.into()))
        .unwrap()
        .policy;
    let oil = case.starts_with("oil");
    policy.mode = if oil {
        MatchMode::Megawealth
    } else {
        MatchMode::NavalWar
    };
    policy.sealed = !oil;
    policy.record_economy = true;
    let mut memory = Memory::default();
    let mut map = Geography::default();
    let mut ids = Registry::default();
    let mut answer = (false, false);
    let dx = match case {
        "late" => 6,
        "last step" => 18,
        _ => 21,
    };
    let samples: &[i32] = if matches!(case, "restored" | "pickets") {
        &[dx + 1, dx, dx + 1, dx]
    } else {
        &[dx + 1, dx]
    };
    for (i, &x) in samples.iter().enumerate() {
        let x = if case == "retreat" { 2 * dx + 1 - x } else { x };
        let mut v = json!({"tick":600+i,"frame":9600+16*i,"rally":[5,5],
            "economy":{"credits":1300,"powerOutput":300,"powerDrain":100},
            "buildings":[{"id":"y","type":yard,"category":"building","x":5,"y":5,"health":100},
                {"id":"b","type":camp,"category":"building","x":7,"y":5,"health":100}],
            "exploredTerrain":(1..15).map(|y|json!({"x":0,"y":y,"cells":"000000000022222222222222222222222222"})).collect::<Vec<_>>(),
            "enemies":[{"id":format!("boat{i}"),"type":"SAPC","health":100,"owner":"east","category":"naval","x":5+x,"y":5}],
            "units":[],"neutralBuildings":[],"production":[],"terrain":[],
            "actions":[{"id":"post","kind":"produce","category":"defense","type":gun},
                       {"id":"guard","kind":"produce","category":"infantry","type":man}]});
        // With a missing refinery the recovery budget owns the next
        // purchase. Isolate that veto from normal defence admission.
        if !oil && case != "lost refinery" {
            v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"ref","type":depot,"category":"building","x":5,"y":8,"health":100}),
            );
        }
        let landed = case == "pickets" && i % 2 == 1;
        match case {
            "pickets" => {
                v["players"] = json!([{"name":"east","own":false,"country":"Arabs"}]);
                v["enemies"] = json!([]);
                if landed {
                    let foes = v["enemies"].as_array_mut().unwrap();
                    foes.extend((0..2).map(|j| {
                        json!({"id":format!("ship{j}"),"owner":"east",
                        "category":"naval","type":"SAPC","health":100,"x":13+j,"y":6})
                    }));
                    foes.extend((0..20).map(|j| {
                        json!({"id":format!("foot{j}"),"owner":"east",
                        "category":"infantry","type":man,"health":100,"x":6+j%4,"y":7+j/4})
                    }));
                }
            }
            "oil dry" => {
                for row in v["exploredTerrain"].as_array_mut().unwrap() {
                    row["cells"] = json!("0".repeat(36));
                }
            }
            "oil port" => v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"dock","type":"PORT","category":"building","x":10,"y":5,"health":100}),
            ),
            "fog" | "restored" if i == 1 => v["enemies"] = json!([]),
            "empty" => v["enemies"][0]["occupants"] = json!(0),
            "poor" => v["economy"]["credits"] = json!(100),
            "blackout" => v["economy"]["powerDrain"] = json!(301),
            "no offers" => v["actions"] = json!([]),
            "port only" => {
                v["buildings"][0]["type"] = json!("PORT");
                v["actions"].as_array_mut().unwrap().pop();
            }
            "ordered" => {
                v["production"] =
                    json!([{"category":"defense","type":gun,"state":"building","progress":20}])
            }
            "one covered" | "pair" | "wrong bank" | "silent" => {
                let x_gun = if case == "wrong bank" { 1 } else { 8 };
                v["buildings"].as_array_mut().unwrap().push(
                    json!({"id":"p","type":gun,"category":"building","x":x_gun,"y":5,"health":100,"online":case != "silent"}),
                );
                if case == "pair" {
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"second","type":"SAPC","health":100,"owner":"east","category":"naval","x":5+x,"y":10}));
                }
            }
            "split" | "reversed" => {
                for row in v["exploredTerrain"].as_array_mut().unwrap() {
                    if row["y"].as_i64().unwrap() >= 10 {
                        row["cells"] = json!("2".repeat(36));
                    }
                }
                v["buildings"].as_array_mut().unwrap().push(
                    json!({"id":"p","type":gun,"category":"building","x":8,"y":1,"health":100}),
                );
                let hulls = v["enemies"].as_array_mut().unwrap();
                hulls.push(json!({"id":"south","type":"SAPC","health":100,"owner":"east","category":"naval","x":5,"y":5+x}));
                if case == "reversed" {
                    hulls.reverse();
                }
            }
            _ => {}
        }
        let w = World::read(&v).unwrap();
        map.update(&w);
        let frame = ids.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, policy);
        memory.observe(&w, &map, &b, &mut intel, policy);
        intel.directive.country = country;
        intel.directive.opening = if matches!(case, "oil port" | "oil inland") {
            Opening::Factory
        } else {
            Opening::Island
        };
        let t = Turn {
            w: &w,
            ids: &frame,
            book: &b,
            map: &map,
            policy,
            intel: &intel,
        };
        let step = Activity::default();
        let report = &step.assessment;
        if i == 1 {
            use crate::outpost::fortify::Assault;
            let beach = || report.exposed_beach(&t);
            if matches!(case, "crossing" | "one covered" | "fog" | "retreat") {
                ready_on_the_shore(&t, gun, case == "crossing");
            }
            match case {
                "wrong bank" | "silent" | "crossing" => {
                    assert_eq!(beach(), Some(Cell(9, 5)), "{country:?} {case}");
                    let guard = Assault::landing(&t, gun, beach).unwrap();
                    let (live, price) = guard.coverage(Cell(8, 5), (1, 1));
                    assert_eq!(live, 0, "a hypothetical landing is not a hostile unit");
                    assert!(price < guard.coverage(Cell(1, 5), (1, 1)).1);
                    assert!(Assault::landing(&t, yard, beach).is_none());
                }
                "one covered" | "fog" | "retreat" | "disabled" | "empty" => {
                    assert_eq!(beach(), None)
                }
                "split" | "reversed" => {
                    assert_eq!(beach(), Some(Cell(5, 9)), "{case}");
                    let guard = Assault::landing(&t, gun, beach).unwrap();
                    assert!(
                        guard.coverage(Cell(5, 8), (1, 1)).1 < guard.coverage(Cell(8, 1), (1, 1)).1
                    );
                }
                _ => {}
            }
        }
        let market = Investment::default();
        assert_eq!(
            lifeline::cut(&t),
            case == "lost refinery",
            "{country:?} {case} recovery"
        );
        if oil {
            assert!(!active(&t));
            assert!(report.bids(&t, &market).is_none());
            if i == 1 && matches!(case, "oil island" | "oil port") {
                let expected = if country == Country::Yuri { man } else { gun };
                assert_eq!(report.weight(&t, &market, expected), Some(RANK));
                assert_eq!(report.requests(&t, &market), [(WATCH, expected.to_owned())]);
            }
        }
        assert_eq!(
            report.shore(&t).landed,
            landed,
            "{country:?}/{case} manifest"
        );
        if matches!(case, "crossing" | "lost refinery") && i == 1 {
            assert_eq!(
                report.shore(&t).watch.map(|w| w.code),
                Some(if country == Country::Yuri { man } else { gun }),
                "{country:?} watch"
            );
        }
        if case == "restored" && i == 1 {
            assert!(report.shore(&t).watch.is_none());
        }
        let mut p = crate::production::Production::default();
        p.observe(&t);
        let mut bids = report
            .requests(&t, &market)
            .into_iter()
            .map(Request::from_pair)
            .collect::<Vec<_>>();
        if case == "pickets" {
            // The general defence planner owns this bid. Give the fleet no
            // other request to mask its admission or rejection.
            assert_eq!(
                report.pickets(&t).urgent(&t, gun),
                landed,
                "{country:?} urgency step={i}"
            );
            if landed {
                assert!(
                    crate::outpost::fortify::requests(&t, &market, &step)
                        .iter()
                        .any(|(_, code)| code == gun),
                    "{country:?} step={i} missing home gun"
                );
                assert!(
                    super::super::super::focus::weight(&t, &market, report, gun, "defense", false)
                        >= 8
                );
            }
            bids.clear();
            bids.push(Request::from_pair((250, gun)));
        }
        let mut out = vec![];
        let receipt = schedule::Offers::read(&w, EconomyPolicy::read(&policy.knobs), &p).suggest(
            &t,
            &market,
            &step,
            &Default::default(),
            &mut bids,
            &mut out,
        );
        let picked = |code: &str| {
            out.iter()
                .any(|(_, o)| matches!(o,Offered(a) if a["type"]==code))
        };
        answer = (picked(gun), picked(man));
        if case == "pickets" {
            assert_eq!(answer, (landed, false), "{country:?} step={i} {receipt:?}");
        }
        if case == "crossing" && i == 1 {
            assert_eq!(
                answer,
                (country != Country::Yuri, country == Country::Yuri),
                "{country:?} accepted offer {receipt:?}, bids {:?}",
                report.requests(&t, &market)
            );
        }
    }
    answer
}

#[test]
fn shared_fire_fills_the_remaining_gap_once() {
    let east = [true, false];
    let both = [true, true];
    let none = [false, false];
    assert_eq!(fixed_cover(2, [east, east, none].into_iter()), east);
    assert_eq!(fixed_cover(2, [both, none].into_iter()), east);
    assert_eq!(fixed_cover(2, [both, both].into_iter()), both);
    assert_eq!(fixed_cover(2, [east, both].into_iter()), both);
    assert_eq!(fixed_cover(2, [both, east].into_iter()), both);
    assert_eq!(fixed_cover(2, [none].into_iter()), none);
}

#[test]
fn an_external_home_defence_bid_survives_each_fleet_veto_only_while_needed() {
    use Country::*;
    for country in [
        America, Korea, France, Germany, Britain, Cuba, Iraq, Libya, Russia, Yuri,
    ] {
        selection(country, "pickets");
    }
}

#[test]
fn the_shore_order_must_fit_the_passage_and_use_an_open_local_line() {
    use Country::*;
    for nation in [
        America, Korea, France, Germany, Britain, Cuba, Iraq, Libya, Russia, Yuri,
    ] {
        assert_eq!(
            selection(nation, "crossing"),
            (nation != Yuri, nation == Yuri),
            "{nation:?}"
        );
        assert_eq!(
            selection(nation, "oil island"),
            (nation != Yuri, nation == Yuri),
            "oil {nation:?}"
        );
    }
    for (case, expected) in [
        ("one covered", (false, false)),
        ("wrong bank", (true, false)),
        ("silent", (true, false)),
        ("split", (true, false)),
        ("reversed", (true, false)),
        ("oil port", (true, false)),
        ("oil dry", (false, false)),
        ("oil inland", (false, false)),
        ("pair", (true, false)),
        ("fog", (false, false)),
        ("empty", (false, false)),
        ("poor", (false, false)),
        ("lost refinery", (false, false)),
        ("disabled", (false, false)),
        ("retreat", (false, false)),
        ("blackout", (false, false)),
        ("last step", (false, true)),
        ("late", (false, false)),
        ("no offers", (false, false)),
        ("port only", (false, false)),
        ("ordered", (false, false)),
        ("restored", (true, false)),
    ] {
        assert_eq!(selection(Korea, case), expected, "{case}");
    }
}

#[test]
fn a_visible_force_unlocks_one_priced_local_counter_and_releases_it_without_a_manifest() {
    let b = compile(
        "[General]\nBuildSpeed=.7\n[BuildingTypes]\n1=GAPILE\n2=GACNST\n\
         [GACNST]\nFactory=BuildingType\nStrength=1000\nConstructionYard=yes\n\
         [GAPILE]\nFactory=InfantryType\nStrength=500\n\
         [VehicleTypes]\n1=SAPC\n[SAPC]\nStrength=300\nSpeed=6\nPassengers=12\nNaval=yes\n\
         [InfantryTypes]\n1=E2\n2=GHOST\n3=SNIPE\n4=INIT\n\
         [GHOST]\nPrimary=Fast\nC4=yes\nStrength=125\nArmor=flak\nCost=1000\nSpeed=5\n\
         [SNIPE]\nPrimary=Slow\nStrength=125\nArmor=none\nCost=600\nSpeed=5\n\
         [E2]\nPrimary=Rifle\nStrength=125\nCost=100\nSpeed=4\nArmor=flak\n\
         [INIT]\nPrimary=Rifle\nStrength=140\nCost=200\nSpeed=4\nArmor=none\n\
         [Fast]\nRange=6\nROF=10\nDamage=125\nWarhead=AP\n\
         [Slow]\nRange=14\nROF=150\nDamage=125\nWarhead=AP\n\
         [Rifle]\nRange=4\nROF=20\nDamage=15\nWarhead=AP\n\
         [AP]\nVerses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%\n",
    );
    let policy = crate::options::Policy {
        mode: MatchMode::NavalWar,
        sealed: true,
        ..Default::default()
    };
    let mut reg = Registry::default();
    let mut history = Memory::default();
    for (step, (case, expected)) in [
        ("no boat", None),
        ("far", Some("GHOST")),
        ("fog", None),
        ("empty", None),
        ("other player", None),
        ("inland", None),
        ("few", None),
        ("unpriced", None),
        ("different armor", None),
        ("tight", Some("SNIPE")),
        ("busy", None),
        ("reserved", Some("GHOST")),
        ("guard present", None),
        ("exposed single", Some("GHOST")),
        ("two ready", None),
        ("little time", None),
        ("empty purse", None),
        ("remote camp", None),
        ("contested outpost", None),
        ("landed", Some("GHOST")),
    ]
    .into_iter()
    .enumerate()
    {
        let mut v = json!({"tick":600+step,"frame":9600+step*16,"rally":[5,5],
            "economy":{"credits":1200,"powerOutput":300,"powerDrain":100},
            "buildings":[{"id":"yard","type":"GACNST","category":"building","x":5,"y":5,"health":100},
                {"id":"camp","type":"GAPILE","category":"building","x":7,"y":5,"health":100}],
            "exploredTerrain":(1..15).map(|y|json!({"x":0,"y":y,"cells":format!("{}{}{}","0".repeat(15),"2".repeat(33),"0".repeat(32))})).collect::<Vec<_>>(),
            "units":[],"enemies":[],"neutralBuildings":[],"production":[],"terrain":[],
            "actions":[{"id":"slow","kind":"produce","category":"infantry","type":"SNIPE"},
                       {"id":"fast","kind":"produce","category":"infantry","type":"GHOST"}]});
        let enemies = v["enemies"].as_array_mut().unwrap();
        if !matches!(case, "no boat" | "fog" | "landed") {
            enemies.push(
                json!({"id":"lift","type":"SAPC","category":"naval","x":44,"y":5,"health":100,
                "owner":if case=="other player" {"west"} else {"east"}}),
            );
        }
        let volley = matches!(
            case,
            "exposed single" | "two ready" | "little time" | "empty purse"
        );
        let count = if case == "few" {
            7
        } else if volley {
            12
        } else {
            10
        };
        for j in 0..count {
            let start = match case {
                "landed" => 8,
                "inland" => 66,
                "little time" => 24,
                _ => 49,
            };
            enemies.push(
                json!({"id":format!("e{j}"),"type":if case=="different armor" {"INIT"} else {"E2"},
                "category":"infantry","owner":"east","x":start+j%4,"y":4+j/4,"health":100}),
            );
        }
        match case {
            "empty" => v["enemies"][0]["occupants"] = json!(0),
            "tight" => v["economy"]["credits"] = json!(700),
            "unpriced" => v["actions"] = json!([]),
            "busy" => {
                v["production"] = json!([{"category":"infantry","type":"ENGINEER","state":"building","progress":50}])
            }
            "reserved" => {
                v["production"] =
                    json!([{"category":"infantry","type":"GHOST","state":"paused","progress":3}]);
                v["economy"]["credits"] = json!(7);
                v["actions"] = json!([]);
            }
            _ if case == "guard present" || volley => {
                v["units"] = json!([{"id":"reserve","type":"GHOST","category":"infantry","x":8,"y":5,"health":100}]);
                match case {
                    "two ready"=>v["units"].as_array_mut().unwrap().push(
                        json!({"id":"second","type":"GHOST","category":"infantry","x":9,"y":5,"health":100})),
                    "little time"=>v["enemies"][0]["x"]=json!(20),
                    "empty purse"=>v["economy"]["credits"]=json!(50),
                    _=>{}
                }
            }
            "remote camp" => v["buildings"][1]["x"] = json!(74),
            "contested outpost" => v["buildings"][1]["x"] = json!(55),
            _ => {}
        }
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        let ids = reg.advance(&w, &b);
        let mut intel = Intel::read(&w, &b, policy);
        history.observe(&w, &map, &b, &mut intel, policy);
        intel.directive.country = Country::Britain;
        let t = Turn {
            w: &w,
            ids: &ids,
            book: &b,
            map: &map,
            policy,
            intel: &intel,
        };
        let a = Assessment::default();
        let shore = a.shore(&t);
        assert_eq!(shore.watch.map(|w| w.code), expected, "{case}");
        if volley {
            assert_eq!(a.landing_reserve(&t), 2, "{case}");
        }
        // Troops next to an overseas producer threaten it in their own
        // right, but they cannot buy an unavailable guard for our home.
        assert_eq!(
            shore.landed,
            matches!(case, "landed" | "contested outpost"),
            "{case}"
        );
        assert_eq!(shore.near_infantry, case == "landed", "{case}");
        if let Some(watch) = shore.watch {
            assert_eq!(watch.bid().is_none(), case == "reserved");
            assert_eq!(
                a.weight(&t, &Investment::default(), watch.code),
                Some(watch.weight())
            );
        }
    }
}
