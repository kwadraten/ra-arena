use super::*;
use crate::{
    airsea::AirSea, campaign::Opening, execute::resolve, geography::Geography, options::MatchMode,
    rules::tests::compile_art, strategic::Intel, tactics::Tactics, tracking::Registry,
    world::World,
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
    rules: &'static str,
    art: &'static str,
}

impl Race {
    fn step(&mut self, mut v: Value, case: &str) -> (Vec<String>, Activity) {
        let hull = v["units"][0]["type"].as_str().unwrap_or("SAPC");
        let man = text(&v["actions"][0], "type");
        let rules = format!(
            "[InfantryTypes]\n1={man}\n[VehicleTypes]\n1={hull}\n[BuildingTypes]\n1=GACNST\n2=CAMP\n3=DOCK\n4=CAOILD\n\
             [{man}]\nStrength=75\nCost=500\nSpeed=4\nEngineer=yes\n\
             [{hull}]\nStrength=300\nCost=900\nSpeed=7\nPassengers=12\nNaval=yes\nSpeedType=Hover\nMovementZone=AmphibiousDestroyer\n\
             [GACNST]\nStrength=1000\nFactory=BuildingType\nConstructionYard=yes\n\
             [CAMP]\nStrength=500\nFactory=InfantryType\n[DOCK]\nFactory=UnitType\nNaval=yes\nStrength=800\n\
             [CAOILD]\nCapturable=yes\nProduceCashStartup=1000\nProduceCashDelay=100\nProduceCashAmount=20\nStrength=500\n{}",
            self.rules
        );
        let mut b = compile_art(&rules, self.art);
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
        if case.starts_with("field") {
            let second = Cell(19, 5);
            map.atlas.islets.extend([second, second]);
            if case == "field barred" {
                map.atlas.barred.push(second);
            }
        }
        if case.starts_with("offshore") {
            map.atlas.islets.extend([Cell(12, 11), Cell(67, 5)]);
            map.atlas.starts.push(Cell(99, 5));
            map.atlas.opposite = Some(Cell(99, 5));
        }
        if case == "barred" {
            map.atlas.barred.push(site);
        }
        if case == "home well" {
            map.atlas.wells.push(Cell(7, 2));
        }
        let ids = self.ids.advance(&w, &b);
        let mut policy = crate::options::Policy::default();
        if matches!(case, "disabled" | "no raid") {
            let flag = if case == "no raid" {
                "oil-raid"
            } else {
                "sea-oil"
            };
            policy = crate::options::Options::parse(["--ablate", flag].map(Into::into))
                .unwrap()
                .policy;
        }
        policy.mode = MatchMode::Megawealth;
        let mut intel = Intel::read(&w, &b, policy);
        intel.directive.opening = Opening::Island;
        for e in w
            .targets
            .values()
            .filter(|e| w.enemy(e.id) && e.category == "building")
        {
            intel
                .knowledge
                .contacts
                .push(crate::memory::Contact::house(e.code, e.pos));
        }
        if matches!(case, "remembered" | "expired" | "fixed guard") {
            let mut guard = crate::memory::Contact::house("APOC", Cell(25, 5));
            guard.fixed = case == "fixed guard";
            guard.seen = w.frame - if case == "remembered" { 16 } else { GUARD };
            intel.knowledge.contacts.push(guard);
        }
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
        if case == "field busy" {
            tasks.occupied.insert(ids.id(w.units[1]));
        }
        let mut out = vec![];
        let lift = self.air.oil_lift(&t, &tasks, &out);
        self.tactics.plan_income(&t, &mut tasks, &mut out, lift);
        let mut market = crate::investment::Investment::default();
        market.imminent = case == "offshore alert";
        crate::economy::plan(
            &t,
            &market,
            &Default::default(),
            Default::default(),
            &Default::default(),
            &mut tasks,
            &mut out,
        );
        self.air.plan(&t, &mut tasks, &mut out);
        let mut orders = resolve(&w, out);
        // The proposal lost arbitration. The pilot still observes the
        // same boat and engineer next turn, but has no dispatch receipt.
        if case == "field denied" {
            orders.retain(|o| o != "board-b2");
        }
        let sent = crate::execute::dispatched(&t, &orders);
        self.air.submitted(&t, &orders, &sent);
        self.tactics.submitted(&t, &orders, &sent);
        (orders, tasks)
    }
}

fn at_pier(mut v: Value, man: &str, actor: &str) -> Value {
    v["units"].as_array_mut().unwrap().push(json!({
        "id":actor,"type":man,"category":"infantry","x":10,"y":5,
        "health":100,"capabilities":["march"]
    }));
    v["actions"].as_array_mut().unwrap().push(json!({
        "id":format!("board-{actor}"),"kind":"board","unit":actor,"target":"b"
    }));
    v
}

#[test]
fn a_passenger_inside_a_barracks_steps_clear_before_entering_the_boat() {
    for (hull, rider) in [
        ("SAPC", "SENGINEER"),
        ("LCRF", "ENGINEER"),
        ("YHVR", "YENGINEER"),
    ] {
        for case in [
            "normal",
            "stale enter",
            "taken",
            "busy",
            "walked",
            "no march",
            "adjacent",
        ] {
            let mut race = Race::default();
            let mut v = boat(hull, rider);
            // Barracks at the rider's birth cell. The east, north and
            // south doors are closed. The boat is just beyond the east wall.
            v["buildings"][2]["x"] = 9.into();
            v["buildings"][2]["y"] = 5.into();
            for (i, (x, y)) in [(10, 5), (9, 4), (9, 6)].into_iter().enumerate() {
                v["buildings"].as_array_mut().unwrap().push(json!({
                    "id":format!("wall{i}"),"type":"CAMP","category":"building","x":x,"y":y,"health":100
                }));
            }
            if case == "adjacent" {
                v["buildings"].as_array_mut().unwrap().remove(3);
                v["units"][0]["x"] = 10.into();
            }
            race.step(v.clone(), "new");
            let mut s = at_pier(v.clone(), rider, "e");
            s["units"][1]["x"] = 9.into();
            match case {
                "stale enter"=>s["units"][1]["mission"]="Enter".into(),
                "no march"=>s["units"][1]["capabilities"]=json!([]),
                "taken"=>s["units"].as_array_mut().unwrap().push(json!({"id":"friend","type":"DOG","category":"infantry","x":8,"y":5,"health":100})),
                "walked"=>s["units"][1]["x"]=8.into(),
                _=>{}
            }
            let label = if case == "busy" {
                "field busy"
            } else {
                "boarding"
            };
            let (orders, tasks) = race.step(s.clone(), label);
            let walked = orders.iter().any(|o| o.ends_with(":march:e:8:5"));
            let exit = matches!(case, "normal" | "stale enter");
            assert_eq!(walked, exit, "{case} {hull}: {orders:?}");
            assert_eq!(
                orders.iter().any(|o| o == "board-e"),
                !exit && case != "busy",
                "{case} {hull}: {orders:?}"
            );
            assert!(!tasks.events.contains(&"outing_sail"));
            if !exit {
                continue;
            }
            s["units"][1]["moving"] = true.into();
            s["units"][1]["mission"] = "Move".into();
            s["units"][1]["destinationX"] = 8.into();
            s["units"][1]["destinationY"] = 5.into();
            let (orders, _) = race.step(s.clone(), "ongoing");
            assert!(
                !orders
                    .iter()
                    .any(|o| o.contains(":march:e:") || o == "board-e"),
                "{hull}: {orders:?}"
            );
            s["units"][1]["x"] = 8.into();
            s["units"][1]["moving"] = false.into();
            s["units"][1]["mission"] = "Guard".into();
            let (orders, tasks) = race.step(s, "outside");
            assert!(orders.iter().any(|o| o == "board-e"), "{hull}: {orders:?}");
            assert!(!tasks.events.contains(&"outing_sail"));
            v["units"][0]["occupants"] = 1.into();
            let (_, tasks) = race.step(v, "loaded");
            assert!(tasks.events.contains(&"outing_sail"), "{hull}");
        }
    }
}

#[test]
fn a_rider_born_inside_a_wide_foundation_uses_only_its_free_side() {
    // The rider is one cell east and south of the building anchor. The
    // nearer diagonal is open, but only the east side has a dry exit.
    for blocked in [false, true] {
        let mut race = Race {
            art: "[CAMP]\nFoundation=2x3\n",
            ..Default::default()
        };
        let mut v = boat("YHVR", "YENGINEER");
        v["buildings"][2]["x"] = 9.into();
        v["exploredTerrain"][5]["cells"] = "0000000000062220000000".into();
        race.step(v.clone(), "start");
        let mut s = at_pier(v, "YENGINEER", "e");
        s["units"][1]["y"] = 7.into();
        if blocked {
            s["units"].as_array_mut().unwrap().push(json!({
                "id":"friend","type":"DOG","category":"infantry","x":11,"y":7,"health":100
            }));
        }
        let (orders, tasks) = race.step(s.clone(), "boarding");
        assert_eq!(
            tasks.events.contains(&"outing_exit"),
            !blocked,
            "{orders:?}"
        );
        assert_eq!(
            orders.iter().any(|o| o.ends_with(":march:e:11:7")),
            !blocked
        );
        assert!(!orders.iter().any(|o| o.ends_with(":march:e:11:6")));
        assert_eq!(orders.iter().any(|o| o == "board-e"), blocked);
        assert!(!tasks.events.contains(&"outing_sail"));
        if !blocked {
            s["units"][1]["x"] = 11.into();
            let (orders, _) = race.step(s, "outside");
            assert!(orders.iter().any(|o| o == "board-e"), "{orders:?}");
        }
    }
}

#[test]
fn only_a_stalled_empty_survey_boat_drives_around_the_wall_to_its_passenger() {
    for case in [
        "stuck",
        "other rider",
        "moving",
        "wrong target",
        "stale",
        "loaded",
        "no ramp",
        "no march",
        "closed",
    ] {
        let mut race = Race::default();
        let mut v = boat("YHVR", "YENGINEER");
        v["buildings"].as_array_mut().unwrap().push(
            json!({"id":"wall","type":"CAMP","category":"building","x":10,"y":5,"health":100}),
        );
        race.step(v.clone(), "start");
        let mut s = at_pier(v.clone(), "YENGINEER", "e");
        s["units"][1]["x"] = 9.into();
        let (orders, _) = race.step(s.clone(), "at pier");
        assert_eq!(orders, ["board-e"], "{case}");
        // This pilot arrived before the engineer was trained.
        race.air.outing.step = Some((Cell(11, 5), 0));
        for _ in 1..HAIL / 16 {
            let (_, tasks) = race.step(s.clone(), "waiting");
            assert!(!tasks.events.contains(&"outing_pickup"), "{case}");
        }
        s["units"][1]["mission"] = "Enter".into();
        match case {
            "other rider"=>s["units"].as_array_mut().unwrap().push(json!({"id":"extra","type":"E2","category":"infantry","x":8,"y":4,"health":100,"mission":"Enter","target":"b"})),
            "moving"=>s["units"][1]["moving"]=true.into(),
            "wrong target"=>s["units"][1]["target"]="other".into(),
            "stale"=>race.air.outing.boarding.clear(),
            "loaded"=>s["units"][0]["occupants"]=1.into(),
            "no ramp"=>s["units"][1]["x"]=10.into(),
            "no march"=>s["units"][0]["capabilities"]=json!([]),
            "closed"=>for (i,(x,y)) in [(9,4),(9,6),(8,5)].into_iter().enumerate() {
                s["buildings"].as_array_mut().unwrap().push(json!({"id":format!("block{i}"),"type":"CAMP","category":"building","x":x,"y":y,"health":100}));
            },
            _=>{}
        }
        let (orders, tasks) = race.step(s.clone(), "still here");
        assert_eq!(
            tasks.events.contains(&"outing_pickup"),
            case == "stuck",
            "{case} {orders:?}"
        );
        if case != "stuck" {
            continue;
        }
        assert_eq!(orders.len(), 1);
        assert!(orders[0].ends_with(":march:b:9:4"), "{orders:?}");
        assert_eq!(race.air.outing.aboard, 0);
        assert!(matches!(race.air.outing.phase, Phase::Load));
        s["units"][0]["x"] = 9.into();
        s["units"][0]["y"] = 4.into();
        let (orders, _) = race.step(s, "alongside");
        assert_eq!(orders, ["board-e"]);
        v["units"][0]["x"] = 9.into();
        v["units"][0]["y"] = 4.into();
        v["units"][0]["occupants"] = 1.into();
        let (_, tasks) = race.step(v, "loaded");
        assert!(tasks.events.contains(&"outing_sail"));
    }
}

// The first board and the second hire need two distinct command slots.
// Keep all other views at the default one-order limit.
fn paired_pier(v: Value, man: &str) -> Value {
    let mut v = at_pier(v, man, "a");
    v["maxOrdersPerStep"] = 2.into();
    v
}

#[test]
fn a_single_order_hires_the_partner_and_leaves_the_first_board_free_to_retry() {
    let mut race = Race::default();
    let mut v = boat("SAPC", "SENGINEER");
    race.step(v.clone(), "field");
    let (orders, tasks) = race.step(at_pier(v.clone(), "SENGINEER", "a"), "field");
    assert_eq!(tasks.assessment.oil_jobs, 2);
    assert!(tasks.events.contains(&"outing_board"));
    assert_eq!(orders, ["hire"]);
    assert!(race.air.outing.boarding.is_empty() && race.air.outing.hail.is_none());

    v["production"] =
        json!([{"category":"infantry","type":"SENGINEER","state":"building","progress":5}]);
    let (orders, _) = race.step(at_pier(v, "SENGINEER", "fresh"), "field");
    assert_eq!(orders, ["board-fresh"]);
    assert_eq!(race.air.outing.boarding.len(), 1);
    assert_eq!(race.air.outing.aboard, 0);
}

#[test]
fn a_second_job_needs_a_nearby_vacancy_and_a_real_rider_at_the_empty_pier() {
    for (hull, man) in [
        ("LCRF", "ENGINEER"),
        ("SAPC", "SENGINEER"),
        ("YHVR", "YENGINEER"),
    ] {
        for (case, jobs) in [
            ("field", 2),
            ("field barred", 1),
            ("field cramped", 1),
            ("field short", 1),
            ("field occupied", 1),
            ("field busy", 1),
            ("single", 1),
        ] {
            let mut v = boat(hull, man);
            let mut race = Race::default();
            race.step(v.clone(), "field");
            let (orders, tasks) = race.step(v.clone(), "field");
            assert_eq!(tasks.assessment.oil_jobs, 1, "{hull} first {case}");
            assert_eq!(orders, ["hire"], "{hull} first {case}");
            match case {
                "field cramped" => v["units"][0]["capacity"] = 1.into(),
                "field short" => v["economy"]["credits"] = 499.into(),
                "field occupied" => {
                    v["enemies"] = json!([{"id":"taken","type":"CAOILD","owner":"red","category":"building","x":19,"y":5}])
                }
                _ => {}
            }
            let v = paired_pier(v, man);
            let (orders, tasks) = race.step(v, case);
            assert_eq!(tasks.assessment.oil_jobs, jobs, "{hull} {case} {orders:?}");
            assert_eq!(
                orders.iter().any(|s| s == "hire"),
                jobs == 2,
                "{hull} {case} {orders:?}"
            );
            assert_eq!(
                orders.iter().any(|s| s == "board-a"),
                case != "field busy",
                "{hull} {case} {orders:?}"
            );
        }
    }
}

#[test]
fn a_paired_survey_counts_only_receipted_boardings_and_releases_the_first_without_a_second() {
    for case in [
        "paid",
        "declined",
        "timeout",
        "extra",
        "lost well",
        "paused",
    ] {
        let mut race = Race::default();
        let mut v = boat("SAPC", "SENGINEER");
        race.step(v.clone(), "field");
        let (orders, _) = race.step(paired_pier(v.clone(), "SENGINEER"), "field");
        assert!(orders.iter().any(|s| s == "board-a"), "{case} {orders:?}");
        v["units"][0]["occupants"] = if case == "extra" { 2 } else { 1 }.into();
        if case != "declined" {
            v["production"] = json!([{"category":"infantry","type":"SENGINEER","state":"building","progress":20}]);
        }
        if case == "paused" {
            v["production"][0]["state"] = "paused".into();
        }
        let label = if case == "lost well" {
            "field barred"
        } else {
            "field"
        };
        let (orders, tasks) = race.step(v.clone(), label);
        assert!(!orders.iter().any(|s| s == "hire"), "{case}");
        let sailed = tasks.events.contains(&"outing_sail");
        if case == "extra" {
            assert!(race.air.outing.surveyor.is_none() && !sailed);
        } else if case == "timeout" {
            assert!(!sailed);
            // Continuous observations even when training never progresses.
            for _ in 0..PATIENCE.div_ceil(16) {
                race.step(v.clone(), label);
            }
            assert!(matches!(race.air.outing.phase, Phase::Sail));
        } else if case == "paid" {
            assert!(!sailed);
            v["production"] = json!([]);
            let (orders, _) = race.step(at_pier(v.clone(), "SENGINEER", "b2"), "field");
            assert_eq!(orders, ["board-b2"]);
            v["units"][0]["occupants"] = 2.into();
            let (_, tasks) = race.step(v, "field");
            assert!(tasks.events.contains(&"outing_sail"));
        } else {
            assert!(sailed, "{case}");
        }
    }
}

#[test]
fn one_change_of_berth_needs_a_listed_lead_and_a_stalled_second_engineer() {
    for case in [
        "load",
        "timeout",
        "denied",
        "unlisted",
        "different cargo",
        "lost offer",
        "entering",
        "moving",
        "other rider",
        "blocked",
        "danger",
    ] {
        let mut race = Race::default();
        let mut v = boat("SAPC", "SENGINEER");
        race.step(v.clone(), "field");
        let (orders, _) = race.step(paired_pier(v.clone(), "SENGINEER"), "field");
        assert!(orders.iter().any(|s| s == "board-a"));
        v["units"][0]["occupants"] = 1.into();
        if case != "unlisted" {
            v["units"][0]["passengers"] = json!(["a"]);
        }
        v["production"] =
            json!([{"category":"infantry","type":"SENGINEER","state":"building","progress":20}]);
        race.step(v.clone(), "field");
        let start = race.air.outing.since;
        v["production"] = json!([]);
        let mut pier = at_pier(v.clone(), "SENGINEER", "b2");
        pier["units"][1]["mission"] = "Guard".into();
        let field = if case == "denied" {
            "field denied"
        } else {
            "field"
        };
        for step in 0..HAIL / 16 {
            let (orders, tasks) = race.step(pier.clone(), field);
            assert!(
                !tasks.events.contains(&"outing_change_side"),
                "{case} {step}"
            );
            if step == 0 || step == 4 {
                assert_eq!(
                    orders.iter().any(|a| a == "board-b2"),
                    case != "denied",
                    "{case} {step} {orders:?}"
                );
            }
        }
        match case {
            "different cargo" => pier["units"][0]["passengers"] = json!(["x"]),
            "lost offer" => {
                pier["actions"].as_array_mut().unwrap().pop();
            }
            "entering" => pier["units"][1]["mission"] = "Enter".into(),
            "moving" => pier["units"][0]["moving"] = true.into(),
            "other rider" => pier["units"].as_array_mut().unwrap().push(json!({
                "id":"extra","category":"infantry","type":"E2","x":8,"y":4,
                "health":100,"mission":"Enter","target":"b"
            })),
            "blocked" => {
                for (i, (x, y)) in [(9, 5), (10, 4), (10, 6)].into_iter().enumerate() {
                    pier["buildings"].as_array_mut().unwrap().push(json!({
                    "id":format!("block{i}"),"type":"CAMP","category":"building","x":x,"y":y,"health":100
                }));
                }
            }
            "danger" => {
                pier["enemies"] = json!([{"id":"guard","category":"vehicle","type":"APOC",
                "x":8,"y":5,"owner":"red","health":100}])
            }
            _ => {}
        }
        let (orders, tasks) = race.step(pier.clone(), field);
        let moved = tasks.events.contains(&"outing_change_side");
        assert_eq!(
            moved,
            matches!(case, "load" | "timeout"),
            "{case} {orders:?}"
        );
        if !moved {
            continue;
        }
        assert_eq!(orders.len(), 1);
        assert!(orders[0].ends_with(":march:b:9:5"), "{orders:?}");
        assert_eq!(race.air.outing.since, start);
        assert_eq!(race.air.outing.aboard, 1);
        if case == "load" {
            pier["units"][0]["x"] = 9.into();
            let (orders, _) = race.step(pier, "field");
            assert_eq!(orders, ["board-b2"]);
            v["units"][0]["x"] = 9.into();
            v["units"][0]["occupants"] = 2.into();
            v["units"][0]["passengers"] = json!(["a", "b2"]);
            let (_, tasks) = race.step(v, "field");
            assert!(tasks.events.contains(&"outing_sail"));
            assert_eq!(race.air.outing.aboard, 2);
        } else {
            // A refused move cannot cause another shift or a fresh deadline.
            while 2400 + 16 * race.now < start + PATIENCE {
                let (_, tasks) = race.step(pier.clone(), "field");
                assert!(
                    !tasks.events.contains(&"outing_change_side")
                        && !tasks.events.contains(&"outing_shift")
                );
                if 2400 + 16 * race.now < start + PATIENCE {
                    assert_eq!(race.air.outing.since, start);
                    assert!(matches!(race.air.outing.phase, Phase::Load));
                }
            }
            assert!(matches!(race.air.outing.phase, Phase::Sail));
            assert_eq!(race.air.outing.aboard, 1);
        }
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

const SINGLE: &str = "[MultiplayerDialogSettings]\nMultiEngineer=no\n";
const MULTI: &str =
    "[MultiplayerDialogSettings]\nMultiEngineer=yes\n[AudioVisual]\nConditionRed=25%\n";

fn disputed(hp: i32) -> Value {
    let mut v = boat("SAPC", "SENGINEER");
    v["buildings"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"ours","type":"CAOILD","category":"building","x":20,"y":5,"health":100}));
    v["enemies"] = json!([{"id":"theirs","owner":"east","type":"CAOILD","category":"building",
        "x":16,"y":5,"health":hp}]);
    v
}

#[test]
fn a_second_trip_can_hire_for_one_exposed_derrick_only_under_the_capture_rules() {
    for (case, config, hp, hire) in [
        ("single", SINGLE, 100, true),
        ("multi", MULTI, 100, false),
        ("rounded", MULTI, 25, false),
        ("damaged", MULTI, 20, true),
        ("unknown", "", 100, false),
        (
            "empty",
            "[MultiplayerDialogSettings]\nMultiEngineer=\n",
            100,
            false,
        ),
        (
            "typo",
            "[MultiplayerDialogSettings]\nMultiEngineer=non\n",
            100,
            false,
        ),
        ("remembered", SINGLE, 100, false),
        ("expired", SINGLE, 100, true),
        ("fixed guard", SINGLE, 100, false),
        ("guard", SINGLE, 100, false),
        ("engineer", SINGLE, 100, false),
        ("first", SINGLE, 100, false),
        ("barred", SINGLE, 100, false),
        ("poor", SINGLE, 100, false),
        ("no raid", SINGLE, 100, false),
        ("occupied", SINGLE, 100, false),
    ] {
        let mut race = Race {
            rules: config,
            ..Default::default()
        };
        let mut v = disputed(hp);
        match case {
            "first" => {
                v["buildings"].as_array_mut().unwrap().pop();
            }
            "poor" => v["economy"]["credits"] = 499.into(),
            "guard" | "engineer" => {
                let (code, category) = if case == "guard" {
                    ("APOC", "vehicle")
                } else {
                    ("SENGINEER", "infantry")
                };
                v["enemies"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id":"guard","type":code,
                    "owner":"east","category":category,"x":18,"y":6,"health":100}));
            }
            _ => {}
        }
        race.step(v.clone(), case);
        let (orders, tasks) = race.step(v, case);
        assert_eq!(
            tasks.assessment.oil_jobs,
            usize::from(hire),
            "{case} {orders:?}"
        );
        assert_eq!(
            orders.iter().any(|o| o == "hire"),
            hire,
            "{case} {orders:?}"
        );
    }
}

#[test]
fn an_oil_raid_waits_for_a_clear_landing_and_a_current_capture_offer() {
    let mut race = Race {
        rules: SINGLE,
        ..Default::default()
    };
    let mut v = disputed(100);
    race.step(v.clone(), "start");
    let (orders, _) = race.step(at_pier(v.clone(), "SENGINEER", "a"), "boarding");
    assert!(orders.iter().any(|a| a == "board-a"), "{orders:?}");
    v["units"][0]["occupants"] = 1.into();
    assert!(
        race.step(v.clone(), "depart")
            .1
            .events
            .contains(&"outing_sail")
    );
    v["units"][0]["x"] = 15.into();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"drop","kind":"unload","unit":"b"}));
    let mut guarded = v.clone();
    guarded["enemies"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"guard","type":"APOC",
        "owner":"east","category":"vehicle","x":18,"y":6,"health":100}));
    assert!(!race.step(guarded, "guarded").0.iter().any(|a| a == "drop"));
    v["units"][0]["x"] = 11.into();
    assert!(
        race.step(v.clone(), "clear")
            .1
            .events
            .contains(&"outing_sail")
    );
    v["units"][0]["x"] = 15.into();
    assert_eq!(race.step(v.clone(), "land").0, ["drop"]);
    v["units"][0]["occupants"] = 0.into();
    v["units"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"a2","type":"SENGINEER",
        "category":"infantry","x":15,"y":6,"health":100,"capabilities":["march"]}));
    v["actions"][1] = json!({"id":"stale","kind":"capture","unit":"a2","target":"theirs"});
    v["enemies"][0]["id"] = "current".into();
    let (orders, _) = race.step(v.clone(), "no token");
    assert!(!orders.iter().any(|o| o == "stale"), "{orders:?}");
    v["actions"].as_array_mut().unwrap().pop();
    v["actions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"claim","kind":"capture",
        "unit":"a2","target":"current"}));
    let (orders, tasks) = race.step(v, "claim");
    assert_eq!(orders, ["claim"]);
    assert_eq!(tasks.verified, 0);
}

#[test]
fn an_open_neutral_derrick_still_takes_the_pier_before_a_closer_rival() {
    let mut race = Race {
        rules: SINGLE,
        ..Default::default()
    };
    let mut v = disputed(100);
    v["neutralBuildings"] =
        json!([{"id":"neutral","type":"CAOILD","category":"building","x":19,"y":5,"health":100}]);
    race.step(v, "field");
    assert_eq!(
        race.air.outing.lift.map(|(_, goal)| goal),
        Some(Cell(19, 5))
    );
}

#[test]
fn a_late_return_ignores_a_guarded_neighbor_and_an_unstaffable_survey_but_respects_an_alarm() {
    let mut race = Race {
        now: 530,
        rules: SINGLE,
        ..Default::default()
    };
    let mut v = disputed(100);
    v["enemies"].as_array_mut().unwrap().extend([
        json!({"id":"near","type":"CAOILD","category":"building","owner":"east","x":12,"y":11,"health":100}),
        json!({"id":"guard","type":"APOC","category":"vehicle","owner":"east","x":8,"y":17,"health":100}),
    ]);
    race.step(v.clone(), "offshore");
    assert_eq!(
        race.air.outing.lift.map(|(_, goal)| goal),
        Some(Cell(16, 5))
    );
    let (orders, tasks) = race.step(v.clone(), "offshore alert");
    assert_eq!(tasks.assessment.oil_jobs, 1);
    assert!(!orders.iter().any(|o| o == "hire"), "{orders:?}");
    let (orders, tasks) = race.step(v, "offshore");
    assert_eq!(tasks.assessment.oil_jobs, 1);
    assert_eq!(orders, ["hire"]);
}
