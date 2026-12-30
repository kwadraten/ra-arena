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

fn selection(country: Country, case: &str) -> (bool, bool) {
    let links = crate::knowledge::yard_links_for(country.faction().unwrap());
    let (yard, camp) = (links.yard, links.barracks);
    let (gun, man, price) = if country.allied() {
        ("GAPILL", "E1", 500)
    } else if country.soviet() {
        ("NALASR", "E2", 500)
    } else {
        ("YAGGUN", "INIT", 1000)
    };
    let b = compile(&format!(
        "[General]\nBuildSpeed=.7\nBuildupTime=.06\n\
         [BuildingTypes]\n1={yard}\n2={camp}\n3={gun}\n4=PORT\n\
         [{yard}]\nFactory=BuildingType\nConstructionYard=yes\nStrength=1000\n\
         [{camp}]\nFactory=InfantryType\nStrength=500\n\
         [PORT]\nFactory=UnitType\nNaval=yes\nStrength=500\n\
         [{gun}]\nIsBaseDefense=yes\nStrength=500\nCost={price}\nPrimary=Gun\n\
         [InfantryTypes]\n1={man}\n[{man}]\nCost=200\nStrength=100\nSpeed=4\nPrimary=Gun\n\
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
    let mut memory = Memory::default();
    let mut map = Geography::default();
    let mut ids = Registry::default();
    let mut answer = (false, false);
    let dx = match case {
        "late" => 6,
        "last step" => 18,
        _ => 21,
    };
    let samples: &[i32] = if case == "restored" {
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
        match case {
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
            "one covered" | "pair" => {
                v["buildings"].as_array_mut().unwrap().push(
                    json!({"id":"p","type":gun,"category":"building","x":8,"y":5,"health":100}),
                );
                if case == "pair" {
                    v["enemies"].as_array_mut().unwrap().push(json!({"id":"second","type":"SAPC","health":100,"owner":"east","category":"naval","x":5+x,"y":10}));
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
        let market = Investment::default();
        if oil {
            assert!(!active(&t));
            assert!(report.bids(&t, &market).is_none());
            if i == 1 && matches!(case, "oil island" | "oil port") {
                let expected = if country == Country::Yuri { man } else { gun };
                assert_eq!(report.weight(&t, &market, expected), Some(RANK));
                assert_eq!(report.requests(&t, &market), [(WATCH, expected.to_owned())]);
            }
        }
        assert!(!report.shore(&t).landed, "{country:?}/{case} manifest");
        if case == "crossing" && i == 1 {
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
        let mut out = vec![];
        schedule::Offers::read(&w, EconomyPolicy::read(&policy.knobs), &p).suggest(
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
    }
    answer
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
        ("oil port", (true, false)),
        ("oil dry", (false, false)),
        ("oil inland", (false, false)),
        ("pair", (true, false)),
        ("fog", (false, false)),
        ("empty", (false, false)),
        ("poor", (false, false)),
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
