use super::*;
use crate::{
    airsea::AirSea, campaign::Opening, execute::resolve, geography::Geography, options::MatchMode,
    rules::tests::compile, strategic::Intel, tactics::Tactics, tracking::Registry, world::World,
};
use serde_json::{Value, json};

fn boat(hull: &str, man: &str) -> Value {
    let mut v = scene((11, 5), (10, 5), false);
    for row in v["exploredTerrain"].as_array_mut().unwrap() {
        row["cells"] = "0000000000002220000000".into();
    }
    v["units"].as_array_mut().unwrap().pop();
    v["units"][0]["type"] = hull.into();
    v["units"][0]["category"] = "naval".into();
    v["units"][0]["occupants"] = 0.into();
    v["buildings"].as_array_mut().unwrap().extend([
        json!({"id":"port","type":"DOCK","category":"building","x":12,"y":7,"health":100}),
        json!({"id":"barracks","type":"CAMP","category":"building","x":8,"y":6,"health":100}),
    ]);
    v["economy"] = json!({"credits":500,"powerOutput":300,"powerDrain":100});
    v["actions"] = json!([{"id":"hire","kind":"produce","category":"infantry","type":man}]);
    v
}

#[derive(Default)]
struct Race {
    air: AirSea,
    ids: Registry,
    tactics: Tactics,
    now: u32,
}

impl Race {
    fn step(&mut self, mut v: Value, case: &str) -> (Vec<String>, Activity) {
        let hull = v["units"][0]["type"].as_str().unwrap_or("SAPC");
        let man = text(&v["actions"][0], "type");
        let mut b = compile(&format!(
            "[InfantryTypes]\n1={man}\n[VehicleTypes]\n1={hull}\n[BuildingTypes]\n1=GACNST\n2=CAMP\n3=DOCK\n4=CAOILD\n\
             [{man}]\nStrength=75\nCost=500\nSpeed=4\nEngineer=yes\n\
             [{hull}]\nStrength=300\nCost=900\nSpeed=7\nPassengers=12\nNaval=yes\nSpeedType=Hover\nMovementZone=AmphibiousDestroyer\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [CAMP]\nStrength=500\nFactory=InfantryType\n[DOCK]\nFactory=UnitType\nNaval=yes\nStrength=800\n\
             [CAOILD]\nCapturable=yes\nProduceCashStartup=1000\nProduceCashDelay=100\nProduceCashAmount=20\nStrength=500\n"
        ));
        b.build_speed = 700;
        b.multi = 800;
        self.now += 1;
        v["tick"] = self.now.into();
        v["frame"] = (2400 + 16 * self.now).into();
        let w = World::read(&v).unwrap();
        let mut map = Geography::default();
        map.update(&w);
        assert!(!map.has_terrain());
        let site = Cell(16, 5);
        if case != "no page" {
            map.atlas.islets.push(site);
        }
        if case == "barred" {
            map.atlas.barred.push(site);
        }
        if case == "home well" {
            map.atlas.wells.push(Cell(7, 2));
        }
        let ids = self.ids.advance(&w, &b);
        let mut policy = crate::options::Policy::default();
        if case == "disabled" {
            policy = crate::options::Options::parse(["--ablate", "sea-oil"].map(Into::into))
                .unwrap()
                .policy;
        }
        policy.mode = MatchMode::Megawealth;
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.opening = Opening::Island;
        let t = Turn {
            w: &w,
            map: &map,
            ids: &ids,
            book: &b,
            intel: &intel,
            policy,
        };
        let mut tasks = Activity::default();
        if case == "occupied" {
            tasks.occupied.insert(ids.id(w.units[0]));
        }
        let mut out = vec![];
        let lift = self.air.oil_lift(&t, &tasks, &out);
        self.tactics.plan_income(&t, &mut tasks, &mut out, lift);
        crate::economy::plan(
            &t,
            &Default::default(),
            &Default::default(),
            Default::default(),
            &Default::default(),
            &mut tasks,
            &mut out,
        );
        self.air.plan(&t, &mut tasks, &mut out);
        let orders = resolve(&w, out);
        let sent = crate::execute::dispatched(&t, &orders);
        self.air.submitted(&t, &orders, &sent);
        self.tactics.submitted(&t, &orders, &sent);
        (orders, tasks)
    }
}

#[test]
fn the_first_wealth_ferry_supplies_one_reachable_job_and_keeps_its_own_rider() {
    for (hull, man) in [
        ("SAPC", "SENGINEER"),
        ("LCRF", "ENGINEER"),
        ("YHVR", "YENGINEER"),
    ] {
        let mut race = Race::default();
        let mut v = boat(hull, man);
        let (orders, tasks) = race.step(v.clone(), "new");
        assert_eq!(tasks.assessment.oil_jobs, 0, "{hull}");
        assert!(!orders.iter().any(|q| q == "hire"));
        assert!(!tasks.events.contains(&"ferry_claim"));
        let (orders, tasks) = race.step(v.clone(), "ready");
        assert_eq!(tasks.assessment.oil_jobs, 1, "{hull}");
        assert_eq!(orders, ["hire"], "{hull}");
        let mut queue = v.clone();
        queue["production"] =
            json!([{"category":"infantry","type":man,"state":"building","progress":50}]);
        assert!(race.step(queue, "paid").0.is_empty(), "{hull}");
        let mut ashore = v.clone();
        ashore["units"].as_array_mut().unwrap().push(json!({"id":"e","type":man,"category":"infantry","x":10,"y":5,"health":100,"capabilities":["march"]}));
        ashore["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"board","kind":"board","unit":"e","target":"b"}));
        assert_eq!(race.step(ashore, "boarding").0, ["board"], "{hull}");
        v["units"][0]["occupants"] = 1.into();
        let (orders, tasks) = race.step(v.clone(), "depart");
        assert_eq!(tasks.assessment.oil_jobs, 0, "{hull}");
        assert!(
            orders.is_empty() && tasks.events.contains(&"outing_sail"),
            "{hull}"
        );
        v["units"][0]["x"] = 13.into();
        race.step(v.clone(), "crossing");
        v["units"][0]["x"] = 15.into();
        v["actions"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"drop","kind":"unload","unit":"b"}));
        let (orders, tasks) = race.step(v.clone(), "fog");
        assert_eq!(tasks.assessment.oil_jobs, 0, "{hull}");
        assert_eq!(orders.len(), 1, "{hull} {orders:?}");
        assert!(orders[0].contains(":march:"), "{hull} {orders:?}");
        v["neutralBuildings"] =
            json!([{"id":"oil","type":"CAOILD","category":"building","x":16,"y":5,"health":100}]);
        assert_eq!(race.step(v.clone(), "visible").0, ["drop"], "{hull}");
        v["units"][0]["occupants"] = 0.into();
        v["units"].as_array_mut().unwrap().push(json!({"id":"landed","type":man,"category":"infantry","x":15,"y":6,"health":100,"capabilities":["march"]}));
        v["actions"][1] = json!({"id":"claim","kind":"capture","unit":"landed","target":"oil"});
        assert_eq!(race.step(v.clone(), "claim").0, ["claim"], "{hull}");
        let well = v["neutralBuildings"].as_array_mut().unwrap().pop().unwrap();
        v["buildings"].as_array_mut().unwrap().push(well);
        v["units"].as_array_mut().unwrap().pop();
        v["actions"].as_array_mut().unwrap().pop();
        let (orders, tasks) = race.step(v, "secured");
        assert_eq!(tasks.assessment.oil_jobs, 0, "{hull}");
        assert!(!orders.iter().any(|q| q == "hire"), "{hull}");
        assert!(race.air.outing.surveyor.is_none());
    }
}

#[test]
fn an_isolated_income_source_allows_a_fresh_safe_trip_but_not_a_second_claim_on_itself() {
    for (hull, man) in [
        ("SAPC", "SENGINEER"),
        ("LCRF", "ENGINEER"),
        ("YHVR", "YENGINEER"),
    ] {
        for (case, x, another) in [
            ("next", 20, true),
            ("same", 16, false),
            ("home well", 7, false),
            ("barred", 20, false),
            ("occupied", 20, false),
        ] {
            let mut race = Race::default();
            let mut v = boat(hull, man);
            v["buildings"].as_array_mut().unwrap().push(
                json!({"id":"ours","type":"CAOILD","category":"building","x":x,"y":5,"health":100}),
            );
            let (orders, tasks) = race.step(v.clone(), case);
            assert_eq!(tasks.assessment.oil_jobs, 0, "{hull} {case}");
            assert!(!orders.iter().any(|q| q == "hire"));
            let (orders, tasks) = race.step(v, case);
            assert_eq!(
                tasks.assessment.oil_jobs,
                usize::from(another),
                "{hull} {case}"
            );
            assert_eq!(
                orders.iter().any(|q| q == "hire"),
                another,
                "{hull} {case} {orders:?}"
            );
        }
    }
}

#[test]
fn only_the_current_empty_free_pilot_can_reserve_the_first_wage() {
    for case in [
        "moving",
        "wounded",
        "no page",
        "no dock",
        "occupied",
        "loaded",
        "barred",
        "disabled",
        "enemy",
        "guard",
        "spent",
        "short",
        "recovered",
    ] {
        let mut race = Race::default();
        let mut v = boat("SAPC", "SENGINEER");
        race.step(v.clone(), "new");
        match case {
            "moving" => v["units"][0]["moving"] = true.into(),
            "wounded" => v["units"][0]["health"] = 30.into(),
            "no dock" => {
                v["buildings"].as_array_mut().unwrap().remove(1);
            }
            "loaded" => v["units"][0]["occupants"] = 1.into(),
            "enemy" => {
                v["enemies"] = json!([{"id":"claimed","owner":"red","type":"CAOILD","category":"building","x":16,"y":5}])
            }
            "guard" => {
                v["enemies"] = json!([{"id":"guard","owner":"red","type":"APOC","category":"vehicle","x":18,"y":6,"health":100}])
            }
            "spent" => v["exploredTerrain"][5]["cells"] = "0000000000002220g".into(),
            "short" => v["economy"]["credits"] = 499.into(),
            "recovered" => {
                race.step(v.clone(), "occupied");
                race.step(v.clone(), "back");
            }
            _ => {}
        }
        let (orders, tasks) = race.step(v, case);
        assert_eq!(
            orders.iter().any(|q| q == "hire"),
            case == "recovered",
            "{case} {orders:?}"
        );
        if !matches!(case, "short" | "recovered") {
            assert_eq!(tasks.assessment.oil_jobs, 0, "{case}");
        }
        assert!(!tasks.events.contains(&"outing_sail"), "{case}");
    }
}

#[test]
fn a_surveyed_road_to_a_visible_well_needs_neither_an_import_nor_a_hull() {
    for (case, road, see, hire) in [
        ("fog", true, false, false),
        ("islet", false, true, false),
        ("road", true, true, true),
    ] {
        let mut v = boat("SAPC", "SENGINEER");
        v["units"] = json!([]);
        v["buildings"].as_array_mut().unwrap().remove(1);
        if road {
            v["exploredTerrain"][5]["cells"] = "0000000000000000000000".into();
        }
        if see {
            v["neutralBuildings"] = json!([{"id":"well","type":"CAOILD","category":"building","x":16,"y":5,"health":100}]);
        }
        let (orders, tasks) = Race::default().step(v, case);
        assert_eq!(tasks.assessment.oil_jobs, usize::from(hire), "{case}");
        assert_eq!(
            orders.iter().any(|q| q == "hire"),
            hire,
            "{case} {orders:?}"
        );
    }
}
